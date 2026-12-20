//! Per-user settings in `$XDG_CONFIG_HOME/seamsmith/settings.nova`: the recent files list.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Most entries kept in [`Settings::recent`].
const MAX_RECENT: usize = 10;

/// What the editor remembers between runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize, novafile::NovaSchema)]
#[nova(name = "seamsmith-settings", version = "1.0.0")]
pub struct Settings {
    /// Recently opened images and projects, newest first; absolute paths.
    #[nova(default = "[]")]
    #[serde(default)]
    pub recent: Vec<String>,
}

impl Settings {
    /// Load the settings; missing or broken files give the defaults.
    pub fn load() -> Self {
        let Some(path) = file() else {
            return Self::default();
        };

        std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| {
                novafile::serde::from_str_with_schema(
                    &text,
                    &<Self as novafile::NovaSchema>::novafile_schema(),
                )
                .ok()
            })
            .unwrap_or_default()
    }

    /// Put `path` at the top of the recent list and save. Failures to save are only logged:
    /// losing the recent list is not worth interrupting the user.
    pub fn remember(&mut self, path: &Path) {
        let entry = std::path::absolute(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .into_owned();
        self.recent.retain(|r| *r != entry);
        self.recent.insert(0, entry);
        self.recent.truncate(MAX_RECENT);
        if let Err(e) = self.save() {
            eprintln!("seamsmith: saving settings: {e}");
        }
    }

    /// Write the settings file, creating its directory.
    fn save(&self) -> anyhow::Result<()> {
        let path = file().ok_or_else(|| anyhow::anyhow!("no config directory"))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }

        let text = novafile::serde::to_string(self).map_err(|e| anyhow::anyhow!("{e}"))?;
        std::fs::write(path, format!("# seamsmith settings\n{text}"))?;
        Ok(())
    }
}

/// The settings file path, if a config directory can be found.
fn file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".config")))?;
    Some(base.join("seamsmith").join("settings.nova"))
}
