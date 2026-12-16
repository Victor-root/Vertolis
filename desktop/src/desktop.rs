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
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Shutdown::ShutdownBlockReasonCreate;
use windows::Win32::System::Shutdown::ShutdownBlockReasonDestroy;
use windows::Win32::System::Threading::SetProcessShutdownParameters;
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub display: u32,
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
    /// Windows is closing and waits for `Desktop::ready_to_end`.
    SessionEnding,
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
}

enum Command {
    Show(u32, Presentation, oneshot::Sender<Area>),
    Hide(u32),
    Wait(Presentation, Arc<AtomicBool>),
    StopWaiting,
    Forget,
}

pub struct Desktop {
    owner: isize,
    commands: mpsc::Sender<Command>,
    ready_to_end: mpsc::Sender<()>,
}

impl Desktop {
    pub fn start(placements: Placements) -> Result<(Self, UnboundedReceiver<Event>)> {
        let (started_sender, started) = mpsc::channel();
        let (commands, command_receiver) = mpsc::channel();
        let (ready_to_end, end_receiver) = mpsc::channel();
        let (events, event_receiver) = unbounded_channel();
        std::thread::Builder::new()
            .name("desktop".into())
            .spawn(move || {
                let thread = WindowThread {
                    events,
                    commands: command_receiver,
                    ready_to_end: end_receiver,
                    half_character: Cell::new(None),
                    windows: RefCell::new(Windows {
                        placements,
                        displays: HashMap::new(),
                        waiting: None,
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

    pub fn hide(&self, display: u32) {
        self.send(Command::Hide(display));
    }

    /// Must be called before the engine stops, its windows go with it.
    pub fn forget(&self) {
        self.send(Command::Forget);
    }

    pub fn ready_to_end(&self) {
        let _ = self.ready_to_end.send(());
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

thread_local! {
    static THREAD: RefCell<Option<&'static WindowThread>> = const { RefCell::new(None) };
}

struct WindowThread {
    events: UnboundedSender<Event>,
    commands: mpsc::Receiver<Command>,
    ready_to_end: mpsc::Receiver<()>,
    /// The first half of a character that comes in two messages.
    half_character: Cell<Option<u16>>,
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
            WM_CLOSE_REQUESTED => {
                let _ = self.events.send(Event::CloseRequested { display });
            }
            WM_POINTER | WM_WHEEL => {
                let [x, y, third, fourth] = [0, 16, 32, 48].map(|shift| (lparam.0 >> shift) as i16);
                let is_wheel = message == WM_WHEEL;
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
                    self.windows.borrow_mut().execute(command);
                }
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
}

struct Windows {
    placements: Placements,
    displays: HashMap<u32, DisplayWindow>,
    waiting: Option<WaitingWindow>,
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
            self.show(display, app);
        }
    }

    fn execute(&mut self, command: Command) {
        match command {
            Command::Show(display, app, area) => {
                if let Some(handle) = self.show(display, app) {
                    let _ = area.send(Area::of(handle));
                }
            }
            Command::Hide(display) => self.hide(display),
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
        }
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

    fn show(&mut self, display: u32, app: Presentation) -> Option<HWND> {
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
        set_identity(handle, &app);
        set_theme(handle);
        let icons = set_icons(handle, &app);
        if let Some(entry) = self.displays.get_mut(&display) {
            for icon in std::mem::replace(&mut entry.icons, icons) {
                // SAFETY: the window has just received other icons.
                let _ = unsafe { DestroyIcon(HICON(icon as *mut _)) };
            }
        }
        match self.placements.get(&app.package) {
            // SAFETY: trivially safe
            _ if same_app => unsafe {
                if IsIconic(handle).as_bool() {
                    let _ = ShowWindow(handle, SW_RESTORE);
                }
            },
            Some(placement) => restore(handle, placement),
            None if visible => {}
            None => place(handle, app.portrait),
        }
        if let Some(entry) = self.displays.get_mut(&display) {
            entry.app = Some(app);
        }
        // SAFETY: trivially safe. Windows refuses when the user is busy elsewhere, the taskbar button then
        // blinks.
        let _ = unsafe { SetForegroundWindow(handle) };
        Some(handle)
    }

    fn hide(&mut self, display: u32) {
        self.save_placement(display);
        if let Some(entry) = self.displays.get_mut(&display) {
            entry.app = None;
            if let Some(handle) = entry.handle {
                // SAFETY: trivially safe
                let _ = unsafe { ShowWindow(window(handle), SW_HIDE) };
            }
        }
    }

    fn save_placement(&mut self, display: u32) {
        let Some(DisplayWindow {
            handle: Some(handle),
            app: Some(app),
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
        match placement {
            Some(placement) => restore(handle, placement),
            None => place(handle, app.portrait),
        }
        // SAFETY: the window belongs to this thread.
        unsafe {
            SetTimer(Some(handle), ANIMATION_TIMER, ANIMATION_INTERVAL_MS, None);
            let _ = SetForegroundWindow(handle);
        }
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
                    format!("\"{}\" launch {}", program.display(), app.package),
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

/// Windows moves the window itself when its monitor is gone.
fn restore(handle: HWND, saved: Placement) {
    let mut placement = empty_placement();
    placement.showCmd = if saved.maximized {
        SW_SHOWMAXIMIZED
    } else {
        SW_SHOWNORMAL
    }
    .0 as u32;
    placement.rcNormalPosition = RECT {
        left: saved.left,
        top: saved.top,
        right: saved.right,
        bottom: saved.bottom,
    };
    // SAFETY: the structure has the length that it declares.
    let _ = unsafe { SetWindowPlacement(handle, &placement) };
}

fn empty_placement() -> WINDOWPLACEMENT {
    WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    }
}

/// Opens the window in the middle of the monitor that the user is looking at.
fn place(handle: HWND, portrait: bool) {
    let mut cursor = POINT::default();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut unused) = (WINDOWS_DPI, 0);
    let (width, height) = if portrait { PHONE_SIZE } else { WIDE_SIZE };
    // SAFETY: every pointer refers to a local that outlives its call, with the size that it declares.
    unsafe {
        let _ = GetCursorPos(&mut cursor);
        let nearest = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(nearest, &mut monitor);
        let _ = GetDpiForMonitor(nearest, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
        let scale = |length: i32| length * dpi as i32 / WINDOWS_DPI as i32;
        let mut frame = RECT {
            right: scale(width),
            bottom: scale(height),
            ..Default::default()
        };
        let _ = AdjustWindowRectExForDpi(&mut frame, APP_WINDOW_STYLE, false, WINDOW_EX_STYLE(0), dpi);
        let area = centered(monitor.rcWork, frame.right - frame.left, frame.bottom - frame.top);
        let _ = SetWindowPos(
            handle,
            None,
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let _ = ShowWindow(handle, SW_SHOWNORMAL);
    }
}

/// A rectangle of this size in the middle of `area`, reduced if it does not fit.
fn centered(area: RECT, width: i32, height: i32) -> RECT {
    let (available_width, available_height) = (area.right - area.left, area.bottom - area.top);
    let (width, height) = (width.min(available_width), height.min(available_height));
    let left = area.left + (available_width - width) / 2;
    let top = area.top + (available_height - height) / 2;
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
    fn large_windows_are_reduced_to_the_monitor() {
        assert_eq!(centered(AREA, 5000, 5000), AREA);
    }

    #[test]
    fn scales_match_between_systems() {
        assert_eq!(android_density(96), 160);
        assert_eq!(android_density(120), 200);
    }
}
