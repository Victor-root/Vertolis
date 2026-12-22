use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use anyhow::Result;
use anyhow::anyhow;
use anyhow::bail;
use log::Level;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::fs::File;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::ReadHalf;
use tokio::io::WriteHalf;
use tokio::io::split;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::Mutex;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tokio::task::spawn_local;
use tokio::time::timeout;

use crate::app::App;
use crate::battery::Battery;
use crate::clipboard::Copied;
use crate::desktop::Area;
use crate::desktop::Pointer;
use crate::home::Cover;
use crate::journal;
use crate::keyboard::Keymap;
use crate::library::InstalledApp;
use crate::message;
use crate::message::Button;
use crate::notifications::Notification;
use crate::notifications::Reaction;
use crate::preferences::Preferences;
use crate::resources::Counters;
use crate::settings::Settings;

const PROTOCOL: u32 = 1;
const PORT: u32 = 7000;
const LAST_PORT: u32 = 7999;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// For what depends on the size of an app.
const WORK_TIMEOUT: Duration = Duration::from_secs(3600);
/// What the agent may write in the journal, beside its own tag.
const LOG_TAGS: [&str; 8] = [
    "adb",
    "frames",
    "install",
    "keyboard",
    "latency",
    "mouse",
    "performance",
    "window",
];
const TRANSFER_BUFFER: usize = 1 << 20;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Incoming {
    Hello {
        protocol: u32,
    },
    Response {
        id: u64,
        result: Option<Value>,
        error: Option<String>,
    },
    Window(WindowContent),
    Apps {
        apps: Vec<InstalledApp>,
    },
    /// The user follows a link to the web.
    Link {
        link: String,
    },
    /// Where the apps wait for connections.
    Ports {
        ports: Vec<u16>,
    },
    Notification(Notification),
    NotificationGone {
        key: String,
    },
    /// The user copied a text.
    Clipboard {
        text: String,
        secret: bool,
    },
    /// For the journal.
    Log {
        tag: String,
        level: String,
        message: String,
    },
}

/// What Android tells without being asked.
pub enum News {
    Window(WindowContent),
    /// All the apps of the user, after each change.
    Apps(Vec<InstalledApp>),
    Link(String),
    /// All the ports of the apps, after each change.
    Ports(Vec<u16>),
    Notification(Notification),
    /// The key of one that Android does not show any more.
    NotificationGone(String),
    Copied(Copied),
}

/// The app in front on a display, if any.
#[derive(Debug, Deserialize)]
pub struct WindowContent {
    pub display: u32,
    pub app: Option<App>,
    pub task: Option<u32>,
}

/// Waits for Android.
pub struct AgentListener {
    pipe: NamedPipeServer,
    host_id: String,
}

impl AgentListener {
    pub fn new(host_id: &str) -> Result<Self> {
        Ok(Self {
            pipe: listen(host_id, PORT)?,
            host_id: host_id.into(),
        })
    }

    /// Returns the agent and its news, until Android stops.
    pub async fn accept(self) -> Result<(Agent, UnboundedReceiver<News>)> {
        let mut pipe = self.pipe;
        pipe.connect().await?;
        match message::read(&mut pipe).await? {
            Incoming::Hello { protocol: PROTOCOL } => {}
            Incoming::Hello { protocol } => bail!("Android speaks protocol {protocol}, expected {PROTOCOL}"),
            _ => bail!("Android did not introduce itself"),
        }
        let (reader, writer) = split(pipe);
        let pending = Pending::default();
        let (news, news_receiver) = unbounded_channel();
        spawn_local(receive(reader, pending.clone(), news));
        Ok((
            Agent {
                writer: Rc::new(Mutex::new(writer)),
                pending,
                host_id: self.host_id.into(),
                last_port: Rc::new(Cell::new(PORT)),
            },
            news_receiver,
        ))
    }
}

