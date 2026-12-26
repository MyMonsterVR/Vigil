use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vigil_core::rules::Rule;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub keep_running: bool,
    pub history: bool,
    pub history_days: u32,
    pub rules: Vec<Rule>,
    pub virus_total_key: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keep_running: true,
            history: true,
            history_days: 7,
            rules: Vec::new(),
            virus_total_key: None,
        }
    }
}

pub struct Store {
    path: PathBuf,
    pub now: Settings,
}

impl Store {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("settings.json");
        let now = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                _ = std::fs::rename(&path, path.with_extension("broken.json"));
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        Self { path, now }
    }

    pub fn change(&mut self, edit: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut next = self.now.clone();
        edit(&mut next);
        let temporary = self.path.with_extension("new");
        serde_json::to_vec_pretty(&next)
            .map_err(std::io::Error::from)
            .and_then(|bytes| std::fs::write(&temporary, bytes))
            .and_then(|()| std::fs::rename(&temporary, &self.path))
            .map_err(|e| format!("Could not save settings: {e}"))?;
        self.now = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_changes_and_survives_a_broken_file() {
        let folder = std::env::temp_dir().join(format!("vigil-settings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut store = Store::open(&folder);
        store.change(|s| s.history_days = 30).unwrap();
        assert_eq!(Store::open(&folder).now.history_days, 30);
        std::fs::write(folder.join("settings.json"), b"{").unwrap();
        assert_eq!(Store::open(&folder).now, Settings::default());
        assert!(folder.join("settings.broken.json").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
