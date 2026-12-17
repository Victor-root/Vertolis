//! Brings connections of this computer, or of its network, to programs inside Android.

use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use tokio::io::copy;
use tokio::io::split;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::task::AbortHandle;
use tokio::task::spawn_local;
use tokio::time::sleep;

use crate::agent::Agent;

const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

/// Accepts connections while it exists. Those that are open live on until one side ends them.
pub struct Relay {
    task: AbortHandle,
    /// Shared with each open connection.
    connections: Rc<()>,
}

impl Relay {
    /// `target` is the port in Android. A client that has said everything may wait this long for the end of
    /// the answer.
    pub fn start(listener: TcpListener, agent: Agent, target: u16, patience: Duration) -> Self {
        let connections = Rc::new(());
        let open = connections.clone();
        let task = spawn_local(async move {
            loop {
                let stream = match listener.accept().await {
                    Ok((stream, _)) => stream,
                    // Windows reports here a client that left too soon.
                    Err(e) => {
                        log::debug!("a connection to port {target} of Android is lost: {e}");
                        sleep(ACCEPT_PAUSE).await;
                        continue;
                    }
                };
                let (agent, open) = (agent.clone(), open.clone());
                spawn_local(async move {
                    let _open = open;
                    if let Err(e) = join(stream, agent, target, patience).await {
                        log::debug!("connection to port {target} of Android ended: {e:#}");
                    }
                });
            }
        });
        Self {
            task: task.abort_handle(),
            connections,
        }
    }

    pub fn is_used(&self) -> bool {
        // This one and the one of the task that accepts.
        Rc::strong_count(&self.connections) > 2
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn join(stream: TcpStream, agent: Agent, target: u16, patience: Duration) -> Result<()> {
    stream.set_nodelay(true)?;
    let (mut from_client, mut to_client) = stream.into_split();
    let (mut from_android, mut to_android) = split(agent.connect_to(target).await?);
    // The connection can outlive it.
    drop(agent);
    let questions = async {
        // Nothing tells Android that the client has finished, the pipe can only be closed as a whole.
        copy(&mut from_client, &mut to_android).await?;
        sleep(patience).await;
        Ok(())
    };
    tokio::select! {
        result = questions => result,
        result = copy(&mut from_android, &mut to_client) => Ok(result.map(drop)?),
    }
}