#[derive(Clone, Default)]
struct Pending(Rc<RefCell<PendingRequests>>);

#[derive(Default)]
struct PendingRequests {
    last_id: u64,
    disconnected: bool,
    senders: HashMap<u64, oneshot::Sender<Result<Value>>>,
}

async fn receive(mut reader: ReadHalf<NamedPipeServer>, pending: Pending, news: UnboundedSender<News>) {
    while let Ok(incoming) = message::read(&mut reader).await {
        match incoming {
            Incoming::Response { id, result, error } => {
                // Nobody waits any more for the answer to a request that timed out.
                if let Some(sender) = pending.0.borrow_mut().senders.remove(&id) {
                    let _ = sender.send(match error {
                        Some(error) => Err(anyhow!(error)),
                        None => Ok(result.unwrap_or_default()),
                    });
                }
            }
            Incoming::Window(content) => {
                let _ = news.send(News::Window(content));
            }
            Incoming::Apps { apps } => {
                let _ = news.send(News::Apps(apps));
            }
            Incoming::Link { link } => {
                let _ = news.send(News::Link(link));
            }
            Incoming::Ports { ports } => {
                let _ = news.send(News::Ports(ports));
            }
            Incoming::Notification(notification) => {
                let _ = news.send(News::Notification(notification));
            }
            Incoming::NotificationGone { key } => {
                let _ = news.send(News::NotificationGone(key));
            }
            Incoming::Clipboard { text, secret } => {
                let is_secret = secret;
                let _ = news.send(News::Copied(Copied { text, is_secret }));
            }
            Incoming::Log { tag, level, message } => {
                let tag = LOG_TAGS.iter().find(|known| **known == tag).unwrap_or(&"agent");
                journal::remember(tag, level.parse().unwrap_or(Level::Info), &message);
            }
            Incoming::Hello { .. } => break,
        }
    }
    log::warn!("the agent is gone");
    let mut pending = pending.0.borrow_mut();
    pending.disconnected = true;
    pending.senders.clear();
}

/// The Vertolis app inside Android.
#[derive(Clone)]
pub struct Agent {
    writer: Rc<Mutex<WriteHalf<NamedPipeServer>>>,
    pending: Pending,
    host_id: Rc<str>,
    last_port: Rc<Cell<u32>>,
}

impl Agent {
    pub fn is_connected(&self) -> bool {
        !self.pending.0.borrow().disconnected
    }

    /// Measures how long Android takes to answer.
    pub async fn ping(&self) -> Result<()> {
        self.order(json!({"type": "ping"})).await
    }

    pub async fn use_settings(&self, settings: &Settings) -> Result<()> {
        self.order(json!({
            "type": "settings",
            "detailed_journal": settings.detailed_journal,
            "mouse_as_phone_buttons": settings.mouse_as_phone_buttons,
            "drag_scrolls": settings.drag_scrolls,
            "frame_counter": settings.frame_counter,
            "adb": settings.adb,
            "shared_network": settings.shared_network,
            "shared_clipboard": settings.shared_clipboard,
            "notifications": settings.notifications,
        }))
        .await
    }

    /// Fades the picture of a display out or back in. Returns once it is hidden.
    /// At once over a picture that has already lost its shape, else it fades in.
    pub async fn veil(&self, display: u32, on: bool, at_once: bool) -> Result<()> {
        self.order(json!({"type": "veil", "display": display, "on": on, "at_once": at_once}))
            .await
    }

    pub async fn show_battery(&self, battery: Battery) -> Result<()> {
        self.order(json!({"type": "battery", "battery": battery})).await
    }

    /// Fails if the app cannot be opened.
    pub async fn describe(&self, package: &str) -> Result<App> {
        let app = self
            .request(json!({"type": "describe", "package": package}))
            .await?;
        Ok(serde_json::from_value(app)?)
    }

