//! Never damage a document: long random runs of edits, undo, saving and reopening, and saves cut
//! short by killing the program.

use axpdf_document::ops::edit::annots::{self, Markup, Shape, stamp};
use axpdf_document::ops::edit::{Anchor, Op, StampFont, StampSpec, blank_pdf};
use axpdf_document::{SaveKind, Session};
use std::path::Path;

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}

/// What a reader would see of each page: its words, its size as turned, its comments.
fn look(s: &mut Session) -> Vec<(String, [i32; 2], Vec<String>)> {
    let doc = s.document().clone();
    (0..doc.page_count())
        .map(|p| {
            let size = doc.page_size(p).unwrap();
            let words = doc.text_page(p).unwrap().chars.iter().map(|c| c.c).filter(|c| !c.is_whitespace()).collect();
            let notes = annots::list(s.editor().unwrap(), p).unwrap().iter().map(|a| format!("{} {:?}", a.subtype, a.markup.as_ref().and_then(|m| m.contents.clone()))).collect();
            (words, [size.w.round() as i32, size.h.round() as i32], notes)
        })
        .collect()
}

fn spec() -> StampSpec {
    StampSpec { font: StampFont::Helvetica, size: 20.0, color: [0.0; 3], opacity: 1.0, rotate: 0.0, anchor: Anchor::Center, margin: 20.0, offset: (0.0, 0.0), under: false, face: None, origin: None, invisible: false, letter_spacing: 0.0, ocg: None, artifact_subtype: None }
}

fn note(page: usize, words: String) -> Op {
    let (id, date) = stamp();
    Op::AddMarkup { page, markup: Markup { shape: Shape::Note([50.0, 50.0]), contents: Some(words), ..Default::default() }, id, date }
}

fn change(s: &mut Session, d: &mut Dice, n: usize) {
    let pages = s.document().page_count();
    let page = d.roll(pages);
    match d.roll(8) {
        0 => s.apply(Op::Rotate { pages: vec![page], degrees: 90, absolute: false }).map(drop),
        1 if pages > 1 => s.delete_pages(&[page]),
        2 => s.move_pages(&[page], d.roll(pages + 1)),
        3 if pages < 12 => s.apply(Op::InsertBlank { at: page, count: 1, size: [300.0, 400.0] }).map(drop),
        4 | 5 => s.apply(note(page, format!("note {n}"))).map(drop),
        6 => {
            let list = annots::list(s.editor().unwrap(), page).unwrap();
            if list.is_empty() { Ok(()) } else { s.apply(Op::DeleteAnnots { items: vec![(page, list[d.roll(list.len())].annot)] }).map(drop) }
        }
        // Several at once, one step to undo.
        _ => s.as_one(|s| {
            s.apply(Op::Stamp { items: vec![(page, format!("w{n}"))], spec: spec() })?;
            s.apply(note(page, format!("with w{n}"))).map(drop)
        }),
    }
    .unwrap_or_else(|e| panic!("change {n}: {}", e.message));
}

fn sequences(from: u64, count: u64) {
    let dir = tempfile::tempdir().unwrap();
    for seed in from..from + count {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let path = dir.path().join("a.pdf");
        let mut s = Session::from_bytes(blank_pdf(300.0, 400.0)).unwrap();
        s.apply(Op::InsertBlank { at: 1, count: 3, size: [300.0, 400.0] }).unwrap();
        s.save(Some(&path), SaveKind::Normal).unwrap();
        // Every state since the file was opened afresh, and where in them we are.
        let (mut past, mut at) = (vec![look(&mut s)], 0);
        // Where a save wrote the file whole. Undo goes on past it; what was done after it can't
        // then be redone.
        let mut walls: Vec<usize> = vec![];
        let can = |s: &Session| { let k = s.snapshot(axpdf_document::Changed::Nothing); (k.can_undo, k.can_redo) };
        for n in 0..10 {
            match d.roll(10) {
                0 | 1 if at > 0 && can(&s).0 => {
                    s.undo().unwrap();
                    while walls.last().is_some_and(|w| *w >= at) {
                        past.truncate(at + 1);
                        walls.pop();
                    }
                    at -= 1;
                }
                2 if at + 1 < past.len() => {
                    assert!(can(&s).1, "sequence {seed}, step {n}: nothing to redo");
                    s.redo().unwrap();
                    at += 1;
                }
                3 | 4 => {
                    let was = s.document().id();
                    s.save(None, if d.roll(4) == 0 { SaveKind::Compact } else { SaveKind::Normal }).unwrap();
                    let mut again = Session::open(&path, None).unwrap();
                    assert_eq!(look(&mut again), past[at], "sequence {seed}, step {n}: the saved file differs");
                    if s.document().id() != was {
                        past.truncate(at + 1);
                        walls.push(at);
                    }
                    if d.roll(2) == 0 || !s.snapshot(axpdf_document::Changed::Nothing).can_undo {
                        (s, past, at) = (again, vec![past.swap_remove(at)], 0);
                        walls.clear();
                    }
                }
                _ => {
                    let was = s.snapshot(axpdf_document::Changed::Nothing).revision;
                    change(&mut s, &mut d, n);
                    if s.snapshot(axpdf_document::Changed::Nothing).revision != was {
                        past.truncate(at + 1);
                        past.push(look(&mut s));
                        at += 1;
                    }
                }
            }
            assert_eq!(look(&mut s), past[at], "sequence {seed}, step {n}");
        }
    }
}

