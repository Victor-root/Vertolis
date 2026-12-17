//! The place of the phone in the main window of Vertolis.
//!
//! The engine draws in a window of its own, which Windows cannot show inside a window of WinUI. It
//! becomes a window without a frame that the main window owns, laid over the place that the page keeps
//! for it, and it follows the main window.

use serde::Deserialize;
use serde::Serialize;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::POINT;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Graphics::Gdi::CombineRgn;
use windows::Win32::Graphics::Gdi::CreateEllipticRgn;
use windows::Win32::Graphics::Gdi::CreateRectRgn;
use windows::Win32::Graphics::Gdi::CreateRoundRectRgn;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Graphics::Gdi::RGN_AND;
use windows::Win32::Graphics::Gdi::RGN_DIFF;
use windows::Win32::Graphics::Gdi::SetWindowRgn;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::Accessibility::SetWinEventHook;
use windows::Win32::UI::Accessibility::UnhookWinEvent;
use windows::Win32::UI::Accessibility::WINEVENTPROC;
use windows::Win32::UI::WindowsAndMessaging::*;

/// In pixels, from the top left corner of the inside of the main window.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Rectangle {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Home {
    /// The main window, as a number.
    pub window: isize,
    pub screen: Rectangle,
    /// The part of the page that can be seen, which may hide a part of the screen.
    pub visible: Rectangle,
    /// Of the corners of the screen, in pixels.
    pub radius: i32,
    /// Where the page draws the camera, through a hole in the screen, from the corner of the screen.
    pub camera: Option<Rectangle>,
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

    /// Lays the window of the engine over its place. It appears only if asked, and it disappears when
    /// its place takes other proportions: Android must first take them too.
    pub fn attach(&self, handle: HWND, reveal: bool) {
        let Rectangle { x, y, width, height } = self.screen;
        let reveal = reveal && !changes_proportions(handle, width, height);
        // SAFETY: both windows exist or the calls fail without harm, and the region is given to Windows,
        // which deletes it with the window.
        unsafe {
            let style = GetWindowLongPtrW(handle, GWL_STYLE);
            let wanted = style & !(WS_OVERLAPPEDWINDOW.0 as isize) | WS_POPUP.0 as isize;
            if style != wanted {
                SetWindowLongPtrW(handle, GWL_STYLE, wanted);
            }
            // The owner keeps it above itself, hides it with itself, and gives it no taskbar button.
            SetWindowLongPtrW(handle, GWLP_HWNDPARENT, self.window);
            let mut corner = POINT::default();
            let _ = ClientToScreen(self.host(), &mut corner);
            let shown = if reveal { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            // Right above the main window, which may have come after it. Windows only reorders them when
            // the main window comes to the front.
            let (above, order) = match GetWindow(self.host(), GW_HWNDPREV) {
                Ok(above) if above == handle => (None, SWP_NOZORDER),
                Ok(above) => (Some(above), SET_WINDOW_POS_FLAGS(0)),
                Err(_) => (Some(HWND_TOP), SET_WINDOW_POS_FLAGS(0)),
            };
            let _ = SetWindowPos(
                handle,
                above,
                corner.x + x,
                corner.y + y,
                width,
                height,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | shown | order,
            );
            let diameter = 2 * self.radius;
            let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
            let visible = self.visible;
            let seen = CreateRectRgn(
                visible.x - x,
                visible.y - y,
                visible.x - x + visible.width,
                visible.y - y + visible.height,
            );
            CombineRgn(Some(region), Some(region), Some(seen), RGN_AND);
            let _ = DeleteObject(seen.into());
            if let Some(camera) = self.camera {
                let hole = CreateEllipticRgn(
                    camera.x,
                    camera.y,
                    camera.x + camera.width,
                    camera.y + camera.height,
                );
                CombineRgn(Some(region), Some(region), Some(hole), RGN_DIFF);
                let _ = DeleteObject(hole.into());
            }
            SetWindowRgn(handle, Some(region), true);
        }
    }
}

/// How far apart proportions may be, in parts of one.
const SAME_PROPORTIONS: f64 = 0.02;

/// Whether the window, if it shows something, would be given a new shape.
fn changes_proportions(handle: HWND, width: i32, height: i32) -> bool {
    let mut area = RECT::default();
    // SAFETY: `area` outlives the call.
    if unsafe { GetClientRect(handle, &mut area) }.is_err() || area.right == 0 || area.bottom == 0 {
        return false;
    }
    !same_proportions((area.right, area.bottom), (width, height))
}

pub fn same_proportions(first: (i32, i32), second: (i32, i32)) -> bool {
    let ratio = |(width, height): (i32, i32)| f64::from(width) / f64::from(height.max(1));
    (ratio(first) / ratio(second) - 1.0).abs() < SAME_PROPORTIONS
}

/// Gives the window of the engine back its frame, for a window of its own.
pub fn detach(handle: HWND) {
    // SAFETY: the window exists or the calls fail without harm.
    unsafe {
        let style = GetWindowLongPtrW(handle, GWL_STYLE);
        SetWindowLongPtrW(
            handle,
            GWL_STYLE,
            style & !(WS_POPUP.0 as isize) | WS_OVERLAPPEDWINDOW.0 as isize,
        );
        SetWindowLongPtrW(handle, GWLP_HWNDPARENT, 0);
        SetWindowRgn(handle, None, true);
        let _ = SetWindowPos(
            handle,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Tells when the main window moves, changes its size or goes away, while it exists.
pub struct Follower(HWINEVENTHOOK);

impl Follower {
    pub fn new(home: &Home, changed: WINEVENTPROC) -> Option<Self> {
        let mut process = 0;
        // SAFETY: `process` outlives the call, and the function is valid as long as the program runs.
        unsafe {
            GetWindowThreadProcessId(home.host(), Some(&mut process));
            let hook = SetWinEventHook(
                EVENT_OBJECT_DESTROY,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                changed,
                process,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            (!hook.is_invalid()).then_some(Self(hook))
        }
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        // SAFETY: the hook was set by this thread.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}
