//! The choices that the user made in Windows and that Android follows.

use serde::Serialize;
use windows::Win32::Globalization::GetUserDefaultGeoName;
use windows::Win32::Globalization::GetUserPreferredUILanguages;
use windows::Win32::Globalization::MUI_LANGUAGE_NAME;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Registry::RRF_RT_REG_DWORD;
use windows::Win32::System::Registry::RegGetValueW;
use windows::Win32::System::Time::DYNAMIC_TIME_ZONE_INFORMATION;
use windows::Win32::System::Time::GetDynamicTimeZoneInformation;
use windows::core::PWSTR;
use windows::core::w;

const MAX_LANGUAGES: usize = 512;
const MAX_REGION: usize = 16;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Preferences {
    dark: bool,
    /// From the most wanted to the least.
    languages: Vec<String>,
    region: String,
    /// The name that Windows gives to it.
    time_zone: String,
}

impl Preferences {
    pub fn current() -> Self {
        Self {
            dark: uses_dark_theme(),
            languages: languages(),
            region: region(),
            time_zone: time_zone(),
        }
    }
}

pub fn uses_dark_theme() -> bool {
    let mut light = 1u32;
    let mut size = size_of_val(&light) as u32;
    // SAFETY: `light` can hold the only type that is accepted, and `size` is its real size.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && light == 0
}

fn languages() -> Vec<String> {
    let (mut count, mut length) = (0, MAX_LANGUAGES as u32);
    let mut names = [0; MAX_LANGUAGES];
    // SAFETY: `names` has the length that is passed.
    let read = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(names.as_mut_ptr())),
            &mut length,
        )
    };
    if read.is_err() {
        return Vec::new();
    }
    names
        .split(|unit| *unit == 0)
        .take_while(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn region() -> String {
    let mut name = [0; MAX_REGION];
    // SAFETY: trivially safe
    unsafe { GetUserDefaultGeoName(&mut name) };
    until_null(&name)
}

fn time_zone() -> String {
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    // SAFETY: `zone` outlives the call.
    unsafe { GetDynamicTimeZoneInformation(&mut zone) };
    until_null(&zone.TimeZoneKeyName)
}

fn until_null(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|unit| *unit == 0).next().unwrap_or_default())
}