    pub async fn launch(&self, package: &str, display: u32) -> Result<()> {
        self.order(json!({"type": "launch", "package": package, "display": display}))
            .await
    }

    pub async fn counters(&self) -> Result<Counters> {
        let counters = self.request(json!({"type": "counters"})).await?;
        Ok(serde_json::from_value(counters)?)
    }

    pub async fn apps(&self) -> Result<Value> {
        self.request(json!({"type": "apps"})).await
    }

    pub async fn configure(&self, preferences: &Preferences) -> Result<()> {
        self.order(with_type("configure", preferences)?).await
    }

    pub async fn use_keyboard(&self, keymap: &Keymap) -> Result<()> {
        self.order(with_type("keyboard", keymap)?).await
    }

    /// Types text in the app that has the keyboard.
    pub async fn type_text(&self, text: &str) -> Result<()> {
        self.tell(json!({"type": "type", "text": text})).await
    }

    pub async fn resize(&self, display: u32, area: Area) -> Result<()> {
        self.order(with_area("resize", display, area)).await
    }

    /// Shows the whole phone with a screen of this size, in the top left corner of the display, with
    /// the navigation buttons of Android or without them.
    pub async fn show_phone(
        &self,
        display: u32,
        area: Area,
        buttons: bool,
        cover: Option<&Cover>,
    ) -> Result<()> {
        let mut request = with_area("show_phone", display, area);
        request["buttons"] = buttons.into();
        request["cover"] = serde_json::to_value(cover)?;
        self.order(request).await
    }

    pub async fn press(&self, display: u32, button: Button) -> Result<()> {
        self.tell(json!({"type": "press", "display": display, "button": button}))
            .await
    }

    /// Goes back to a single app on each display.
    pub async fn hide_phone(&self) -> Result<()> {
        self.order(json!({"type": "hide_phone"})).await
    }

    pub async fn go_home(&self) -> Result<()> {
        self.order(json!({"type": "go_home"})).await
    }

    /// Asks or changes something about an installed app.
    pub async fn manage(&self, kind: &str, package: &str) -> Result<Value> {
        self.request(json!({"type": kind, "package": package})).await
    }

    pub async fn allow(&self, package: &str, permission: &str, granted: bool) -> Result<()> {
        self.order(json!({
            "type": "allow",
            "package": package,
            "permission": permission,
            "granted": granted,
        }))
        .await
    }

    pub async fn use_high_resolution(&self, package: &str, wanted: bool) -> Result<()> {
        self.order(json!({"type": "use_high_resolution", "package": package, "wanted": wanted}))
            .await
    }

    pub async fn close(&self, task: u32) -> Result<()> {
        self.order(json!({"type": "close", "task": task})).await
    }

    pub async fn move_pointer(&self, pointer: Pointer) -> Result<()> {
        let mut request = at(pointer, "pointer");
        request["inside"] = pointer.inside.into();
        self.tell(request).await
    }

    /// Movements are in steps of the wheel.
    pub async fn scroll(&self, pointer: Pointer, (horizontal, vertical): (f64, f64)) -> Result<()> {
        let mut request = at(pointer, "scroll");
        request["horizontal"] = horizontal.into();
        request["vertical"] = vertical.into();
        self.tell(request).await
    }

    /// Sends a file on a connection of its own and returns what Android found in it. The file then has an
    /// `id` there, until it is discarded.
    pub async fn receive(&self, file: File, progress: watch::Sender<f64>) -> Result<Value> {
        self.send_file(file, json!({"type": "receive"}), progress).await
    }

    /// Puts a file in the downloads of Android, under this name or a close one.
    pub async fn save_file(&self, path: &Path) -> Result<()> {
        let name = path
            .file_name()
            .context("this file has no name")?
            .to_string_lossy();
        let request = json!({"type": "save_file", "name": name});
        self.send_file(File::open(path).await?, request, watch::Sender::new(0.0))
            .await
            .map(drop)
    }

