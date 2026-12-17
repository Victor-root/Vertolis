//! The text that the user copied. Nothing of it ever goes to the journal.

use windows::Win32::Foundation::GlobalFree;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::DataExchange::CloseClipboard;
use windows::Win32::System::DataExchange::EmptyClipboard;
use windows::Win32::System::DataExchange::GetClipboardData;
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
use windows::Win32::System::DataExchange::OpenClipboard;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::DataExchange::SetClipboardData;
use windows::Win32::System::Memory::GMEM_MOVEABLE;
use windows::Win32::System::Memory::GlobalAlloc;
use windows::Win32::System::Memory::GlobalLock;
use windows::Win32::System::Memory::GlobalSize;
use windows::Win32::System::Memory::GlobalUnlock;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::core::PCWSTR;
use windows::core::Result;
use windows::core::w;

/// In UTF-16 units. Longer texts stay on their side.
const LONGEST: usize = 200_000;
/// What password managers add to their texts. The history of Windows then ignores them.
const SECRET: PCWSTR = w!("ExcludeClipboardContentFromMonitorProcessing");
const FORBIDDEN: [PCWSTR; 2] = [
    w!("CanIncludeInClipboardHistory"),
    w!("CanUploadToCloudClipboard"),
];

#[derive(Clone)]
pub struct Copied {
    pub text: String,
    /// Whether it must not be kept or shown anywhere.
    pub is_secret: bool,
}

impl std::fmt::Debug for Copied {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} characters", self.text.chars().count())
    }
}

/// Changes each time that something is copied.
pub fn version() -> u32 {
    // SAFETY: trivially safe
    unsafe { GetClipboardSequenceNumber() }
}

/// Returns `None` if what was copied is not a text, or if another program is using the clipboard.
pub fn read(owner: HWND) -> Option<Copied> {
    let _open = Open::new(owner).ok()?;
    // SAFETY: the handle belongs to the clipboard, which stays open. The text ends with it.
    unsafe {
        let memory = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0.into()).ok()?.0);
        let units = GlobalLock(memory).cast::<u16>();
        if units.is_null() {
            return None;
        }
        let most = GlobalSize(memory) / size_of::<u16>();
        let units = std::slice::from_raw_parts(units, most);
        let length = units.iter().position(|unit| *unit == 0).unwrap_or(most);
        let text = (length <= LONGEST).then(|| String::from_utf16_lossy(&units[..length]));
        let _ = GlobalUnlock(memory);
        Some(Copied {
            text: text?,
            is_secret: IsClipboardFormatAvailable(RegisterClipboardFormatW(SECRET)).is_ok(),
        })
    }
}

pub fn write(owner: HWND, copied: &Copied) -> Result<()> {
    let _open = Open::new(owner)?;
    let units: Vec<u16> = copied.text.encode_utf16().chain([0]).collect();
    // SAFETY: trivially safe, the clipboard is open.
    unsafe { EmptyClipboard() }?;
    put(CF_UNICODETEXT.0.into(), &units)?;
    if copied.is_secret {
        // SAFETY: the names are static.
        let format = |name| unsafe { RegisterClipboardFormatW(name) };
        put(format(SECRET), &[0u32])?;
        for name in FORBIDDEN {
            put(format(name), &[0u32])?;
        }
    }
    Ok(())
}

/// The clipboard must be open, and belongs to this program.
fn put<T: Copy>(format: u32, content: &[T]) -> Result<()> {
    // SAFETY: the memory has the size of the content, and belongs to Windows once it is accepted.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(content))?;
        let target = GlobalLock(memory).cast::<T>();
        if !target.is_null() {
            target.copy_from_nonoverlapping(content.as_ptr(), content.len());
            let _ = GlobalUnlock(memory);
        }
        if let Err(e) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(e);
        }
    }
    Ok(())
}

/// No other program can use the clipboard while it exists.
struct Open;

impl Open {
    fn new(owner: HWND) -> Result<Self> {
        // SAFETY: trivially safe
        unsafe { OpenClipboard(Some(owner)) }.map(|()| Self)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: it was opened by `new`.
        let _ = unsafe { CloseClipboard() };
    }
}
