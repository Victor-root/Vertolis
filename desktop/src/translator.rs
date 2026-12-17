//! Fetches the translator of ARM apps, which belongs to Google and does not come with Vertolis.
//!
//! The recipe, made by `image/arm.py`, tells which blocks of Google's emulator make a small disk with it.

use std::collections::BTreeMap;
use std::io;
use std::io::BufReader;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
use std::process::ChildStderr;
use std::process::ChildStdout;
use std::process::Command;
use std::process::Stdio;

use anyhow::Context;
use anyhow::Result;
use anyhow::anyhow;
use anyhow::bail;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use flate2::read::DeflateDecoder;
use serde::Deserialize;
use tokio::io::AsyncWrite;
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use windows::Win32::Security::Cryptography::BCRYPT_SHA256_ALG_HANDLE;
use windows::Win32::Security::Cryptography::BCryptHash;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::message;
use crate::message::Reply;
use crate::text::Text;

const BLOCK: usize = 4096;
const PROGRESS_STEPS: usize = 200;
const NAME_LENGTH: usize = 8;

#[derive(Deserialize)]
struct Recipe {
    url: String,
    /// Where the compressed image starts in the file of Google.
    start: u64,
    size: usize,
    sha256: String,
    /// Places in the disk and in the image, then how many blocks to copy. In the order of the image.
    runs: Vec<(usize, usize, usize)>,
    /// The blocks that the image does not have, in base64.
    literals: BTreeMap<usize, String>,
}

pub struct Translator {
    recipe: PathBuf,
    directory: PathBuf,
}

impl Translator {
    pub fn new(recipe: PathBuf, directory: PathBuf) -> Self {
        Self { recipe, directory }
    }

    /// The disk to give to Android, once it has been downloaded.
    pub fn disk(&self) -> Result<Option<PathBuf>> {
        let path = self.path(&self.read_recipe()?);
        Ok(path.exists().then_some(path))
    }

    /// Writes the disk and tells the client how far it is. Stops if the client goes away.
    pub async fn download(&self, client: &mut (impl AsyncWrite + Unpin)) -> Result<()> {
        let recipe = self.read_recipe()?;
        let path = self.path(&recipe);
        log::info!("downloading the ARM translator from {}", recipe.url);
        let mut transfer = Transfer::start(&recipe)?;
        let (image, mut errors) = transfer.outputs()?;
        let (progress, mut steps) = watch::channel(0.0);
        let mut assembling = spawn_blocking(move || recipe.assemble(image, &progress));
        let disk = loop {
            tokio::select! {
                disk = &mut assembling => break disk?,
                Ok(()) = steps.changed() => {
                    let done = *steps.borrow_and_update();
                    message::write(client, &Reply::Progress(done)).await?;
                }
            }
        };
        drop(transfer);
        let disk = disk.map_err(|e| {
            let mut reason = String::new();
            let _ = errors.read_to_string(&mut reason);
            log::error!("the ARM translator could not be downloaded: {e:#} {reason}");
            anyhow!(Text::NotDownloaded.localized())
        })?;
        self.save(&disk, &path)?;
        log::info!("the ARM translator is ready");
        Ok(())
    }

    fn save(&self, disk: &[u8], path: &Path) -> Result<()> {
        let _ = std::fs::remove_dir_all(&self.directory);
        std::fs::create_dir_all(&self.directory)?;
        let partial = path.with_extension("partial");
        std::fs::write(&partial, disk).with_context(|| format!("cannot write {}", partial.display()))?;
        std::fs::rename(&partial, path)?;
        Ok(())
    }

    fn read_recipe(&self) -> Result<Recipe> {
        let text =
            std::fs::read(&self.recipe).with_context(|| format!("cannot read {}", self.recipe.display()))?;
        Ok(serde_json::from_slice(&text)?)
    }

    /// The name changes with the content, so that a new recipe does not use an old disk.
    fn path(&self, recipe: &Recipe) -> PathBuf {
        self.directory
            .join(format!("{}.img", &recipe.sha256[..NAME_LENGTH]))
    }
}

