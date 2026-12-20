//! The windows that show Android's displays.
//!
//! They belong to the engine, which draws in them. Their title, icon, place and visibility are decided
//! here, by a thread that receives what the user does to them.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use anyhow::Result;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::oneshot;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::LRESULT;
use windows::Win32::Foundation::POINT;
use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::WPARAM;
use windows::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE;
use windows::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows::Win32::Graphics::Gdi::GetMonitorInfoW;
use windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST;
use windows::Win32::Graphics::Gdi::MONITORINFO;
use windows::Win32::Graphics::Gdi::MonitorFromPoint;
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_RelaunchCommand;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_RelaunchDisplayNameResource;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_RelaunchIconResource;
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::RegisterPowerSettingNotification;
use windows::Win32::System::Shutdown::ShutdownBlockReasonCreate;
use windows::Win32::System::Shutdown::ShutdownBlockReasonDestroy;
use windows::Win32::System::SystemServices::GUID_BATTERY_PERCENTAGE_REMAINING;
use windows::Win32::System::Threading::SetProcessShutdownParameters;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::Accessibility::SetWinEventHook;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::HiDpi::GetDpiForMonitor;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::PropertiesSystem::SHGetPropertyStoreForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;
use windows::core::HSTRING;
use windows::core::PCWSTR;
use windows::core::w;

use crate::clipboard;
use crate::clipboard::Copied;
use crate::format::Shape;
use crate::format::fit;
use crate::home::Follower;
use crate::home::Home;
use crate::home::Surface;
use crate::keyboard::layout_of;
use crate::placement::Placement;
use crate::placement::Placements;
use crate::preferences::uses_dark_theme;
use crate::shell;
use crate::shell::app_id;
use crate::shell::set_property;
use crate::text::Text;
use crate::waiting::Painter;

// Sent by the engine with the display in `wParam`, see `AppWindowManager` in its sources.
const WM_WINDOW_READY: u32 = WM_APP;
const WM_WINDOW_RESIZED: u32 = WM_APP + 1;
const WM_CLOSE_REQUESTED: u32 = WM_APP + 2;
const WM_POINTER: u32 = WM_APP + 3;
const WM_WHEEL: u32 = WM_APP + 4;
const WM_KEYBOARD_CHANGED: u32 = WM_APP + 5;
const WM_CHARACTER: u32 = WM_APP + 6;
const WM_RESIZING: u32 = WM_APP + 7;
// Sent by the page of the main window that shows the phone, with the same numbers as `WM_POINTER` and
// `WM_WHEEL`, the place being in pixels of the screen of the phone in the page.
const WM_HOME_POINTER: u32 = WM_APP + 8;
const WM_HOME_WHEEL: u32 = WM_APP + 9;
/// What the engine sends with the names of files, one on each line.
const FILES_DROPPED: usize = 1;
// Sent to the engine.
const WM_SHOW_PART: u32 = WM_APP + 32;
/// With 1, the window keeps the last picture of Android, stretched, until it gets 0.
const WM_FREEZE: u32 = WM_APP + 33;
/// With 1, the engine draws in a composition surface whose handle it returns, with 0 in the window.
const WM_COMPOSE: u32 = WM_APP + 34;
/// With the side of the squares that the composition surface leaves transparent in its corners.
const WM_CUT_CORNERS: u32 = WM_APP + 35;
/// With `WM_SHOW_PART`, the user may only resize the window to the proportions of the part.
const KEEP_PROPORTIONS: usize = 1;
// Sent by this program to its own window.
const WM_COMMANDS: u32 = WM_APP + 16;
const WM_PREFERENCES_CHANGED: u32 = WM_APP + 17;

/// What Windows calls the theme and the regional settings when they change.
const FOLLOWED_SETTINGS: [&str; 2] = ["ImmersiveColorSet", "intl"];
const CLASS_NAME: PCWSTR = w!("VertolisDesktop");
const WAITING_CLASS_NAME: PCWSTR = w!("VertolisWaiting");
const ANIMATION_TIMER: usize = 1;
const ANIMATION_INTERVAL_MS: u32 = 16;
const APP_WINDOW_STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;
/// Closes before the engine when the session ends. Other programs use 0x280.
const SHUTDOWN_LEVEL: u32 = 0x300;
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(30);
const MESSAGE_TIMEOUT_MS: u32 = 2000;

/// Windows describes scales relative to 96 dots per inch, Android to 160.
const WINDOWS_DPI: u32 = 96;
const ANDROID_DPI: u32 = 160;
/// Window contents of an app opened for the first time, at a scale of 100 %.
const PHONE_SIZE: (i32, i32) = (420, 780);
const WIDE_SIZE: (i32, i32) = (1080, 720);
/// How far from the proportions of its format a window may be, in parts of one.
const SAME_PROPORTIONS: f64 = 0.02;
/// Stands for the package of the window that shows the whole phone. No package can have this name.
pub const PHONE: &str = "phone";

/// The part of a window that shows the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub width: u32,
    pub height: u32,
    /// As Android counts it, 160 at a scale of 100 %.
    pub density: u32,
}

impl Area {
    fn of(handle: HWND) -> Self {
        let mut area = RECT::default();
        // SAFETY: `area` outlives the call. It stays empty if the window is gone.
        let _ = unsafe { GetClientRect(handle, &mut area) };
        Self {
            width: area.right as u32,
            height: area.bottom as u32,
            // SAFETY: trivially safe
            density: android_density(unsafe { GetDpiForWindow(handle) }),
        }
    }
}

/// The part of the display that Android draws in, from its top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub width: u16,
    pub height: u16,
    /// Whether the window keeps its proportions, or only shows them within any shape.
    pub keeps_proportions: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub display: u32,
    /// In the part of the display that the window shows.
    pub x: i16,
    pub y: i16,
    /// Mouse buttons and modifier keys, as Windows counts them.
    pub keys: u16,
    /// Whether it is over the app, or dragging from it.
    pub inside: bool,
}

