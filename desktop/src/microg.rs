//! microG, the free replacement of the services of Google, which apps of Google Play often need. Vertolis
//! downloads it from its makers when the user turns it on, and installs it in Android. The image of Android
//! lets it pass for the services of Google, see `image/services`.

use std::io;
use std::io::Read;
use std::path::PathBuf;

use anyhow::Result;
use anyhow::anyhow;
use anyhow::bail;
use tokio::io::AsyncWrite;
use tokio::sync::watch;
use tokio::task::spawn_blocking;

use crate::agent::Agent;
use crate::download::Transfer;
use crate::download::sha256;
use crate::message;
use crate::message::Reply;
use crate::text::Text;

const RELEASE: &str = "https://github.com/microg/GmsCore/releases/download/v0.3.18.252432";
const READ_SIZE: usize = 1 << 16;
/// Vertolis installed it, and may remove it.
const INSTALLED_MARK: &str = "installed";

struct Package {
    name: &'static str,
    file: &'static str,
    size: u64,
    sha256: &'static str,
}

/// The services, then what passes for Google Play, which some apps look for.
const PACKAGES: [Package; 2] = [
    Package {
        name: "com.google.android.gms",
        file: "com.google.android.gms-252432036.apk",
        size: 108_520_063,
        sha256: "1094fa60ace2367ac52bd08d1bd4f33fa8144ba930e355121b28234b8ebbf382",
    },
    Package {
        name: "com.android.vending",
        file: "com.android.vending-84022636.apk",
        size: 4_212_484,
        sha256: "3f1bde2f72bca746fbb53b61a32c2a85fcb026f886ee96d6fe9a05de9a6c6d5b",
    },
];

pub struct MicroG {
    directory: PathBuf,
}

impl MicroG {
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    pub fn is_downloaded(&self) -> bool {
        PACKAGES.iter().all(|package| self.path(package).exists())
    }

    /// Writes the files and tells the client how far it is. Stops if the client goes away.
    pub async fn download(&self, client: &mut (impl AsyncWrite + Unpin)) -> Result<()> {
        log::info!("downloading microG from {RELEASE}");
        // An earlier version may be there.
        let _ = std::fs::remove_dir_all(&self.directory);
        std::fs::create_dir_all(&self.directory)?;
        let total = PACKAGES.iter().map(|package| package.size).sum::<u64>() as f64;
        let mut done = 0;
        for package in &PACKAGES {
            let mut transfer = Transfer::start(&format!("{RELEASE}/{}", package.file), 0)?;
            let (output, mut errors) = transfer.outputs()?;
            let (progress, mut steps) = watch::channel(0);
            let size = package.size;
            let mut reading = spawn_blocking(move || read(output, size, &progress));
            let content = loop {
                tokio::select! {
                    content = &mut reading => break content?,
                    Ok(()) = steps.changed() => {
                        let received = *steps.borrow_and_update();
                        message::write(client, &Reply::Progress((done + received) as f64 / total)).await?;
                    }
                }
            };
            drop(transfer);
            let content = content
                .map_err(anyhow::Error::from)
                .and_then(|content| match sha256(&content) == package.sha256 {
                    true => Ok(content),
                    false => bail!("{} is not the expected one", package.file),
                })
                .map_err(|e| {
                    let mut reason = String::new();
                    let _ = errors.read_to_string(&mut reason);
                    log::error!("microG could not be downloaded: {e:#} {reason}");
                    anyhow!(Text::NotDownloaded.localized())
                })?;
            let path = self.path(package);
            let partial = path.with_extension("partial");
            std::fs::write(&partial, content)?;
            std::fs::rename(&partial, path)?;
            done += package.size;
        }
        log::info!("microG is ready to install");
        Ok(())
    }

    /// Installs it when the user wants it and it is not there, removes it when the user no longer wants it.
    /// A microG that the user installed is left alone.
    pub async fn follow(&self, agent: &Agent, wanted: bool) -> Result<()> {
        let mark = self.directory.join(INSTALLED_MARK);
        for package in &PACKAGES {
            let is_installed = agent.describe(package.name).await.is_ok();
            if wanted && !is_installed {
                agent.install_file(&self.path(package)).await?;
                agent.trust(package.name).await?;
                std::fs::write(&mark, [])?;
                log::info!("{} is installed", package.name);
            } else if !wanted && is_installed && mark.exists() {
                agent.uninstall(package.name).await?;
                log::info!("{} is removed", package.name);
            }
        }
        if !wanted {
            let _ = std::fs::remove_file(mark);
        }
        Ok(())
    }

    fn path(&self, package: &Package) -> PathBuf {
        self.directory.join(package.file)
    }
}

fn read(mut source: impl Read, size: u64, progress: &watch::Sender<u64>) -> io::Result<Vec<u8>> {
    let mut content = Vec::with_capacity(size as usize);
    let mut part = [0; READ_SIZE];
    loop {
        let count = source.read(&mut part)?;
        if count == 0 {
            return Ok(content);
        }
        content.extend_from_slice(&part[..count]);
        progress.send_replace(content.len() as u64);
    }
}
