//! An open document, its unsaved edits and how it is saved.

use reader_core::{Document, Error, ErrorKind, Result};
use reader_ops::edit::{EditDoc, EncryptOptions, Op, OpResult, SaveOptions, SaveReport};
use std::path::{Path, PathBuf};

/// Why a file didn't open.
#[derive(Debug)]
pub enum OpenError {
    /// It needs a password, or the one given is wrong (`true`).
    Password { wrong: bool },
    Failed(String),
}

/// What an edit changed, so a view keeps the pages it has already drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Changed {
    /// These pages look different; the list is as it was.
    Pages(Vec<usize>),
    /// Anything may have changed.
    All,
    /// Nothing drawn did (properties, bookmarks).
    Nothing,
}

/// What a window draws: never changes once published.
#[derive(Clone)]
pub struct Snapshot {
    pub doc: Document,
    pub path: Option<PathBuf>,
    pub revision: u64,
    pub modified: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub changed: Changed,
}

/// How to save.
#[derive(Clone, Debug, Default)]
pub enum SaveKind {
    /// Add the changes to the end of the file where that is allowed; rewrite where data was
    /// removed or signatures and passwords ask for it.
    #[default]
    Normal,
    /// Rewrite without the password the file has now.
    Unprotect,
    /// Rewrite with this password and these permissions.
    Encrypt(EncryptOptions),
    /// Rewrite whole, smaller, without a password change.
    Compact,
}

pub struct Session {
    base: Document,
    edit: Option<EditDoc>,
    shown: Document,
    path: Option<PathBuf>,
    password: Option<String>,
    revision: u64,
    saved_mark: u64,
    /// The file's length and time as our last save left it: later saves replace that update.
    saved_file: Option<(u64, i128)>,
    /// The file's time when it was opened.
    opened: i128,
    /// How many operations the step ending at a mark is, when more than one; and, for redo, the
    /// step beginning there.
    groups: std::collections::HashMap<u64, usize>,
    regroups: std::collections::HashMap<u64, usize>,
    /// The document's usual type sizes, for telling paragraphs (see `content.rs`).
    pub(crate) pass: Option<std::sync::Arc<reader_export::Pass>>,
    /// The document as it was edited before a save wrote it whole: undo goes on in it.
    past: Option<Box<Session>>,
    /// Taken up again from `past`: the file on disk is a later writing of it, not what its
    /// changes were made on, so only a whole writing can follow.
    pub(crate) rewritten: bool,
    /// Leave nothing of earlier versions in the file at the next save.
    pub(crate) whole: bool,
    pub(crate) redacted: crate::protect::Redacted,
}

fn stamp_of(path: &Path) -> Option<(u64, i128)> {
    let m = std::fs::metadata(path).ok()?;
    let at = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as i128;
    Some((m.len(), at))
}

impl Session {
    pub fn open(path: &Path, password: Option<&str>) -> std::result::Result<Session, OpenError> {
        let doc = Document::open_with_password(path, password).map_err(|e| {
            if e.kind == ErrorKind::Encrypted { OpenError::Password { wrong: password.is_some() } } else { OpenError::Failed(e.message) }
        })?;
        Ok(Session::new(doc, Some(path.to_path_buf()), password))
    }

    /// A document that has no file yet (made from pages, images or a scan).
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Session> {
        Ok(Session::new(Document::from_bytes(bytes, None)?, None, None))
    }

    fn new(doc: Document, path: Option<PathBuf>, password: Option<&str>) -> Session {
        let unsaved = path.is_none();
        let opened = path.as_deref().and_then(stamp_of).map_or(0, |s| s.1);
        Session { groups: Default::default(), regroups: Default::default(), pass: None, past: None, rewritten: false, whole: false, redacted: Default::default(),
            shown: doc.clone(),
            base: doc,
            edit: None,
            path,
            password: password.map(str::to_owned),
            revision: 0,
            // A document without a file counts as changed until it's saved somewhere.
            saved_mark: if unsaved { u64::MAX } else { 0 },
            saved_file: None,
            opened,
        }
    }

    /// A document with changes put back by [`crate::recovery`].
    pub(crate) fn restored(base: Document, edit: EditDoc, path: PathBuf, saved: Option<(u64, i128)>, password: Option<&str>) -> Result<Session> {
        // Marked unsaved whatever its history says: that is what was recovered.
        let mut s = Session { edit: Some(edit), saved_file: saved, saved_mark: u64::MAX, ..Session::new(base, Some(path), password) };
        s.refresh()?;
        Ok(s)
    }
    pub(crate) fn opened_mtime(&self) -> i128 {
        self.opened
    }
    pub(crate) fn was_saved(&self) -> bool {
        self.saved_file.is_some()
    }

    /// The document as it looks now, unsaved edits included.
    pub fn document(&self) -> &Document {
        &self.shown
    }