#[derive(Debug)]
pub enum Event {
    Resized {
        display: u32,
        area: Area,
    },
    /// The user starts or stops moving or resizing the window.
    Resizing {
        display: u32,
        started: bool,
    },
    CloseRequested {
        display: u32,
    },
    Pointer(Pointer),
    /// Movements are in steps of the wheel.
    Wheel {
        pointer: Pointer,
        movement: (f64, f64),
    },
    /// The layout, as a number.
    KeyboardChanged(isize),
    /// Text that no key typed, such as an emoji.
    Text(String),
    PreferencesChanged,
    /// The battery of the computer charges, or its level changed.
    PowerChanged,
    /// There is a new text to paste in the app.
    Copied(Copied),
    FilesDropped(Vec<PathBuf>),
    /// Windows is closing and waits for `Desktop::ready_to_end`.
    SessionEnding,
    /// The main window of Vertolis is gone, with the place of the phone.
    HomeGone,
}

/// Shows the window of an app until the app takes its place.
pub struct Waiting {
    owner: isize,
    commands: mpsc::Sender<Command>,
    is_open: Arc<AtomicBool>,
}

impl Waiting {
    pub fn is_open(&self) -> bool {
        self.is_open.load(Ordering::Relaxed)
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        send_command(self.owner, &self.commands, Command::StopWaiting);
    }
}

/// What a window shows of its app.
pub struct Presentation {
    pub package: String,
    pub label: String,
    pub icon: PathBuf,
    pub portrait: bool,
    /// The size to open at. Without one, it is the last one that the window had.
    pub format: Option<Shape>,
}

impl Presentation {
    fn command(&self) -> String {
        match self.package.as_str() {
            PHONE => PHONE.into(),
            package => format!("launch {package}"),
        }
    }
}

enum Command {
    Show(u32, Presentation, oneshot::Sender<Area>),
    /// The same for a window that stays hidden until it is revealed.
    Prepare(u32, Presentation, oneshot::Sender<Area>),
    Reveal(u32),
    ShowPart(u32, Option<Part>),
    Freeze(u32, bool),
    Hide(u32),
    Copy(Copied),
    ShareClipboard(bool),
    Wait(Presentation, Arc<AtomicBool>),
    StopWaiting,
    Forget,
    SetHome(Option<Home>),
    /// Whether the window of the display shows in the main window of Vertolis.
    Embed(u32, bool),
    /// Whether the main window hides the display while it changes.
    Veil(u32, bool),
}

pub struct Desktop {
    owner: isize,
    commands: mpsc::Sender<Command>,
    ready_to_end: mpsc::Sender<()>,
    is_in_front: Arc<AtomicBool>,
}

impl Desktop {
    pub fn start(placements: Placements) -> Result<(Self, UnboundedReceiver<Event>)> {
        let (started_sender, started) = mpsc::channel();
        let (commands, command_receiver) = mpsc::channel();
        let (ready_to_end, end_receiver) = mpsc::channel();
        let (events, event_receiver) = unbounded_channel();
        let is_in_front = Arc::new(AtomicBool::new(false));
        let shared_is_in_front = is_in_front.clone();
        std::thread::Builder::new()
            .name("desktop".into())
            .spawn(move || {
                let thread = WindowThread {
                    events: events.clone(),
                    commands: command_receiver,
                    ready_to_end: end_receiver,
                    half_character: Cell::new(None),
                    is_in_front: shared_is_in_front,
                    shares_clipboard: Cell::new(false),
                    clipboard_version: Cell::new(clipboard::version()),
                    windows: RefCell::new(Windows {
                        placements,
                        displays: HashMap::new(),
                        waiting: None,
                        home: None,
                        follower: None,
                        events,
                    }),
                };
                thread.run(&started_sender);
            })?;
        let owner = started.recv().context("the window thread stopped")??;
        Ok((
            Self {
                owner,
                commands,
                ready_to_end,
                is_in_front,
            },
            event_receiver,
        ))
    }

    /// The window to which the engine reports, as a number.
    pub fn owner(&self) -> isize {
        self.owner
    }

    /// Opens the window, or brings it to the front, and returns the area that the app must fill. There
    /// is none yet if the engine is still creating the window, which then opens by itself.
    pub async fn show(&self, display: u32, app: Presentation) -> Option<Area> {
        let (sender, area) = oneshot::channel();
        self.send(Command::Show(display, app, sender));
        area.await.ok()
    }

    /// Gives the hidden window its place and its look, and returns the area that Android must fill.
    pub async fn prepare(&self, display: u32, app: Presentation) -> Option<Area> {
        let (sender, area) = oneshot::channel();
        self.send(Command::Prepare(display, app, sender));
        area.await.ok()
    }

    pub fn reveal(&self, display: u32) {
        self.send(Command::Reveal(display));
    }

    /// Makes the window show exactly a part of the display, as large as it fits, or show the display from
    /// its top left corner without ever enlarging it.
    pub fn show_part(&self, display: u32, part: Option<Part>) {
        self.send(Command::ShowPart(display, part));
    }

    pub fn hide(&self, display: u32) {
        self.send(Command::Hide(display));
    }

    /// The window keeps the last picture of Android, stretched to its size, until it is unfrozen. The
    /// user then does not see Android lay the display out anew.
    pub fn freeze(&self, display: u32, frozen: bool) {
        self.send(Command::Freeze(display, frozen));
    }

    /// Where the main window keeps room for the phone, or none while it does not show it.
    pub fn set_home(&self, home: Option<Home>) {
        self.send(Command::SetHome(home));
    }

    /// In the main window, the page fades the display out until it is unveiled, then back in.
    pub fn veil(&self, display: u32, veiled: bool) {
        self.send(Command::Veil(display, veiled));
    }

    /// Takes effect the next time that the window is shown.
    pub fn embed(&self, display: u32, embedded: bool) {
        self.send(Command::Embed(display, embedded));
    }

