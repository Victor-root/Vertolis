use std::rc::Rc;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use serde_json::Value;
use serde_json::json;
use tokio::time::timeout;
use uuid::Uuid;

use crate::agent::Agent;
use crate::agent::AgentListener;
use crate::disk;
use crate::engine::Engine;
use crate::message::Request;
use crate::paths::Installed;
use crate::paths::User;
use crate::session::Session;
use crate::settings::Settings;

const START_TIMEOUT: Duration = Duration::from_secs(300);
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

struct Running {
    engine: Engine,
    agent: Agent,
    last_used: Instant,
}

/// Starts Android when something needs it and stops it when nothing does.
pub struct Android {
    installed: Installed,
    user: User,
    session: Rc<Session>,
    running: Option<Running>,
}

impl Android {
    pub fn new(user: User, session: Rc<Session>) -> Result<Self> {
        Ok(Self {
            installed: Installed::locate()?,
            user,
            session,
            running: None,
        })
    }

    pub async fn handle(&mut self, request: Request) -> Result<Value> {
        match request {
            Request::Launch { package } => {
                self.started().await?;
                self.session.launch(&package).await?;
                Ok(Value::Null)
            }
            Request::Apps => self.started().await?.agent.apps().await,
            Request::Status => Ok(json!({"running": self.is_running()})),
            Request::Stop => {
                self.stop().await?;
                Ok(Value::Null)
            }
        }
    }

    fn is_running(&mut self) -> bool {
        if self
            .running
            .as_mut()
            .is_some_and(|running| running.engine.has_stopped())
        {
            self.running = None;
            self.session.end();
        }
        self.running.is_some()
    }

    async fn started(&mut self) -> Result<&mut Running> {
        if !self.is_running() {
            self.running = Some(self.start().await?);
        }
        let Some(running) = &mut self.running else {
            bail!("Android did not start");
        };
        running.last_used = Instant::now();
        Ok(running)
    }

    async fn start(&self) -> Result<Running> {
        let settings = Settings::load(&self.user.settings)?;
        disk::create_data_disk(&self.user.data_disk, &self.installed.data_table)?;

        let host_id = Uuid::new_v4().to_string();
        let listener = AgentListener::new(&host_id)?;
        let mut engine = Engine::start(
            &self.installed,
            &self.user,
            &settings,
            &host_id,
            self.session.window_owner(),
        )?;
        let (agent, contents) = tokio::select! {
            agent = timeout(START_TIMEOUT, listener.accept()) => agent??,
            status = engine.wait() => bail!(
                "the engine stopped while Android was starting ({}), see {}",
                status?,
                self.user.engine_log.display()
            ),
        };
        self.session.follow(agent.clone(), contents).await?;
        Ok(Running {
            engine,
            agent,
            last_used: Instant::now(),
        })
    }

    /// Powers Android off. If it does not cooperate, the engine is ended and the reason returned.
    pub async fn stop(&mut self) -> Result<()> {
        let Some(mut running) = self.running.take() else {
            return Ok(());
        };
        self.session.end();
        running
            .agent
            .shutdown()
            .await
            .context("Android refused to power off and was ended")?;
        timeout(STOP_TIMEOUT, running.engine.wait())
            .await
            .context("Android took too long to power off and was ended")??;
        Ok(())
    }

    /// Called at regular intervals to give the memory back once every app has been closed a while.
    pub async fn stop_if_idle(&mut self) -> Result<()> {
        let Some(idle_timeout) = Settings::load(&self.user.settings)?.idle_timeout() else {
            return Ok(());
        };
        if !self.is_running() {
            return Ok(());
        }
        let Some(running) = &mut self.running else {
            return Ok(());
        };
        if self.session.has_windows() {
            running.last_used = Instant::now();
        } else if running.last_used.elapsed() >= idle_timeout {
            self.stop().await?;
        }
        Ok(())
    }
}
