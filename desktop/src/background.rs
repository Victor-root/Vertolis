use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use log::Level;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::Mutex;
use tokio::time::interval;
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
use windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
use windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;

use crate::agent::Agent;
use crate::android::Android;
use crate::client;
use crate::desktop::Desktop;
use crate::download::Downloads;
use crate::hardware;
use crate::installer;
use crate::journal;
use crate::library::Library;
use crate::message;
use crate::message::Reply;
use crate::message::Request;
use crate::microg::MicroG;
use crate::notifications::Notifications;
use crate::paths::Installed;
use crate::paths::User;
use crate::placement::Placements;
use crate::session::Session;
use crate::settings::Settings;
use crate::shell;
use crate::translator::Translator;

const IDLE_CHECK: Duration = Duration::from_secs(30);

/// Serves the commands of this user until Windows closes the session.
pub async fn run() -> Result<()> {
    let name = client::pipe_name()?;
    let mut pipe = match listen(&name, true) {
        Ok(pipe) => pipe,
        // Another copy already serves this user.
        Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED.0 as i32) => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    // SAFETY: trivially safe, no window exists yet.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };
    shell::initialize()?;
    let user = User::locate()?;
    let path = user.settings.clone();
    let settings = Settings::load(&path).unwrap_or_default();
    journal::start(&user.journal, settings.detailed_journal);
    log::info!("Vertolis {} starts", env!("VERTOLIS_VERSION"));
    for line in hardware::describe().lines() {
        journal::remember("computer", Level::Info, line);
    }
    let (notifications, reactions) = Notifications::new();
    let (desktop, events) = Desktop::start(Placements::load(user.windows.clone()))?;
    let session = Rc::new(Session::new(
        desktop,
        user.icons.clone(),
        Library::load(user.library.clone(), user.icons.clone())?,
        &settings,
        notifications,
    ));
    let installed = Installed::locate()?;
    let downloads = Rc::new(Downloads {
        translator: Translator::new(installed.translator_recipe.clone(), user.translator.clone()),
        microg: MicroG::new(user.microg.clone()),
    });
    let android = Android::new(installed, user, session.clone(), downloads.clone())?;
    let android = Rc::new(Mutex::new(android));
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async move {
            tokio::task::spawn_local(session.clone().obey(events, android.clone()));
            tokio::task::spawn_local(session.clone().react(reactions));
            let mut idle_check = interval(IDLE_CHECK);
            loop {
                tokio::select! {
                    connected = pipe.connect() => {
                        let next = listen(&name, false)?;
                        let client = std::mem::replace(&mut pipe, next);
                        if connected.is_ok() {
                            let keeper = SettingsKeeper {
                                session: session.clone(),
                                path: path.clone(),
                                downloads: downloads.clone(),
                            };
                            tokio::task::spawn_local(serve(client, android.clone(), keeper));
                        }
                    }
                    _ = idle_check.tick() => {
                        // A locked Android is busy with a command, so it is not idle.
                        if let Ok(mut android) = android.try_lock() {
                            let _ = android.look_after().await;
                        }
                    }
                }
            }
        })
        .await
}

fn listen(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    ServerOptions::new()
        .first_pipe_instance(first)
        .reject_remote_clients(true)
        .create(name)
}

async fn serve(
    mut client: NamedPipeServer,
    android: Rc<Mutex<Android>>,
    keeper: SettingsKeeper,
) -> Result<()> {
    let request = message::read(&mut client).await?;
    let result = answer(request, &mut client, &android, &keeper).await;
    let reply = match result {
        Ok(result) => Reply::Result(result),
        Err(e) => {
            log::error!("{e:#}");
            Reply::Error(format!("{e:#}"))
        }
    };
    message::write(&mut client, &reply).await
}

/// Answers at once, even while Android starts.
struct SettingsKeeper {
    session: Rc<Session>,
    path: PathBuf,
    downloads: Rc<Downloads>,
}

impl SettingsKeeper {
    async fn change(&self, changes: Map<String, Value>) -> Result<()> {
        log::info!("new settings: {changes:?}");
        let settings = Settings::load(&self.path)?.with(changes)?;
        settings.save(&self.path)?;
        journal::set_detailed(settings.detailed_journal);
        self.session.use_settings(&settings).await
    }

    async fn manage(&self, android: &Mutex<Android>, kind: &str, package: &str) -> Result<()> {
        let (agent, _work) = android.lock().await.work().await?;
        agent.manage(kind, package).await?;
        self.refresh(package, &agent).await
    }

    async fn refresh(&self, package: &str, agent: &Agent) -> Result<()> {
        self.session.refresh(package, agent).await
    }
}

async fn answer(
    request: Request,
    client: &mut NamedPipeServer,
    android: &Mutex<Android>,
    keeper: &SettingsKeeper,
) -> Result<Value> {
    match request {
        Request::Journal(wanted) => return Ok(journal::view(&wanted)),
        Request::JournalText(wanted) => return Ok(journal::text(&wanted, &hardware::describe()).into()),
        Request::ForgetJournal => journal::forget(),
        Request::Settings => return Ok(serde_json::to_value(Settings::load(&keeper.path)?)?),
        Request::IsDownloaded { download } => return Ok(keeper.downloads.is_downloaded(download)?.into()),
        Request::Download { download } => keeper.downloads.download(download, client).await?,
        Request::ChangeSettings(changes) => keeper.change(changes).await?,
        Request::Overview => return Ok(keeper.session.overview().await),
        Request::Home { place } => keeper.session.set_home(place),
        Request::Press { button } => keeper.session.press(button).await?,
        Request::Screenshot => return Ok(json!({"path": keeper.session.screenshot().await?})),
        Request::StartRecording => keeper.session.start_recording().await?,
        Request::TurnPhone => return Ok(keeper.session.turn_phone().await?.into()),
        Request::VeilPhone { on } => {
            keeper.session.veil_phone(on, false).await;
        }
        Request::StopRecording => return Ok(json!({"path": keeper.session.stop_recording().await?})),
        Request::ChangeApp { package, change } => {
            keeper.session.library().lock().await.change(&package, change)?;
        }
        Request::Refresh { package } => {
            let (agent, _work) = android.lock().await.work().await?;
            keeper.refresh(&package, &agent).await?;
        }
        Request::Allow {
            package,
            permission,
            granted,
        } => {
            let (agent, _work) = android.lock().await.work().await?;
            agent.allow(&package, &permission, granted).await?;
            keeper.refresh(&package, &agent).await?;
        }
        Request::UseHighResolution { package, wanted } => {
            let (agent, _work) = android.lock().await.work().await?;
            agent.use_high_resolution(&package, wanted).await?;
            keeper.refresh(&package, &agent).await?;
        }
        Request::ForceStop { package } => keeper.manage(android, "force_stop", &package).await?,
        Request::ClearCache { package } => keeper.manage(android, "clear_cache", &package).await?,
        Request::ClearData { package } => keeper.manage(android, "clear_data", &package).await?,
        Request::Install { path } => {
            let (agent, _work) = android.lock().await.work().await?;
            installer::install(client, &agent, &path).await?;
        }
        Request::Uninstall { package } => {
            let (agent, _work) = android.lock().await.work().await?;
            agent.uninstall(&package).await?;
        }
        request => return android.lock().await.handle(request).await,
    }
    Ok(Value::Null)
}
