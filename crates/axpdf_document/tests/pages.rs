//! Arranging pages and recovering unsaved changes, checked by reading the files back.

use axpdf_document::core::Document;
use axpdf_document::ops::edit::fonts::{FontSpec, StandardFont};
use axpdf_document::ops::edit::{Align, Op, TextBox};
use axpdf_document::pages::{SplitMode, merge};
use axpdf_document::{SaveKind, Session, recovery};
use std::path::{Path, PathBuf};

fn text(page: usize, words: &str) -> Op {
    let item = TextBox { text: words.into(), rect: [72.0, 72.0, 500.0, 120.0], font: FontSpec::Standard(StandardFont::Helvetica), size: 14.0, line_height: 0.0, letter_spacing: 0.0, color: [0.0; 3], opacity: 1.0, align: Align::Left, rotate_deg: 0.0, under: false, ocg: None, invisible: false };
    Op::AddText { page, item }
}
fn file(dir: &Path, name: &str, pages: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let mut s = Session::from_bytes(axpdf_document::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    if pages.len() > 1 {
        s.apply(Op::InsertBlank { at: 1, count: pages.len() - 1, size: [595.0, 842.0] }).unwrap();
    }
    for (p, w) in pages.iter().enumerate() {
        s.apply(text(p, w)).unwrap();
    }
    s.save(Some(&path), SaveKind::Normal).unwrap();
    path
}
fn words(d: &Document) -> Vec<String> {
    (0..d.page_count()).map(|p| d.text_page(p).unwrap().text().trim().to_string()).collect()
}
fn read(p: &Path) -> Vec<String> {
    words(&Document::open(p).unwrap())
}

#[test]
fn pages_move_go_and_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["a", "b", "c", "d"]);
    let mut s = Session::open(&path, None).unwrap();
    s.move_pages(&[0, 2], 4).unwrap();
    assert_eq!(words(s.document()), ["b", "d", "a", "c"]);
    s.move_pages(&[3], 0).unwrap();
    assert_eq!(words(s.document()), ["c", "b", "d", "a"]);
    s.delete_pages(&[1, 3]).unwrap();
    assert_eq!(words(s.document()), ["c", "d"]);
    assert!(s.delete_pages(&[0, 1]).is_err(), "the last page can't go");
    for _ in 0..3 {
        s.undo().unwrap();
    }
    assert_eq!(words(s.document()), ["a", "b", "c", "d"]);
    s.redo().unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    assert_eq!(read(&path), ["b", "d", "a", "c"]);
}

#[test]
fn files_go_in_and_come_out() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (file(dir.path(), "a.pdf", &["a", "b"]), file(dir.path(), "b.pdf", &["x", "y"]));
    let mut s = Session::open(&a, None).unwrap();
    assert_eq!(s.insert_file(&b, None, 1).unwrap(), 2);
    assert_eq!(words(s.document()), ["a", "x", "y", "b"]);
    let out = dir.path().join("out.pdf");
    s.extract(&[1, 3], &out).unwrap();
    assert_eq!(read(&out), ["x", "b"]);
    let parts = s.split(&SplitMode::Every(3), dir.path(), "part").unwrap();
    assert_eq!(parts.iter().map(|p| read(p)).collect::<Vec<_>>(), [vec!["a", "x", "y"], vec!["b"]]);
    assert!(s.split(&SplitMode::Every(3), dir.path(), "part").is_err(), "files there are never replaced");
    s.save(None, SaveKind::Normal).unwrap();
    assert_eq!(read(&a), ["a", "x", "y", "b"]);
}

#[test]
fn joined_files_keep_their_order_and_names() {
    let dir = tempfile::tempdir().unwrap();
    let files = [file(dir.path(), "one.pdf", &["a", "b"]), file(dir.path(), "two.pdf", &["c"])];
    let to = dir.path().join("all.pdf");
    assert_eq!(merge(&files, &to).unwrap(), 3);
    let d = Document::open(&to).unwrap();
    assert_eq!(words(&d), ["a", "b", "c"]);
    assert_eq!(d.outline().iter().map(|o| (o.title.clone(), o.page)).collect::<Vec<_>>(), [("one".into(), Some(0)), ("two".into(), Some(2))]);
    assert!(merge(&files, &files[0]).is_err());
}

#[test]
fn unsaved_changes_survive_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("recovery");
    let path = file(dir.path(), "a.pdf", &["a", "b"]);
    let left = || recovery::left(&keep, |_| false);

    // Killed before any save, then after one with more changes on top.
    for saved in [false, true] {
        let mut s = Session::open(&path, None).unwrap();
        if saved {
            s.apply(text(1, "kept")).unwrap();
            s.save(None, SaveKind::Normal).unwrap();
        }
        s.apply(Op::Rotate { pages: vec![0], degrees: 90, absolute: false }).unwrap();
        s.move_pages(&[1], 0).unwrap();
        s.keep_recovery(&keep).unwrap();
        let (want, before) = (words(s.document()), std::fs::read(&path).unwrap());
        drop(s);
        let found = left();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].document.as_path(), &found[0].lost), (path.as_path(), &None));
        let mut back = found[0].restore().unwrap();
        assert_eq!(words(back.document()), want);
        assert!(back.is_modified());
        assert_eq!(std::fs::read(&path).unwrap(), before, "recovering writes nothing to the document");
        back.save(None, SaveKind::Normal).unwrap();
        assert_eq!(read(&path), want);
        back.keep_recovery(&keep).unwrap();
        assert!(left().is_empty(), "saved: nothing to recover");
    }

    // Changed by another program since: say so instead of guessing.
    let mut s = Session::open(&path, None).unwrap();
    s.apply(text(0, "lost")).unwrap();
    s.keep_recovery(&keep).unwrap();
    file(dir.path(), "a.pdf", &["other"]);
    let found = left();
    assert!(found[0].lost.is_some());
    found[0].discard().unwrap();
    assert!(left().is_empty());
}
