//! Keeps the windows of the desktop and the apps of a running Android in step.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use anyhow::Result;
use log::Level;
use tokio::sync::Mutex;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::task::spawn_local;
use tokio::time::timeout;

use crate::agent::Agent;
use crate::agent::News;
use crate::agent::WindowContent;
use crate::android::Android;
use crate::app::App;
use crate::desktop::Area;
use crate::desktop::Desktop;
use crate::desktop::Event;
use crate::desktop::Pointer;
use crate::desktop::Presentation;
use crate::desktop::Waiting;
use crate::journal;
use crate::keyboard::Keymap;
use crate::library::Library;
use crate::preferences::Preferences;
use crate::settings::Settings;

const MAIN_DISPLAY: u32 = 0;
const OPENING_TIMEOUT: Duration = Duration::from_secs(30);

pub struct Session {
    desktop: Desktop,
    icons: PathBuf,
    library: Mutex<Library>,
    state: RefCell<State>,
    /// Known as soon as the engine has a window, long before Android runs.
    keyboard: Cell<Option<isize>>,
    /// The mouse since the last line about it: how many moves, and what it holds.
    moves: Cell<u32>,
    keys: Cell<u16>,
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
    pub fn new(desktop: Desktop, icons: PathBuf, library: Library) -> Self {
        Self {
            desktop,
            icons,
            library: Mutex::new(library),
            state: RefCell::default(),
            keyboard: Cell::default(),
            moves: Cell::default(),
            keys: Cell::default(),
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

    /// Prepares an agent that has just started and shows its apps from now on.
    pub async fn follow(
        self: &Rc<Self>,
        agent: Agent,
        mut news: UnboundedReceiver<News>,
        settings: &Settings,
    ) -> Result<()> {
        let preferences = Preferences::current();
        log::info!("Android follows {preferences:?}");
        agent.configure(&preferences).await?;
        agent.use_settings(settings).await?;
        if let Some(layout) = self.keyboard.get() {
            agent.use_keyboard(&Keymap::of(layout)).await?;
        }
        let areas = {
            let mut state = self.state.borrow_mut();
            state.agent = Some(agent.clone());
            let areas = state
                .displays
                .iter()
                .filter_map(|(id, known)| Some((*id, known.area?)));
            areas.collect::<Vec<_>>()
        };
        for (display, area) in areas {
            agent.resize(display, area).await?;
        }
        let session = self.clone();
        let (apps, mut lists) = watch::channel(Vec::new());
        spawn_local(async move {
            while let Some(news) = news.recv().await {
                match news {
                    News::Window(content) => session.update(content).await,
                    News::Apps(list) => drop(apps.send_replace(list)),
                }
            }
        });
        // On its own, so that the windows never wait for the shortcuts.
        let session = self.clone();
        spawn_local(async move {
            while lists.changed().await.is_ok() {
                let list = lists.borrow_and_update().clone();
                // The next change tries again.
                let _ = session.library.lock().await.sync(&list, &agent).await;
            }
        });
        Ok(())
    }

    /// Forgets an agent that stopped by itself, its windows stay for the next one.
    pub fn disconnect(&self) {
        self.state.borrow_mut().agent = None;
    }

    /// Takes the windows away, Android is about to stop or has stopped.
    pub fn end(&self) {
        self.state.take();
        self.desktop.forget();
    }

    /// Shows the window of an app that Android must start for, if the app is known.
    pub async fn wait_for(&self, package: &str) -> Option<Waiting> {
        let app = self.library.lock().await.presentation(package)?;
        Some(self.desktop.wait(app))
    }

    /// Opens the window of an app, then the app, which so has the right size from the start.
    pub async fn launch(&self, package: &str) -> Result<()> {
        let agent = self
            .state
            .borrow()
            .agent
            .clone()
            .context("Android is not running")?;
        let started = Instant::now();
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
            log::info!("{package} opened in {} ms", started.elapsed().as_millis());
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
        let package = app.as_ref().map(|app| app.package.as_str());
        log::info!("display {display} shows {package:?}, task {task:?}");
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
            log::info!("display {display} gets {area:?}");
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
                    event => {
                        if let Err(e) = self.relay(event).await {
                            log::warn!("lost: {e:#}");
                        }
                    }
                }
            }
        }
    }

    /// An Android that starts later reads the settings by itself.
    pub async fn use_settings(&self, settings: &Settings) -> Result<()> {
        let agent = self.state.borrow().agent.clone();
        match agent {
            Some(agent) => agent.use_settings(settings).await,
            None => Ok(()),
        }
    }

    /// Never says what the user types.
    fn describe(&self, event: &Event, agent: &Agent) {
        if !journal::is_detailed() {
            return;
        }
        match event {
            Event::Pointer(pointer) => {
                let moves = self.moves.get() + 1;
                if self.keys.replace(pointer.keys) == pointer.keys {
                    self.moves.set(moves);
                    return;
                }
                self.moves.set(0);
                let Pointer { x, y, keys, .. } = pointer;
                let text = format!("buttons {keys:#x} at {x},{y} after {moves} moves");
                journal::remember("mouse", Level::Debug, &text);
                let agent = agent.clone();
                spawn_local(async move { agent.ping().await });
            }
            Event::Wheel { movement, .. } => {
                journal::remember("mouse", Level::Debug, &format!("wheel {movement:?}"));
            }
            Event::Text(text) => {
                let count = text.chars().count();
                journal::remember(
                    "keyboard",
                    Level::Debug,
                    &format!("{count} characters without a key"),
                );
            }
            Event::KeyboardChanged(layout) => {
                journal::remember("keyboard", Level::Info, &format!("layout {layout:#x}"));
            }
            event => log::info!("{event:?}"),
        }
    }

    async fn relay(&self, event: Event) -> Result<()> {
        if let Event::KeyboardChanged(layout) = event {
            self.keyboard.set(Some(layout));
        }
        let Some(agent) = self.state.borrow().agent.clone() else {
            return Ok(());
        };
        self.describe(&event, &agent);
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
            Event::Pointer(pointer) => agent.move_pointer(pointer).await?,
            Event::Wheel { pointer, movement } => agent.scroll(pointer, movement).await?,
            Event::KeyboardChanged(layout) => agent.use_keyboard(&Keymap::of(layout)).await?,
            Event::Text(text) => agent.type_text(&text).await?,
            Event::PreferencesChanged => agent.configure(&Preferences::current()).await?,
            Event::SessionEnding => {}
        }
        Ok(())
    }
}

/// Drops the sizes that the window no longer has and the places that the mouse has already left, so
/// that Android never lags behind.
fn latest(events: Vec<Event>) -> Vec<Event> {
    let mut kept: Vec<Event> = Vec::new();
    for event in events {
        match (&event, kept.last()) {
            (Event::Resized { display, .. }, _) => {
                kept.retain(
                    |other| !matches!(other, Event::Resized { display: other, .. } if other == display),
                );
            }
            (Event::Pointer(new), Some(Event::Pointer(old)))
                if (new.display, new.keys, new.inside) == (old.display, old.keys, old.inside) =>
            {
                kept.pop();
            }
            _ => {}
        }
        kept.push(event);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Pointer;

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

    #[test]
    fn clicks_survive_fast_moves() {
        let pointer = |x, keys| {
            Event::Pointer(Pointer {
                display: 0,
                x,
                y: 0,
                keys,
                inside: true,
            })
        };
        let events = latest(vec![
            pointer(1, 0),
            pointer(2, 0),
            pointer(2, 1),
            pointer(2, 0),
            pointer(3, 0),
        ]);
        assert_eq!(
            format!("{events:?}"),
            format!("{:?}", vec![pointer(2, 0), pointer(2, 1), pointer(3, 0)])
        );
    }
}
