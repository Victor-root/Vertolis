use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub memory_mib: u32,
    /// Keeps Android on without any open app, to receive notifications.
    pub keep_running: bool,
    pub idle_minutes: u64,
    /// Vulkan driver manifest to use instead of the graphics card, for machines without one.
    pub software_vulkan: Option<PathBuf>,
    /// Writes the log of Android next to the one of the engine, to look into a problem.
    pub android_log: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            memory_mib: 2048,
            keep_running: false,
            idle_minutes: 10,
            software_vulkan: None,
            android_log: false,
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
    fn keep_running_disables_the_timeout() {
        let settings: Settings = serde_json::from_str(r#"{"keep_running": true}"#).unwrap();
        assert_eq!(settings.idle_timeout(), None);
    }
}
