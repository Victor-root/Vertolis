use std::io;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::Mutex;
use tokio::time::interval;
use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;

use crate::android::Android;
use crate::client;
use crate::message;
use crate::message::Reply;

const IDLE_CHECK: Duration = Duration::from_secs(30);

/// Serves the commands of this user until Windows closes the session.
pub async fn run() -> Result<()> {
    let name = client::pipe_name()?;
    let mut pipe = match listen(&name, true) {
        Ok(pipe) => pipe,
        // Another copy already serves this user.
        Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let android = Rc::new(Mutex::new(Android::new()?));
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async move {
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
                            let _ = android.stop_if_idle().await;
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
    let reply = match android.lock().await.handle(request).await {
        Ok(result) => Reply::Result(result),
        Err(e) => Reply::Error(format!("{e:#}")),
    };
    message::write(&mut client, &reply).await
}
