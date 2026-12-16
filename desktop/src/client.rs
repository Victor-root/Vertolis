use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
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
use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;
use windows_sys::Win32::Foundation::HANDLE_FLAG_INHERIT;
use windows_sys::Win32::Foundation::SetHandleInformation;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::message;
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
    message::write(&mut pipe, request).await?;
    match message::read(&mut pipe).await? {
        Reply::Result(result) => Ok(result),
        Reply::Error(error) => bail!(error),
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

fn is(error: &io::Error, code: u32) -> bool {
    error.raw_os_error() == Some(code as i32)
}

fn start_background() -> Result<()> {
    release_output()?;
    Command::new(std::env::current_exe()?)
        .arg(BACKGROUND_COMMAND)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .context("cannot start the background program")?;
    Ok(())
}

/// Keeps the background program from inheriting the output of this one. A caller that reads the output
/// until its end would otherwise wait for as long as the background program runs.
fn release_output() -> Result<()> {
    for handle in [io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {
        // SAFETY: the handle is null or stays open for the life of the process.
        if !handle.is_null() && unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) } == 0 {
            return Err(io::Error::last_os_error()).context("cannot detach the background program");
        }
    }
    Ok(())
}
