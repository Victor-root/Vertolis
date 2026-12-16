//! Keeps the Start menu and the list of installed apps of Windows in step with Android.

use std::collections::BTreeMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use serde::Deserialize;
use serde::Serialize;

use crate::agent::Agent;
use crate::app::is_package_name;
use crate::desktop::Presentation;
use crate::shell;
use crate::shell::Shortcut;
use crate::shell::Uninstaller;

const MAX_FILE_NAME: usize = 100;
/// Windows opens devices under these names, with any extension.
const RESERVED_NAMES: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];

/// An app that the user installed, as Android lists it.
#[derive(Clone, Debug, Deserialize)]
pub struct InstalledApp {
    package: String,
    label: String,
    version: String,
    /// Changes with each update.
    updated: u64,
    /// In bytes.
    size: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Entry {
    label: String,
    updated: u64,
    portrait: bool,
    shortcut: PathBuf,
}

pub struct Library {
    path: PathBuf,
    icons: PathBuf,
    menu: PathBuf,
    entries: BTreeMap<String, Entry>,
}

impl Library {
    /// A damaged file only means that the shortcuts are made again.
    pub fn load(path: PathBuf, icons: PathBuf) -> Result<Self> {
        let entries = std::fs::read(&path)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        Ok(Self {
            path,
            icons,
            menu: shell::start_menu()?,
            entries,
        })
    }

    /// What is known of an app before Android runs.
    pub fn presentation(&self, package: &str) -> Option<Presentation> {
        let entry = self.entries.get(package)?;
        Some(Presentation {
            package: package.into(),
            label: entry.label.clone(),
            icon: self.icons.join(format!("{package}.ico")),
            portrait: entry.portrait,
        })
    }

    pub async fn sync(&mut self, apps: &[InstalledApp], agent: &Agent) -> Result<()> {
        let apps: Vec<_> = apps.iter().filter(|app| is_package_name(&app.package)).collect();
        let installed: HashSet<_> = apps.iter().map(|app| app.package.as_str()).collect();
        let gone: Vec<_> = self
            .entries
            .keys()
            .filter(|package| !installed.contains(package.as_str()))
            .cloned()
            .collect();
        for package in gone {
            self.remove(&package)?;
        }
        for app in apps {
            let known = self.entries.get(&app.package);
            if known.is_none_or(|entry| entry.label != app.label || entry.updated != app.updated) {
                self.add(app, agent).await?;
            }
        }
        Ok(())
    }

    async fn add(&mut self, app: &InstalledApp, agent: &Agent) -> Result<()> {
        log::info!(
            "{} {} is installed, {} MB",
            app.package,
            app.version,
            app.size >> 20
        );
        let details = agent.describe(&app.package).await?;
        let icon = details.save_icon(&self.icons)?;
        let previous = self.entries.get(&app.package).cloned();
        let shortcut = match &previous {
            Some(entry) if entry.label == app.label => entry.shortcut.clone(),
            _ => self.free_shortcut(app),
        };
        if let Some(previous) = &previous
            && previous.shortcut != shortcut
        {
            delete(&previous.shortcut)?;
        }
        // A shortcut that the user deleted does not come back with an update.
        if previous
            .as_ref()
            .is_none_or(|entry| entry.shortcut != shortcut || shortcut.exists())
        {
            shell::write_shortcut(
                &shortcut,
                &Shortcut {
                    package: &app.package,
                    icon: &icon,
                },
            )?;
        }
        shell::register_uninstaller(&Uninstaller {
            package: &app.package,
            label: &app.label,
            version: &app.version,
            icon: &icon,
            size: app.size,
        })?;
        self.entries.insert(
            app.package.clone(),
            Entry {
                label: app.label.clone(),
                updated: app.updated,
                portrait: details.portrait,
                shortcut,
            },
        );
        self.save()
    }

    pub fn clear(&mut self) -> Result<()> {
        for package in self.entries.keys().cloned().collect::<Vec<_>>() {
            self.remove(&package)?;
        }
        Ok(())
    }

    fn remove(&mut self, package: &str) -> Result<()> {
        if let Some(entry) = self.entries.get(package) {
            log::info!("{package} is gone");
            delete(&entry.shortcut)?;
            shell::unregister_uninstaller(package)?;
            delete(&self.icons.join(format!("{package}.ico")))?;
            self.entries.remove(package);
        }
        self.save()
    }

    /// Never takes the place of the shortcut of another program, or of another app with the same name.
    fn free_shortcut(&self, app: &InstalledApp) -> PathBuf {
        let name = file_name(&app.label);
        let numbers = (2..).map(|number| format!("{name} ({number})"));
        std::iter::once(name.clone())
            .chain(numbers)
            .map(|name| self.menu.join(format!("{name}.lnk")))
            .find(|path| !path.exists() || shell::opens(path, &app.package))
            .expect("there is always another number")
    }

    fn save(&self) -> Result<()> {
        std::fs::write(&self.path, serde_json::to_vec_pretty(&self.entries)?)
            .with_context(|| format!("cannot write {}", self.path.display()))
    }
}

fn delete(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("cannot delete {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// The label comes from the app, so it can hold anything.
fn file_name(label: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .take(MAX_FILE_NAME)
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = cleaned.trim_matches(|c: char| c == '.' || c == ' ');
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_lowercase();
    let is_reserved = RESERVED_NAMES.contains(&stem.trim_end_matches(|c: char| c.is_ascii_digit()));
    match name {
        "" => "Android".into(),
        _ if is_reserved => format!("{name} (Android)"),
        _ => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_become_safe_file_names() {
        assert_eq!(file_name("Carnet de notes"), "Carnet de notes");
        assert_eq!(file_name(r"..\..\Startup/evil"), "Startup evil");
        assert_eq!(file_name("A: B?\n"), "A B");
        assert_eq!(file_name("..."), "Android");
        assert_eq!(file_name("COM1"), "COM1 (Android)");
        assert_eq!(file_name("nul.txt"), "nul.txt (Android)");
        assert_eq!(file_name("Comics"), "Comics");
        assert_eq!(file_name(&"x".repeat(300)).len(), MAX_FILE_NAME);
    }
}
