//! Whether Windows can run a virtual machine.

use std::ffi::c_void;

use windows::Win32::System::LibraryLoader::GetProcAddress;
use windows::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32;
use windows::Win32::System::LibraryLoader::LoadLibraryExW;
use windows::core::BOOL;
use windows::core::HRESULT;
use windows::core::s;
use windows::core::w;

/// `WHvCapabilityCodeHypervisorPresent`.
const HYPERVISOR_PRESENT: u32 = 0;

type GetCapability = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> HRESULT;

/// The library is missing while the feature of Windows is off, so this program must not be linked to it.
pub fn is_available() -> bool {
    let mut present = BOOL::default();
    let mut written = 0;
    // SAFETY: the function has the signature documented by Windows, and the buffer has the size passed.
    let result = unsafe {
        let Ok(library) = LoadLibraryExW(w!("WinHvPlatform.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else {
            return false;
        };
        let Some(function) = GetProcAddress(library, s!("WHvGetCapability")) else {
            return false;
        };
        let get_capability: GetCapability = std::mem::transmute(function);
        get_capability(
            HYPERVISOR_PRESENT,
            (&raw mut present).cast(),
            size_of::<BOOL>() as u32,
            &mut written,
        )
    };
    result.is_ok() && present.as_bool()
}
