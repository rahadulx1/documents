//! Unsaved changes, kept in a small file beside the settings, so a crash loses none of them.

use crate::{OpenError, Session};
use reader_core::{Document, Error, ErrorKind, Result};
use reader_ops::edit::journal::{self, Fit, Journal};
use std::path::{Path, PathBuf};

/// Unsaved changes a run of the program left behind.
pub struct Left {
    file: PathBuf,
    pub document: PathBuf,
    /// How many; not known of a protected document until it is open.
    pub edits: usize,
    pub protected: bool,
    /// Why they can't be put back, if they can't.
    pub lost: Option<String>,
}

/// What earlier runs left in `dir`. `alive` says whether a process is still running: its changes
/// are its own.
pub fn left(dir: &Path, alive: impl Fn(u32) -> bool) -> Vec<Left> {
    journal::list(dir)
        .into_iter()
        .filter_map(|file| {
            let j = Journal::read(&file).ok()?;
            if j.pid != std::process::id() && alive(j.pid) || j.edits() == 0 {
                return None;
            }
            let lost = match j.fit() {
                Fit::Same => None,
                Fit::Changed(why) => Some(why),
                Fit::Missing => Some("the document is no longer there".into()),
            };
            Some(Left { document: j.document_path().to_path_buf(), edits: j.edits(), lost, protected: j.sealed(), file })
        })
        .collect()
}

impl Left {
    /// The document with its changes put back, still unsaved. Those of a protected document are
    /// kept so that only its password opens them.
    pub fn restore(&self, password: Option<&str>) -> std::result::Result<Session, OpenError> {
        if self.protected && password.is_none() {
            return Err(OpenError::Password { wrong: false });
        }
        self.put_back(password).map_err(|e| match e.kind {
            ErrorKind::Encrypted => OpenError::Password { wrong: password.is_some() },
            _ => OpenError::Failed(format!("The changes couldn't be put back: {}", e.message)),
        })
    }
    fn put_back(&self, password: Option<&str>) -> Result<Session> {
        let mut j = Journal::read(&self.file)?;
        let mut ed = j.open(password)?;
        if let Some(key) = ed.source(0).file_key() {
            j.unseal(key)?;
        }
        let base = Document::from_engine(ed.source(0).engine_pdf())?;
        if let (_, Some(e)) = j.replay(&mut ed) {
            return Err(e);
        }
        let saved = j.disk.as_ref().map(|d| (d.size, d.mtime));
        Session::restored(base, ed, j.document_path().to_path_buf(), saved, password)
    }
    pub fn discard(&self) -> Result<()> {
        let dir = self.file.parent().unwrap_or(Path::new("."));
        journal::remove(dir, &self.document).map_err(|e| Error::new(ErrorKind::Io, e.to_string()))
    }
}

/// Nothing is left to recover of `document`.
pub fn forget(dir: &Path, document: &Path) {
    let _ = journal::remove(dir, document);
}

impl Session {
    /// Bring the recovery file in `dir` up to date: written while there are unsaved changes, gone
    /// when there are none. A protected document's is encrypted with its own key. Documents never
    /// saved are left out: they have no file to go back to.
    pub fn keep_recovery(&mut self, dir: &Path) -> Result<()> {
        if self.rewritten {
            // The file its changes were made on is no longer there to put them back on.
            self.drop_recovery(dir);
            return Ok(());
        }
        let Some(path) = self.path().map(Path::to_path_buf) else { return Ok(()) };
        let io = |e: std::io::Error| Error::new(ErrorKind::Io, e.to_string());
        if !self.is_modified() {
            return if dir.is_dir() { journal::remove(dir, &path).map_err(io) } else { Ok(()) };
        }
        let (opened, saved) = (self.opened_mtime(), self.was_saved());
        Journal::keep(self.editor()?, &path, opened, saved, dir)
    }

    /// The document was closed without saving on purpose: nothing to recover.
    pub fn drop_recovery(&self, dir: &Path) {
        if let Some(p) = self.path() {
            let _ = journal::remove(dir, p);
        }
    }
}
