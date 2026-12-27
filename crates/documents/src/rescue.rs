//! Unsaved changes against a crash: kept after every change, offered at the next start.

use crate::app::{Main, guarded};
use crate::dialog::{Dialog, Said};
use documents_core::{OpenError, Session, recovery};
use gpui::*;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// This run's folder for them, and the lock that tells other runs it is still going.
pub struct Rescue {
    pub dir: Option<Arc<PathBuf>>,
    _alive: Option<File>,
    /// Tabs that bring back changes, for when they turn out to need a password.
    pub waiting: std::collections::HashMap<u64, (Arc<Vec<recovery::Left>>, usize)>,
}

fn lock_of(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("run-{pid}.lock"))
}

/// Whether the run with this number still holds its lock. The system lets go of it when a run
/// ends, however it ends.
fn alive(dir: &Path, pid: u32) -> bool {
    File::open(lock_of(dir, pid)).is_ok_and(|f| matches!(f.try_lock(), Err(TryLockError::WouldBlock)))
}

impl Rescue {
    pub fn new() -> Rescue {
        let Some(dir) = crate::settings::recovery_dir() else { return Rescue { dir: None, _alive: None, waiting: Default::default() } };
        let _ = std::fs::create_dir_all(&dir);
        // Locks of runs that ended.
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let pid = f.file_name().to_str().and_then(|n| n.strip_prefix("run-")?.strip_suffix(".lock")?.parse::<u32>().ok());
            if let Some(pid) = pid.filter(|p| *p != std::process::id() && !alive(&dir, *p)) {
                let _ = std::fs::remove_file(lock_of(&dir, pid));
            }
        }
        let lock = File::create(lock_of(&dir, std::process::id())).ok().filter(|f| f.try_lock().is_ok());
        Rescue { dir: Some(Arc::new(dir)), _alive: lock, waiting: Default::default() }
    }
}

/// Bring the kept changes of `s` up to date. A failure here must not get in the way of the work.
pub fn keep(s: &mut Session, dir: &Option<Arc<PathBuf>>) {
    if let Some(d) = dir {
        let _ = guarded(|| s.keep_recovery(d));
    }
}

impl Main {
    /// Offer what a crash left behind.
    pub fn offer_rescue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.rescue.dir.clone() else { return };
        let left = Arc::new(recovery::left(&dir, |pid| alive(&dir, pid)));
        if left.is_empty() {
            return;
        }
        let list = left.clone();
        let mut d = Dialog::new("Unsaved changes were found", &["Recover", "Not now", "Discard"], move |m, b, _, w, cx| {
            match b {
                0 => (0..list.len()).filter(|i| list[*i].lost.is_none()).for_each(|i| m.bring_back(list.clone(), i, None, w, cx)),
                2 => for l in list.iter() {
                    if let Err(e) = l.discard() {
                        m.say(format!("They couldn't be removed: {}", e.message), true, cx);
                    }
                },
                _ => {}
            }
            Said::Close
        }, cx)
        .note("Documents closed before these were saved. Recovering opens them with their changes, still unsaved. The files on disk are as you last saved them.");
        for l in left.iter() {
            let name = l.document.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let changes = if l.protected { "changes that its password opens".into() } else if l.edits == 1 { "1 change".into() } else { format!("{} changes", l.edits) };
            d = d.fact(name, match &l.lost {
                None => changes,
                Some(why) => format!("{changes} that can't be put back: {why}"),
            });
        }
        self.show(d.note("If you choose Not now and then change one of these documents, its older changes are replaced."), window, cx);
    }

    pub fn bring_back(&mut self, left: Arc<Vec<recovery::Left>>, i: usize, password: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let path = left[i].document.clone();
        if let Some(at) = self.tabs.iter().position(|t| t.path.as_ref() == Some(&path)) {
            self.remove_tab(at, window, cx);
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mine = left.clone();
        self.open_session(name, Some(path), move || {
            guarded(|| Ok(left[i].restore(password.as_deref()))).unwrap_or_else(|e| Err(OpenError::Failed(e.message)))
        }, window, cx);
        self.rescue.waiting.insert(self.ids, (mine, i));
    }
}
