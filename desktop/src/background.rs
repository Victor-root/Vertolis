use std::io;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use serde_json::Value;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::Mutex;
use tokio::time::interval;
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
use windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
use windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;

use crate::android::Android;
use crate::client;
use crate::desktop::Desktop;
use crate::installer;
use crate::library::Library;
use crate::message;
use crate::message::Reply;
use crate::message::Request;
use crate::paths::User;
use crate::placement::Placements;
use crate::session::Session;
use crate::shell;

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
    let (desktop, events) = Desktop::start(Placements::load(user.windows.clone()))?;
    let session = Rc::new(Session::new(
        desktop,
        user.icons.clone(),
        Library::load(user.library.clone(), user.icons.clone())?,
    ));
    let android = Rc::new(Mutex::new(Android::new(user, session.clone())?));
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async move {
            tokio::task::spawn_local(session.obey(events, android.clone()));
            let mut idle_check = interval(IDLE_CHECK);
            loop {
                tokio::select! {
                    connected = pipe.connect() => {
                        let next = listen(&name, false)?;
                        let client = std::mem::replace(&mut pipe, next);
                        if connected.is_ok() {
                            tokio::task::spawn_local(serve(client, android.clone()));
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

async fn serve(mut client: NamedPipeServer, android: Rc<Mutex<Android>>) -> Result<()> {
    let request = message::read(&mut client).await?;
    let result = answer(request, &mut client, &android).await;
    let reply = match result {
        Ok(result) => Reply::Result(result),
        Err(e) => Reply::Error(format!("{e:#}")),
    };
    message::write(&mut client, &reply).await
}

async fn answer(request: Request, client: &mut NamedPipeServer, android: &Mutex<Android>) -> Result<Value> {
    match request {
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