    /// Must be called before the engine stops, its windows go with it.
    pub fn forget(&self) {
        self.send(Command::Forget);
    }

    pub fn ready_to_end(&self) {
        let _ = self.ready_to_end.send(());
    }

    /// Whether the user is busy with one of the windows.
    pub fn is_in_front(&self) -> bool {
        self.is_in_front.load(Ordering::Relaxed)
    }

    /// Gives Windows a text that was copied in an app.
    pub fn copy(&self, copied: Copied) {
        self.send(Command::Copy(copied));
    }

    pub fn share_clipboard(&self, wanted: bool) {
        self.send(Command::ShareClipboard(wanted));
    }

    pub fn wait(&self, app: Presentation) -> Waiting {
        let is_open = Arc::new(AtomicBool::new(true));
        self.send(Command::Wait(app, is_open.clone()));
        Waiting {
            owner: self.owner,
            commands: self.commands.clone(),
            is_open,
        }
    }

    fn send(&self, command: Command) {
        send_command(self.owner, &self.commands, command);
    }
}

fn send_command(owner: isize, commands: &mpsc::Sender<Command>, command: Command) {
    // The thread lives as long as the program, so both calls can only fail while it exits.
    let _ = commands.send(command);
    // SAFETY: no pointer is passed.
    let _ = unsafe { PostMessageW(Some(window(owner)), WM_COMMANDS, WPARAM(0), LPARAM(0)) };
}

fn android_density(windows_dpi: u32) -> u32 {
    windows_dpi * ANDROID_DPI / WINDOWS_DPI
}

fn window(handle: isize) -> HWND {
    HWND(handle as *mut _)
}

fn home_area(home: &Home) -> Area {
    Area {
        width: home.screen.width.max(0) as u32,
        height: home.screen.height.max(0) as u32,
        density: android_density(home.dpi()),
    }
}

/// Has the engine draw in a composition surface, which it returns, or in its window again.
fn compose(engine: HWND, wanted: bool) -> Option<Surface> {
    let mut surface = 0;
    // SAFETY: `surface` outlives the call, and the message carries no pointer.
    let answered = unsafe {
        SendMessageTimeoutW(
            engine,
            WM_COMPOSE,
            WPARAM(usize::from(wanted)),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            MESSAGE_TIMEOUT_MS,
            Some(&mut surface),
        )
    };
    Surface::new(engine, surface as isize).filter(|_| answered.0 != 0)
}

/// Has the engine leave out of its composition surface the corners that the page rounds.
fn cut_corners(engine: HWND, home: &Home) {
    // SAFETY: trivially safe
    let _ = unsafe {
        PostMessageW(
            Some(engine),
            WM_CUT_CORNERS,
            WPARAM(home.corners as usize),
            LPARAM(0),
        )
    };
}

thread_local! {
    static THREAD: RefCell<Option<&'static WindowThread>> = const { RefCell::new(None) };
}

struct WindowThread {
    events: UnboundedSender<Event>,
    commands: mpsc::Receiver<Command>,
    ready_to_end: mpsc::Receiver<()>,
    /// The first half of a character that comes in two messages.
    half_character: Cell<Option<u16>>,
    is_in_front: Arc<AtomicBool>,
    shares_clipboard: Cell<bool>,
    /// The last one that Android knows, or that does not concern it.
    clipboard_version: Cell<u32>,
    /// Borrowed only by posted messages. Windows can deliver the others at any time.
    windows: RefCell<Windows>,
}

