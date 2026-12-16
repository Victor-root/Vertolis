use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::DEVMODEW;
use windows::Win32::Graphics::Gdi::ENUM_CURRENT_SETTINGS;
use windows::Win32::Graphics::Gdi::EnumDisplayMonitors;
use windows::Win32::Graphics::Gdi::EnumDisplaySettingsW;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::core::BOOL;

/// The engine draws only widths that are a multiple of this.
const WIDTH_STEP: u32 = 8;
const MIN_REFRESH_RATE: u32 = 60;

/// What Android's displays must offer so that an app can fill any monitor.
#[derive(Clone, Copy, Debug, Default)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub refresh_rate: u32,
}

impl Screen {
    pub fn current() -> Self {
        let mut screen = Self::default();
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        // SAFETY: `mode` declares its real size, `screen` outlives the enumeration and `measure` expects it.
        unsafe {
            let _ = EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut mode);
            let _ = EnumDisplayMonitors(None, None, Some(measure), LPARAM(&raw mut screen as isize));
        }
        screen.width = screen.width.next_multiple_of(WIDTH_STEP);
        screen.refresh_rate = mode.dmDisplayFrequency.max(MIN_REFRESH_RATE);
        screen
    }
}

extern "system" fn measure(_monitor: HMONITOR, _context: HDC, area: *mut RECT, screen: LPARAM) -> BOOL {
    // SAFETY: Windows passes a valid rectangle, and `Screen::current` the only reference to its screen.
    let (area, screen) = unsafe { (&*area, &mut *(screen.0 as *mut Screen)) };
    screen.width = screen.width.max((area.right - area.left) as u32);
    screen.height = screen.height.max((area.bottom - area.top) as u32);
    BOOL::from(true)
}
