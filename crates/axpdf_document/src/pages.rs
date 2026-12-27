//! Arranging pages: moving, inserting, deleting, taking out, splitting and joining files.

use crate::Session;
use reader_core::{Error, ErrorKind, Result};
use reader_ops::edit::split_merge::{SplitPart, build_split_part_bytes, merge_encryption};
use reader_ops::edit::{AssembleOptions, Op, OutlineMode, Pick, SaveMode, SaveOptions, source};
use reader_ops::pdf::durable;
use reader_ops::Bytes;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use reader_ops::edit::split_merge::{SplitMode, plan_split};

fn wrong(why: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidArgument, why)
}

impl Session {
    fn set_pages(&mut self, picks: Vec<Pick>) -> Result<()> {
        if picks.is_empty() {
            return Err(wrong("a document needs at least one page"));
        }
        self.apply(Op::SetPages { picks, options: AssembleOptions::default() }).map(drop)
    }

    pub fn delete_pages(&mut self, pages: &[usize]) -> Result<()> {
        let picks = self.editor()?.picks();
        self.set_pages(picks.into_iter().enumerate().filter(|(i, _)| !pages.contains(i)).map(|p| p.1).collect())
    }

    /// Put `pages` in front of page `to` (the page count: at the end), in the order they have.
    pub fn move_pages(&mut self, pages: &[usize], to: usize) -> Result<()> {
        let picks = self.editor()?.picks();
        let (mut before, mut moved, mut after) = (vec![], vec![], vec![]);
        for (i, p) in picks.iter().enumerate() {
            if pages.contains(&i) {
                moved.push(*p);
            } else if i < to {
                before.push(*p);
            } else {
                after.push(*p);
            }
        }
        before.extend(moved);
        before.extend(after);
        if before == picks { Ok(()) } else { self.set_pages(before) }
    }

    /// Put every page of the file at `path` in front of page `at`. Says how many there were.
    pub fn insert_file(&mut self, path: &Path, password: Option<&str>, at: usize) -> Result<usize> {
        let ed = self.editor()?;
        let src = source(Arc::new(Bytes::open(path)?), password, Some(path), ed.source_count() as u16)?;
        let n = src.page_refs().len();
        let source = ed.add_source(Arc::new(src));
        let mut picks = ed.picks();
        let at = at.min(picks.len());
        picks.splice(at..at, (0..n).map(|page| Pick { source, page, rotate: 0 }));
        self.set_pages(picks)?;
        Ok(n)
    }

    /// Write `pages` to a file of their own.
    pub fn extract(&mut self, pages: &[usize], to: &Path) -> Result<()> {
        let bytes = build_split_part_bytes(self.editor()?, pages)?;
        durable::write(to, &bytes).map_err(|e| Error::new(ErrorKind::Io, format!("{}: {e}", to.display())))
    }

    /// Split into files in `dir` named after `stem`. Nothing there is ever replaced.
    pub fn split(&mut self, mode: &SplitMode, dir: &Path, stem: &str) -> Result<Vec<PathBuf>> {
        let starts: Vec<(usize, String)> = self.document().outline().iter().filter_map(|o| Some((o.page?, o.title.clone()))).collect();
        let parts = plan_split(self.document().page_count(), mode, &starts)?;
        let wide = parts.len().to_string().len();
        let name = |p: &SplitPart| {
            let label = p.label.as_deref().map(|l| l.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c }).take(60).collect::<String>());
            let label = label.as_deref().map(str::trim).filter(|l| !l.is_empty()).map_or(String::new(), |l| format!(" {l}"));
            dir.join(format!("{stem} {:0wide$}{label}.pdf", p.index + 1))
        };
        let names: Vec<PathBuf> = parts.iter().map(name).collect();
        if let Some(n) = names.iter().find(|n| n.exists()) {
            return Err(wrong(format!("{} is already there. Choose another folder.", n.display())));
        }
        for (part, to) in parts.iter().zip(&names) {
            self.extract(&part.pages, to)?;
        }
        Ok(names)
    }
}

/// Join files, in order, into a new one at `to`, each under a bookmark with its name.
pub fn merge(files: &[PathBuf], to: &Path) -> Result<usize> {
    let [first, rest @ ..] = files else { return Err(wrong("choose at least two files")) };
    if files.iter().any(|f| f == to) {
        return Err(wrong("the joined file can't replace one of the files it's made from"));
    }
    let bad = |f: &Path, e: Error| {
        let why = if e.kind == ErrorKind::Encrypted { "it needs a password. Open it, remove the password and save it first".into() } else { e.message };
        Error::new(e.kind, format!("{}: {why}", f.display()))
    };
    let open = |f: &Path| Bytes::open(f).map(Arc::new).map_err(Error::from);
    let mut doc = open(first).and_then(|b| reader_ops::edit::open(b, None, Some(first))).map_err(|e| bad(first, e))?;
    for f in rest {
        let i = doc.source_count() as u16;
        let s = open(f).and_then(|b| source(b, None, Some(f), i)).map_err(|e| bad(f, e))?;
        doc.add_source(Arc::new(s));
    }
    let mut picks = vec![];
    for source in 0..doc.source_count() {
        picks.extend((0..doc.source(source).page_refs().len()).map(|page| Pick { source, page, rotate: 0 }));
    }
    let n = picks.len();
    let names = files.iter().map(|f| f.file_stem().unwrap_or_default().to_string_lossy().into_owned()).collect();
    doc.apply(Op::SetPages { picks, options: AssembleOptions { outline: OutlineMode::Files(names), ..Default::default() } })?;
    let encrypt = merge_encryption(&doc)?.0;
    doc.save(to, false, &SaveOptions { mode: SaveMode::Rewrite, new_file: true, encrypt, ..Default::default() })?;
    Ok(n)
}
