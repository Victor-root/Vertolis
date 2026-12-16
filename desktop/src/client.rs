use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::process::Stdio;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use serde_json::Value;
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::net::windows::named_pipe::NamedPipeClient;
use tokio::time::sleep;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::Foundation::ERROR_PIPE_BUSY;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Foundation::HANDLE_FLAG_INHERIT;
use windows::Win32::Foundation::HANDLE_FLAGS;
use windows::Win32::Foundation::SetHandleInformation;
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::ASFW_ANY;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::message;
use crate::message::Decision;
use crate::message::Reply;
use crate::message::Request;

pub const BACKGROUND_COMMAND: &str = "background";
const CONNECT_ATTEMPTS: u32 = 50;
const CONNECT_PAUSE: Duration = Duration::from_millis(100);

/// Each Windows user has a separate Android.
pub fn pipe_name() -> Result<String> {
    let user = std::env::var("USERNAME").context("USERNAME is not set")?;
    Ok(format!(r"\\.\pipe\vertolis-{user}"))
}

/// Asks the background program, after starting it if needed.
pub async fn send(request: &Request) -> Result<Value> {
    let mut pipe = connect().await?;
    // The user started this program, so it may hand the keyboard over to the window of the app.
    // SAFETY: trivially safe. Refused when this program is not in front, which changes nothing.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    message::write(&mut pipe, request).await?;
    match message::read(&mut pipe).await? {
        Reply::Result(result) => Ok(result),
        Reply::Error(error) => bail!(error),
        Reply::Progress(_) | Reply::Package(_) => bail!("unexpected reply"),
    }
}

/// Installs an app without asking, unless Android would refuse it.
pub async fn install(path: &Path) -> Result<()> {
    let mut pipe = connect().await?;
    message::write(&mut pipe, &Request::Install { path: path.into() }).await?;
    loop {
        match message::read(&mut pipe).await? {
            Reply::Progress(_) => {}
            Reply::Package(details) => {
                if let Some(problem) = details["problem"].as_str() {
                    message::write(&mut pipe, &Decision::Cancel).await?;
                    bail!("this app cannot be installed: {problem}");
                }
                println!("{} {}", details["package"], details["version"]);
                message::write(&mut pipe, &Decision::Install).await?;
            }
            Reply::Result(_) => return Ok(()),
            Reply::Error(error) => bail!(error),
        }
    }
}

async fn connect() -> Result<NamedPipeClient> {
    let name = pipe_name()?;
    let mut started = false;
    for _ in 0..CONNECT_ATTEMPTS {
        match ClientOptions::new().open(&name) {
            Ok(pipe) => return Ok(pipe),
            Err(e) if is(&e, ERROR_FILE_NOT_FOUND) && !started => {
                start_background()?;
                started = true;
            }
            Err(e) if is(&e, ERROR_FILE_NOT_FOUND) || is(&e, ERROR_PIPE_BUSY) => {}
            Err(e) => return Err(e).context("cannot reach the background program"),
        }
        sleep(CONNECT_PAUSE).await;
    }
    bail!("the background program does not answer")
}

fn is(error: &io::Error, code: WIN32_ERROR) -> bool {
    error.raw_os_error() == Some(code.0 as i32)
}

fn start_background() -> Result<()> {
    release_output()?;
    Command::new(std::env::current_exe()?)
        .arg(BACKGROUND_COMMAND)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .context("cannot start the background program")?;
    Ok(())
}

/// Keeps the background program from inheriting the output of this one. A caller that reads the output
/// until its end would otherwise wait for as long as the background program runs.
fn release_output() -> Result<()> {
    for handle in [io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {
        if !handle.is_null() {
            // SAFETY: the handle stays open for the life of the process.
            unsafe { SetHandleInformation(HANDLE(handle), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) }
                .context("cannot detach the background program")?;
        }
    }
    Ok(())
}
