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
    crate::settings::TEST_FILE.set(Some(dir.join("settings.json")));
    let n = files.len();
    let window = cx.update(|cx| {
        crate::field::bind(cx);
        crate::commands::bind(cx);
        open_window(cx, files, true)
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
        if !matches!(c, Cmd::Open | Cmd::SaveAs | Cmd::Close | Cmd::Quit | Cmd::Print | Cmd::NewWindow) {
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
    w.until("the tab closes", |m| m.tabs.len() == 1);
    assert_eq!(w.main.read_with(w.cx, |m, _| (m.tabs.len(), m.dialog.is_some())), (1, false));
}

impl Win<'_> {
    fn choose(&mut self, pages: &[usize]) {
        let pages = pages.iter().copied().collect();
        self.main.update(self.cx, |m, _| m.tab_mut().unwrap().chosen = pages);
    }
    fn press(&mut self, button: usize) {
        self.main.update_in(self.cx, |m, w, cx| m.press(button, w, cx));
        self.idle();
        self.main.read_with(self.cx, |m, _| assert!(m.dialog.as_ref().is_none_or(|d| d.wrong.is_none())));
    }
    fn words(&mut self) -> Vec<String> {
        self.main.read_with(self.cx, |m, _| {
            let d = m.doc().unwrap();
            (0..d.page_count()).map(|p| d.text_page(p).unwrap().chars.iter().map(|c| c.c).collect::<String>().trim().to_string()).collect()
        })
    }
    fn no_complaint(&mut self) {
        self.main.read_with(self.cx, |m, _| assert!(m.toast.as_ref().is_none_or(|t| !t.1), "{:?}", m.toast));
    }
}

#[gpui::test]
fn pages_are_organised(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha", "bravo", "charlie", "delta"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.run(Cmd::Organise);
    w.choose(&[1, 2]);
    w.run(Cmd::DeletePages);
    assert_eq!(w.words(), ["alpha", "delta"]);
    w.run(Cmd::Undo);
    assert_eq!(w.words(), ["alpha", "bravo", "charlie", "delta"]);
    w.choose(&[0]);
    w.run(Cmd::InsertBlank);
    assert_eq!(w.words(), ["alpha", "", "bravo", "charlie", "delta"]);
    w.choose(&[0]);
    w.run(Cmd::RotateRight);
    w.main.read_with(w.cx, |m, _| assert!(m.tab().unwrap().layout.sizes()[0].w > 800.0));
    w.choose(&[0, 1, 2, 3, 4]);
    w.run(Cmd::DeletePages);
    assert_eq!(w.words().len(), 5, "never the last page");
    w.main.update(w.cx, |m, _| m.toast = None);
    w.run(Cmd::Organise);
    for c in [Cmd::PageNumbers, Cmd::Watermark, Cmd::PaperSize] {
        w.run(c);
        w.press(0);
        w.no_complaint();
    }
    let words = w.words();
    assert!(words[4].contains('5') && words[4].contains("CONFIDENTIAL"), "{words:?}");
    w.run(Cmd::HeaderFooter);
    w.main.update_in(w.cx, |m, win, cx| {
        let d = m.dialog.as_ref().unwrap();
        let crate::dialog::Row::Text(_, f) = &d.rows[1] else { panic!("the first place") };
        f.clone().update(cx, |f, cx| f.set("{page} of {pages} in {file}", cx));
        m.press(0, win, cx);
    });
    w.idle();
    assert!(w.words()[1].contains("2 of 5 in a.pdf"), "{:?}", w.words());
}

#[gpui::test]
fn bookmarks_and_stamps(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha", "bravo"]);
    let mut w = open(cx, dir.path(), vec![path]);
    let marks = |w: &mut Win, want: usize| w.until("the bookmarks are read", move |m| m.tab().unwrap().outline.as_ref().is_some_and(|o| o.len() == want));
    marks(&mut w, 0);
    w.run(Cmd::Show(Panel::Bookmarks));
    for n in 1..=2 {
        w.run(Cmd::AddBookmark);
        w.press(0);
        marks(&mut w, n);
    }
    w.main.update(w.cx, |m, _| m.tab_mut().unwrap().mark = Some(1));
    w.run(Cmd::IndentBookmark);
    marks(&mut w, 1);
    w.main.update(w.cx, |m, _| m.tab_mut().unwrap().mark = Some(0));
    w.run(Cmd::DeleteBookmark);
    w.run(Cmd::ChooseStamp);
    w.press(0);
    w.main.read_with(w.cx, |m, _| assert_eq!(m.tool, Tool::Stamp));
    let at = w.at(0, 300.0, 200.0);
    w.drag(at, at);
    assert_eq!(w.comments(0), ["Stamp"]);
    w.no_complaint();
}

#[gpui::test]
fn comments_are_answered_and_judged(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.run(Cmd::Use(Tool::Note));
    let at = w.at(0, 300.0, 300.0);
    w.drag(at, at);
    w.cx.simulate_input("why?");
    w.main.update_in(w.cx, |m, win, cx| m.keep_card(win, cx));
    w.idle();
    w.facts(0);
    w.main.update_in(w.cx, |m, win, cx| {
        let a = m.doc().unwrap().annots(0)[0].clone();
        m.pick_index(0, a, cx);
        m.reply(0, 0, win, cx);
    });
    w.cx.simulate_input("because");
    w.main.update_in(w.cx, |m, win, cx| m.keep_card(win, cx));
    w.idle();
    w.main.update(w.cx, |m, cx| m.set_status(0, 0, axpdf_document::core::measure::AnnotStatus::Accepted, cx));
    w.idle();
    w.run(Cmd::Show(Panel::Comments));
    w.until("the list is read", |m| m.tab().unwrap().comments.is_some());
    w.main.read_with(w.cx, |m, _| {
        let l = m.tab().unwrap().comments.clone().unwrap();
        assert_eq!((l.len(), l[0].status.as_deref(), l[1].reply, l[1].annot.contents.as_deref()), (2, Some("Accepted"), true, Some("because")));
    });
    w.main.update(w.cx, |m, cx| m.arrange_comments(1, 1, cx));
    w.until("the open ones are listed", |m| m.tab().unwrap().comments.as_ref().is_some_and(|l| l.is_empty()));
}

#[gpui::test]
fn a_crash_loses_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha", "bravo"]);
    // (What could be put back: not a file still being written.)
    let kept = || axpdf_document::recovery::left(&dir.path().join("recovery"), |_| false).len();
    let mut w = open(cx, dir.path(), vec![path.clone()]);
    w.choose(&[0]);
    w.run(Cmd::DeletePages);
    w.until("the change is kept", |_| kept() > 0);
    // Gone without a word, as in a crash.
    let mut again = w.cx.cx.clone();
    let mut w = open(&mut again, dir.path(), vec![path]);
    w.main.read_with(w.cx, |m, _| assert!(m.dialog.is_some(), "it offers what was left"));
    w.press(0);
    assert_eq!(w.words(), ["bravo"]);
    assert!(w.main.read_with(w.cx, |m, _| m.tabs.len() == 1 && m.tab().unwrap().snap.as_ref().unwrap().modified));
    w.run(Cmd::Save);
    assert_eq!(kept(), 0, "nothing left once saved");
}

