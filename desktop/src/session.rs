//! Keeps the windows of the desktop and the apps of a running Android in step.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use anyhow::Result;
use log::Level;
use serde_json::Value;
use serde_json::json;
use tokio::sync::Mutex;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::task::spawn_local;
use tokio::time::timeout;

use crate::adb::Adb;
use crate::agent::Agent;
use crate::agent::News;
use crate::agent::WindowContent;
use crate::android::Android;
use crate::app::App;
use crate::battery::Battery;
use crate::desktop::Area;
use crate::desktop::Desktop;
use crate::desktop::Event;
use crate::desktop::PHONE;
use crate::desktop::Part;
use crate::desktop::Pointer;
use crate::desktop::Presentation;
use crate::desktop::Waiting;
use crate::format::Format;
use crate::format::Shape;
use crate::format::WindowSize;
use crate::format::fit;
use crate::home::Cover;
use crate::home::Home;
use crate::home::same_proportions;
use crate::journal;
use crate::keyboard::Keymap;
use crate::library::InstalledApp;
use crate::library::Library;
use crate::message::Button;
use crate::network::SharedPorts;
use crate::notifications::Notification;
use crate::notifications::Notifications;
use crate::notifications::Reaction;
use crate::paths;
use crate::preferences::Preferences;
use crate::settings::Settings;
use crate::shell;
use crate::text::Text;
use windows::Win32::System::SystemInformation::GetLocalTime;

const MAIN_DISPLAY: u32 = 0;
/// Dots per inch at a scale of 100 %.
const ANDROID_DPI: u32 = 160;
const OPENING_TIMEOUT: Duration = Duration::from_secs(30);

/// What Android is doing, for the main window.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Phase {
    Starting,
    Stopping,
    /// On or off.
    #[default]
    Steady,
}

pub struct Session {
    phase: Cell<Phase>,
    /// Held while the phone opens or closes, which both take several steps.
    phone_changes: Mutex<()>,
    desktop: Desktop,
    /// Whether the main window has room for the phone.
    has_home: Cell<bool>,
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
    phone_format: Cell<Format>,
    /// Whether the user turned the phone sideways.
    phone_turned: Cell<bool>,
    window_size: Cell<WindowSize>,
    /// Shown instead of the battery of the computer.
    simulated_battery: Cell<Option<Battery>>,
    adb: RefCell<Option<Adb>>,
    notifications: RefCell<Notifications>,
    ports: Mutex<SharedPorts>,
    /// Since when the phone is recorded, if it is.
    recording: Cell<Option<Instant>>,
    /// What the main window wants Android to draw over the phone.
    home_cover: RefCell<Option<Cover>>,
    /// Whether the phone is veiled while it changes, by the page that shows it or by Android.
    phone_veiled: Cell<bool>,
    /// Whether Android draws the veil, which only a window of its own needs.
    android_veils: Cell<bool>,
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
    package: Option<String>,
    /// The size that the window wants, and the one that Android has.
    wanted: Option<Area>,
    area: Option<Area>,
    /// Whether Android is being resized, how long each step took and how the user holds the window.
    is_following: bool,
    steps: Vec<Duration>,
    is_held: bool,
    /// The shape of the phone that it shows, instead of a single app.
    phone: Option<Shape>,
    /// Whether the phone shows in the main window of Vertolis, which then has its buttons.
    at_home: bool,
    /// Whether Android draws the navigation buttons of the phone that it shows.
    has_buttons: bool,
    /// What Android draws over the phone that it shows.
    cover: Option<Cover>,
    /// The size of the window that the phone was last laid out for.
    window: Option<Area>,
}

