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
use windows::Win32::Graphics::Gdi::CreateRectRgn;
use windows::Win32::Graphics::Gdi::CreateRoundRectRgn;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Graphics::Gdi::RGN_AND;
use windows::Win32::Graphics::Gdi::SetWindowRgn;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::Accessibility::SetWinEventHook;
use windows::Win32::UI::Accessibility::UnhookWinEvent;
use windows::Win32::UI::Accessibility::WINEVENTPROC;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// In pixels, from the top left corner of the inside of the main window.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Rectangle {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Home {
    /// The main window, as a number.
    pub window: isize,
    pub screen: Rectangle,
    /// The part of the page that can be seen, which may hide a part of the screen.
    pub visible: Rectangle,
    /// Of the corners that cut the screen, in pixels. Android draws smooth ones over them.
    pub radius: i32,
    /// What Android draws over its screen, the device around it being drawn by the page.
    pub cover: Option<Cover>,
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

    /// Windows then hides the windows that it owns, and shows them back with it.
    pub fn is_minimized(&self) -> bool {
        // SAFETY: trivially safe
        unsafe { IsIconic(self.host()) }.as_bool()
    }

    /// While Windows animates the main window, the page shows a live picture of the phone, whose window is
    /// away: it must not be laid over its place.
    pub fn is_lent(&self) -> bool {
        // SAFETY: the name is a valid string, and the call fails without harm if the window is gone.
        !unsafe { GetPropW(self.host(), w!("Vertolis.PhoneLent")) }.is_invalid()
    }

    /// Where the main window is on the screen.
    fn corner(&self) -> POINT {
        let mut corner = POINT::default();
        // SAFETY: `corner` outlives the call, which fails without harm if the window is gone.
        let _ = unsafe { ClientToScreen(self.host(), &mut corner) };
        corner
    }

    /// The part of the screen that the page shows, from its corner.
    fn visible_part(&self) -> Rectangle {
        let (screen, visible) = (self.screen, self.visible);
        let left = visible.x.max(screen.x);
        let top = visible.y.max(screen.y);
        let right = (visible.x + visible.width).min(screen.x + screen.width);
        let bottom = (visible.y + visible.height).min(screen.y + screen.height);
        Rectangle {
            x: left - screen.x,
            y: top - screen.y,
            width: (right - left).max(0),
            height: (bottom - top).max(0),
        }
    }

    /// Lays the window of the engine over its place. It appears only if asked, and it disappears when
    /// its place takes other proportions, unless Android veils it: Android must first take them too.
    pub fn attach(&self, handle: HWND, reveal: bool, is_veiled: bool) {
        let Rectangle { x, y, width, height } = self.screen;
        let reveal = reveal && (is_veiled || !changes_proportions(handle, width, height));
        // SAFETY: both windows exist or the calls fail without harm, and the region is given to Windows,
        // which deletes it with the window.
        unsafe {
            let style = GetWindowLongPtrW(handle, GWL_STYLE);
            let wanted = style & !(WS_OVERLAPPEDWINDOW.0 as isize) | WS_POPUP.0 as isize;
            if style != wanted {
                SetWindowLongPtrW(handle, GWL_STYLE, wanted);
            }
            // The owner keeps it above itself, hides it with itself, and gives it no taskbar button, even
            // while the page lends it out of its hands.
            SetWindowLongPtrW(handle, GWLP_HWNDPARENT, self.window);
            let extended = GetWindowLongPtrW(handle, GWL_EXSTYLE);
            if extended & WS_EX_TOOLWINDOW.0 as isize == 0 {
                SetWindowLongPtrW(handle, GWL_EXSTYLE, extended | WS_EX_TOOLWINDOW.0 as isize);
            }
            let corner = self.corner();
            // A window of its own that the user maximized would otherwise take its former size back when the
            // owner comes back from the taskbar.
            if IsZoomed(handle).as_bool() {
                let mut placement = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(handle, &mut placement).is_ok() {
                    placement.showCmd = SW_SHOWNOACTIVATE.0 as u32;
                    placement.rcNormalPosition = RECT {
                        left: corner.x + x,
                        top: corner.y + y,
                        right: corner.x + x + width,
                        bottom: corner.y + y + height,
                    };
                    let _ = SetWindowPlacement(handle, &placement);
                }
            }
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
            let part = self.visible_part();
            let seen = CreateRectRgn(part.x, part.y, part.x + part.width, part.y + part.height);
            CombineRgn(Some(region), Some(region), Some(seen), RGN_AND);
            let _ = DeleteObject(seen.into());
            SetWindowRgn(handle, Some(region), true);
        }
    }
}

/// How far apart proportions may be, in parts of one: as far as rounding to whole pixels takes them, less
/// than two formats are.
const SAME_PROPORTIONS: f64 = 0.006;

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
        let extended = GetWindowLongPtrW(handle, GWL_EXSTYLE);
        SetWindowLongPtrW(handle, GWL_EXSTYLE, extended & !(WS_EX_TOOLWINDOW.0 as isize));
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

/// Tells when the main window moves, changes its size or goes away, and when the user starts and stops
/// moving it or changing its size, while it exists.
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
                hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE),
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
