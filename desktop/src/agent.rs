use std::time::Duration;

use anyhow::Result;
use anyhow::bail;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::time::timeout;

use crate::message;

const PROTOCOL: u32 = 1;
const PORT: u32 = 7000;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Incoming {
    Hello {
        protocol: u32,
    },
    Response {
        id: u64,
        result: Option<Value>,
        error: Option<String>,
    },
}

/// Waits for Android. The engine turns a vsock connection to the host into this named pipe.
pub struct AgentListener(NamedPipeServer);

impl AgentListener {
    pub fn new(host_id: &str) -> Result<Self> {
        let name = format!(r"\\.\pipe\{host_id}\vsock-{PORT}");
        Ok(Self(
            ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .max_instances(1)
                .create(name)?,
        ))
    }

    pub async fn accept(self) -> Result<Agent> {
        let mut pipe = self.0;
        pipe.connect().await?;
        match message::read(&mut pipe).await? {
            Incoming::Hello { protocol: PROTOCOL } => Ok(Agent { pipe, last_id: 0 }),
            Incoming::Hello { protocol } => bail!("Android speaks protocol {protocol}, expected {PROTOCOL}"),
            Incoming::Response { .. } => bail!("Android did not introduce itself"),
        }
    }
}

/// The Vertolis app inside Android.
pub struct Agent {
    pipe: NamedPipeServer,
    last_id: u64,
}

impl Agent {
    pub async fn launch(&mut self, package: &str, display: u32) -> Result<()> {
        self.request(json!({"type": "launch", "package": package, "display": display}))
            .await?;
        Ok(())
    }

    pub async fn apps(&mut self) -> Result<Value> {
        self.request(json!({"type": "apps"})).await
    }

    pub async fn has_open_apps(&mut self) -> Result<bool> {
        let apps: Vec<String> = serde_json::from_value(self.request(json!({"type": "open_apps"})).await?)?;
        Ok(!apps.is_empty())
    }

    pub async fn shutdown(&mut self) -> Result<()> {
        self.request(json!({"type": "shutdown"})).await?;
        Ok(())
    }

    async fn request(&mut self, mut request: Value) -> Result<Value> {
        self.last_id += 1;
        let expected = self.last_id;
        request["id"] = expected.into();
        timeout(REQUEST_TIMEOUT, async {
            message::write(&mut self.pipe, &request).await?;
            loop {
                // An answer to a request that timed out can still arrive, it is skipped.
                if let Incoming::Response { id, result, error } = message::read(&mut self.pipe).await?
                    && id == expected
                {
                    return match error {
                        Some(error) => bail!(error),
                        None => Ok(result.unwrap_or_default()),
                    };
                }
            }
        })
        .await?
    }
}
