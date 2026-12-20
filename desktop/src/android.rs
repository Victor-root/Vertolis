use std::rc::Rc;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use serde_json::Value;
use serde_json::json;
use tokio::time::sleep;
use tokio::time::timeout;
use uuid::Uuid;

use crate::agent::Agent;
use crate::agent::AgentListener;
use crate::disk;
use crate::download::Downloads;
use crate::engine::Engine;
use crate::hypervisor;
use crate::message::Request;
use crate::paths::Installed;
use crate::paths::User;
use crate::resources::Resources;
use crate::session::Phase;
use crate::session::Session;
use crate::settings::Place;
use crate::settings::Settings;
use crate::text::Text;

const START_TIMEOUT: Duration = Duration::from_secs(300);
/// Android starts the agent again by itself if it stops.
const RECONNECTION_TIMEOUT: Duration = Duration::from_secs(20);
const LISTEN_PAUSE: Duration = Duration::from_millis(50);
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

const ROOT_PACKAGE: &str = "me.weishu.kernelsu";

struct Running {
    engine: Engine,
    host_id: String,
    agent: Agent,
    last_used: Instant,
    resources: Resources,
}

/// Starts Android when something needs it and stops it when nothing does.
pub struct Android {
    installed: Installed,
    user: User,
    session: Rc<Session>,
    downloads: Rc<Downloads>,
    running: Option<Running>,
    /// Shared with each task in progress, so that Android does not stop during one.
    work: Rc<()>,
}