impl Session {
    pub fn new(
        desktop: Desktop,
        icons: PathBuf,
        library: Library,
        settings: &Settings,
        notifications: Notifications,
    ) -> Self {
        desktop.share_clipboard(settings.shared_clipboard);
        Self {
            phase: Cell::default(),
            phone_changes: Mutex::default(),
            desktop,
            has_home: Cell::default(),
            icons,
            library: Mutex::new(library),
            state: RefCell::default(),
            keyboard: Cell::default(),
            moves: Cell::default(),
            keys: Cell::default(),
            changed: watch::Sender::default(),
            phone_format: Cell::new(settings.phone_format),
            phone_turned: Cell::default(),
            window_size: Cell::new(settings.window_size),
            simulated_battery: Cell::new(settings.simulated_battery),
            adb: RefCell::default(),
            notifications: RefCell::new(notifications),
            ports: Mutex::default(),
            recording: Cell::default(),
            home_cover: RefCell::default(),
            phone_veiled: Cell::default(),
            android_veils: Cell::default(),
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
            .any(|known| known.task.is_some() || known.phone.is_some())
    }

    pub fn has_phone(&self) -> bool {
        self.read(MAIN_DISPLAY, |known| known.phone.is_some())
    }

    /// What the main window shows, as far as it is known without Android.
    pub async fn overview(&self) -> Value {
        let (is_running, front) = {
            let state = self.state.borrow();
            let front = state
                .displays
                .get(&MAIN_DISPLAY)
                .and_then(|known| known.package.clone());
            (state.agent.is_some(), front)
        };
        json!({
            "version": env!("VERTOLIS_VERSION"),
            "running": is_running,
            "starting": self.phase.get() == Phase::Starting,
            "stopping": self.phase.get() == Phase::Stopping,
            "phone": self.has_phone(),
            "home": self.read(MAIN_DISPLAY, |known| known.at_home),
            "turned": self.is_phone_turned(),
            "front": front,
            "recording": self.recording.get().filter(|_| is_running).map(|since| since.elapsed().as_secs()),
            "apps": self.library.lock().await.overview(),
        })
    }

    pub fn enter(&self, phase: Phase) {
        self.phase.set(phase);
    }

    pub fn library(&self) -> &Mutex<Library> {
        &self.library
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
        // From now on, changes of the settings go to the agent.
        self.state.borrow_mut().agent = Some(agent.clone());
        self.recording.set(None);
        agent.configure(&preferences).await?;
        agent.use_settings(settings).await?;
        self.show_battery(&agent).await?;
        self.use_adb(settings.adb, &agent).await;
        if let Some(layout) = self.keyboard.get() {
            agent.use_keyboard(&Keymap::of(layout)).await?;
        }
        let areas = {
            let mut state = self.state.borrow_mut();
            // A new agent knows nothing of the sizes that the previous one had.
            let areas = state
                .displays
                .iter_mut()
                .filter_map(|(id, known)| Some((*id, known.area.take()?)));
            areas.collect::<Vec<_>>()
        };
        for (display, area) in areas {
            if self.read(display, |known| known.phone.is_some()) {
                self.lay_phone_out(&agent, display, area).await?;
            } else {
                self.resize(&agent, display, area, false, false).await?;
            }
        }
        let session = self.clone();
        let (apps, mut lists) = watch::channel(Vec::new());
        let messenger = agent.clone();
        spawn_local(async move {
            while let Some(news) = news.recv().await {
                match news {
                    News::Window(content) => session.update(content).await,
                    News::Apps(list) => drop(apps.send_replace(list)),
                    News::Link(link) => shell::open_link(&link),
                    News::Notification(notification) => session.notify(&notification),
                    News::NotificationGone(key) => session.notifications.borrow_mut().hide(&key),
                    News::Copied(copied) => session.desktop.copy(copied),
                    News::Ports(ports) => session.ports.lock().await.follow(&ports, &messenger).await,
                }
            }
            // The next agent tells its own ports.
            *session.ports.lock().await = SharedPorts::default();
        });
        // On its own, so that the windows never wait for the shortcuts.
        let session = self.clone();
        spawn_local(async move {
            while lists.changed().await.is_ok() {
                let list = lists.borrow_and_update().clone();
                // The next change tries again.
                if let Err(e) = session.sync(&list, &agent).await {
                    log::warn!("the list of apps is not up to date: {e:#}");
                }
            }
        });
        Ok(())
    }

    /// Android is asked while nobody waits for the library.
    async fn sync(&self, apps: &[InstalledApp], agent: &Agent) -> Result<()> {
        let changed = self.library.lock().await.compare(apps)?;
        for app in changed {
            let presented = agent.describe(&app.package).await?;
            let details = agent.manage("details", &app.package).await?;
            self.library.lock().await.add(&app, &presented, details)?;
        }
        Ok(())
    }

    /// Asks Android again about an app, for its page.
    pub async fn refresh(&self, package: &str, agent: &Agent) -> Result<()> {
        let details = agent.manage("details", package).await?;
        self.library.lock().await.refresh(package, details)
    }

    /// Forgets an agent that stopped by itself, its windows stay for the next one.
    pub fn disconnect(&self) {
        self.state.borrow_mut().agent = None;
        self.adb.take();
    }

    /// Takes the windows away, Android is about to stop or has stopped.
    pub fn end(&self) {
        self.state.take();
        self.adb.take();
        self.notifications.borrow_mut().clear();
        self.desktop.forget();
    }

    /// Shows the window of an app that Android must start for, if the app is known.
    pub async fn wait_for(&self, package: &str) -> Option<Waiting> {
        let mut app = self.library.lock().await.presentation(package)?;
        app.format = self.window_format(package).await.map(Shape::from);
        Some(self.desktop.wait(app))
    }

    /// The same for the whole phone.
    pub fn wait_for_phone(&self) -> Waiting {
        self.desktop.wait(self.phone())
    }

    fn phone(&self) -> Presentation {
        Presentation {
            package: PHONE.into(),
            label: "Android".into(),
            icon: paths::own_icon().unwrap_or_default(),
            portrait: true,
            format: Some(self.phone_shape()),
        }
    }

    /// The phone turns in the main window only: a window of its own takes any shape, and Android would
    /// not place its navigation buttons in a phone that is wider than tall.
    fn phone_shape(&self) -> Shape {
        self.phone_shape_at(self.read(MAIN_DISPLAY, |known| known.at_home))
    }

    /// It turns only in the main window, which has its buttons.
    fn phone_shape_at(&self, at_home: bool) -> Shape {
        Shape {
            format: self.phone_format.get(),
            turned: self.is_phone_turned() && at_home,
        }
    }

    /// A TV does not turn.
    fn is_phone_turned(&self) -> bool {
        self.phone_turned.get() && self.phone_format.get() != Format::Tv
    }

    /// Turns the phone sideways, or back, and returns whether it is sideways.
    pub async fn turn_phone(&self) -> Result<bool> {
        let turned = !self.phone_turned.get();
        self.phone_turned.set(turned);
        if self.has_phone() {
            self.open_phone(self.read(MAIN_DISPLAY, |known| known.at_home))
                .await?;
        }
        Ok(turned)
    }

    async fn window_format(&self, package: &str) -> Option<Format> {
        let own = self.library.lock().await.window_size(package);
        own.unwrap_or(self.window_size.get())
            .format(self.phone_format.get())
    }

    pub fn is_phone_at_home(&self) -> bool {
        self.read(MAIN_DISPLAY, |known| known.at_home)
    }

    pub fn has_home(&self) -> bool {
        self.has_home.get()
    }

    pub async fn press(&self, button: Button) -> Result<()> {
        self.agent()?.press(MAIN_DISPLAY, button).await
    }

    /// Returns where the picture of the phone is.
    pub async fn screenshot(&self) -> Result<PathBuf> {
        let path = capture_file(&shell::pictures()?, "png")?;
        self.agent()?.screenshot(&path).await?;
        log::info!("screenshot of the phone in {}", path.display());
        Ok(path)
    }

    pub async fn start_recording(&self) -> Result<()> {
        self.agent()?.start_recording().await?;
        self.recording.set(Some(Instant::now()));
        Ok(())
    }

    /// Returns where the video of the phone is.
    pub async fn stop_recording(&self) -> Result<PathBuf> {
        self.recording.set(None);
        let path = capture_file(&shell::videos()?, "mp4")?;
        self.agent()?.stop_recording(&path).await?;
        log::info!("video of the phone in {}", path.display());
        Ok(path)
    }

    /// Where the main window keeps room for the phone, or none while it does not show it.
    pub fn set_home(self: &Rc<Self>, home: Option<Home>) {
        self.has_home.set(home.is_some());
        // Without a place, the phone is hidden and Android keeps what covers it.
        let cover = home.as_ref().map(|home| home.cover.clone());
        let is_new_cover = cover
            .as_ref()
            .is_some_and(|cover| *self.home_cover.borrow() != *cover);
        if let Some(cover) = cover {
            self.home_cover.replace(cover);
        }
        self.desktop.set_home(home);
        // The window keeps its size, nothing else would tell Android.
        if is_new_cover && self.is_phone_at_home() {
            let session = self.clone();
            spawn_local(async move {
                if let Err(e) = session.cover_phone().await {
                    log::warn!("the phone keeps what covered it: {e:#}");
                }
            });
        }
    }

    async fn cover_phone(&self) -> Result<()> {
        match self.read(MAIN_DISPLAY, |known| known.window) {
            Some(window) => self
                .lay_phone_out(&self.agent()?, MAIN_DISPLAY, window)
                .await
                .map(drop),
            None => Ok(()),
        }
    }

    /// Opens the whole phone in the main window of Vertolis, or in a window of its own, which comes to
    /// the front. It shows the home screen if it was closed.
    pub async fn open_phone(&self, at_home: bool) -> Result<()> {
        let _change = self.phone_changes.lock().await;
        let at_home = at_home && self.has_home.get();
        let shape = self.phone_shape_at(at_home);
        // The phone fades out where it is, changes behind a veil, and fades back in once it has drawn
        // itself anew, instead of showing each step. The main window may have veiled it already.
        let changes = self.has_phone()
            && self.read(MAIN_DISPLAY, |known| {
                known.at_home != at_home || known.phone != Some(shape)
            });
        if changes {
            let stays_in_page = at_home && self.read(MAIN_DISPLAY, |known| known.at_home);
            self.veil_phone_with(true, false, !stays_in_page).await;
        }
        let opened = self.change_phone(at_home).await;
        if opened.is_err() {
            self.veil_phone(false, false).await;
        }
        opened
    }

    /// Returns whether the phone is veiled. In the main window, the page fades it out and back in
    /// itself; in a window of its own, Android draws the veil.
    pub async fn veil_phone(&self, on: bool, at_once: bool) -> bool {
        let in_page = self.read(MAIN_DISPLAY, |known| known.at_home);
        self.veil_phone_with(on, at_once, !in_page).await
    }

    async fn veil_phone_with(&self, on: bool, at_once: bool, by_android: bool) -> bool {
        if self.phone_veiled.get() == on {
            return on;
        }
        if on {
            self.desktop.veil(MAIN_DISPLAY, true);
            let by_android = by_android && self.veil_android(true, at_once).await;
            self.android_veils.set(by_android);
        } else {
            // The page fades the phone back in once Android no longer veils it.
            if self.android_veils.replace(false) {
                self.veil_android(false, true).await;
            }
            self.desktop.veil(MAIN_DISPLAY, false);
        }
        self.phone_veiled.set(on);
        on
    }

    async fn veil_android(&self, on: bool, at_once: bool) -> bool {
        let veiled = match self.agent() {
            Ok(agent) => agent.veil(MAIN_DISPLAY, on, at_once).await,
            Err(e) => Err(e),
        };
        if let Err(e) = &veiled {
            log::warn!("the phone is not veiled: {e:#}");
        }
        veiled.is_ok()
    }

    /// Shows the phone that Android has laid out, and lifts the veil.
    async fn reveal_phone(&self) {
        self.desktop.reveal(MAIN_DISPLAY);
        self.veil_phone(false, false).await;
    }

    async fn change_phone(&self, at_home: bool) -> Result<()> {
        self.desktop.embed(MAIN_DISPLAY, at_home);
        self.change(MAIN_DISPLAY, |known| known.at_home = at_home);
        let shape = self.phone_shape();
        if self.read(MAIN_DISPLAY, |known| known.phone == Some(shape)) {
            // Its buttons may go to the main window or come back.
            if let Some(window) = self.desktop.show(MAIN_DISPLAY, self.phone()).await {
                self.lay_phone_out(&self.agent()?, MAIN_DISPLAY, window).await?;
            }
            return Ok(());
        }
        let agent = self.agent()?;
        let started = Instant::now();
        let was_open = self.has_phone();
        self.change(MAIN_DISPLAY, |known| {
            known.phone = Some(shape);
            // Its size changes on the way, only the last one matters.
            known.is_held = true;
            known.wanted = None;
        });
        let opened = async {
            // Behind a veil, the window keeps showing it.
            let window = match self.phone_veiled.get() {
                true => self.desktop.show(MAIN_DISPLAY, self.phone()).await,
                false => self.desktop.prepare(MAIN_DISPLAY, self.phone()).await,
            }
            .context("the engine has no window yet")?;
            if !was_open {
                agent.go_home().await?;
            }
            self.lay_phone_out(&agent, MAIN_DISPLAY, window).await
        }
        .await;
        self.change(MAIN_DISPLAY, |known| known.is_held = false);
        // In the main window, its place takes the new shape on the way.
        let opened = match (opened, self.read(MAIN_DISPLAY, |known| known.wanted)) {
            (Ok(_), Some(window)) => self.lay_phone_out(&agent, MAIN_DISPLAY, window).await,
            (opened, _) => opened,
        };
        match &opened {
            Ok(is_ready) => {
                // Otherwise its place in the main window is about to take the shape of the format.
                if *is_ready {
                    self.reveal_phone().await;
                }
                log::info!("the phone opened in {} ms", started.elapsed().as_millis());
            }
            Err(error) => {
                log::warn!("the phone did not open: {error:#}");
                self.change(MAIN_DISPLAY, |known| {
                    known.phone = None;
                    known.at_home = false;
                    known.area = None;
                });
                // Its window would show the whole display of Android.
                self.desktop.hide(MAIN_DISPLAY);
                self.desktop.embed(MAIN_DISPLAY, false);
                // Android may have done a part of it.
                let _ = agent.hide_phone().await;
                self.desktop.show_part(MAIN_DISPLAY, None);
            }
        }
        opened.map(drop)
    }

    pub async fn close_phone(&self) -> Result<()> {
        let _change = self.phone_changes.lock().await;
        if !self.has_phone() {
            return Ok(());
        }
        // The window goes at once, Android catches up.
        self.desktop.hide(MAIN_DISPLAY);
        self.veil_phone(false, false).await;
        let hidden = match self.agent() {
            Ok(agent) => agent.hide_phone().await,
            Err(_) => Ok(()),
        };
        self.change(MAIN_DISPLAY, |known| {
            known.phone = None;
            known.at_home = false;
            known.task = None;
            known.package = None;
            known.area = None;
        });
        self.desktop.embed(MAIN_DISPLAY, false);
        self.desktop.show_part(MAIN_DISPLAY, None);
        hidden
    }

    /// Gives the phone the largest screen of its format that fits in the window, and returns whether
    /// it can be shown. In the main window, its place must first take the shape of the format, and
    /// Android then takes exactly its size: a picture that the engine would stretch would be blurred.
    async fn lay_phone_out(&self, agent: &Agent, display: u32, window: Area) -> Result<bool> {
        let Some(shape) = self.read(display, |known| known.phone) else {
            return Ok(true);
        };
        self.change(display, |known| known.window = Some(window));
        let shape = shape.size();
        let size = (window.width as i32, window.height as i32);
        let at_home = self.read(display, |known| known.at_home);
        if at_home && !same_proportions(shape, size) {
            return Ok(false);
        }
        let (width, height) = if at_home { size } else { fit(shape, size) };
        if width == 0 || height == 0 {
            return Ok(false);
        }
        let area = Area {
            width: width as u32,
            height: height as u32,
            // Rounded down, so that no tablet falls under the size that makes it one.
            density: ANDROID_DPI * width as u32 / shape.0 as u32,
        };
        let cover = self.home_cover.borrow().clone().filter(|_| at_home);
        if self.read(display, |known| {
            known.area == Some(area) && known.has_buttons != at_home && known.cover == cover
        }) {
            return Ok(true);
        }
        log::info!("the phone gets {area:?}, at home: {at_home}, covered by {cover:?}");
        agent.show_phone(display, area, !at_home, cover.as_ref()).await?;
        self.change(display, |known| {
            known.area = Some(area);
            known.has_buttons = !at_home;
            known.cover = cover;
        });
        let part = Part {
            width: area.width as u16,
            height: area.height as u16,
            keeps_proportions: true,
        };
        self.desktop.show_part(display, Some(part));
        Ok(true)
    }

    fn agent(&self) -> Result<Agent> {
        self.state
            .borrow()
            .agent
            .clone()
            .context("Android is not running")
    }

    fn change<T>(&self, display: u32, change: impl FnOnce(&mut Display) -> T) -> T {
        change(self.state.borrow_mut().displays.entry(display).or_default())
    }

    fn read<T: Default>(&self, display: u32, read: impl FnOnce(&Display) -> T) -> T {
        self.state
            .borrow()
            .displays
            .get(&display)
            .map(read)
            .unwrap_or_default()
    }

    /// Opens the window of an app, then the app, which so has the right size from the start.
    /// While the phone is open, the app opens in it instead.
    pub async fn launch(&self, package: &str) -> Result<()> {
        let agent = self.agent()?;
        if self.has_phone() {
            self.desktop.show(MAIN_DISPLAY, self.phone()).await;
            return agent.launch(package, MAIN_DISPLAY).await;
        }
        let started = Instant::now();
        let app = agent.describe(package).await?;
        let area = self.present(MAIN_DISPLAY, app).await;
        let opened = async {
            if let Some(area) = area {
                self.resize(&agent, MAIN_DISPLAY, area, false, false).await?;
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
        let package = app.as_ref().map(|app| app.package.clone());
        log::info!("display {display} shows {package:?}, task {task:?}");
        // The last messages of an Android that stops are of no use.
        if self.state.borrow().agent.is_none() {
            return;
        }
        let is_phone = self.change(display, |known| {
            known.task = task;
            known.package = package;
            known.phone.is_some()
        });
        match app {
            _ if is_phone => {}
            Some(app) => drop(self.present(display, app).await),
            None => self.desktop.hide(display),
        }
        self.changed.send_replace(());
    }

    async fn present(&self, display: u32, app: App) -> Option<Area> {
        let presentation = Presentation {
            // The window keeps the icon that it has if this one cannot be used.
            icon: app.save_icon(&self.icons).unwrap_or_default(),
            format: self.window_format(&app.package).await.map(Shape::from),
            package: app.package,
            label: app.label,
            portrait: app.portrait,
        };
        self.desktop.show(display, presentation).await
    }

    fn task(&self, display: u32) -> Option<u32> {
        self.state.borrow().displays.get(&display)?.task
    }

    /// Gives Android the size that its window wants, one step after the other: the next one starts once
    /// the app has drawn itself, with the size that the window has by then. In sight, the picture fades
    /// out meanwhile, and back in at its new size.
    async fn resize(
        &self,
        agent: &Agent,
        display: u32,
        area: Area,
        in_sight: bool,
        at_once: bool,
    ) -> Result<()> {
        let (is_followed, changes) = self.change(display, |known| {
            known.wanted = Some(area);
            let changes = known.area != Some(area);
            (std::mem::replace(&mut known.is_following, true), changes)
        });
        if is_followed {
            return Ok(());
        }
        let is_veiled = in_sight && changes && self.veil(agent, display, true, at_once).await;
        let resized = async {
            while let Some(area) = self.read(display, |known| {
                known.wanted.filter(|_| known.wanted != known.area)
            }) {
                let started = Instant::now();
                agent.resize(display, area).await?;
                self.change(display, |known| {
                    known.area = Some(area);
                    known.steps.push(started.elapsed());
                });
            }
            Ok(())
        }
        .await;
        self.change(display, |known| known.is_following = false);
        self.describe_steps(display);
        if in_sight {
            // The picture took any shape while the user held the window.
            self.desktop.show_part(display, None);
        }
        if is_veiled {
            self.veil(agent, display, false, false).await;
        }
        resized
    }

    /// Returns whether Android veils the display.
    async fn veil(&self, agent: &Agent, display: u32, on: bool, at_once: bool) -> bool {
        match agent.veil(display, on, at_once).await {
            Ok(()) => on,
            Err(e) => {
                log::warn!("display {display} is not veiled: {e:#}");
                false
            }
        }
    }

    fn describe_steps(&self, display: u32) {
        let steps = self.change(display, |known| match known.is_held {
            true => Vec::new(),
            false => std::mem::take(&mut known.steps),
        });
        if let Some(longest) = steps.iter().max() {
            let usual = steps.iter().sum::<Duration>() / steps.len() as u32;
            log::info!(
                "display {display} was resized in {} steps of {} ms, {} ms at most, to {:?}",
                steps.len(),
                usual.as_millis(),
                longest.as_millis(),
                self.read(display, |known| known.area)
            );
        }
    }

    /// The window changed its size. While the user holds it, the engine stretches the picture, which
    /// takes its final size at the end.
    /// The window takes another size suddenly, as when maximized, or when the user lets it go.
    async fn follow_window(
        self: &Rc<Self>,
        agent: Agent,
        display: u32,
        area: Area,
        suddenly: bool,
    ) -> Result<()> {
        let is_held = self.change(display, |known| {
            known.wanted = Some(area);
            known.is_held
        });
        if !self.read(display, |known| known.phone.is_some()) {
            if !is_held {
                // On its own, the mouse and the keyboard must not wait for the app.
                let session = self.clone();
                spawn_local(async move {
                    if let Err(e) = session.resize(&agent, display, area, true, suddenly).await {
                        log::warn!("not resized: {e:#}");
                    }
                });
            }
            return Ok(());
        }
        if is_held {
            return Ok(());
        }
        // A phone that keeps its shape keeps its picture, stretched, until Android has laid it out at the
        // new size: always in a window of its own, which fits it, and in the main window unless its place
        // takes another shape, which takes a veil.
        let (former, at_home) = self.read(display, |known| {
            (known.window.filter(|window| *window != area), known.at_home)
        });
        let keeps_shape = former.is_some_and(|former| {
            !at_home
                || same_proportions(
                    (former.width as i32, former.height as i32),
                    (area.width as i32, area.height as i32),
                )
        });
        if keeps_shape {
            self.desktop.freeze(display, true);
        } else if former.is_some() {
            self.veil_phone(true, suddenly).await;
        }
        let laid_out = self.lay_phone_out(&agent, display, area).await;
        // In the main window, it was hidden while Android took the new shape, which its place has not
        // taken yet if it is not ready, or the new size.
        if !matches!(laid_out, Ok(false)) && self.read(display, |known| known.at_home) {
            self.desktop.reveal(display);
        }
        if keeps_shape {
            self.desktop.freeze(display, false);
        }
        if !matches!(laid_out, Ok(false)) {
            self.veil_phone(false, false).await;
        }
        laid_out.map(drop)
    }

    async fn hold_window(self: &Rc<Self>, agent: Agent, display: u32, is_held: bool) -> Result<()> {
        let (wanted, app_area) = self.change(display, |known| {
            known.is_held = is_held;
            (known.wanted, known.area.filter(|_| known.phone.is_none()))
        });
        // The picture of an app takes any shape until the user lets the window go, as Android would
        // otherwise lay the app out again at each step.
        if let Some(area) = app_area.filter(|_| is_held) {
            let part = Part {
                width: area.width as u16,
                height: area.height as u16,
                keeps_proportions: false,
            };
            self.desktop.show_part(display, Some(part));
        }
        self.describe_steps(display);
        match wanted {
            Some(area) if !is_held => self.follow_window(agent, display, area, false).await,
            _ => Ok(()),
        }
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
        let has_other_format = self.phone_format.replace(settings.phone_format) != settings.phone_format;
        self.window_size.set(settings.window_size);
        self.simulated_battery.set(settings.simulated_battery);
        self.desktop.share_clipboard(settings.shared_clipboard);
        let Ok(agent) = self.agent() else {
            return Ok(());
        };
        agent.use_settings(settings).await?;
        self.show_battery(&agent).await?;
        self.use_adb(settings.adb, &agent).await;
        match self.has_phone() && has_other_format {
            true => {
                self.open_phone(self.read(MAIN_DISPLAY, |known| known.at_home))
                    .await
            }
            false => Ok(()),
        }
    }

    async fn show_battery(&self, agent: &Agent) -> Result<()> {
        agent
            .show_battery(self.simulated_battery.get().unwrap_or_else(Battery::of_computer))
            .await
    }

    /// What the user already sees needs no notification.
    fn notify(&self, notification: &Notification) {
        let front = self.read(MAIN_DISPLAY, |known| known.package.clone());
        if self.desktop.is_in_front() && front.as_deref() == Some(&notification.package) {
            return;
        }
        match self.notifications.borrow_mut().show(notification) {
            Ok(()) => log::info!("{} notifies", notification.package),
            Err(e) => log::warn!("a notification of {} is lost: {e}", notification.package),
        }
    }

    /// Follows what the user does with the notifications, for the life of the program.
    pub async fn react(self: Rc<Self>, mut reactions: UnboundedReceiver<Reaction>) {
        while let Some(reaction) = reactions.recv().await {
            let Ok(agent) = self.agent() else {
                continue;
            };
            if matches!(reaction, Reaction::Open(_)) && self.has_phone() {
                self.desktop.show(MAIN_DISPLAY, self.phone()).await;
            }
            if let Err(e) = agent.react(&reaction).await {
                log::warn!("the notification was not followed: {e:#}");
            }
        }
    }

    /// Installs apps, and gives the other files to Android.
    async fn take_files(&self, agent: Agent, files: Vec<PathBuf>) -> Result<()> {
        let mut is_copied = false;
        for file in files {
            if shell::is_android_app(&file) {
                shell::install(&file)?;
            } else if file.is_file() {
                agent.save_file(&file).await?;
                is_copied = true;
            }
        }
        if is_copied {
            agent.say(Text::InDownloads.localized()).await?;
        }
        Ok(())
    }

    async fn use_adb(&self, wanted: bool, agent: &Agent) {
        if !wanted {
            self.adb.take();
        } else if self.adb.borrow().is_none() {
            match Adb::start(agent.clone()).await {
                Ok(adb) => drop(self.adb.replace(Some(adb))),
                Err(e) => log::error!("adb cannot be used: {e:#}"),
            }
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

    async fn relay(self: &Rc<Self>, event: Event) -> Result<()> {
        if let Event::KeyboardChanged(layout) = event {
            self.keyboard.set(Some(layout));
        }
        if let Event::HomeGone = event {
            self.has_home.set(false);
        }
        let Some(agent) = self.state.borrow().agent.clone() else {
            return Ok(());
        };
        self.describe(&event, &agent);
        match event {
            Event::Resized { display, area } => self.follow_window(agent, display, area, true).await?,
            Event::Resizing { display, started } => self.hold_window(agent, display, started).await?,
            Event::CloseRequested { display } if self.read(display, |known| known.phone.is_some()) => {
                self.close_phone().await?;
            }
            Event::CloseRequested { display } => {
                // The window goes at once, Android catches up.
                self.desktop.hide(display);
                let closed = self
                    .state
                    .borrow_mut()
                    .displays
                    .get_mut(&display)
                    .and_then(|known| {
                        known.package = None;
                        known.task.take()
                    });
                if let Some(task) = closed {
                    agent.close(task).await?;
                }
            }
            Event::HomeGone if self.read(MAIN_DISPLAY, |known| known.at_home) => self.close_phone().await?,
            Event::HomeGone => {}
            Event::Pointer(pointer) => agent.move_pointer(pointer).await?,
            Event::Wheel { pointer, movement } => agent.scroll(pointer, movement).await?,
            Event::KeyboardChanged(layout) => agent.use_keyboard(&Keymap::of(layout)).await?,
            Event::Text(text) => agent.type_text(&text).await?,
            Event::PreferencesChanged => agent.configure(&Preferences::current()).await?,
            Event::PowerChanged => self.show_battery(&agent).await?,
            Event::Copied(copied) => agent.copy(&copied).await?,
            Event::FilesDropped(files) => {
                let session = self.clone();
                spawn_local(async move {
                    if let Err(e) = session.take_files(agent, files).await {
                        log::error!("a file is lost: {e:#}");
                    }
                });
            }
            Event::SessionEnding => {}
        }
        Ok(())
    }
}

/// Drops the sizes that the window no longer has and the places that the mouse has already left, so
/// that Android never lags behind.
/// A new file in a folder of Vertolis inside this one, named after the moment.
fn capture_file(folder: &Path, extension: &str) -> Result<PathBuf> {
    let folder = folder.join("Vertolis");
    std::fs::create_dir_all(&folder)?;
    // SAFETY: trivially safe.
    let now = unsafe { GetLocalTime() };
    let name = format!(
        "Android_{:04}{:02}{:02}_{:02}{:02}{:02}.{extension}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    );
    Ok(folder.join(name))
}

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
