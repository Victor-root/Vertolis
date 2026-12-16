//! Installs and removes apps, in a conversation with the program that asked for it.

use std::path::Path;
use std::time::Instant;

use anyhow::Context;
use anyhow::Result;
use tokio::fs::File;
use tokio::io::AsyncRead;
use tokio::io::AsyncWrite;

use crate::agent::Agent;
use crate::message;
use crate::message::Decision;
use crate::message::Reply;

/// Sends the file to Android, tells what is in it, then installs it once the user agrees.
pub async fn install(
    client: &mut (impl AsyncRead + AsyncWrite + Unpin),
    agent: &Agent,
    path: &Path,
) -> Result<()> {
    let file = File::open(path)
        .await
        .with_context(|| format!("cannot read {}", path.display()))?;
    let size = file.metadata().await?.len();
    let started = Instant::now();
    log::info!("sending {}, {} MB", path.display(), size >> 20);
    let (progress, mut steps) = tokio::sync::watch::channel(0.0);
    let mut receiving = std::pin::pin!(agent.receive(file, progress));
    let details = loop {
        tokio::select! {
            details = &mut receiving => break details?,
            Ok(()) = steps.changed() => {
                let sent = *steps.borrow_and_update();
                message::write(client, &Reply::Progress(sent)).await?;
            }
        }
    };
    log::info!(
        "{} {} read in {} ms, installed: {}, problem: {}",
        details["package"],
        details["version"],
        started.elapsed().as_millis(),
        details["installed_version"],
        details["problem"]
    );
    let file = details["id"]
        .as_str()
        .context("Android lost the file")?
        .to_string();
    let installed = async {
        message::write(client, &Reply::Package(details)).await?;
        // A client that goes away has not agreed.
        if message::read::<Decision>(client).await? == Decision::Install {
            let started = Instant::now();
            agent.install(&file).await?;
            log::info!("installed in {} ms", started.elapsed().as_millis());
        }
        Ok(())
    }
    .await;
    agent.discard(&file).await?;
    installed
}