impl WindowThread {
    fn run(self, started: &mpsc::Sender<Result<isize>>) {
        // The pictures of the waiting window need it. Without it there is only no picture.
        let _ = shell::initialize();
        // The window procedure needs it until the program ends.
        THREAD.set(Some(Box::leak(Box::new(self))));
        let _ = started.send(create_owner().context("cannot create the owner window"));
        // SAFETY: the function stays valid, and Windows calls it from the loop below. Without it, only the
        // clipboard does not follow.
        unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        let mut message = MSG::default();
        // SAFETY: `message` outlives each call.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
            // SAFETY: `message` was filled by `GetMessageW`.
            unsafe { DispatchMessageW(&message) };
        }
    }

    /// Returns `None` when Windows should do what it usually does.
    fn handle(&self, owner: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let display = wparam.0 as u32 & 0xffff;
        match message {
            WM_WINDOW_READY => {
                self.windows.borrow_mut().add(display, lparam.0);
                let _ = self
                    .events
                    .send(Event::KeyboardChanged(layout_of(window(lparam.0))));
            }
            WM_WINDOW_RESIZED => {
                if let Some(handle) = self.windows.borrow().handle(display) {
                    let area = Area::of(handle);
                    let _ = self.events.send(Event::Resized { display, area });
                }
            }
            WM_RESIZING => {
                let started = lparam.0 != 0;
                let _ = self.events.send(Event::Resizing { display, started });
            }
            WM_CLOSE_REQUESTED => {
                let _ = self.events.send(Event::CloseRequested { display });
            }
            WM_POINTER | WM_WHEEL | WM_HOME_POINTER | WM_HOME_WHEEL => {
                let [x, y, third, fourth] = [0, 16, 32, 48].map(|shift| (lparam.0 >> shift) as i16);
                let (x, y) = match message {
                    WM_HOME_POINTER | WM_HOME_WHEEL => self.windows.borrow().in_part(display, x, y),
                    _ => (x, y),
                };
                let is_wheel = matches!(message, WM_WHEEL | WM_HOME_WHEEL);
                let pointer = Pointer {
                    display,
                    x,
                    y,
                    keys: (wparam.0 >> 16) as u16,
                    inside: is_wheel || third != 0,
                };
                let steps = |movement: i16| f64::from(movement) / f64::from(WHEEL_DELTA);
                let _ = self.events.send(if is_wheel {
                    Event::Wheel {
                        pointer,
                        movement: (steps(third), steps(fourth)),
                    }
                } else {
                    Event::Pointer(pointer)
                });
            }
            WM_KEYBOARD_CHANGED => {
                let _ = self.events.send(Event::KeyboardChanged(lparam.0));
            }
            WM_CHARACTER => {
                let unit = lparam.0 as u16;
                let units = self
                    .half_character
                    .take()
                    .into_iter()
                    .chain([unit])
                    .collect::<Vec<_>>();
                match String::from_utf16(&units) {
                    Ok(text) => drop(self.events.send(Event::Text(text))),
                    Err(_) if units.len() == 1 => self.half_character.set(Some(unit)),
                    Err(_) => {}
                }
            }
            WM_COMMANDS => {
                for command in self.commands.try_iter() {
                    match command {
                        Command::Copy(copied) => {
                            // Another program may be using the clipboard. The text then stays in Android.
                            let _ = clipboard::write(owner, &copied);
                            self.clipboard_version.set(clipboard::version());
                        }
                        Command::ShareClipboard(wanted) => self.shares_clipboard.set(wanted),
                        command => self.windows.borrow_mut().execute(command),
                    }
                }
            }
            WM_CLIPBOARDUPDATE => self.share_clipboard(owner),
            WM_POWERBROADCAST => {
                if matches!(wparam.0 as u32, PBT_APMPOWERSTATUSCHANGE | PBT_POWERSETTINGCHANGE) {
                    let _ = self.events.send(Event::PowerChanged);
                }
                return Some(LRESULT(1));
            }
            WM_COPYDATA => {
                // SAFETY: Windows passes a structure that is valid during the call, and its content too.
                let names = unsafe {
                    let data = &*(lparam.0 as *const COPYDATASTRUCT);
                    let length = data.cbData as usize / size_of::<u16>();
                    if data.dwData != FILES_DROPPED || length == 0 {
                        return Some(LRESULT(0));
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(data.lpData.cast(), length))
                };
                let files = names.split('\n').map(PathBuf::from).collect();
                let _ = self.events.send(Event::FilesDropped(files));
            }
            WM_PREFERENCES_CHANGED => {
                self.windows.borrow().apply_theme();
                let _ = self.events.send(Event::PreferencesChanged);
            }
            WM_SETTINGCHANGE | WM_TIMECHANGE => {
                let changed = PCWSTR(lparam.0 as *const u16);
                let is_followed = message == WM_TIMECHANGE
                    || !changed.is_null()
                        // SAFETY: Windows passes a string or nothing with `WM_SETTINGCHANGE`.
                        && unsafe { changed.to_string() }
                            .is_ok_and(|name| FOLLOWED_SETTINGS.contains(&name.as_str()));
                if is_followed {
                    // SAFETY: no pointer is passed.
                    let _ =
                        unsafe { PostMessageW(Some(owner), WM_PREFERENCES_CHANGED, WPARAM(0), LPARAM(0)) };
                }
                return None;
            }
            WM_QUERYENDSESSION => {
                // SAFETY: the window belongs to this thread.
                let _ = unsafe {
                    ShutdownBlockReasonCreate(owner, &HSTRING::from(Text::ClosingAndroid.localized()))
                };
                let _ = self.events.send(Event::SessionEnding);
                return Some(LRESULT(1));
            }
            WM_ENDSESSION => {
                if wparam.0 != 0 {
                    let _ = self.ready_to_end.recv_timeout(SHUTDOWN_TIMEOUT);
                }
                // SAFETY: the window belongs to this thread.
                let _ = unsafe { ShutdownBlockReasonDestroy(owner) };
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

impl WindowThread {
    /// Android gets what was copied only once the user comes to it.
    fn share_clipboard(&self, owner: HWND) {
        let version = clipboard::version();
        if !self.shares_clipboard.get()
            || !self.is_in_front.load(Ordering::Relaxed)
            || self.clipboard_version.replace(version) == version
        {
            return;
        }
        if let Some(copied) = clipboard::read(owner) {
            let _ = self.events.send(Event::Copied(copied));
        }
    }

    fn follow_home(&self, event: u32, changed: HWND) {
        let Ok(mut windows) = self.windows.try_borrow_mut() else {
            return;
        };
        if windows.home.as_ref().map(|home| home.window) != Some(changed.0 as isize) {
            return;
        }
        match event {
            // The phone that it shows stretches until the user lets it go, as in a window of its own.
            EVENT_SYSTEM_MOVESIZESTART | EVENT_SYSTEM_MOVESIZEEND => {
                let started = event == EVENT_SYSTEM_MOVESIZESTART;
                for display in windows.embedded() {
                    let _ = self.events.send(Event::Resizing { display, started });
                }
            }
            EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE => {
                windows.set_home(None);
                let _ = self.events.send(Event::HomeGone);
            }
            _ => {}
        }
    }

    fn follow_foreground(&self, front: HWND) {
        let Ok(windows) = self.windows.try_borrow() else {
            return;
        };
        let is_ours = windows
            .displays
            .values()
            .any(|entry| entry.handle == Some(front.0 as isize))
            || windows
                .home
                .as_ref()
                .is_some_and(|home| home.window == front.0 as isize)
                && windows.displays.values().any(DisplayWindow::is_at_home);
        self.is_in_front.store(is_ours, Ordering::Relaxed);
        if is_ours {
            self.share_clipboard(front);
        }
    }
}

extern "system" fn foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    THREAD.with_borrow(|thread| {
        if let Some(thread) = thread {
            thread.follow_foreground(window);
        }
    });
}

extern "system" fn home_changed(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    THREAD.with_borrow(|thread| {
        if let Some(thread) = thread {
            thread.follow_home(event, window);
        }
    });
}

fn create_owner() -> Result<isize> {
    // SAFETY: the class outlives the window, its procedure has the expected signature, and the strings
    // are static.
    unsafe {
        SetProcessShutdownParameters(SHUTDOWN_LEVEL, 0)?;
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_procedure),
            hInstance: instance,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        let waiting_class = WNDCLASSW {
            lpfnWndProc: Some(waiting_procedure),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: WAITING_CLASS_NAME,
            ..class
        };
        if RegisterClassW(&class) == 0 || RegisterClassW(&waiting_class) == 0 {
            return Err(windows::core::Error::from_win32().into());
        }
        // Windows tells only top level windows about the theme and the end of the session.
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS_NAME,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        // Without it, Android only gets what was copied before the user came to it.
        let _ = AddClipboardFormatListener(owner);
        // Windows otherwise only tells when the computer starts or stops charging.
        let _ = RegisterPowerSettingNotification(
            HANDLE(owner.0),
            &GUID_BATTERY_PERCENTAGE_REMAINING,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        Ok(owner.0 as isize)
    }
}

extern "system" fn window_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    THREAD
        .with_borrow(|thread| *thread)
        .and_then(|thread| thread.handle(window, message, wparam, lparam))
        // SAFETY: these are the arguments that Windows passed.
        .unwrap_or_else(|| unsafe { DefWindowProcW(window, message, wparam, lparam) })
}

#[derive(Default)]
struct DisplayWindow {
    /// Unknown until the engine has created the window.
    handle: Option<isize>,
    app: Option<Presentation>,
    /// Handles as numbers, like `handle`.
    icons: Vec<isize>,
    /// How to show the window that was prepared.
    maximized: bool,
    /// Shown in the main window of Vertolis, see `home`.
    embedded: bool,
    /// Whether it may be seen there, once Android has laid it out.
    revealed: bool,
    /// Hidden by the page while it changes.
    veiled: bool,
    /// What the engine draws in instead of its window, while embedded.
    surface: Option<Surface>,
    /// The main window that has the surface.
    given_to: Option<isize>,
    /// The size of the part of the display that the window shows.
    part: Option<(u16, u16)>,
}

impl DisplayWindow {
    fn is_at_home(&self) -> bool {
        self.embedded && self.revealed && self.app.is_some()
    }
}

struct Windows {
    placements: Placements,
    displays: HashMap<u32, DisplayWindow>,
    waiting: Option<WaitingWindow>,
    home: Option<Home>,
    follower: Option<Follower>,
    events: UnboundedSender<Event>,
}

/// The window that an app will have, before Android can draw in it.
struct WaitingWindow {
    handle: isize,
    package: String,
    painter: Option<Painter>,
    since: Instant,
    is_open: Arc<AtomicBool>,
}

impl Windows {
    fn handle(&self, display: u32) -> Option<HWND> {
        self.displays.get(&display)?.handle.map(window)
    }

    fn add(&mut self, display: u32, handle: isize) {
        let entry = self.displays.entry(display).or_default();
        entry.handle = Some(handle);
        if let Some(app) = entry.app.take() {
            self.show(display, app, true);
        }
    }

    fn execute(&mut self, command: Command) {
        match command {
            Command::Show(display, app, area) => {
                if let Some(shown) = self.show(display, app, true) {
                    let _ = area.send(shown);
                }
            }
            Command::Prepare(display, app, area) => {
                self.hide(display);
                if let Some(shown) = self.show(display, app, false) {
                    let _ = area.send(shown);
                }
            }
            Command::Reveal(display) => {
                if let Some(entry) = self.displays.get_mut(&display)
                    && let Some(handle) = entry.handle.map(window)
                {
                    entry.revealed = true;
                    if entry.embedded {
                        self.show_at_home(display);
                    } else {
                        show(handle, entry.maximized);
                    }
                }
            }
            Command::ShowPart(display, part) => {
                self.displays.entry(display).or_default().part = part.map(|part| (part.width, part.height));
                // The place comes first, and is always the corner.
                let packed = part.map_or(0, |part| {
                    u64::from(part.height) << 48 | u64::from(part.width) << 32
                });
                let keeps_proportions = part.is_some_and(|part| part.keeps_proportions);
                if let Some(handle) = self.handle(display) {
                    // SAFETY: no pointer is passed. An engine that is gone shows nothing any more.
                    let _ = unsafe {
                        PostMessageW(
                            Some(handle),
                            WM_SHOW_PART,
                            WPARAM(if keeps_proportions { KEEP_PROPORTIONS } else { 0 }),
                            LPARAM(packed as isize),
                        )
                    };
                }
            }
            Command::Freeze(display, frozen) => {
                if let Some(handle) = self.handle(display) {
                    // SAFETY: no pointer is passed. An engine that is gone shows nothing any more.
                    let _ = unsafe {
                        PostMessageW(Some(handle), WM_FREEZE, WPARAM(usize::from(frozen)), LPARAM(0))
                    };
                }
            }
            Command::Hide(display) => self.hide(display),
            // They do not concern the windows.
            Command::Copy(_) | Command::ShareClipboard(_) => {}
            Command::Wait(app, is_open) => {
                self.stop_waiting();
                // Without this window the app only opens later, with nothing to see until then.
                self.waiting = WaitingWindow::open(&app, is_open, self.placements.get(&app.package)).ok();
            }
            Command::StopWaiting => self.stop_waiting(),
            Command::Forget => {
                for display in self.displays.keys().copied().collect::<Vec<_>>() {
                    self.hide(display);
                }
                self.displays.clear();
            }
            Command::SetHome(home) => self.set_home(home),
            Command::Veil(display, veiled) => {
                let entry = self.displays.entry(display).or_default();
                if std::mem::replace(&mut entry.veiled, veiled) != veiled && entry.embedded {
                    self.show_at_home(display);
                }
            }
            Command::Embed(display, embedded) => {
                let entry = self.displays.entry(display).or_default();
                if std::mem::replace(&mut entry.embedded, embedded) && !embedded {
                    // Its place in the main window says nothing of where its own window goes.
                    entry.app = None;
                    entry.revealed = false;
                    self.leave_home(display);
                }
            }
        }
    }

    fn set_home(&mut self, home: Option<Home>) {
        let home = home.filter(Home::exists);
        let former = std::mem::replace(&mut self.home, home);
        let page = self.home.as_ref().map(|home| home.window);
        if former.as_ref().map(|home| home.window) != page {
            self.follower = self
                .home
                .as_ref()
                .and_then(|home| Follower::new(home, Some(home_changed)));
        }
        let former_area = former.as_ref().map(home_area);
        let area = self.home.as_ref().map(home_area);
        let corners = self.home.as_ref().map(|home| home.corners);
        for display in self.embedded() {
            // A page that comes back has nothing to show yet.
            if self.displays[&display].given_to != page {
                self.show_at_home(display);
            } else if corners != former.as_ref().map(|home| home.corners)
                && let Some(home) = &self.home
                && let Some(entry) = self
                    .displays
                    .get(&display)
                    .filter(|entry| entry.surface.is_some())
                && let Some(engine) = entry.handle.map(window)
            {
                cut_corners(engine, home);
            }
            if let Some(area) = area.filter(|area| former_area != Some(*area)) {
                let _ = self.events.send(Event::Resized { display, area });
            }
        }
    }

    /// The displays shown in the main window.
    fn embedded(&self) -> Vec<u32> {
        let embedded = self
            .displays
            .iter()
            .filter(|(_, entry)| entry.embedded && entry.app.is_some());
        embedded.map(|(display, _)| *display).collect()
    }

    /// Where the page shows the phone, the place of a pointer in its part of the display.
    fn in_part(&self, display: u32, x: i16, y: i16) -> (i16, i16) {
        let part = self.displays.get(&display).and_then(|entry| entry.part);
        match (part, &self.home) {
            (Some((width, height)), Some(home)) if home.screen.width > 0 && home.screen.height > 0 => {
                let scale =
                    |place: i16, part: u16, screen: i32| (i32::from(place) * i32::from(part) / screen) as i16;
                (
                    scale(x, width, home.screen.width),
                    scale(y, height, home.screen.height),
                )
            }
            _ => (x, y),
        }
    }

    /// Has the engine draw the display in the main window, which shows it once Android has laid it out.
    /// Its own window stays hidden, and takes the keys from the page.
    fn show_at_home(&mut self, display: u32) {
        let Some(home) = &self.home else {
            return;
        };
        let Some(entry) = self.displays.get_mut(&display) else {
            return;
        };
        let Some(handle) = entry.handle.map(window) else {
            return;
        };
        // SAFETY: trivially safe
        let _ = unsafe { ShowWindow(handle, SW_HIDE) };
        if entry.surface.is_none() {
            entry.surface = compose(handle, true);
            entry.given_to = None;
            if entry.surface.is_none() {
                log::error!("the engine cannot draw display {display} in the main window");
            }
        }
        if entry.surface.is_some() {
            cut_corners(handle, home);
        }
        let surface = entry.surface.filter(|_| entry.given_to != Some(home.window));
        let shown = (entry.is_at_home() && !entry.veiled).then_some(handle);
        if home.show(shown, surface) && surface.is_some() {
            entry.given_to = Some(home.window);
        }
    }

    /// The engine draws in the window of the display again, which the page no longer shows.
    fn leave_home(&mut self, display: u32) {
        let Some(entry) = self.displays.get_mut(&display) else {
            return;
        };
        if let Some(home) = &self.home {
            home.show(None, None);
        }
        if entry.surface.take().is_some()
            && let Some(handle) = entry.handle.map(window)
        {
            compose(handle, false);
        }
        entry.given_to = None;
    }

    /// Leaves the place of the window to the app.
    fn stop_waiting(&mut self) {
        let Some(waiting) = self.waiting.take() else {
            return;
        };
        let handle = window(waiting.handle);
        if let Some(placement) = current_placement(handle) {
            let _ = self.placements.set(&waiting.package, placement);
        }
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { DestroyWindow(handle) };
    }

    /// Returns the area that Android must fill.
    fn show(&mut self, display: u32, app: Presentation, reveal: bool) -> Option<Area> {
        let Some(handle) = self.handle(display) else {
            self.displays.entry(display).or_default().app = Some(app);
            return None;
        };
        // SAFETY: trivially safe
        let visible = unsafe { IsWindowVisible(handle) }.as_bool();
        let waiting = self
            .waiting
            .as_ref()
            .filter(|waiting| waiting.package == app.package);
        if let Some(placement) = waiting.and_then(|waiting| current_placement(window(waiting.handle))) {
            let _ = self.placements.set(&app.package, placement);
        }
        let previous = self.displays.get(&display).and_then(|entry| entry.app.as_ref());
        let same_app = visible && previous.is_some_and(|previous| previous.package == app.package);
        if visible && !same_app {
            self.save_placement(display);
        }
        set_title(handle, &app.label);
        if let Some(entry) = self.displays.get_mut(&display).filter(|entry| entry.embedded) {
            entry.app = Some(app);
            entry.revealed = reveal;
            self.show_at_home(display);
            let Some(area) = self.home.as_ref().map(home_area) else {
                return Some(Area::of(handle));
            };
            // As a window would tell when it takes the place, which lifts what veils the display.
            let _ = self.events.send(Event::Resized { display, area });
            return Some(area);
        }
        set_identity(handle, &app);
        set_theme(handle);
        let icons = set_icons(handle, &app);
        if let Some(entry) = self.displays.get_mut(&display) {
            for icon in std::mem::replace(&mut entry.icons, icons) {
                // SAFETY: the window has just received other icons.
                let _ = unsafe { DestroyIcon(HICON(icon as *mut _)) };
            }
        }
        let saved = self.placements.get(&app.package);
        let maximized = if same_app {
            // SAFETY: trivially safe
            unsafe { IsZoomed(handle) }.as_bool()
        } else if visible && saved.is_none() && app.format.is_none() {
            false
        } else {
            place(handle, &app, saved)
        };
        if let Some(entry) = self.displays.get_mut(&display) {
            entry.app = Some(app);
            entry.maximized = maximized;
        }
        if reveal {
            show(handle, maximized);
        }
        Some(Area::of(handle))
    }

    fn hide(&mut self, display: u32) {
        self.save_placement(display);
        if let Some(entry) = self.displays.get_mut(&display) {
            entry.app = None;
            entry.revealed = false;
            if let Some(handle) = entry.handle {
                // SAFETY: trivially safe
                let _ = unsafe { ShowWindow(window(handle), SW_HIDE) };
            }
            if entry.embedded
                && let Some(home) = &self.home
            {
                home.show(None, None);
            }
        }
    }

    fn save_placement(&mut self, display: u32) {
        let Some(DisplayWindow {
            handle: Some(handle),
            app: Some(app),
            embedded: false,
            ..
        }) = self.displays.get(&display)
        else {
            return;
        };
        if let Some(placement) = current_placement(window(*handle)) {
            // Without it the window only opens at its previous place.
            let _ = self.placements.set(&app.package, placement);
        }
    }

    fn apply_theme(&self) {
        self.displays
            .values()
            .filter_map(|entry| entry.handle)
            .chain(self.waiting.as_ref().map(|waiting| waiting.handle))
            .for_each(|handle| set_theme(window(handle)));
    }
}

impl WaitingWindow {
    fn open(app: &Presentation, is_open: Arc<AtomicBool>, placement: Option<Placement>) -> Result<Self> {
        // SAFETY: the class was registered before the first command, and the strings are static.
        let handle = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                WAITING_CLASS_NAME,
                PCWSTR::null(),
                APP_WINDOW_STYLE,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        };
        set_title(handle, &app.label);
        set_identity(handle, app);
        set_theme(handle);
        // They live as long as the program at worst, there are few of them.
        set_icons(handle, app);
        show(handle, place(handle, app, placement));
        // SAFETY: the window belongs to this thread.
        unsafe { SetTimer(Some(handle), ANIMATION_TIMER, ANIMATION_INTERVAL_MS, None) };
        Ok(Self {
            handle: handle.0 as isize,
            package: app.package.clone(),
            painter: Painter::new(handle, &app.icon).ok(),
            since: Instant::now(),
            is_open,
        })
    }
}