    /// Writes a picture of the whole phone, in PNG.
    pub async fn screenshot(&self, path: &Path) -> Result<()> {
        self.fetch_file(json!({"type": "screenshot"}), path).await
    }

    pub async fn start_recording(&self) -> Result<()> {
        self.order(json!({"type": "start_recording"})).await
    }

    /// Writes the video of the whole phone since the recording started, in MP4.
    pub async fn stop_recording(&self, path: &Path) -> Result<()> {
        self.fetch_file(json!({"type": "stop_recording"}), path).await
    }

    /// Shows a short message over the app in front.
    pub async fn say(&self, text: &str) -> Result<()> {
        self.tell(json!({"type": "say", "text": text})).await
    }

    async fn send_file(
        &self,
        mut file: File,
        mut request: Value,
        progress: watch::Sender<f64>,
    ) -> Result<Value> {
        let size = file.metadata().await?.len();
        let port = self.next_port();
        let mut pipe = listen(&self.host_id, port)?;
        request["port"] = port.into();
        request["size"] = size.into();
        let transfer = async {
            pipe.connect().await?;
            let mut buffer = vec![0; TRANSFER_BUFFER];
            let mut sent = 0;
            loop {
                let count = file.read(&mut buffer).await?;
                if count == 0 {
                    break;
                }
                pipe.write_all(&buffer[..count]).await?;
                sent += count as u64;
                progress.send_replace(sent as f64 / size as f64);
            }
            // The pipe stays open until the answer comes, for what Android has not read yet.
            std::future::pending::<Result<Value>>().await
        };
        tokio::select! {
            result = transfer => result,
            answer = self.request_within(WORK_TIMEOUT, request) => answer,
        }
    }

    /// Writes a file that Android sends on a connection of its own, and answers once it is sent.
    async fn fetch_file(&self, mut request: Value, path: &Path) -> Result<()> {
        let port = self.next_port();
        let mut pipe = listen(&self.host_id, port)?;
        request["port"] = port.into();
        let mut file = File::create(path).await?;
        let transfer = async {
            pipe.connect().await?;
            tokio::io::copy(&mut pipe, &mut file).await?;
            file.flush().await?;
            anyhow::Ok(())
        };
        let answer = self.request_within(WORK_TIMEOUT, request);
        tokio::pin!(transfer, answer);
        // Android answers once it has sent everything, unless it fails before it connects.
        let fetched = tokio::select! {
            sent = &mut transfer => match sent {
                Ok(()) => answer.await.map(drop),
                Err(error) => Err(error),
            },
            answered = &mut answer => match answered {
                Ok(_) => transfer.await,
                Err(error) => Err(error),
            },
        };
        if fetched.is_err() {
            let _ = tokio::fs::remove_file(path).await;
        }
        fetched
    }

    /// Opens a connection to a port of Android itself.
    pub async fn connect_to(&self, target: u16) -> Result<NamedPipeServer> {
        let port = self.next_port();
        let pipe = listen(&self.host_id, port)?;
        self.tell(json!({"type": "relay", "port": port, "target": target}))
            .await?;
        timeout(REQUEST_TIMEOUT, pipe.connect()).await??;
        Ok(pipe)
    }

    pub async fn copy(&self, copied: &Copied) -> Result<()> {
        self.tell(json!({"type": "clipboard", "text": copied.text, "secret": copied.is_secret}))
            .await
    }

    pub async fn react(&self, reaction: &Reaction) -> Result<()> {
        let (kind, key) = match reaction {
            Reaction::Open(key) => ("open_notification", key),
            Reaction::Dismiss(key) => ("dismiss_notification", key),
        };
        self.order(json!({"type": kind, "key": key})).await
    }

    /// Makes this public key the only one that adb accepts.
    pub async fn allow_adb(&self, key: &str) -> Result<()> {
        self.order(json!({"type": "allow_adb", "key": key})).await
    }

