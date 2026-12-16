//! Keeps the windows of the desktop and the apps of a running Android in step.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use tokio::sync::Mutex;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::task::spawn_local;
use tokio::time::timeout;

use crate::agent::Agent;
use crate::agent::WindowContent;
use crate::android::Android;
use crate::app::App;
use crate::desktop::Area;
use crate::desktop::Desktop;
use crate::desktop::Event;
use crate::desktop::Presentation;
use crate::desktop::uses_dark_theme;

const MAIN_DISPLAY: u32 = 0;
const OPENING_TIMEOUT: Duration = Duration::from_secs(30);

pub struct Session {
    desktop: Desktop,
    icons: PathBuf,
    state: RefCell<State>,
    /// Signals each change of the app in front.
    changed: watch::Sender<()>,
}

#[derive(Default)]
struct State {
    agent: Option<Agent>,
    displays: HashMap<u32, Display>,
}

#[derive(Default)]
struct Display {
    /// The task in front.
    task: Option<u32>,
    area: Option<Area>,
}

impl Session {
    pub fn new(desktop: Desktop, icons: PathBuf) -> Self {
        Self {
            desktop,
            icons,
            state: RefCell::default(),
            changed: watch::Sender::default(),
        }
    }

    pub fn window_owner(&self) -> isize {
        self.desktop.owner()
    }

    pub fn has_windows(&self) -> bool {
        self.state
            .borrow()
            .displays
            .values()
            .any(|known| known.task.is_some())
    }

    /// Prepares an Android that has just started and shows its apps from now on.
    pub async fn follow(
        self: &Rc<Self>,
        agent: Agent,
        mut contents: UnboundedReceiver<WindowContent>,
    ) -> Result<()> {
        agent.use_theme(uses_dark_theme()).await?;
        self.state.borrow_mut().agent = Some(agent);
        let session = self.clone();
        spawn_local(async move {
            while let Some(content) = contents.recv().await {
                session.update(content).await;
            }
        });
        Ok(())
    }

    /// Takes the windows away, Android is about to stop or has stopped.
    pub fn end(&self) {
        self.state.take();
        self.desktop.forget();
    }

    /// Opens the window of an app, then the app, which so has the right size from the start.
    pub async fn launch(&self, package: &str) -> Result<()> {
        let agent = self
            .state
            .borrow()
            .agent
            .clone()
            .context("Android is not running")?;
        let app = agent.describe(package).await?;
        let area = self.present(MAIN_DISPLAY, app).await;
        let opened = async {
            if let Some(area) = area {
                self.resize(&agent, MAIN_DISPLAY, area).await?;
            }
            agent.launch(package, MAIN_DISPLAY).await?;
            let mut changes = self.changed.subscribe();
            timeout(
                OPENING_TIMEOUT,
                changes.wait_for(|()| self.task(MAIN_DISPLAY).is_some()),
            )
            .await
            .context("the app does not open")??;
            Ok(())
        }
        .await;
        if self.task(MAIN_DISPLAY).is_none() {
            self.desktop.hide(MAIN_DISPLAY);
        }
        opened
    }

    async fn update(&self, content: WindowContent) {
        let WindowContent { display, app, task } = content;
        // The last messages of an Android that stops are of no use.
        if self.state.borrow().agent.is_none() {
            return;
        }
        self.state.borrow_mut().displays.entry(display).or_default().task = task;
        match app {
            Some(app) => drop(self.present(display, app).await),
            None => self.desktop.hide(display),
        }
        self.changed.send_replace(());
    }

    async fn present(&self, display: u32, app: App) -> Option<Area> {
        let presentation = Presentation {
            // The window keeps the icon that it has if this one cannot be used.
            icon: app.save_icon(&self.icons).unwrap_or_default(),
            package: app.package,
            label: app.label,
            portrait: app.portrait,
        };
        self.desktop.show(display, presentation).await
    }

    fn task(&self, display: u32) -> Option<u32> {
        self.state.borrow().displays.get(&display)?.task
    }

    async fn resize(&self, agent: &Agent, display: u32, area: Area) -> Result<()> {
        let known = self
            .state
            .borrow_mut()
            .displays
            .entry(display)
            .or_default()
            .area
            .replace(area);
        if known != Some(area) {
            agent.resize(display, area).await?;
        }
        Ok(())
    }

    /// Carries out what the user does to the windows, for the life of the program.
    pub async fn obey(self: Rc<Self>, mut events: UnboundedReceiver<Event>, android: Rc<Mutex<Android>>) {
        let mut waiting = Vec::new();
        while events.recv_many(&mut waiting, usize::MAX).await > 0 {
            for event in latest(std::mem::take(&mut waiting)) {
                match event {
                    Event::SessionEnding => {
                        let _ = android.lock().await.stop().await;
                        self.desktop.ready_to_end();
                    }
                    // Android may be stopping, the window then goes away with it.
                    event => drop(self.relay(event).await),
                }
            }
        }
    }

    async fn relay(&self, event: Event) -> Result<()> {
        let Some(agent) = self.state.borrow().agent.clone() else {
            return Ok(());
        };
        match event {
            Event::Resized { display, area } => self.resize(&agent, display, area).await?,
            Event::CloseRequested { display } => {
                // The window goes at once, Android catches up.
                self.desktop.hide(display);
                let closed = self
                    .state
                    .borrow_mut()
                    .displays
                    .get_mut(&display)
                    .and_then(|known| known.task.take());
                if let Some(task) = closed {
                    agent.close(task).await?;
                }
            }
            Event::Wheel {
                display,
                pointer,
                movement,
            } => agent.scroll(display, pointer, movement).await?,
            Event::AppearanceChanged => agent.use_theme(uses_dark_theme()).await?,
            Event::SessionEnding => {}
        }
        Ok(())
    }
}

/// Drops the sizes that the window no longer has, so that Android never lags behind the mouse.
fn latest(events: Vec<Event>) -> Vec<Event> {
    let resized = |event: &Event| match event {
        Event::Resized { display, .. } => Some(*display),
        _ => None,
    };
    let mut kept: Vec<Event> = Vec::new();
    for event in events {
        if let Some(display) = resized(&event) {
            kept.retain(|other| resized(other) != Some(display));
        }
        kept.push(event);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resized(display: u32, width: u32) -> Event {
        Event::Resized {
            display,
            area: Area {
                width,
                height: 600,
                density: 160,
            },
        }
    }

    #[test]
    fn only_the_last_size_of_each_display_is_kept() {
        let events = latest(vec![
            resized(0, 100),
            resized(1, 200),
            Event::CloseRequested { display: 1 },
            resized(0, 300),
        ]);
        assert_eq!(
            format!("{events:?}"),
            format!(
                "{:?}",
                vec![
                    resized(1, 200),
                    Event::CloseRequested { display: 1 },
                    resized(0, 300)
                ]
            )
        );
    }
}
