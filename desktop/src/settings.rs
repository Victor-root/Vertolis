use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;

use crate::format::Format;
use crate::format::WindowSize;

/// Values that the battery of Android shows instead of its own.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct SimulatedBattery {
    /// In percent.
    #[serde(deserialize_with = "percent")]
    pub level: u8,
    pub plugged: bool,
}

fn percent<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    let level = u8::deserialize(deserializer)?;
    if level > 100 {
        return Err(serde::de::Error::custom("a level is at most 100"));
    }
    Ok(level)
}

/// Where the main window opens an app.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Phone,
    Window,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    /// Gives the main window the accent color of Windows instead of the green of Vertolis.
    pub follow_windows_color: bool,
    pub open_in: Place,
    /// The size of the window of an app that has none of its own.
    pub window_size: WindowSize,
    pub phone_format: Format,
    /// Draws a phone around the screen of Android in the main window.
    pub phone_frame: bool,
    /// Draws the camera of the phone, through a hole in the screen or in the frame.
    pub phone_camera: bool,
    /// Shows how many images the app in front draws each second.
    pub frame_counter: bool,
    pub memory_mib: u32,
    /// Whether the devices of the local network can reach the apps.
    pub shared_network: bool,
    /// Lets KernelSU give root access to the apps that the user chooses.
    pub root: bool,
    /// Opens the apps made for ARM processors, once the translator has been downloaded.
    pub arm_apps: bool,
    /// Opens Android to the tools of developers.
    pub adb: bool,
    /// For developers, or none to show the real battery.
    pub simulated_battery: Option<SimulatedBattery>,
    /// Keeps Android on without any open app, to receive notifications.
    pub keep_running: bool,
    /// Shows the notifications of the apps in Windows.
    pub notifications: bool,
    /// What is copied on one side can be pasted on the other.
    pub shared_clipboard: bool,
    pub idle_minutes: u64,
    pub right_click_goes_back: bool,
    /// Holding the left button moves the content of an app, as a finger does.
    pub drag_scrolls: bool,
    /// Vulkan driver manifest to use instead of the graphics card, for machines without one.
    pub software_vulkan: Option<PathBuf>,
    /// Keeps everything in the journal, to look into a problem.
    #[serde(alias = "android_log")]
    pub detailed_journal: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            follow_windows_color: false,
            open_in: Place::Phone,
            window_size: WindowSize::Last,
            phone_format: Format::CompactPhone,
            phone_frame: true,
            phone_camera: false,
            frame_counter: false,
            memory_mib: 2048,
            shared_network: false,
            root: false,
            arm_apps: false,
            adb: false,
            simulated_battery: None,
            keep_running: false,
            notifications: true,
            shared_clipboard: true,
            idle_minutes: 10,
            right_click_goes_back: true,
            drag_scrolls: true,
            software_vulkan: None,
            detailed_journal: false,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).with_context(|| format!("invalid {}", path.display())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    /// The same settings with some of them replaced. Wrong names and values are refused.
    pub fn with(&self, changes: Map<String, Value>) -> Result<Self> {
        let mut settings = serde_json::to_value(self)?;
        for (name, value) in changes {
            let Some(setting) = settings.get_mut(&name) else {
                bail!("there is no setting {name}");
            };
            *setting = value;
        }
        Ok(serde_json::from_value(settings)?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        std::fs::write(path, serde_json::to_vec_pretty(self)?)
            .with_context(|| format!("cannot write {}", path.display()))
    }

    /// How long Android stays on once every app is closed, or `None` to never stop it.
    pub fn idle_timeout(&self) -> Option<Duration> {
        (!self.keep_running).then(|| Duration::from_secs(self.idle_minutes * 60))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_keep_their_default() {
        let settings: Settings = serde_json::from_str(r#"{"memory_mib": 3072}"#).unwrap();
        assert_eq!(settings.memory_mib, 3072);
        assert_eq!(settings.idle_timeout(), Some(Duration::from_secs(600)));
    }

    #[test]
    fn only_known_settings_can_change() {
        let change =
            |name: &str, value: Value| Settings::default().with(Map::from_iter([(name.into(), value)]));
        assert!(!change("drag_scrolls", false.into()).unwrap().drag_scrolls);
        assert!(change("drag_scrolls", "no".into()).is_err());
        assert!(change("unknown", true.into()).is_err());
        let battery = serde_json::json!({"level": 101, "plugged": true});
        assert!(change("simulated_battery", battery).is_err());
    }

    #[test]
    fn settings_of_a_newer_version_are_ignored() {
        let settings: Settings = serde_json::from_str(r#"{"idle_minutes": 5, "unknown": 1}"#).unwrap();
        assert_eq!(settings.idle_minutes, 5);
    }

    #[test]
    fn keep_running_disables_the_timeout() {
        let settings: Settings = serde_json::from_str(r#"{"keep_running": true}"#).unwrap();
        assert_eq!(settings.idle_timeout(), None);
    }
}