#[gpui::test]
fn two_documents_side_by_side(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let files = vec![file(dir.path(), "a.pdf", &["alpha", "bravo"]), file(dir.path(), "b.pdf", &["alpha alpha"])];
    let mut w = open(cx, dir.path(), files);
    w.run(Cmd::SplitView);
    w.main.update(w.cx, |m, _| m.settings.find_all = true);
    w.run(Cmd::Find);
    w.cx.simulate_input("alpha");
    w.until("both are searched", |m| m.tabs.iter().map(|t| t.find.count).collect::<Vec<_>>() == [1, 2]);
    w.run(Cmd::Escape);
    let (a, b) = w.main.read_with(w.cx, |m, _| (m.tabs[0].id, m.tabs[1].id));
    w.main.update_in(w.cx, |m, win, cx| m.pages_to_tab(a, vec![1], b, win, cx));
    w.until("the page arrives", |m| m.tabs[1].layout.pages() == 2);
    assert_eq!(w.words(), ["alpha alpha", "bravo"]);
    w.no_complaint();
}

fn page_words(w: &Win) -> String {
    w.main.read_with(w.cx, |m, _| { let t = m.doc().unwrap().text_page(0).unwrap(); t.text_range(0..t.chars.len()) })
}
fn click(w: &mut Win, at: Point<Pixels>) {
    w.cx.simulate_click(at, Modifiers::default());
    w.idle();
}
fn parts(w: &mut Win) {
    w.until("the page's parts are read", |m| m.tab().is_some_and(|t| t.busy.is_none() && t.content.parts.contains_key(&0)));
}

