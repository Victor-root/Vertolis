//! Remembers where the user left the window of each app.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Placement {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub maximized: bool,
}

pub struct Placements {
    path: PathBuf,
    placements: HashMap<String, Placement>,
}

impl Placements {
    /// A missing or damaged file only means that windows open at their usual place.
    pub fn load(path: PathBuf) -> Self {
        let placements = std::fs::read(&path)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        Self { path, placements }
    }

    pub fn get(&self, package: &str) -> Option<Placement> {
        self.placements.get(package).copied()
    }

    pub fn set(&mut self, package: &str, placement: Placement) -> std::io::Result<()> {
        if self.placements.insert(package.into(), placement) == Some(placement) {
            return Ok(());
        }
        std::fs::write(&self.path, serde_json::to_vec_pretty(&self.placements)?)
    }
}
