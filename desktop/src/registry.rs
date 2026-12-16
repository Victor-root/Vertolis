//! Reads short texts from the registry of Windows.

use windows::Win32::System::Registry::HKEY;
use windows::Win32::System::Registry::RRF_RT_REG_SZ;
use windows::Win32::System::Registry::RegGetValueW;
use windows::core::HSTRING;

const LONGEST_TEXT: usize = 256;

pub fn text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut value = [0u16; LONGEST_TEXT];
    let mut size = size_of_val(&value) as u32;
    // SAFETY: the strings outlive the call, and the buffer has the size that is passed.
    unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let length = (size as usize / size_of::<u16>()).saturating_sub(1);
    Some(String::from_utf16_lossy(&value[..length]))
}
