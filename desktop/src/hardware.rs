//! Describes this computer at the top of the journal.

use windows::Win32::Graphics::Gdi::DISPLAY_DEVICE_ATTACHED_TO_DESKTOP;
use windows::Win32::Graphics::Gdi::DISPLAY_DEVICEW;
use windows::Win32::Graphics::Gdi::EnumDisplayDevicesW;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::SystemInformation::GlobalMemoryStatusEx;
use windows::Win32::System::SystemInformation::MEMORYSTATUSEX;
use windows::core::PCWSTR;

use crate::registry;
use crate::screen::Screen;

const PROCESSOR: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
const WINDOWS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
/// The keys of the graphics cards are given in the words of the kernel.
const MACHINE: &str = r"\Registry\Machine\";

pub fn describe() -> String {
    let machine = |key, name| registry::text(HKEY_LOCAL_MACHINE, key, name).unwrap_or_default();
    let cores = std::thread::available_parallelism().map_or(0, usize::from);
    let screen = Screen::current();
    let mut lines = vec![
        format!(
            "windows: {} build {}",
            machine(WINDOWS, "DisplayVersion"),
            machine(WINDOWS, "CurrentBuild")
        ),
        format!(
            "processor: {}, {cores} threads",
            machine(PROCESSOR, "ProcessorNameString").trim()
        ),
        format!("memory: {} MB", memory()),
        format!(
            "screen: {}x{} at {} Hz",
            screen.width, screen.height, screen.refresh_rate
        ),
    ];
    lines.extend(
        graphics_cards()
            .into_iter()
            .map(|card| format!("graphics: {card}")),
    );
    lines.join("\n")
}

fn memory() -> u64 {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure has the size that it declares.
    let _ = unsafe { GlobalMemoryStatusEx(&mut status) };
    status.ullTotalPhys >> 20
}

/// Those that drive a screen. Each screen of a card comes separately.
fn graphics_cards() -> Vec<String> {
    let mut cards = Vec::new();
    for index in 0.. {
        let mut device = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // SAFETY: the structure has the size that it declares.
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), index, &mut device, 0) }.as_bool() {
            break;
        }
        if !device.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) {
            continue;
        }
        let key = until_null(&device.DeviceKey);
        let driver = key
            .strip_prefix(MACHINE)
            .and_then(|key| registry::text(HKEY_LOCAL_MACHINE, key, "DriverVersion"))
            .unwrap_or_else(|| "unknown".into());
        let card = format!("{}, driver {driver}", until_null(&device.DeviceString));
        if !cards.contains(&card) {
            cards.push(card);
        }
    }
    cards
}

fn until_null(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|unit| *unit == 0).next().unwrap_or_default())
}
