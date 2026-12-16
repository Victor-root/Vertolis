//! What Windows shows of the apps outside their windows.

use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
use windows::Win32::System::Com::COINIT_APARTMENTTHREADED;
use windows::Win32::System::Com::CoCreateInstance;
use windows::Win32::System::Com::CoInitializeEx;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::IPersistFile;
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Registry::REG_DWORD;
use windows::Win32::System::Registry::REG_SZ;
use windows::Win32::System::Registry::RRF_RT_REG_SZ;
use windows::Win32::System::Registry::RegDeleteKeyValueW;
use windows::Win32::System::Registry::RegDeleteTreeW;
use windows::Win32::System::Registry::RegGetValueW;
use windows::Win32::System::Registry::RegSetKeyValueW;
use windows::Win32::UI::Shell::FOLDERID_Programs;
use windows::Win32::UI::Shell::IShellLinkW;
use windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::SHCNE_ASSOCCHANGED;
use windows::Win32::UI::Shell::SHCNE_UPDATEITEM;
use windows::Win32::UI::Shell::SHCNF_IDLIST;
use windows::Win32::UI::Shell::SHCNF_PATHW;
use windows::Win32::UI::Shell::SHChangeNotify;
use windows::Win32::UI::Shell::SHGetKnownFolderPath;
use windows::Win32::UI::Shell::ShellLink;
use windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR;
use windows::Win32::UI::WindowsAndMessaging::MB_SETFOREGROUND;
use windows::Win32::UI::WindowsAndMessaging::MessageBoxW;
use windows::core::HSTRING;
use windows::core::Interface;
use windows::core::PCWSTR;
use windows::core::w;

use crate::paths;
use crate::text::Text;

const MAX_ARGUMENTS: usize = 512;
const UNINSTALLERS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Vertolis";
const CLASSES: &str = r"Software\Classes";
const FILE_TYPE: &str = "Vertolis.AndroidApp";
const FILE_EXTENSIONS: [&str; 4] = [".apk", ".apks", ".apkm", ".xapk"];

pub struct Shortcut<'a> {
    pub package: &'a str,
    pub icon: &'a Path,
}

pub struct Uninstaller<'a> {
    pub package: &'a str,
    pub label: &'a str,
    pub version: &'a str,
    pub icon: &'a Path,
    /// In bytes.
    pub size: u64,
}

/// Must be called first by the thread that uses this module.
pub fn initialize() -> Result<()> {
    // SAFETY: called once by a thread that lives as long as the program.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    Ok(())
}

/// For a program that the user started without any console.
pub fn show_error(message: &str) {
    let message = format!("{}\n\n{message}", Text::CannotOpen.localized());
    // SAFETY: the strings outlive the call.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("Vertolis"),
            MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
}

pub fn start_menu() -> Result<PathBuf> {
    // SAFETY: the string is read and then freed as documented.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Programs, KNOWN_FOLDER_FLAG(0), None)?;
        let menu = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(menu?.into())
    }
}

/// Groups the windows of an app, its shortcut and its pinned button in the taskbar.
pub fn app_id(package: &str) -> String {
    format!("Vertolis.{package}")
}

pub fn write_shortcut(path: &Path, shortcut: &Shortcut) -> Result<()> {
    let program = std::env::current_exe()?;
    // SAFETY: every string outlives the call that it is passed to.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program.as_os_str()))?;
        link.SetArguments(&HSTRING::from(launch_arguments(shortcut.package)))?;
        link.SetIconLocation(&HSTRING::from(shortcut.icon.as_os_str()), 0)?;
        let properties: IPropertyStore = link.cast()?;
        set_property(&properties, &PKEY_AppUserModel_ID, &app_id(shortcut.package))?;
        properties.Commit()?;
        link.cast::<IPersistFile>()?
            .Save(&HSTRING::from(path.as_os_str()), true)
            .with_context(|| format!("cannot write {}", path.display()))?;
    }
    notify_change(path);
    Ok(())
}

/// Whether a shortcut is one of ours, for this app.
pub fn opens(path: &Path, package: &str) -> bool {
    let read = || -> windows::core::Result<bool> {
        let mut arguments = [0; MAX_ARGUMENTS];
        // SAFETY: the strings outlive the calls, and the buffer has the length that is passed.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?
                .Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
            link.GetArguments(&mut arguments)?;
        }
        let length = arguments
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(arguments.len());
        Ok(String::from_utf16_lossy(&arguments[..length]) == launch_arguments(package))
    };
    read().unwrap_or(false)
}

fn launch_arguments(package: &str) -> String {
    format!("launch {package}")
}

