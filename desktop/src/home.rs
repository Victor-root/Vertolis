//! The place of the phone in the main window of Vertolis.
//!
//! The engine draws the phone in a composition surface that the main window shows itself, as a part of
//! its page: it moves, resizes and animates with the window, in the same frames. The window of the
//! engine stays hidden, and only receives the keys that the page passes on.

use serde::Deserialize;
use serde::Serialize;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Foundation::DUPLICATE_SAME_ACCESS;
use windows::Win32::Foundation::DuplicateHandle;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::WPARAM;
use windows::Win32::System::Threading::OpenProcess;
use windows::Win32::System::Threading::PROCESS_DUP_HANDLE;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::Accessibility::SetWinEventHook;
use windows::Win32::UI::Accessibility::UnhookWinEvent;
use windows::Win32::UI::Accessibility::WINEVENTPROC;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Home {
    /// The main window, as a number.
    pub window: isize,
    /// Of the screen of the phone, in pixels.
    pub screen: Size,
    /// What Android draws over its screen, the device around it being drawn by the page.
    pub cover: Option<Cover>,
    /// The side, in pixels, of the squares in the corners of the screen that its rounded corners leave
    /// out. Windows would show the phone there under the page, however the page cuts them.
    pub corners: u32,
}

/// The corners and the camera of the device, as a picture of the assets of the agent, or as corners of a
/// color.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Cover {
    Picture { picture: String },
    Corners { radius: i32, color: u32 },
}

impl Home {
    fn host(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    /// A window that is gone, or a number that is not a window, is no place.
    pub fn exists(&self) -> bool {
        // SAFETY: trivially safe
        unsafe { IsWindow(Some(self.host())) }.as_bool()
    }

    /// The scale of the main window, in dots per inch.
    pub fn dpi(&self) -> u32 {
        // SAFETY: trivially safe
        unsafe { GetDpiForWindow(self.host()) }
    }

    /// Hands the page the surface that the engine draws the phone in, a handle of the engine, and the
    /// window of the engine, which takes the keys. Without a window, the page hides the phone. Returns
    /// whether the page got it.
    pub fn show(&self, engine: Option<HWND>, surface: Option<Surface>) -> bool {
        let given = surface.and_then(|surface| surface.give_to(self.host()));
        let window = engine.map_or(0, |engine| engine.0 as usize);
        // SAFETY: the name is static, and the handle that the message carries belongs to the page.
        unsafe {
            let message = RegisterWindowMessageW(w!("Vertolis.Phone"));
            PostMessageW(
                Some(self.host()),
                message,
                WPARAM(window),
                LPARAM(given.map_or(0, |handle| handle.0 as isize)),
            )
            .is_ok()
        }
    }
}

/// A composition surface of the engine, valid in the process of its window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    engine: HWND,
    handle: isize,
}

impl Surface {
    pub fn new(engine: HWND, handle: isize) -> Option<Self> {
        (handle != 0).then_some(Self { engine, handle })
    }

    /// Copies the handle into the process of the window.
    fn give_to(self, window: HWND) -> Option<HANDLE> {
        let (mut engine_process, mut window_process) = (0, 0);
        // SAFETY: the processes stay open during the copy, and the copy belongs to the other process.
        unsafe {
            GetWindowThreadProcessId(self.engine, Some(&mut engine_process));
            GetWindowThreadProcessId(window, Some(&mut window_process));
            let source = OpenProcess(PROCESS_DUP_HANDLE, false, engine_process).ok()?;
            let target = OpenProcess(PROCESS_DUP_HANDLE, false, window_process);
            let mut copy = HANDLE::default();
            let copied = target.as_ref().ok().and_then(|target| {
                DuplicateHandle(
                    source,
                    HANDLE(self.handle as *mut _),
                    *target,
                    &mut copy,
                    0,
                    false,
                    DUPLICATE_SAME_ACCESS,
                )
                .ok()
            });
            let _ = CloseHandle(source);
            if let Ok(target) = target {
                let _ = CloseHandle(target);
            }
            copied.map(|()| copy)
        }
    }
}

pub fn same_proportions(first: (i32, i32), second: (i32, i32)) -> bool {
    let ratio = |(width, height): (i32, i32)| f64::from(width) / f64::from(height.max(1));
    (ratio(first) / ratio(second) - 1.0).abs() < SAME_PROPORTIONS
}

/// How far apart proportions may be, in parts of one: as far as rounding to whole pixels takes them, less
/// than two formats are.
const SAME_PROPORTIONS: f64 = 0.006;

/// Tells when the main window goes away, and when the user starts and stops changing its size, while
/// it exists.
pub struct Follower([HWINEVENTHOOK; 2]);

impl Follower {
    pub fn new(home: &Home, changed: WINEVENTPROC) -> Option<Self> {
        let mut process = 0;
        // SAFETY: `process` outlives the call, and the function is valid as long as the program runs.
        unsafe {
            GetWindowThreadProcessId(home.host(), Some(&mut process));
            let hook =
                |first, last| SetWinEventHook(first, last, None, changed, process, 0, WINEVENT_OUTOFCONTEXT);
            let hooks = [
                hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
                hook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            ];
            // Dropped when one is missing, which unhooks the other.
            let follower = Self(hooks);
            follower
                .0
                .iter()
                .all(|hook| !hook.is_invalid())
                .then_some(follower)
        }
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        for hook in self.0 {
            // SAFETY: the hook was set by this thread, or is invalid and the call fails without harm.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
    }
}