    pub(crate) fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The editor, opened the first time something asks for it.
    pub fn editor(&mut self) -> Result<&mut EditDoc> {
        if self.edit.is_none() {
            let pdf = self.base.engine_pdf().ok_or_else(|| Error::new(ErrorKind::Unsupported, "this document can't be edited"))?;
            let doc = reader_ops::edit::open_engine(pdf, self.password.as_deref(), self.path.as_deref())?;
            // A page that can't be read has its place on the screen but none in the editor: every
            // change after it would land on the page next to the one meant.
            if doc.page_count() != self.base.page_count() {
                return Err(Error::new(ErrorKind::Unsupported, "a page of this document is damaged, so it can be read but not changed"));
            }
            if self.saved_mark != u64::MAX {
                self.saved_mark = doc.state_mark();
            }
            self.edit = Some(doc);
        }
        Ok(self.edit.as_mut().expect("just opened"))
    }

    pub fn is_modified(&self) -> bool {
        match &self.edit {
            Some(e) => self.whole || e.state_mark() != self.saved_mark,
            None => self.whole || self.saved_mark == u64::MAX,
        }
    }

    pub fn snapshot(&self, changed: Changed) -> Snapshot {
        Snapshot {
            doc: self.shown.clone(),
            path: self.path.clone(),
            revision: self.revision,
            modified: self.is_modified(),
            can_undo: self.can_undo(),
            can_redo: self.edit.as_ref().is_some_and(|e| e.can_redo()),
            changed,
        }
    }

    /// Make the shown document match the editor.
    pub(crate) fn refresh(&mut self) -> Result<()> {
        if let Some(e) = &self.edit {
            self.shown = if e.has_overlay() { self.base.with_overlay(e.overlay()?)? } else { self.base.clone() };
            self.revision += 1;
        }
        Ok(())
    }

    /// Apply one change. If the result can't be shown, the change is taken back.
    pub fn apply(&mut self, op: Op) -> Result<OpResult> {
        let out = self.editor()?.apply(op)?;
        self.refresh_or_undo(1)?;
        Ok(out)
    }

    /// Several changes as one step: all of them or none.
    pub fn apply_all(&mut self, ops: Vec<Op>) -> Result<()> {
        if ops.is_empty() {
            return Ok(());
        }
        let n = ops.len();
        self.editor()?.apply_batch(ops)?;
        self.refresh_or_undo(n)?;
        self.groups.insert(self.mark(), n);
        Ok(())
    }

    /// Show what the editor holds after it was changed directly.
    pub(crate) fn show(&mut self) -> Result<()> {
        self.refresh()
    }

    /// Show what `made` steps applied straight to the editor did, or take them back.
    pub(crate) fn shown_or_undone(&mut self, made: usize) -> Result<()> {
        if made > 0 { self.refresh_or_undo(made) } else { Ok(()) }
    }

    fn refresh_or_undo(&mut self, steps: usize) -> Result<()> {
        if let Err(e) = self.refresh() {
            let ed = self.edit.as_mut().expect("applied to it");
            ed.undo_many(steps)?;
            ed.forget_redo();
            self.refresh()?;
            return Err(e);
        }
        Ok(())
    }

    fn mark(&self) -> u64 {
        self.edit.as_ref().map_or(0, |e| e.state_mark())
    }
    pub(crate) fn steps(&self) -> usize {
        self.edit.as_ref().map_or(0, |e| e.history().len())
    }

    /// Whatever `f` changes is one step to undo. If it fails, none of it stays.
    pub fn as_one(&mut self, f: impl FnOnce(&mut Session) -> Result<()>) -> Result<()> {
        let before = self.steps();
        let r = f(self);
        let made = self.steps().saturating_sub(before);
        if made > 1 || (made > 0 && r.is_err()) {
            if r.is_err() {
                let ed = self.editor()?;
                ed.undo_many(made)?;
                ed.forget_redo();
                self.refresh()?;
            } else {
                self.groups.insert(self.mark(), made);
            }
        }
        r
    }

    fn can_undo(&self) -> bool {
        self.edit.as_ref().is_some_and(|e| e.can_undo()) || self.past.as_ref().is_some_and(|p| p.can_undo())
    }

    pub fn undo(&mut self) -> Result<()> {
        if !self.edit.as_ref().is_some_and(|e| e.can_undo())
            && let Some(p) = self.past.take()
        {
            let revision = self.revision;
            *self = *p;
            self.revision = revision;
        }
        let n = self.groups.get(&self.mark()).copied().unwrap_or(1);
        self.editor()?.undo_many(n)?;
        self.regroups.insert(self.mark(), n);
        self.refresh()
    }

    pub fn redo(&mut self) -> Result<()> {
        let n = self.regroups.get(&self.mark()).copied().unwrap_or(1);
        let ed = self.editor()?;
        for done in 0..n {
            if let Err(e) = ed.redo() {
                ed.undo_many(done)?;
                self.refresh()?;
                return Err(e);
            }
        }
        self.refresh()
    }

