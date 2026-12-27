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
    pub stamp: usize,
    pub stamp_words: String,
    pub comments_by: usize,
    pub comments_show: usize,
    pub find_all: bool,
    /// For text added to a page.
    pub font: String,
    pub size: f64,
    pub highlight_fields: bool,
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
        Self { mode: Mode::System, dark_pages: false, author: String::new(), recent: vec![], color: [0.86, 0.15, 0.15], width: 1.5, sidebar: true, stamp: 0, stamp_words: String::new(), comments_by: 0, comments_show: 0, find_all: false, font: "Helvetica".into(), size: 12.0, highlight_fields: true }
    }
}

const RECENT: usize = 20;

#[cfg(test)]
thread_local! {
    /// Each test has settings of its own.
    pub static TEST_FILE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn file() -> Option<PathBuf> {
    #[cfg(test)]
    return TEST_FILE.with_borrow(Clone::clone);
    #[cfg(not(test))]
    real_file()
}

#[cfg_attr(test, allow(dead_code))]
fn real_file() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("DOCUMENTS_SETTINGS") {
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
    let ours = dir.join("Documents");
    // The app was called AxPDF before 0.5.5: its settings, and changes kept against a crash, come along.
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let before = dir.join("AxPDF");
        if !ours.exists() && before.is_dir() {
            let _ = std::fs::rename(before, &ours);
        }
    });
    Some(ours.join("settings.json"))
}

/// Faults are written down beside the settings, on this computer only.
pub fn log_faults() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        usual(i);
        let Some(f) = file().map(|f| f.with_file_name("crash.log")) else { return };
        // A log nobody reads must not grow for ever.
        if std::fs::metadata(&f).is_ok_and(|m| m.len() > 1 << 20) {
            let _ = std::fs::remove_file(&f);
        }
        let _ = f.parent().map(std::fs::create_dir_all);
        if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
            use std::io::Write;
            let _ = writeln!(out, "Documents {} on {}: {i}\n{}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::backtrace::Backtrace::force_capture());
        }
    }));
}

/// A file kept beside the settings.
pub fn beside(name: &str) -> Option<PathBuf> {
    Some(file()?.with_file_name(name))
}

/// Where unsaved changes are kept against a crash.
pub fn recovery_dir() -> Option<PathBuf> {
    Some(file()?.with_file_name("recovery"))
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
