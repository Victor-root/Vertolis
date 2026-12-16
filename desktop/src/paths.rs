use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;

/// Files that come with the program, next to its executable.
pub struct Installed {
    pub engine: PathBuf,
    pub system_disk: PathBuf,
    pub data_table: PathBuf,
    pub kernel: PathBuf,
    pub ramdisk: PathBuf,
}

impl Installed {
    pub fn locate() -> Result<Self> {
        let program = std::env::current_exe()?;
        let root = program.parent().context("the program has no directory")?;
        let android = root.join("android");
        Ok(Self {
            engine: root.join("engine").join("crosvm.exe"),
            system_disk: android.join("system.img"),
            data_table: android.join("data.gpt"),
            kernel: android.join("kernel"),
            ramdisk: android.join("initrd.img"),
        })
    }
}

/// The program that installs and removes apps with a window.
pub fn setup_program() -> Result<PathBuf> {
    let program = std::env::current_exe()?;
    Ok(program
        .parent()
        .context("the program has no directory")?
        .join("setup")
        .join("VertolisSetup.exe"))
}

/// Files that belong to the user.
pub struct User {
    pub settings: PathBuf,
    pub data_disk: PathBuf,
    pub engine_log: PathBuf,
    pub android_log: PathBuf,
    pub windows: PathBuf,
    pub icons: PathBuf,
    pub library: PathBuf,
}

impl User {
    pub fn locate() -> Result<Self> {
        let local = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
        let root = PathBuf::from(local).join("Vertolis");
        std::fs::create_dir_all(&root)?;
        Ok(Self {
            settings: root.join("settings.json"),
            data_disk: root.join("data.img"),
            engine_log: root.join("engine.log"),
            android_log: root.join("android.log"),
            windows: root.join("windows.json"),
            icons: root.join("icons"),
            library: root.join("library.json"),
        })
    }
}