/// A download by the program that Windows has for it, which ends with this value.
struct Transfer(Child);

impl Transfer {
    fn start(recipe: &Recipe) -> Result<Self> {
        let system = std::env::var_os("SystemRoot").context("SystemRoot is not set")?;
        let process = Command::new(PathBuf::from(system).join(r"System32\curl.exe"))
            .args(["--fail", "--silent", "--show-error", "--proto", "=https"])
            .args(["--range", &format!("{}-", recipe.start), &recipe.url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .context("cannot start the download")?;
        Ok(Self(process))
    }

    fn outputs(&mut self) -> Result<(ChildStdout, ChildStderr)> {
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

impl Recipe {
    fn assemble(&self, compressed: impl Read, progress: &watch::Sender<f64>) -> Result<Vec<u8>> {
        let mut disk = vec![0; self.size];
        for (index, block) in &self.literals {
            place(&mut disk, *index)?.copy_from_slice(&BASE64_STANDARD.decode(block)?);
        }
        let mut copies = self
            .runs
            .iter()
            .flat_map(|&(target, source, count)| (0..count).map(move |i| (source + i, target + i)))
            .collect::<Vec<_>>();
        // The image can only be read forward, and the disk may need the same block several times.
        copies.sort_unstable();
        let last = copies.last().context("the recipe is empty")?.0;
        let step = last / PROGRESS_STEPS + 1;

        let mut image = DeflateDecoder::new(BufReader::new(compressed));
        let mut block = [0; BLOCK];
        let mut position = 0;
        for (source, target) in copies {
            while position <= source {
                image
                    .read_exact(&mut block)
                    .with_context(|| format!("the image stops at block {position}"))?;
                if position % step == 0 {
                    progress.send_replace(position as f64 / last as f64);
                }
                position += 1;
            }
            place(&mut disk, target)?.copy_from_slice(&block);
        }
        if sha256(&disk) != self.sha256 {
            bail!("the content is not the expected one");
        }
        Ok(disk)
    }
}

fn place(disk: &mut [u8], index: usize) -> io::Result<&mut [u8; BLOCK]> {
    disk.as_chunks_mut::<BLOCK>()
        .0
        .get_mut(index)
        .ok_or_else(|| io::Error::other("the recipe writes outside of the disk"))
}

fn sha256(data: &[u8]) -> String {
    let mut hash = [0; 32];
    // SAFETY: trivially safe, both buffers outlive the call and the constant needs no cleaning.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) };
    debug_assert!(status.is_ok());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::DeflateEncoder;

    use super::*;

    fn image() -> Vec<u8> {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        for value in 0..6 {
            encoder.write_all(&[value; BLOCK]).unwrap();
        }
        encoder.finish().unwrap()
    }

    fn recipe(disk: &[u8]) -> Recipe {
        Recipe {
            url: String::new(),
            start: 0,
            size: disk.len(),
            sha256: sha256(disk),
            // The second one needs a block that the first one already read.
            runs: vec![(2, 1, 3), (1, 2, 1)],
            literals: BTreeMap::from([(0, BASE64_STANDARD.encode([9; BLOCK]))]),
        }
    }

    #[test]
    fn the_disk_follows_the_recipe() {
        let disk = [9, 2, 1, 2, 3, 0].map(|value| [value; BLOCK]).concat();
        let (progress, steps) = watch::channel(0.0);
        assert_eq!(
            recipe(&disk).assemble(image().as_slice(), &progress).unwrap(),
            disk
        );
        assert_eq!(*steps.borrow(), 1.0);
    }

    #[test]
    fn a_wrong_or_short_image_is_refused() {
        let (progress, _) = watch::channel(0.0);
        let disk = vec![7; 6 * BLOCK];
        assert!(recipe(&disk).assemble(image().as_slice(), &progress).is_err());
        assert!(recipe(&disk).assemble(&image()[..10], &progress).is_err());
    }
}
