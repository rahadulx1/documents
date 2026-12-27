//! What is remembered between runs: a small JSON file on this computer, nothing else.

use crate::layout::{Fit, Spread};
use crate::theme::Mode;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub dark_pages: bool,
    pub author: String,
    pub recent: Vec<Recent>,
    pub color: [f64; 3],
    pub width: f64,
    pub sidebar: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    pub path: PathBuf,
    pub page: usize,
    pub zoom: f64,
    pub fit: Fit,
    pub spread: Spread,
}

impl Default for Settings {
    fn default() -> Self {
        Self { mode: Mode::System, dark_pages: false, author: String::new(), recent: vec![], color: [0.86, 0.15, 0.15], width: 1.5, sidebar: true }
    }
}

const RECENT: usize = 20;

fn file() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("AXPDF_SETTINGS") {
        return Some(d.into());
    }
    let home = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let dir = if cfg!(target_os = "macos") {
        home("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        home("APPDATA")?
    } else {
        home("HOME")?.join(".config")
    };
    Some(dir.join("AxPDF/settings.json"))
}

impl Settings {
    pub fn load() -> Settings {
        file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Written beside and moved into place, so a crash can't leave half a file.
    pub fn save(&self) {
        let Some(f) = file() else { return };
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(f.parent().unwrap_or(Path::new(".")))?;
            let tmp = f.with_extension(format!("{}.tmp", std::process::id()));
            std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(tmp, &f)
        };
        let _ = write();
    }

    pub fn visited(&mut self, r: Recent) {
        self.recent.retain(|x| x.path != r.path);
        self.recent.insert(0, r);
        self.recent.truncate(RECENT);
    }
    pub fn place_of(&self, path: &Path) -> Option<&Recent> {
        self.recent.iter().find(|r| r.path == path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_settings_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"dark_pages": true, "gone": 1}"#).unwrap();
        assert!(s.dark_pages && s.sidebar);
    }

    #[test]
    fn a_file_is_listed_once_newest_first() {
        let mut s = Settings::default();
        for p in ["a", "b", "a"] {
            s.visited(Recent { path: p.into(), ..Default::default() });
        }
        assert_eq!(s.recent.iter().map(|r| r.path.to_str().unwrap()).collect::<Vec<_>>(), ["a", "b"]);
    }
}