extern "system" fn waiting_procedure(handle: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let with_waiting = |action: &dyn Fn(&WaitingWindow)| {
        THREAD.with_borrow(|thread| {
            // Borrowed when the window changes while a command is carried out, which paints it later.
            if let Some(windows) = thread.and_then(|thread| thread.windows.try_borrow().ok())
                && let Some(waiting) = &windows.waiting
            {
                action(waiting);
            }
        });
    };
    match message {
        WM_PAINT | WM_TIMER => {
            with_waiting(&|waiting| {
                if let Some(painter) = &waiting.painter {
                    let _ = painter.paint(waiting.since.elapsed().as_secs_f32());
                }
            });
            // SAFETY: the window belongs to this thread.
            let _ = unsafe { ValidateRect(Some(handle), None) };
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_CLOSE => {
            with_waiting(&|waiting| waiting.is_open.store(false, Ordering::Relaxed));
            // SAFETY: trivially safe
            let _ = unsafe { ShowWindow(handle, SW_HIDE) };
        }
        // SAFETY: these are the arguments that Windows passed.
        _ => return unsafe { DefWindowProcW(handle, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn set_title(handle: HWND, title: &str) {
    let title = HSTRING::from(title);
    send(handle, WM_SETTEXT, WPARAM(0), LPARAM(title.as_ptr() as isize));
}

fn set_icons(handle: HWND, app: &Presentation) -> Vec<isize> {
    let path = HSTRING::from(app.icon.as_os_str());
    // SAFETY: trivially safe
    let dpi = unsafe { GetDpiForWindow(handle) };
    [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)]
        .into_iter()
        .filter_map(|(kind, metric)| {
            // SAFETY: the path is a valid string that outlives the call.
            let icon = unsafe {
                let size = GetSystemMetricsForDpi(metric, dpi);
                LoadImageW(None, &path, IMAGE_ICON, size, size, LR_LOADFROMFILE)
            }
            .ok()?;
            send(handle, WM_SETICON, WPARAM(kind as usize), LPARAM(icon.0 as isize));
            Some(icon.0 as isize)
        })
        .collect()
}

/// Gives the app its own taskbar button, which opens it again once pinned.
fn set_identity(handle: HWND, app: &Presentation) {
    let apply = || -> Result<()> {
        let program = std::env::current_exe()?;
        // SAFETY: the window exists, the keys are constants and the values outlive the calls.
        unsafe {
            let properties: IPropertyStore = SHGetPropertyStoreForWindow(handle)?;
            let values = [
                (
                    &PKEY_AppUserModel_RelaunchCommand,
                    format!("\"{}\" {}", program.display(), app.command()),
                ),
                (&PKEY_AppUserModel_RelaunchDisplayNameResource, app.label.clone()),
                (
                    &PKEY_AppUserModel_RelaunchIconResource,
                    app.icon.display().to_string(),
                ),
                // Read last by the taskbar, which then looks at the others.
                (&PKEY_AppUserModel_ID, app_id(&app.package)),
            ];
            for (key, value) in values {
                set_property(&properties, key, &value)?;
            }
        }
        Ok(())
    };
    // Without it the app shares the taskbar button of the engine, and still works.
    let _ = apply();
}

fn set_theme(handle: HWND) {
    let dark = BOOL::from(uses_dark_theme());
    // SAFETY: the attribute is a `BOOL`, passed with its real size.
    let _ = unsafe {
        DwmSetWindowAttribute(
            handle,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of_val(&dark) as u32,
        )
    };
}

/// Does not wait forever for an engine that stopped answering.
fn send(handle: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) {
    // SAFETY: the callers pass what each message expects, and it stays valid during the call.
    unsafe {
        SendMessageTimeoutW(
            handle,
            message,
            wparam,
            lparam,
            SMTO_ABORTIFHUNG,
            MESSAGE_TIMEOUT_MS,
            None,
        )
    };
}

fn current_placement(handle: HWND) -> Option<Placement> {
    let mut placement = empty_placement();
    // SAFETY: the structure has the length that it declares.
    unsafe { GetWindowPlacement(handle, &mut placement) }.ok()?;
    let RECT {
        left,
        top,
        right,
        bottom,
    } = placement.rcNormalPosition;
    Some(Placement {
        left,
        top,
        right,
        bottom,
        maximized: placement.showCmd == SW_SHOWMAXIMIZED.0 as u32
            || placement.flags.contains(WPF_RESTORETOMAXIMIZED),
    })
}

fn show(handle: HWND, maximized: bool) {
    // SAFETY: trivially safe
    let command = match unsafe { IsIconic(handle) }.as_bool() {
        true => SW_RESTORE,
        false if maximized => SW_SHOWMAXIMIZED,
        false => SW_SHOWNORMAL,
    };
    // SAFETY: trivially safe. Windows refuses to bring it to the front when the user is busy elsewhere,
    // the taskbar button then blinks.
    unsafe {
        let _ = ShowWindow(handle, command);
        let _ = SetForegroundWindow(handle);
    }
}

/// Puts the window where the user left it, or in the middle of the monitor, and returns whether it
/// must be maximized. A hidden window stays hidden.
fn place(handle: HWND, app: &Presentation, saved: Option<Placement>) -> bool {
    let size = match app.format {
        Some(format) => format.size(),
        None if app.portrait => PHONE_SIZE,
        None => WIDE_SIZE,
    };
    match saved {
        Some(saved) if app.format.is_none() || has_proportions(saved, size) => restore(handle, saved),
        _ => {
            place_in_the_middle(handle, size);
            false
        }
    }
}

fn has_proportions(saved: Placement, size: (i32, i32)) -> bool {
    let frame = outside(WINDOWS_DPI, (0, 0));
    let width = f64::from(saved.right - saved.left - frame.0);
    let height = f64::from(saved.bottom - saved.top - frame.1);
    let wanted = f64::from(size.0) / f64::from(size.1);
    (width / height / wanted - 1.0).abs() < SAME_PROPORTIONS
}

/// Windows moves the window itself when its monitor is gone.
fn restore(handle: HWND, saved: Placement) -> bool {
    // SAFETY: trivially safe
    let command = match unsafe { IsWindowVisible(handle) }.as_bool() {
        false => SW_HIDE,
        true if saved.maximized => SW_SHOWMAXIMIZED,
        true => SW_SHOWNORMAL,
    };
    let placement = WINDOWPLACEMENT {
        showCmd: command.0 as u32,
        rcNormalPosition: RECT {
            left: saved.left,
            top: saved.top,
            right: saved.right,
            bottom: saved.bottom,
        },
        ..empty_placement()
    };
    // SAFETY: the structure has the length that it declares.
    let _ = unsafe { SetWindowPlacement(handle, &placement) };
    saved.maximized
}

fn empty_placement() -> WINDOWPLACEMENT {
    WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    }
}

/// The size of a window whose content has this size.
fn outside(dpi: u32, content: (i32, i32)) -> (i32, i32) {
    let mut frame = RECT {
        right: content.0,
        bottom: content.1,
        ..Default::default()
    };
    // SAFETY: `frame` outlives the call.
    let _ = unsafe { AdjustWindowRectExForDpi(&mut frame, APP_WINDOW_STYLE, false, WINDOW_EX_STYLE(0), dpi) };
    (frame.right - frame.left, frame.bottom - frame.top)
}

/// Uses the monitor that the user is looking at. The size is the one at a scale of 100 %.
fn place_in_the_middle(handle: HWND, size: (i32, i32)) {
    let mut cursor = POINT::default();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut unused) = (WINDOWS_DPI, 0);
    // SAFETY: every pointer refers to a local that outlives its call, with the size that it declares.
    unsafe {
        let _ = GetCursorPos(&mut cursor);
        let nearest = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(nearest, &mut monitor);
        let _ = GetDpiForMonitor(nearest, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
    }
    let scale = |length: i32| length * dpi as i32 / WINDOWS_DPI as i32;
    let frame = outside(dpi, (0, 0));
    let work = monitor.rcWork;
    let room = (work.right - work.left - frame.0, work.bottom - work.top - frame.1);
    let wanted = (scale(size.0), scale(size.1));
    let content = if wanted.0 > room.0 || wanted.1 > room.1 {
        fit(wanted, room)
    } else {
        wanted
    };
    let (width, height) = outside(dpi, content);
    let area = centered(work, width, height);
    // SAFETY: no pointer is passed.
    let _ = unsafe {
        SetWindowPos(
            handle,
            None,
            area.left,
            area.top,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    };
}

/// A rectangle of this size in the middle of `area`.
fn centered(area: RECT, width: i32, height: i32) -> RECT {
    let left = area.left + (area.right - area.left - width) / 2;
    let top = area.top + (area.bottom - area.top - height) / 2;
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: RECT = RECT {
        left: -1000,
        top: 0,
        right: 0,
        bottom: 800,
    };

    #[test]
    fn windows_open_in_the_middle() {
        assert_eq!(
            centered(AREA, 400, 600),
            RECT {
                left: -700,
                top: 100,
                right: -300,
                bottom: 700
            }
        );
    }

    #[test]
    fn a_window_that_was_resized_freely_gets_its_format_back() {
        let frame = outside(WINDOWS_DPI, (0, 0));
        let saved = |width: i32, height: i32| Placement {
            left: 10,
            top: 10,
            right: 10 + width + frame.0,
            bottom: 10 + height + frame.1,
            maximized: false,
        };
        assert!(has_proportions(saved(540, 1170), (360, 780)));
        assert!(!has_proportions(saved(800, 600), (360, 780)));
    }

    #[test]
    fn scales_match_between_systems() {
        assert_eq!(android_density(96), 160);
        assert_eq!(android_density(120), 200);
    }
}
