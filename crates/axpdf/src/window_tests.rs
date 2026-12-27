//! The window itself, drawn off screen: opening, drawing, every command, typing and commenting.

use crate::app::{Main, State, open_window};
use crate::commands::{Cmd, KEYS, Panel, Run, Tool};
use crate::layout::Spread;
use axpdf_document::ops::edit::fonts::{FontSpec, StandardFont};
use axpdf_document::ops::edit::{Align, Op, TextBox};
use axpdf_document::{SaveKind, Session};
use core::prelude::v1::test;
use gpui::*;
use std::path::{Path, PathBuf};

fn file(dir: &Path, name: &str, pages: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let mut s = Session::from_bytes(axpdf_document::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    if pages.len() > 1 {
        s.apply(Op::InsertBlank { at: 1, count: pages.len() - 1, size: [595.0, 842.0] }).unwrap();
    }
    for (page, w) in pages.iter().enumerate() {
        let item = TextBox { text: (*w).into(), rect: [72.0, 72.0, 500.0, 120.0], font: FontSpec::Standard(StandardFont::Helvetica), size: 24.0, line_height: 0.0, letter_spacing: 0.0, color: [0.0; 3], opacity: 1.0, align: Align::Left, rotate_deg: 0.0, under: false, ocg: None, invisible: false };
        s.apply(Op::AddText { page, item }).unwrap();
    }
    s.save(Some(&path), SaveKind::Normal).unwrap();
    path
}

struct Win<'a> {
    main: Entity<Main>,
    cx: &'a mut VisualTestContext,
}

impl Win<'_> {
    /// Let threads and tasks finish until `done` says so.
    fn until(&mut self, what: &str, done: impl Fn(&Main) -> bool) {
        for _ in 0..600 {
            self.cx.run_until_parked();
            self.cx.refresh().unwrap();
            if self.main.read_with(self.cx, |m, _| done(m)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("never happened: {what}");
    }
    fn run(&mut self, c: Cmd) {
        self.cx.dispatch_action(Run(c));
        self.idle();
    }
    fn idle(&mut self) {
        self.until("the work ends", |m| m.tabs.iter().all(|t| t.busy.is_none() && !matches!(t.state, State::Opening)));
    }
    /// Where a point of a page is in the window.
    fn at(&self, page: usize, x: f64, y: f64) -> Point<Pixels> {
        self.main.read_with(self.cx, |m, _| {
            let (t, v) = (m.tab().unwrap(), m.view_size());
            let r = t.layout.place(page, t.zoom, t.wide(v.0));
            m.view.origin + point(px((r.x + x * t.zoom - t.x) as f32), px((r.y + y * t.zoom - t.y) as f32))
        })
    }
    fn drag(&mut self, a: Point<Pixels>, b: Point<Pixels>) {
        self.cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_move(a + (b - a) * 0.5, MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
        self.idle();
    }
    fn facts(&mut self, page: usize) {
        self.until("the page's text is read", move |m| m.tab().is_some_and(|t| t.facts.contains_key(&page)));
    }
    fn comments(&self, page: usize) -> Vec<String> {
        self.main.read_with(self.cx, |m, _| m.doc().unwrap().annots(page).iter().map(|a| a.subtype.clone()).collect())
    }
}

fn open<'a>(cx: &'a mut TestAppContext, dir: &Path, files: Vec<PathBuf>) -> Win<'a> {
    // The document threads are real ones.
    cx.executor().allow_parking();
    // SAFETY: every test sets the same kind of value, before the window reads it.
    unsafe { std::env::set_var("AXPDF_SETTINGS", dir.join("settings.json")) };
    let n = files.len();
    let window = cx.update(|cx| {
        crate::field::bind(cx);
        crate::commands::bind(cx);
        open_window(cx, files)
    });
    let window = cx.foreground_executor().block_test(window).unwrap();
    let main = window.root(cx).unwrap();
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let mut w = Win { main, cx };
    w.until("the files open", move |m| m.tabs.len() == n && m.tabs.iter().all(|t| matches!(t.state, State::Ready)));
    w
}

