//! Opening, changing, undoing and saving, through the public interface only.

use documents_core::core::{CancelToken, Document};
use documents_core::ops::edit::annots::{Markup, Shape, stamp};
use documents_core::ops::edit::fonts::{FontSpec, StandardFont};
use documents_core::ops::edit::{Align, EncryptOptions, Op, TextBox};
use documents_core::{Changed, Handle, OpenError, SaveKind, Session};
use std::path::Path;
use std::sync::mpsc::channel;

fn text(page: usize, words: &str) -> Op {
    Op::AddText {
        page,
        item: TextBox {
            text: words.into(),
            rect: [72.0, 72.0, 500.0, 120.0],
            font: FontSpec::Standard(StandardFont::Helvetica),
            size: 14.0,
            line_height: 0.0,
            letter_spacing: 0.0,
            color: [0.0; 3],
            opacity: 1.0,
            align: Align::Left,
            rotate_deg: 0.0,
            under: false,
            ocg: None,
            invisible: false,
        },
    }
}

fn highlight(page: usize) -> Op {
    let (id, date) = stamp();
    let markup = Markup { shape: Shape::Highlight(vec![[72.0, 72.0, 200.0, 90.0]]), color: [1.0, 0.9, 0.2], opacity: 0.5, ..Default::default() };
    Op::AddMarkup { page, markup, id, date }
}

/// Three pages, each saying which it is.
fn file(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("three.pdf");
    let mut s = Session::from_bytes(documents_core::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    s.apply(Op::InsertBlank { at: 1, count: 2, size: [595.0, 842.0] }).unwrap();
    for (p, w) in ["alpha", "bravo", "charlie"].into_iter().enumerate() {
        s.apply(text(p, w)).unwrap();
    }
    assert!(s.is_modified(), "a new document asks to be saved");
    s.save(Some(&path), SaveKind::Normal).unwrap();
    assert!(!s.is_modified());
    path
}

fn words(d: &Document, page: usize) -> String {
    d.text_page(page).unwrap().text().trim().to_string()
}

#[test]
fn edits_show_undo_and_save_without_touching_the_original_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path());
    let before = std::fs::read(&path).unwrap();
    let mut s = Session::open(&path, None).ok().unwrap();
    s.apply(highlight(1)).unwrap();
    assert_eq!(s.document().annots(1).len(), 1);
    assert!(s.is_modified());
    s.undo().unwrap();
    assert!(!s.is_modified() && s.document().annots(1).is_empty());
    s.redo().unwrap();
    let r = s.save(None, SaveKind::Normal).unwrap();
    assert_eq!(r.mode, "incremental");
    assert!(!s.is_modified());
    assert!(std::fs::read(&path).unwrap().starts_with(&before));

    // Undo reaches back past a save, and saving again replaces that update.
    s.undo().unwrap();
    assert!(s.is_modified());
    s.apply(highlight(2)).unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    let d = Document::open(&path).unwrap();
    assert_eq!((d.annots(1).len(), d.annots(2).len()), (0, 1));
    assert_eq!(words(&d, 2), "charlie");
}

#[test]
fn a_file_changed_by_another_program_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path());
    let mut s = Session::open(&path, None).ok().unwrap();
    s.apply(highlight(0)).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"someone else's work").unwrap();
    assert!(s.save(None, SaveKind::Normal).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"someone else's work");
    assert!(s.is_modified(), "the edits are still there to save elsewhere");
    let mine = dir.path().join("mine.pdf");
    s.save(Some(&mine), SaveKind::Normal).unwrap();
    let d = Document::open(&mine).unwrap();
    assert_eq!((words(&d, 2).as_str(), d.annots(0).len()), ("charlie", 1));
}