    /// Save to `to`, or over the document's own file. The new file is written beside it, read
    /// back, and only then takes its place: a failure at any point leaves the old file whole.
    pub fn save(&mut self, to: Option<&Path>, kind: SaveKind) -> Result<SaveReport> {
        let own = self.path.clone();
        let path = to.map(Path::to_path_buf).or_else(|| own.clone()).ok_or_else(|| Error::new(ErrorKind::Io, "choose where to save this document"))?;
        let in_place = own.as_deref().is_some_and(|p| same_file(p, &path));
        let mut o = SaveOptions { saved_file: if in_place { self.saved_file } else { None }, ..Default::default() };
        let rewrote = !matches!(kind, SaveKind::Normal);
        let mut password = self.password.clone();
        let mut keep = true;
        match kind {
            SaveKind::Normal => {
                // Made in memory, or its file was replaced by another program since: there is
                // nothing to add an update to, so the whole document is written from here.
                let saved = self.saved_file;
                let gone = match &own {
                    Some(p) => !in_place && !(p.exists() && self.editor()?.file_fits(p, saved)),
                    None => true,
                };
                if gone {
                    o.new_file = true;
                    o.mode = reader_ops::edit::SaveMode::Rewrite;
                }
            }
            SaveKind::Compact => o = SaveOptions { saved_file: o.saved_file, ..reader_ops::edit::compress::options() },
            SaveKind::Unprotect => {
                o.mode = reader_ops::edit::SaveMode::Rewrite;
                password = None;
                keep = false;
            }
            SaveKind::Encrypt(e) => {
                o.mode = reader_ops::edit::SaveMode::Rewrite;
                password = Some(if e.user_password.is_empty() { e.owner_password.clone() } else { e.user_password.clone() }).filter(|p| !p.is_empty());
                o.encrypt = Some(e);
            }
        }
        let private = self.redacted_pages()?;
        let forget = self.whole || !private.is_empty();
        if self.rewritten || forget {
            o.mode = reader_ops::edit::SaveMode::Rewrite;
        }
        if keep {
            self.keep_password(&mut o)?;
        }
        let mut report = match self.editor()?.save(&path, in_place, &o) {
            // An update added to a damaged file may not read back. Written anew it does.
            Err(e) if o.mode != reader_ops::edit::SaveMode::Rewrite && e.message.contains(": not saved: ") => {
                o.mode = reader_ops::edit::SaveMode::Rewrite;
                self.editor()?.save(&path, in_place, &o)?
            }
            r => r?,
        };
        tell_of_signatures(&mut report);
        // After a rewrite, or in a new place, the file on disk is a different document from the
        // one the edits were made on: go on from the file. After an update it still begins with
        // it, and undo keeps working.
        if rewrote || report.mode != "incremental" || !in_place {
            let doc = Document::open_with_password(&path, password.as_deref())?;
            if !private.is_empty() {
                Session::prove_redacted(&doc, &private)?;
            }
            let revision = self.revision + 1;
            let now = Session::new(doc, Some(path.clone()), password.as_deref());
            let mut old = std::mem::replace(self, now);
            self.revision = revision;
            // What was taken out for good isn't kept to go back to either.
            if !rewrote && !forget {
                old.saved_mark = old.mark();
                old.saved_file = stamp_of(&path);
                old.path = Some(path);
                old.rewritten = true;
                // Two saves back is as far as undo goes: each holds the whole document's edits.
                if let Some(p) = old.past.as_mut() {
                    p.past = None;
                }
                self.past = Some(Box::new(old));
            }
        } else {
            self.saved_file = stamp_of(&path);
            self.saved_mark = self.editor()?.state_mark();
        }
        Ok(report)
    }

    /// Write a copy somewhere else and stay on this document.
    pub fn save_copy(&mut self, to: &Path, o: &SaveOptions) -> Result<SaveReport> {
        if self.path.as_deref().is_some_and(|p| same_file(p, to)) {
            return Err(Error::new(ErrorKind::Io, "a copy can't replace the open document; choose another name"));
        }
        let mut o = o.clone();
        self.keep_password(&mut o)?;
        let mut report = self.editor()?.save(to, false, &o)?;
        tell_of_signatures(&mut report);
        Ok(report)
    }

    /// The engine writes a protected document without its password unless it is told to keep it.
    fn keep_password(&mut self, o: &mut SaveOptions) -> Result<()> {
        if o.encrypt.is_none() {
            o.encrypt = reader_ops::pdf::crypt::kept(self.editor()?.source(0))?;
        }
        Ok(())
    }
}

/// A signature holds for the very bytes that were signed: a file written anew is without it.
fn tell_of_signatures(r: &mut SaveReport) {
    if r.signatures > 0 && r.mode != "incremental" {
        r.warnings.insert(0, "This copy is not signed: a signature holds only for the original, so it was left out.".into());
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}
