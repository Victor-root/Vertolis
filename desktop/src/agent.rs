use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use anyhow::anyhow;
use anyhow::bail;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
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
use tokio::task::spawn_local;
use tokio::time::timeout;

use crate::app::App;
use crate::desktop::Area;
use crate::message;

const PROTOCOL: u32 = 1;
const PORT: u32 = 7000;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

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
}

/// The app in front on a display, if any.
#[derive(Debug, Deserialize)]
pub struct WindowContent {
    pub display: u32,
    pub app: Option<App>,
    pub task: Option<u32>,
}

/// Waits for Android. The engine turns a vsock connection to the host into this named pipe.
pub struct AgentListener(NamedPipeServer);

impl AgentListener {
    pub fn new(host_id: &str) -> Result<Self> {
        let name = format!(r"\\.\pipe\{host_id}\vsock-{PORT}");
        Ok(Self(
            ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .max_instances(1)
                .create(name)?,
        ))
    }

    /// Returns the agent and what it tells about its windows, until Android stops.
    pub async fn accept(self) -> Result<(Agent, UnboundedReceiver<WindowContent>)> {
        let mut pipe = self.0;
        pipe.connect().await?;
        match message::read(&mut pipe).await? {
            Incoming::Hello { protocol: PROTOCOL } => {}
            Incoming::Hello { protocol } => bail!("Android speaks protocol {protocol}, expected {PROTOCOL}"),
            Incoming::Response { .. } | Incoming::Window(_) => bail!("Android did not introduce itself"),
        }
        let (reader, writer) = split(pipe);
        let pending = Pending::default();
        let (windows, window_receiver) = unbounded_channel();
        spawn_local(receive(reader, pending.clone(), windows));
        Ok((
            Agent {
                writer: Rc::new(Mutex::new(writer)),
                pending,
            },
            window_receiver,
        ))
    }
}

#[derive(Clone, Default)]
struct Pending(Rc<RefCell<PendingRequests>>);

#[derive(Default)]
struct PendingRequests {
    last_id: u64,
    senders: HashMap<u64, oneshot::Sender<Result<Value>>>,
}

async fn receive(
    mut reader: ReadHalf<NamedPipeServer>,
    pending: Pending,
    windows: UnboundedSender<WindowContent>,
) {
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
                let _ = windows.send(content);
            }
            Incoming::Hello { .. } => break,
        }
    }
    pending.0.borrow_mut().senders.clear();
}

/// The Vertolis app inside Android.
#[derive(Clone)]
pub struct Agent {
    writer: Rc<Mutex<WriteHalf<NamedPipeServer>>>,
    pending: Pending,
}

impl Agent {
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

    pub async fn apps(&self) -> Result<Value> {
        self.request(json!({"type": "apps"})).await
    }

    pub async fn use_theme(&self, dark: bool) -> Result<()> {
        self.order(json!({"type": "theme", "dark": dark})).await
    }

    pub async fn resize(&self, display: u32, area: Area) -> Result<()> {
        self.order(json!({
            "type": "resize",
            "display": display,
            "width": area.width,
            "height": area.height,
            "density": area.density,
        }))
        .await
    }

    pub async fn close(&self, task: u32) -> Result<()> {
        self.order(json!({"type": "close", "task": task})).await
    }

    /// Movements are in steps of the wheel.
    pub async fn scroll(
        &self,
        display: u32,
        (x, y): (i16, i16),
        (horizontal, vertical): (f64, f64),
    ) -> Result<()> {
        self.order(json!({
            "type": "scroll",
            "display": display,
            "x": x,
            "y": y,
            "horizontal": horizontal,
            "vertical": vertical,
        }))
        .await
    }

    pub async fn shutdown(&self) -> Result<()> {
        self.order(json!({"type": "shutdown"})).await
    }

    async fn order(&self, request: Value) -> Result<()> {
        self.request(request).await.map(drop)
    }

    async fn request(&self, mut request: Value) -> Result<Value> {
        let (sender, receiver) = oneshot::channel();
        {
            let mut pending = self.pending.0.borrow_mut();
            pending.last_id += 1;
            request["id"] = pending.last_id.into();
            let id = pending.last_id;
            pending.senders.insert(id, sender);
        }
        timeout(REQUEST_TIMEOUT, async {
            message::write(&mut *self.writer.lock().await, &request).await?;
            receiver.await.context("Android closed the connection")?
        })
        .await
        .context("Android does not answer")?
    }
}
