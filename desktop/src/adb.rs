//! Lets adb and Android Studio use Android, for the Windows user who runs it and nobody else.

use std::net::Ipv4Addr;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::task::AbortHandle;
use tokio::task::spawn_local;
use tokio::time::sleep;
use tokio::time::timeout;

use crate::agent::Agent;
use crate::relay::Relay;

/// The one that the Windows Subsystem for Android had.
const PORT: u16 = 58526;
const ANDROID_PORT: u16 = 5555;
/// Where the adb program of the computer takes requests, while it runs.
const PROGRAM_PORT: u16 = 5037;
const INTRODUCTION_PAUSE: Duration = Duration::from_secs(5);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

/// Open while it exists.
pub struct Adb(AbortHandle);

impl Adb {
    pub async fn start(agent: Agent) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT))
            .await
            .with_context(|| format!("port {PORT} is taken"))?;
        log::info!("adb finds Android at 127.0.0.1:{PORT}");
        let relay = Relay::start(listener, agent.clone(), ANDROID_PORT, Duration::ZERO);
        let task = spawn_local(async move {
            let mut allowed = None;
            loop {
                // The first start of adb makes the key, which may come long after this one.
                let key = own_key();
                if key != allowed
                    && let Some(key) = &key
                    && agent.allow_adb(key).await.is_ok()
                {
                    allowed = Some(key.clone());
                }
                // The user then needs no command to find Android in their tools.
                if !relay.is_used() {
                    let _ = ask_program(&format!("host:connect:127.0.0.1:{PORT}")).await;
                }
                sleep(INTRODUCTION_PAUSE).await;
            }
        });
        Ok(Self(task.abort_handle()))
    }
}

impl Drop for Adb {
    fn drop(&mut self) {
        self.0.abort();
        spawn_local(ask_program_quietly(format!("host:disconnect:127.0.0.1:{PORT}")));
    }
}

async fn ask_program_quietly(request: String) {
    let _ = ask_program(&request).await;
}

/// Fails if adb does not run, which is most of the time.
async fn ask_program(request: &str) -> Result<()> {
    let exchange = async {
        let mut program = TcpStream::connect((Ipv4Addr::LOCALHOST, PROGRAM_PORT)).await?;
        let message = format!("{:04x}{request}", request.len());
        program.write_all(message.as_bytes()).await?;
        let mut answer = Vec::new();
        program.read_to_end(&mut answer).await?;
        Ok::<_, std::io::Error>(answer)
    };
    let answer = timeout(ANSWER_TIMEOUT, exchange).await??;
    if !answer.starts_with(b"OKAY") {
        bail!("adb refused {request}");
    }
    log::debug!(
        "{request}: {}",
        String::from_utf8_lossy(answer.get(8..).unwrap_or_default())
    );
    Ok(())
}

/// The public key of the adb program of this Windows user.
fn own_key() -> Option<String> {
    let home = std::env::home_dir()?;
    let key = std::fs::read_to_string(home.join(".android").join("adbkey.pub")).ok()?;
    let key = key.trim();
    (!key.is_empty() && !key.contains('\n')).then(|| key.to_owned())
}