    /// Installs an app that comes with Vertolis, without any question.
    pub async fn install_file(&self, path: &Path) -> Result<()> {
        let details = self
            .receive(File::open(path).await?, watch::Sender::new(0.0))
            .await?;
        let file = details["id"].as_str().context("Android lost the file")?;
        self.install(file).await
    }

    pub async fn install(&self, file: &str) -> Result<()> {
        self.request_within(WORK_TIMEOUT, json!({"type": "install", "file": file}))
            .await
            .map(drop)
    }

    pub async fn discard(&self, file: &str) -> Result<()> {
        self.order(json!({"type": "discard", "file": file})).await
    }

    /// Gives the app every permission that it asks for, and lets it work in the background without limit.
    pub async fn trust(&self, package: &str) -> Result<()> {
        self.request_within(WORK_TIMEOUT, json!({"type": "trust", "package": package}))
            .await
            .map(drop)
    }

    pub async fn uninstall(&self, package: &str) -> Result<()> {
        self.request_within(WORK_TIMEOUT, json!({"type": "uninstall", "package": package}))
            .await
            .map(drop)
    }

    pub async fn shutdown(&self) -> Result<()> {
        self.order(json!({"type": "shutdown"})).await
    }

    /// Without an `id` Android does not answer, so that what the user does never waits.
    async fn tell(&self, message: Value) -> Result<()> {
        timeout(REQUEST_TIMEOUT, async {
            message::write(&mut *self.writer.lock().await, &message).await
        })
        .await
        .context("Android does not answer")?
    }

    async fn order(&self, request: Value) -> Result<()> {
        self.request(request).await.map(drop)
    }

    /// Each transfer has its own port, as Windows could still hold the pipe of the previous one.
    fn next_port(&self) -> u32 {
        let port = self.last_port.get() % LAST_PORT + 1;
        self.last_port.set(port.max(PORT + 1));
        self.last_port.get()
    }

    async fn request(&self, request: Value) -> Result<Value> {
        self.request_within(REQUEST_TIMEOUT, request).await
    }

    async fn request_within(&self, limit: Duration, mut request: Value) -> Result<Value> {
        let (sender, receiver) = oneshot::channel();
        let kind = request["type"].to_string();
        let sent = Instant::now();
        {
            let mut pending = self.pending.0.borrow_mut();
            pending.last_id += 1;
            request["id"] = pending.last_id.into();
            let id = pending.last_id;
            pending.senders.insert(id, sender);
        }
        let result = timeout(limit, async {
            message::write(&mut *self.writer.lock().await, &request).await?;
            receiver.await.context("Android closed the connection")?
        })
        .await
        .context("Android does not answer")
        .flatten();
        match &result {
            Ok(_) => log::debug!("{kind} took {:.1} ms", milliseconds(sent)),
            Err(e) => log::warn!("{kind} failed after {:.1} ms: {e:#}", milliseconds(sent)),
        }
        result
    }
}

fn milliseconds(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

fn at(pointer: Pointer, kind: &str) -> Value {
    json!({
        "type": kind,
        "display": pointer.display,
        "x": pointer.x,
        "y": pointer.y,
        "keys": pointer.keys,
    })
}

fn with_area(kind: &str, display: u32, area: Area) -> Value {
    json!({
        "type": kind,
        "display": display,
        "width": area.width,
        "height": area.height,
        "density": area.density,
    })
}

fn with_type(kind: &str, content: &impl Serialize) -> Result<Value> {
    let mut request = serde_json::to_value(content)?;
    request["type"] = kind.into();
    Ok(request)
}

/// The engine turns the connections that Android opens to a port into this named pipe.
fn listen(host_id: &str, port: u32) -> Result<NamedPipeServer> {
    Ok(ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .max_instances(1)
        .create(format!(r"\\.\pipe\{host_id}\vsock-{port}"))?)
}