// A thousand, in parts that run side by side.
#[test]
fn random_runs_1() {
    sequences(1, 250);
}
#[test]
fn random_runs_2() {
    sequences(251, 250);
}
#[test]
fn random_runs_3() {
    sequences(501, 250);
}
#[test]
fn random_runs_4() {
    sequences(751, 250);
}

/// Not a test of its own: what `a_save_cut_short_leaves_a_whole_file` starts and kills.
#[test]
fn child_that_saves() {
    let Some(path) = std::env::var_os("AXPDF_SAVE_LOOP") else { return };
    let mut s = Session::open(Path::new(&path), None).unwrap();
    for n in 0.. {
        s.apply(note(0, format!("{n}"))).unwrap();
        let kind = if n % 3 == 0 { SaveKind::Compact } else { SaveKind::Normal };
        s.save(None, kind).unwrap();
    }
}

#[test]
fn a_save_cut_short_leaves_a_whole_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let mut s = Session::from_bytes(blank_pdf(300.0, 400.0)).unwrap();
    s.save(Some(&path), SaveKind::Normal).unwrap();
    let mut d = Dice(77);
    let mut notes = 0;
    for round in 0..40 {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_that_saves"])
            .env("AXPDF_SAVE_LOOP", &path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(60 + d.roll(140) as u64));
        child.kill().unwrap();
        child.wait().unwrap();
        let mut now = Session::open(&path, None).unwrap_or_else(|e| {
            let there: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|f| (f.file_name(), f.metadata().map(|m| m.len()).ok())).collect();
            panic!("round {round}: the file no longer opens: {e:?}; its folder holds {there:?}")
        });
        let n = look(&mut now)[0].2.len();
        assert!(n >= notes, "round {round}: saved notes were lost ({notes}, then {n})");
        notes = n;
    }
    assert!(notes > 0, "nothing was ever saved");
}

/// Windows marks files from the internet; a save must not wash that off.
#[cfg(windows)]
#[test]
fn a_save_keeps_the_mark_of_the_web() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let mut s = Session::from_bytes(blank_pdf(300.0, 400.0)).unwrap();
    s.save(Some(&path), SaveKind::Normal).unwrap();
    let zone = dir.path().join("a.pdf:Zone.Identifier");
    std::fs::write(&zone, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    for kind in [SaveKind::Normal, SaveKind::Compact] {
        s.apply(note(0, "kept".into())).unwrap();
        s.save(None, kind).unwrap();
        assert!(std::fs::read_to_string(&zone).unwrap().contains("ZoneId=3"));
    }
}

/// 1 KB whose picture asked for 2.7 GB and 7 seconds.
#[test]
fn a_damaged_scan_is_drawn_at_once() {
    let s = axpdf_document::Session::open(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/symbols-without-end.pdf")), None).ok().unwrap();
    let from = std::time::Instant::now();
    let _ = s.document().text_page(0);
    let _ = s.document().render(&axpdf_document::core::RenderRequest::page(0, 1.0), &Default::default());
    assert!(from.elapsed().as_secs() < 5, "{:?}", from.elapsed());
}