pub fn set_property(store: &IPropertyStore, key: &PROPERTYKEY, value: &str) -> windows::core::Result<()> {
    // SAFETY: the key and the value outlive the call.
    unsafe { store.SetValue(key, &value.into()) }
}

/// Adds the app to the installed apps in the settings of Windows.
pub fn register_uninstaller(app: &Uninstaller) -> Result<()> {
    let key = uninstaller_key(app.package);
    let command = format!(
        "\"{}\" --uninstall {}",
        paths::setup_program()?.display(),
        app.package
    );
    set_text(&key, "DisplayName", app.label)?;
    set_text(&key, "DisplayVersion", app.version)?;
    set_text(&key, "DisplayIcon", &app.icon.display().to_string())?;
    set_text(&key, "Publisher", "Android")?;
    set_text(&key, "UninstallString", &command)?;
    set_number(
        &key,
        "EstimatedSize",
        u32::try_from(app.size / 1024).unwrap_or(u32::MAX),
    )?;
    set_number(&key, "NoModify", 1)?;
    set_number(&key, "NoRepair", 1)
}

pub fn unregister_uninstaller(package: &str) -> Result<()> {
    delete_key(&uninstaller_key(package))
}

/// Opens Android apps with a double click, for this user.
pub fn register_file_types() -> Result<()> {
    let program = paths::setup_program()?.display().to_string();
    let file_type = format!(r"{CLASSES}\{FILE_TYPE}");
    set_text(&file_type, "", Text::AndroidApp.localized())?;
    set_text(&format!(r"{file_type}\DefaultIcon"), "", &format!("{program},0"))?;
    set_text(
        &format!(r"{file_type}\shell\open\command"),
        "",
        &format!("\"{program}\" \"%1\""),
    )?;
    for extension in FILE_EXTENSIONS {
        set_text(&format!(r"{CLASSES}\{extension}"), "", FILE_TYPE)?;
        set_text(&format!(r"{CLASSES}\{extension}\OpenWithProgids"), FILE_TYPE, "")?;
    }
    notify_file_types();
    Ok(())
}

/// Leaves the types that the user has since given to another program as they are.
pub fn unregister_file_types() -> Result<()> {
    delete_key(&format!(r"{CLASSES}\{FILE_TYPE}"))?;
    for extension in FILE_EXTENSIONS {
        let key = format!(r"{CLASSES}\{extension}");
        if text(&key, "").as_deref() == Some(FILE_TYPE) {
            delete_value(&key, "")?;
        }
        delete_value(&format!(r"{key}\OpenWithProgids"), FILE_TYPE)?;
    }
    notify_file_types();
    Ok(())
}

fn notify_file_types() {
    // SAFETY: this event takes no item.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn uninstaller_key(package: &str) -> String {
    format!("{UNINSTALLERS}.{package}")
}

fn notify_change(path: &Path) {
    let path = HSTRING::from(path.as_os_str());
    // SAFETY: the path is a string that outlives the call, as this event expects.
    unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(path.as_ptr().cast()), None) };
}

fn delete_key(key: &str) -> Result<()> {
    // SAFETY: the string outlives the call.
    unless_missing(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) })
}

fn delete_value(key: &str, name: &str) -> Result<()> {
    // SAFETY: the strings outlive the call.
    unless_missing(unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name))
    })
}

fn unless_missing(result: WIN32_ERROR) -> Result<()> {
    match result {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => Ok(result.ok()?),
    }
}

/// Only for short texts.
fn text(key: &str, name: &str) -> Option<String> {
    let mut value = [0u16; 64];
    let mut size = size_of_val(&value) as u32;
    // SAFETY: the strings outlive the call, and the buffer has the size that is passed.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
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

fn set_text(key: &str, name: &str, value: &str) -> Result<()> {
    let value = HSTRING::from(value);
    let size = (value.len() + 1) * size_of::<u16>();
    set_value(key, name, REG_SZ.0, value.as_ptr().cast(), size)
}

fn set_number(key: &str, name: &str, value: u32) -> Result<()> {
    set_value(
        key,
        name,
        REG_DWORD.0,
        (&raw const value).cast(),
        size_of::<u32>(),
    )
}

/// `value` must point to `size` bytes of the given type.
fn set_value(key: &str, name: &str, kind: u32, value: *const std::ffi::c_void, size: usize) -> Result<()> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    // SAFETY: the callers above pass a value with its type and its real size.
    let written = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &key,
            PCWSTR(name.as_ptr()),
            kind,
            Some(value),
            size as u32,
        )
    };
    written
        .ok()
        .with_context(|| format!("cannot write {key} in the registry"))
}
