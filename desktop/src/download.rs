//! Downloads what does not come with Vertolis, from those who make it.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Child;
use std::process::ChildStderr;
use std::process::ChildStdout;
use std::process::Command;
use std::process::Stdio;

use anyhow::Context;
use anyhow::Result;
use tokio::io::AsyncWrite;
use windows::Win32::Security::Cryptography::BCRYPT_SHA256_ALG_HANDLE;
use windows::Win32::Security::Cryptography::BCryptHash;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::message::Download;
use crate::microg::MicroG;
use crate::translator::Translator;

/// A download by the program that Windows has for it, which ends with this value.
pub struct Transfer(Child);

impl Transfer {
    /// Downloads `url` from the byte `start` on.
    pub fn start(url: &str, start: u64) -> Result<Self> {
        let system = std::env::var_os("SystemRoot").context("SystemRoot is not set")?;
        let process = Command::new(PathBuf::from(system).join(r"System32\curl.exe"))
            .args([
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
            ])
            .args(["--range", &format!("{start}-"), url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .context("cannot start the download")?;
        Ok(Self(process))
    }

    pub fn outputs(&mut self) -> Result<(ChildStdout, ChildStderr)> {
        let Self(process) = self;
        process
            .stdout
            .take()
            .zip(process.stderr.take())
            .context("the download has no output")
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        let Self(process) = self;
        let _ = process.kill();
        let _ = process.wait();
    }
}

pub fn sha256(data: &[u8]) -> String {
    let mut hash = [0; 32];
    // SAFETY: trivially safe, both buffers outlive the call and the constant needs no cleaning.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) };
    debug_assert!(status.is_ok());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Everything that Vertolis downloads when the user wants it.
pub struct Downloads {
    pub translator: Translator,
    pub microg: MicroG,
}

impl Downloads {
    pub fn is_downloaded(&self, download: Download) -> Result<bool> {
        Ok(match download {
            Download::Translator => self.translator.disk()?.is_some(),
            Download::MicroG => self.microg.is_downloaded(),
        })
    }

    pub async fn download(&self, download: Download, client: &mut (impl AsyncWrite + Unpin)) -> Result<()> {
        match download {
            Download::Translator => self.translator.download(client).await,
            Download::MicroG => self.microg.download(client).await,
        }
    }
}