/// Keeps Android running while it exists.
pub struct Work(#[expect(dead_code)] Rc<()>);

impl Android {
    pub fn new(
        installed: Installed,
        user: User,
        session: Rc<Session>,
        downloads: Rc<Downloads>,
    ) -> Result<Self> {
        Ok(Self {
            installed,
            user,
            session,
            downloads,
            running: None,
            work: Rc::default(),
        })
    }

    /// Starts Android if needed, for a task that does not prevent others.
    pub async fn work(&mut self) -> Result<(Agent, Work)> {
        let agent = self.started().await?.agent.clone();
        Ok((agent, Work(self.work.clone())))
    }

    pub async fn handle(&mut self, request: Request) -> Result<Value> {
        log::info!("{request:?}");
        match request {
            Request::Launch { package, place } => {
                let waiting = match (self.is_running(), place) {
                    (true, _) => None,
                    (false, Place::Phone) if self.session.has_home() => None,
                    (false, Place::Phone) => Some(self.session.wait_for_phone()),
                    (false, Place::Window) => self.session.wait_for(&package).await,
                };
                self.started().await?;
                // Closing the window while it waits gives the app up.
                if waiting.as_ref().is_none_or(|waiting| waiting.is_open()) {
                    // The engine shows one window at a time, the one that the user asks for.
                    match place {
                        Place::Phone => self.session.open_phone(true).await?,
                        Place::Window => self.session.close_phone().await?,
                    }
                    self.session.launch(&package).await?;
                }
                Ok(Value::Null)
            }
            Request::OpenPhone { at_home } => {
                // The main window shows by itself that Android starts.
                let at_home = at_home && self.session.has_home();
                let waiting = (!self.is_running() && !at_home).then(|| self.session.wait_for_phone());
                self.started().await?;
                if waiting.as_ref().is_none_or(|waiting| waiting.is_open()) {
                    self.session.open_phone(at_home).await?;
                }
                Ok(Value::Null)
            }
            Request::ClosePhone => {
                self.session.close_phone().await?;
                Ok(Value::Null)
            }
            Request::Apps => self.started().await?.agent.apps().await,
            Request::Status => Ok(json!({"running": self.is_running()})),
            Request::Resources => match &mut self.running {
                Some(running) => {
                    let engine = running.engine.id().context("the engine has no process")?;
                    let data_disk = &self.user.data_disk;
                    running.resources.measure(engine, &running.agent, data_disk).await
                }
                None => Ok(Value::Null),
            },
            Request::Stop => {
                self.stop().await?;
                Ok(Value::Null)
            }
            Request::Restart => {
                let at_home = self.session.is_phone_at_home();
                self.stop().await?;
                self.started().await?;
                if at_home {
                    self.session.open_phone(true).await?;
                }
                Ok(Value::Null)
            }
            _ => bail!("this request is not for Android"),
        }
    }

    fn is_running(&mut self) -> bool {
        if self
            .running
            .as_mut()
            .is_some_and(|running| running.engine.has_stopped())
        {
            log::error!("the engine stopped by itself");
            self.running = None;
            self.session.end();
        }
        self.running.is_some()
    }

    async fn started(&mut self) -> Result<&mut Running> {
        if self.is_running() {
            self.mend().await;
        }
        if self.running.is_none() {
            self.session.enter(Phase::Starting);
            let started = self.start().await;
            self.session.enter(Phase::Steady);
            self.running = Some(started?);
        }
        let Some(running) = &mut self.running else {
            bail!("Android did not start");
        };
        running.last_used = Instant::now();
        Ok(running)
    }

    /// Follows the agent again if it stopped by itself. If it does not come back, the engine is ended.
    async fn mend(&mut self) {
        let Some(running) = self.running.take_if(|running| !running.agent.is_connected()) else {
            return;
        };
        let Running {
            engine,
            host_id,
            agent,
            last_used,
            resources,
        } = running;
        // Windows accepts the new connection once the old one is closed.
        drop(agent);
        self.session.disconnect();
        match self.reconnect(&host_id).await {
            Ok(agent) => {
                self.running = Some(Running {
                    engine,
                    host_id,
                    agent,
                    last_used,
                    resources,
                });
            }
            Err(e) => {
                log::error!("Android must start again: {e:#}");
                self.session.end();
            }
        }
    }

    async fn reconnect(&self, host_id: &str) -> Result<Agent> {
        let connection = async {
            loop {
                match AgentListener::new(host_id) {
                    Ok(listener) => return listener.accept().await,
                    // What used the previous connection is still ending.
                    Err(_) => sleep(LISTEN_PAUSE).await,
                }
            }
        };
        let (agent, news) = timeout(RECONNECTION_TIMEOUT, connection).await??;
        let settings = Settings::load(&self.user.settings)?;
        self.session.follow(agent.clone(), news, &settings).await?;
        Ok(agent)
    }

    async fn start(&self) -> Result<Running> {
        if !hypervisor::is_available() {
            bail!(Text::NoVirtualization.localized());
        }
        let settings = Settings::load(&self.user.settings)?;
        let started = Instant::now();
        log::info!("starting Android with {settings:?}");
        disk::create_data_disk(&self.user.data_disk, &self.installed.data_table)?;

        let translator = match settings.arm_apps {
            true => self.downloads.translator.disk()?,
            false => None,
        };

        let host_id = Uuid::new_v4().to_string();
        let listener = AgentListener::new(&host_id)?;
        let mut engine = Engine::start(
            &self.installed,
            &self.user,
            &settings,
            translator.as_deref(),
            &host_id,
            self.session.window_owner(),
        )?;
        let (agent, contents) = tokio::select! {
            agent = timeout(START_TIMEOUT, listener.accept()) => agent??,
            status = engine.wait() => bail!(
                "the engine stopped while Android was starting ({}), see {}",
                status?,
                self.user.journal.display()
            ),
        };
        log::info!("Android is ready after {:.1} s", started.elapsed().as_secs_f64());
        // The user may have changed some of them meanwhile.
        let settings = Settings::load(&self.user.settings)?;
        self.session.follow(agent.clone(), contents, &settings).await?;
        if let Err(e) = self.manage_root(&agent, settings.root).await {
            log::error!("the app of KernelSU could not be changed: {e:#}");
        }
        let microg = &self.downloads.microg;
        if settings.microg && !microg.is_downloaded() {
            log::error!("microG is wanted but was not downloaded");
        } else if let Err(e) = microg.follow(&agent, settings.microg).await {
            log::error!("microG could not be changed: {e:#}");
        }
        Ok(Running {
            engine,
            host_id,
            agent,
            last_used: Instant::now(),
            resources: Resources::default(),
        })
    }

    /// The app of KernelSU comes and goes with the root access, which only it can give.
    async fn manage_root(&self, agent: &Agent, wanted: bool) -> Result<()> {
        let is_installed = agent.describe(ROOT_PACKAGE).await.is_ok();
        if wanted && !is_installed {
            agent.install_file(&self.installed.root_app).await?;
        } else if !wanted && is_installed {
            agent.uninstall(ROOT_PACKAGE).await?;
        }
        Ok(())
    }

    /// Powers Android off. If it does not cooperate, the engine is ended and the reason returned.
    pub async fn stop(&mut self) -> Result<()> {
        let Some(running) = self.running.take() else {
            return Ok(());
        };
        log::info!("stopping Android");
        self.session.end();
        self.session.enter(Phase::Stopping);
        let stopped = Self::power_off(running).await;
        self.session.enter(Phase::Steady);
        stopped
    }

    async fn power_off(mut running: Running) -> Result<()> {
        running
            .agent
            .shutdown()
            .await
            .context("Android refused to power off and was ended")?;
        timeout(STOP_TIMEOUT, running.engine.wait())
            .await
            .context("Android took too long to power off and was ended")??;
        log::info!("Android is off");
        Ok(())
    }

    /// Called at regular intervals to mend the connection, and to give the memory back once every app has
    /// been closed a while.
    pub async fn look_after(&mut self) -> Result<()> {
        if !self.is_running() {
            return Ok(());
        }
        self.mend().await;
        let Some(idle_timeout) = Settings::load(&self.user.settings)?.idle_timeout() else {
            return Ok(());
        };
        let Some(running) = &mut self.running else {
            return Ok(());
        };
        if self.session.has_windows() || Rc::strong_count(&self.work) > 1 {
            running.last_used = Instant::now();
        } else if running.last_used.elapsed() >= idle_timeout {
            self.stop().await?;
        }
        Ok(())
    }
}