#[gpui::test]
fn a_document_opens_and_every_command_runs(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha", "bravo", "charlie"]);
    let mut w = open(cx, dir.path(), vec![path]);
    for (_, c) in KEYS {
        if !matches!(c, Cmd::Open | Cmd::SaveAs | Cmd::Close | Cmd::Quit | Cmd::Print) {
            w.run(*c);
            w.run(Cmd::Escape);
        }
    }
    for p in [Panel::Pages, Panel::Bookmarks, Panel::Comments, Panel::Layers, Panel::Attachments] {
        w.run(Cmd::Show(p));
    }
    for s in [Spread::Two, Spread::Book, Spread::One] {
        w.run(Cmd::Spread(s));
    }
    w.run(Cmd::Last);
    assert_eq!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().page()), 2);
    w.run(Cmd::Back);
    assert_eq!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().page()), 0);
}

#[gpui::test]
fn searching_finds_and_steps(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha", "bravo alpha", "charlie"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" });
    w.cx.simulate_input("alpha");
    w.until("both are found", |m| m.tab().unwrap().find.count == 2 && !m.tab().unwrap().find.running);
    assert_eq!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().find.now), Some((0, 0)));
    w.cx.simulate_keystrokes("enter");
    assert_eq!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().find.now), Some((1, 0)));
    w.cx.simulate_keystrokes("escape");
    assert!(!w.main.read_with(w.cx, |m, _| m.tab().unwrap().find.open));
}

#[gpui::test]
fn text_is_selected_marked_and_the_mark_deleted(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha beta gamma"]);
    let mut w = open(cx, dir.path(), vec![path.clone()]);
    w.facts(0);
    let (a, b) = (w.at(0, 74.0, 88.0), w.at(0, 400.0, 88.0));
    w.drag(a, b);
    assert!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().sel.is_some()));
    w.run(Cmd::Copy);
    w.until("the text is copied", |m| m.toast.is_some());
    assert_eq!(w.cx.read_from_clipboard().and_then(|c| c.text()).unwrap().trim(), "alpha beta gamma");
    w.run(Cmd::Use(Tool::Highlight));
    assert_eq!(w.comments(0), ["Highlight"]);
    w.run(Cmd::Undo);
    assert!(w.comments(0).is_empty());
    w.run(Cmd::Redo);
    w.run(Cmd::Use(Tool::Select));
    w.facts(0);
    let on = w.at(0, 90.0, 88.0);
    w.cx.simulate_click(on, Modifiers::default());
    w.run(Cmd::Delete);
    assert!(w.comments(0).is_empty());
}

#[gpui::test]
fn shapes_notes_and_boxes_are_drawn_and_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha"]);
    let mut w = open(cx, dir.path(), vec![path.clone()]);
    for (i, t) in [Tool::Ink, Tool::Line, Tool::Arrow, Tool::Rect, Tool::Ellipse].into_iter().enumerate() {
        w.run(Cmd::Use(t));
        let y = 160.0 + 30.0 * i as f64;
        let (a, b) = (w.at(0, 100.0, y), w.at(0, 200.0, y + 20.0));
        w.drag(a, b);
    }
    w.run(Cmd::Use(Tool::Note));
    let at = w.at(0, 300.0, 200.0);
    w.cx.simulate_click(at, Modifiers::default());
    w.cx.simulate_input("check this");
    w.main.clone().update_in(w.cx, |m, window, cx| m.keep_card(window, cx));
    w.idle();
    assert_eq!(w.comments(0), ["Ink", "Line", "Line", "Square", "Circle", "Text"]);
    w.run(Cmd::Save);
    let d = axpdf_document::core::Document::open(&path).unwrap();
    assert_eq!(d.annots(0).len(), 6);
    assert_eq!(d.annots(0)[5].contents.as_deref(), Some("check this"));
}

#[gpui::test]
fn closing_with_changes_asks_first(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = vec![file(dir.path(), "a.pdf", &["alpha"]), file(dir.path(), "b.pdf", &["bravo"])];
    let mut w = open(cx, dir.path(), files);
    w.run(Cmd::Use(Tool::Rect));
    let (a, b) = (w.at(0, 100.0, 200.0), w.at(0, 200.0, 260.0));
    w.drag(a, b);
    w.run(Cmd::Close);
    assert_eq!(w.main.read_with(w.cx, |m, _| (m.tabs.len(), m.dialog.is_some())), (2, true));
    // Don't Save.
    w.cx.dispatch_action(crate::dialog::Press(2));
    w.idle();
    assert_eq!(w.main.read_with(w.cx, |m, _| (m.tabs.len(), m.dialog.is_some())), (1, false));
}