#[gpui::test]
fn text_is_changed_where_it_stands(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let f = file(dir.path(), "a.pdf", &["Hello there"]);
    let mut w = open(cx, dir.path(), vec![f.clone()]);
    w.run(Cmd::Use(Tool::Edit));
    parts(&mut w);
    let on = w.at(0, 100.0, 86.0);
    click(&mut w, on);
    assert!(w.main.read_with(w.cx, |m, _| m.typing.is_none() && m.held().len() == 1), "the first click chooses");
    click(&mut w, on);
    assert!(w.main.read_with(w.cx, |m, _| m.typing.is_some()), "the second starts typing");
    w.cx.simulate_input(" world");
    // Saving keeps what is being typed.
    w.run(Cmd::Save);
    w.until("it is saved", |m| m.tab().is_some_and(|t| t.busy.is_none() && !t.snap.as_ref().unwrap().modified));
    assert_eq!(page_words(&w).trim(), "Hello there world");
    let again = Session::open(&f, None).ok().unwrap();
    assert!(again.document().text_page(0).unwrap().chars.len() > 14);
    w.run(Cmd::Undo);
    assert_eq!(page_words(&w).trim(), "Hello there");
}

#[gpui::test]
fn text_is_moved_deleted_and_added(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let f = file(dir.path(), "a.pdf", &["Hello there"]);
    let mut w = open(cx, dir.path(), vec![f]);
    w.run(Cmd::Use(Tool::Edit));
    parts(&mut w);
    let place = |w: &Win| w.main.read_with(w.cx, |m, _| m.tab().unwrap().content.parts[&0].text[0].rect);
    let before = place(&w);
    let (a, b) = (w.at(0, 100.0, 86.0), w.at(0, 150.0, 186.0));
    w.drag(a, b);
    parts(&mut w);
    let after = place(&w);
    assert!((after[0] - before[0] - 50.0).abs() < 1.5 && (after[1] - before[1] - 100.0).abs() < 1.5, "{before:?} {after:?}");
    assert_eq!(w.main.read_with(w.cx, |m, _| m.held().len()), 1, "it stays chosen");
    w.run(Cmd::Bold);
    parts(&mut w);
    assert!(w.main.read_with(w.cx, |m, _| m.look_is(Cmd::Bold)));
    w.run(Cmd::Delete);
    assert_eq!(page_words(&w).trim(), "");
    w.run(Cmd::Use(Tool::AddText));
    let at = w.at(0, 80.0, 300.0);
    click(&mut w, at);
    w.cx.simulate_input("New words");
    w.run(Cmd::Escape);
    assert_eq!(page_words(&w).trim(), "New words");
    assert_eq!(w.main.read_with(w.cx, |m, _| m.tool), Tool::AddText);
}

#[gpui::test]
fn every_match_is_replaced_and_undone_together(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let f = file(dir.path(), "a.pdf", &["one two one"]);
    let mut w = open(cx, dir.path(), vec![f]);
    w.run(Cmd::Replace);
    w.main.update(w.cx, |m, cx| { m.find_field.clone().update(cx, |f, cx| f.set("one", cx)); m.replace_field.clone().update(cx, |f, cx| f.set("six", cx)); m.search(cx) });
    w.until("both are found", |m| m.tab().unwrap().find.count == 2 && !m.tab().unwrap().find.running);
    w.main.update(w.cx, |m, cx| m.replace_hits(true, cx));
    w.idle();
    assert_eq!(page_words(&w).trim(), "six two six");
    w.until("the list is searched again", |m| !m.tab().unwrap().find.running && m.tab().unwrap().find.count == 0);
    w.run(Cmd::Undo);
    assert_eq!(page_words(&w).trim(), "one two one");
}