#[test]
fn a_password_is_asked_for_and_kept_by_later_saves() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path());
    let mut s = Session::open(&path, None).ok().unwrap();
    let e = EncryptOptions {
        user_password: "open".into(),
        owner_password: "owner".into(),
        print: true,
        print_high_quality: true,
        modify: true,
        copy: true,
        annotate: true,
        fill_forms: true,
        accessibility: true,
        assemble: true,
        encrypt_metadata: true,
    };
    s.save(None, SaveKind::Encrypt(e)).unwrap();
    s.apply(highlight(0)).unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    assert!(matches!(Session::open(&path, None), Err(OpenError::Password { wrong: false })));
    assert!(matches!(Session::open(&path, Some("no")), Err(OpenError::Password { wrong: true })));
    let s = Session::open(&path, Some("open")).ok().unwrap();
    assert_eq!((words(s.document(), 0).as_str(), s.document().annots(0).len()), ("alpha", 1));

    let mut s = s;
    s.save(None, SaveKind::Unprotect).unwrap();
    assert!(Session::open(&path, None).is_ok());
}

#[test]
fn removed_text_is_gone_from_the_saved_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path());
    let mut s = Session::open(&path, None).ok().unwrap();
    s.apply(Op::Redact { areas: vec![(1, vec![[60.0, 60.0, 510.0, 130.0]])], images: vec![], fill: Some([0.0; 3]), terms: vec!["bravo".into()], remove_hidden: true }).unwrap();
    let r = s.save(None, SaveKind::Normal).unwrap();
    assert_eq!(r.mode, "rewrite", "an update would leave the old text in the file");
    let d = Document::open(&path).unwrap();
    assert_eq!((words(&d, 0).as_str(), words(&d, 1).as_str(), words(&d, 2).as_str()), ("alpha", "", "charlie"));
}

#[test]
fn the_worker_survives_a_fault_and_finishes_its_queue_when_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path());
    let (tx, rx) = channel();
    let (p, t) = (path.clone(), tx.clone());
    let h = Handle::open(move || Session::open(&p, None), move |s| t.send(s.is_ok()).unwrap());
    assert!(rx.recv().unwrap());
    h.send(|s| {
        s.apply(highlight(0)).unwrap();
    });
    h.send(|_| panic!("a fault in one job (expected in this test)"));
    h.send(move |s| {
        s.save(None, SaveKind::Normal).unwrap();
        tx.send(s.snapshot(Changed::Nothing).modified).unwrap();
    });
    drop(h);
    assert!(!rx.recv().unwrap());
    assert_eq!(Document::open(&path).unwrap().annots(0).len(), 1);
}

#[test]
fn a_page_is_drawn() {
    let dir = tempfile::tempdir().unwrap();
    let s = Session::open(&file(dir.path()), None).ok().unwrap();
    let b = s.document().render(&documents_core::core::RenderRequest::page(0, 1.0), &CancelToken::new()).unwrap();
    assert!(b.data.as_chunks::<4>().0.iter().any(|p| p[0] < 100), "the text is dark");
}

/// On a disk that can share blocks (every Mac's), saving a note into a large file must not
/// rewrite the file.
#[cfg(target_os = "macos")]
#[test]
fn a_small_change_to_a_large_file_saves_quickly() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path());
    let mut s = Session::open(&path, None).ok().unwrap();
    let noise: Vec<u8> = (0..80u32 << 18).flat_map(|i| i.wrapping_mul(2654435761).to_le_bytes()).collect();
    let spec = documents_core::ops::edit::attachments::AttachmentSpec { name: "big.bin".into(), bytes: std::sync::Arc::new(noise), ..Default::default() };
    s.apply(Op::AddAttachment { spec }).unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    let mut s = Session::open(&path, None).ok().unwrap();
    s.apply(highlight(0)).unwrap();
    let t = std::time::Instant::now();
    s.save(None, SaveKind::Normal).unwrap();
    let took = t.elapsed();
    let len = std::fs::metadata(&path).unwrap().len();
    eprintln!("saved {} MB in {took:?}", len >> 20);
    assert!(len > 64 << 20);
    assert_eq!(Document::open(&path).unwrap().annots(0).len(), 1);
    assert!(took.as_millis() < 1000, "took {took:?}");
}
