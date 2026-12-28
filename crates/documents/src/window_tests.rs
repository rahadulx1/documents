//! The window itself, drawn off screen: opening, drawing, every command, typing and commenting.

use crate::app::{Main, State, open_window};
use crate::commands::{Cmd, KEYS, Panel, Run, Tool};
use crate::layout::Spread;
use documents_core::ops::edit::fonts::{FontSpec, StandardFont};
use documents_core::ops::edit::{Align, Op, TextBox};
use documents_core::{SaveKind, Session};
use core::prelude::v1::test;
use gpui::*;
use std::path::{Path, PathBuf};

fn file(dir: &Path, name: &str, pages: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let mut s = Session::from_bytes(documents_core::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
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
        self.within(600, what, done);
    }
    fn within(&mut self, tries: usize, what: &str, done: impl Fn(&Main) -> bool) {
        for _ in 0..tries {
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
        self.until("the work ends", |m| m.task.is_none() && m.tabs.iter().all(|t| t.busy.is_none() && !matches!(t.state, State::Opening)));
    }
    /// Where a point of a page is in the window.
    fn at(&self, page: usize, x: f64, y: f64) -> Point<Pixels> {
        self.main.read_with(self.cx, |m, _| {
            let (t, v) = (m.tab().unwrap(), m.view_size());
            let r = t.layout.place(page, t.zoom, t.wide(v.0));
            let [x, y, ..] = t.layout.on(page, [x, y, x, y]);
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
    /// Press and let go of a key, as pressing a button with the keyboard takes.
    fn tap(&mut self, key: &'static str) {
        self.cx.simulate_keystrokes(key);
        self.cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() });
        self.idle();
    }
    fn at_page(&mut self) -> bool {
        let f = self.main.read_with(self.cx, |m, _| m.focus.clone());
        self.cx.update(|w, _| f.is_focused(w))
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
    // From a known page: whether the layouts above were each drawn decides where they end.
    w.run(Cmd::First);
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

/// Reading works on pages shown turned, on the page's own places, and the document stays as it is.
#[gpui::test]
fn a_turned_view_reads_like_a_straight_one(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha beta gamma", "bravo", "charlie"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.run(Cmd::FitPage);
    for turn in [1, 2, 3] {
        w.run(Cmd::ViewRight);
        w.facts(0);
        assert_eq!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().layout.turn()), turn);
        for (x, y) in [(74.0, 88.0), (500.0, 60.0)] {
            let (page, p) = { let at = w.at(0, x, y); w.main.read_with(w.cx, |m, _| m.page_point(at)).unwrap() };
            assert!(page == 0 && (p.x as f64 - x).abs() < 1.0 && (p.y as f64 - y).abs() < 1.0, "{turn}: {p:?}");
        }
        let (a, b) = (w.at(0, 74.0, 88.0), w.at(0, 400.0, 88.0));
        w.drag(a, b);
        w.main.update(w.cx, |m, _| m.toast = None);
        w.run(Cmd::Copy);
        w.until("the text is copied", |m| m.toast.is_some());
        assert_eq!(w.cx.read_from_clipboard().and_then(|c| c.text()).unwrap().trim(), "alpha beta gamma", "{turn}");
        w.run(Cmd::Use(Tool::Highlight));
        assert_eq!(w.comments(0), ["Highlight"], "{turn}");
        w.run(Cmd::Undo);
        w.run(Cmd::Use(Tool::Select));
    }
    w.run(Cmd::Last);
    assert_eq!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().page()), 2);
    w.run(Cmd::First);
    // Drawing puts the page the right way up.
    w.run(Cmd::Use(Tool::Rect));
    w.idle();
    assert_eq!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().layout.turn()), 0);
    // And turning the view again puts the tool down.
    w.run(Cmd::ViewLeft);
    assert_eq!(w.main.read_with(w.cx, |m, _| (m.tab().unwrap().layout.turn(), m.tool, m.tab().unwrap().snap.as_ref().unwrap().modified)), (3, Tool::Select, false));
}

#[gpui::test]
fn a_part_of_a_page_is_copied_as_a_picture(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha beta gamma"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.run(Cmd::Use(Tool::Snapshot));
    let (a, b) = (w.at(0, 72.0, 72.0), w.at(0, 216.0, 108.0));
    w.drag(a, b);
    w.until("it is copied", |m| m.toast.is_some());
    let Some(ClipboardEntry::Image(i)) = w.cx.read_from_clipboard().and_then(|c| c.entries().first().cloned()) else { panic!("no picture") };
    let i = image::load_from_memory(&i.bytes).unwrap().to_luma8();
    // Two inches by half an inch, at 200 dots to the inch.
    assert!(i.width().abs_diff(400) < 6 && i.height().abs_diff(100) < 6, "{:?}", i.dimensions());
    assert!(i.pixels().any(|p| p.0[0] < 80) && i.pixels().any(|p| p.0[0] > 250));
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
    let d = documents_core::core::Document::open(&path).unwrap();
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
    w.main.update(w.cx, |m, cx| m.set_status(0, 0, documents_core::core::measure::AnnotStatus::Accepted, cx));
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
    let kept = || documents_core::recovery::left(&dir.path().join("recovery"), |_| false).len();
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

/// The same with a password, asked for again when the changes are brought back.
#[gpui::test]
fn a_crash_loses_nothing_of_a_protected_document(cx: &mut TestAppContext) {
    use documents_core::ops::edit::EncryptOptions;
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha", "bravo"]);
    let mut s = Session::open(&path, None).ok().unwrap();
    s.apply(Op::Rotate { pages: vec![0], degrees: 90, absolute: false }).unwrap();
    let o = EncryptOptions { user_password: "open".into(), owner_password: "change".into(), print: true, print_high_quality: true, modify: true, copy: true, annotate: true, fill_forms: true, accessibility: true, assemble: true, encrypt_metadata: true };
    s.save(None, SaveKind::Encrypt(o)).unwrap();
    let mut s = Session::open(&path, Some("open")).ok().unwrap();
    s.apply(Op::InsertBlank { at: 2, count: 1, size: [200.0, 200.0] }).unwrap();
    let keep = dir.path().join("recovery");
    s.keep_recovery(&keep).unwrap();
    drop(s);
    // (This run made them, so only one that takes itself for ended offers them.)
    let left = std::sync::Arc::new(documents_core::recovery::left(&keep, |_| false));
    let other = file(dir.path(), "b.pdf", &["other"]);
    let mut w = open(cx, dir.path(), vec![other]);
    w.main.update_in(w.cx, |m, w, cx| { m.close_dialog(w, cx); m.bring_back(left, 0, None, w, cx) });
    for word in ["no", "open"] {
        w.until("it asks", |m| m.dialog.is_some());
        w.answer(0, word);
        w.press(0);
    }
    w.until("it is back", |m| m.tabs.len() == 2 && m.tab().is_some_and(|t| t.snap.as_ref().is_some_and(|s| s.modified && s.doc.page_count() == 3)));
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
fn bangla_is_typed_found_and_replaced(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let f = file(dir.path(), "a.pdf", &["আমি বাংলায় গান গাই"]);
    let mut w = open(cx, dir.path(), vec![f.clone()]);
    w.run(Cmd::Use(Tool::Edit));
    parts(&mut w);
    let on = w.at(0, 100.0, 90.0);
    click(&mut w, on);
    click(&mut w, on);
    assert!(w.main.read_with(w.cx, |m, _| m.typing.is_some()));
    w.cx.simulate_input(" বন্ধুর ক্ষি");
    // One sign at a time, not the whole joined letter.
    w.cx.simulate_keystrokes("backspace");
    w.cx.simulate_input("ীর");
    w.run(Cmd::Save);
    w.until("it is saved", |m| m.tab().is_some_and(|t| t.busy.is_none() && !t.snap.as_ref().unwrap().modified));
    assert_eq!(page_words(&w).trim(), "আমি বাংলায় গান গাই বন্ধুর ক্ষীর");
    w.run(Cmd::Escape);
    w.run(Cmd::Replace);
    w.main.update(w.cx, |m, cx| { m.find_field.clone().update(cx, |f, cx| f.set("গান", cx)); m.replace_field.clone().update(cx, |f, cx| f.set("কবিতা", cx)); m.search(cx) });
    w.until("it is found", |m| m.tab().unwrap().find.count == 1 && !m.tab().unwrap().find.running);
    w.main.update(w.cx, |m, cx| m.replace_hits(true, cx));
    w.idle();
    assert_eq!(page_words(&w).trim(), "আমি বাংলায় কবিতা গাই বন্ধুর ক্ষীর");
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

pub fn form_file(dir: &Path) -> PathBuf {
    use documents_core::ops::edit::form_author::{ChoiceOption, FieldKindSpec, FieldSpec};
    let path = file(dir, "form.pdf", &["A form", "More"]);
    let mut s = Session::open(&path, None).ok().unwrap();
    let f = |name: &str, page: usize, y: f64, h: f64, kind: FieldKindSpec| FieldSpec { name: name.into(), label: None, page, rect: [100.0, y, 300.0, y + h], kind, read_only: false, required: name == "name", hidden: false, no_export: false, look: Default::default() };
    let text = |multiline: bool| FieldKindSpec::Text { multiline, password: false, comb: false, max_len: Some(12).filter(|_| !multiline), default: None };
    let o = |e: &str, d: &str| ChoiceOption { export: e.into(), display: Some(d.into()) };
    s.apply(Op::AddFields { specs: vec![
        f("name", 0, 150.0, 20.0, text(false)), f("agree", 0, 190.0, 16.0, FieldKindSpec::Check { on_state: "Yes".into(), checked: false, style: Default::default() }),
        f("land", 0, 230.0, 20.0, FieldKindSpec::Combo { options: vec![o("no", "Norway"), o("se", "Sweden")], editable: false, selected: None }),
        f("notes", 1, 150.0, 60.0, text(true)),
    ] }).unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    path
}

impl Win<'_> {
    fn click(&mut self, p: Point<Pixels>) {
        self.cx.simulate_mouse_down(p, MouseButton::Left, Modifiers::default());
        self.cx.simulate_mouse_up(p, MouseButton::Left, Modifiers::default());
        self.idle();
    }
    fn value(&self, name: &str) -> String {
        self.main.read_with(self.cx, |m, _| m.tab().unwrap().form.fields.as_ref().unwrap().iter().find(|f| f.name == name).map_or("no such field".into(), |f| documents_core::forms::text_of(&f.value)))
    }
    /// Fill in the dialog's `n`th text row.
    fn answer(&mut self, n: usize, text: &str) {
        self.main.update(self.cx, |m, cx| {
            let f = m.dialog.as_ref().expect("a dialog").rows.iter().filter_map(|r| if let crate::dialog::Row::Text(_, f) = r { Some(f.clone()) } else { None }).nth(n).unwrap();
            f.update(cx, |f, cx| f.set(text, cx));
        });
    }
    fn first(&self) -> String {
        self.main.read_with(self.cx, |m, _| { let t = m.doc().unwrap().text_page(0).unwrap(); t.text_range(0..t.chars.len()) })
    }
}

#[gpui::test]
fn a_form_is_filled_in_with_the_mouse_and_the_keyboard(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = form_file(dir.path());
    let mut w = open(cx, dir.path(), vec![path.clone()]);
    w.until("the form is read", |m| m.tab().is_some_and(|t| t.form.fields.is_some()));
    let at = w.at(0, 150.0, 160.0);
    w.click(at);
    assert!(w.main.read_with(w.cx, |m, _| m.filling.is_some()), "typing in it");
    w.cx.simulate_input("Ann Examples of Oslo");
    w.cx.simulate_keystrokes("tab");
    w.idle();
    w.until("the name is in, as long as it may be", |m| m.tab().unwrap().form.fields.as_ref().unwrap()[0].value == documents_core::ops::edit::forms::Value::Text("Ann Examples".into()));
    w.cx.simulate_keystrokes("space");
    w.idle();
    // To the last choice and up from it, or down from the first: the same one of three.
    w.cx.simulate_keystrokes("tab space home down enter");
    w.idle();
    w.cx.simulate_keystrokes("tab");
    w.cx.simulate_input("On another page");
    // Saving keeps what is still being typed.
    w.run(Cmd::Save);
    w.until("the form is read again", |m| m.tab().unwrap().form.fields.as_ref().unwrap().iter().any(|f| documents_core::forms::text_of(&f.value) == "On another page"));
    assert_eq!((w.value("agree").as_str(), w.value("land").as_str()), ("Yes", "se"));
    let mut s = Session::open(&path, None).ok().unwrap();
    assert_eq!(s.fields().unwrap().iter().map(|f| documents_core::forms::text_of(&f.value)).collect::<Vec<_>>(), ["Ann Examples", "Yes", "se", "On another page"]);
}

#[gpui::test]
fn fields_are_drawn_named_moved_and_deleted(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = form_file(dir.path());
    let mut w = open(cx, dir.path(), vec![path]);
    w.facts(0);
    w.run(Cmd::FitPage);
    w.run(Cmd::Use(Tool::NewField(crate::forms::NewField::Combo)));
    let (a, b) = (w.at(0, 100.0, 400.0), w.at(0, 260.0, 420.0));
    w.drag(a, b);
    w.until("the form is read", |m| m.tab().unwrap().form.fields.is_some());
    w.answer(0, "name");
    w.cx.dispatch_action(crate::dialog::Press(0));
    assert!(w.main.read_with(w.cx, |m, _| m.dialog.as_ref().unwrap().wrong.is_some()), "that name is taken");
    w.answer(0, "colour");
    w.answer(2, "Red\nGreen");
    w.press(0);
    let named = |m: &Main, n: &str| m.tab().unwrap().form.fields.as_ref().and_then(|f| f.iter().find(|f| f.name == n).map(|f| f.widgets[0].rect));
    w.until("it's there, and held", move |m| named(m, "colour").is_some() && m.held().len() == 1);
    let (a, b) = (w.at(0, 180.0, 410.0), w.at(0, 200.0, 460.0));
    w.drag(a, b);
    w.until("it moved", move |m| named(m, "colour").is_some_and(|r| (r[0] - 120.0).abs() < 1.5 && (r[1] - 450.0).abs() < 1.5) && m.held().len() == 1);
    w.run(Cmd::DuplicateField);
    w.until("there are two", move |m| named(m, "colour 2").is_some() && m.held().len() == 1);
    w.run(Cmd::Delete);
    w.until("there is one", move |m| named(m, "colour 2").is_none() && named(m, "colour").is_some());
    w.run(Cmd::FlattenForm);
    w.until("none are left", |m| m.tab().unwrap().form.fields.as_ref().is_some_and(|f| f.is_empty()));
}

#[gpui::test]
fn a_new_field_cannot_have_the_name_of_one_pages_away(cx: &mut TestAppContext) {
    use documents_core::ops::edit::form_author::{FieldKindSpec, FieldSpec};
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "far.pdf", &["One", "Two", "Three", "Four", "Five", "Six"]);
    let mut s = Session::open(&path, None).ok().unwrap();
    let kind = FieldKindSpec::Text { multiline: false, password: false, comb: false, max_len: None, default: None };
    s.apply(Op::AddFields { specs: vec![FieldSpec { name: "far".into(), label: None, page: 5, rect: [100.0, 150.0, 300.0, 170.0], kind, read_only: false, required: false, hidden: false, no_export: false, look: Default::default() }] }).unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    let mut w = open(cx, dir.path(), vec![path]);
    w.facts(0);
    w.run(Cmd::FitPage);
    assert!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().form.fields.is_none()), "nothing asked for the fields yet");
    w.run(Cmd::Use(Tool::NewField(crate::forms::NewField::Text)));
    w.until("the form is read", |m| m.tab().unwrap().form.fields.is_some());
    let (a, b) = (w.at(0, 100.0, 400.0), w.at(0, 260.0, 420.0));
    w.drag(a, b);
    w.answer(0, "far");
    w.cx.dispatch_action(crate::dialog::Press(0));
    assert!(w.main.read_with(w.cx, |m, _| m.dialog.as_ref().unwrap().wrong.is_some()), "that name is taken");
}

#[gpui::test]
fn marks_are_redacted_only_when_applied(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha secret bravo", "charlie"]);
    let mut w = open(cx, dir.path(), vec![path.clone()]);
    w.facts(0);
    w.run(Cmd::RedactFind);
    w.answer(0, "SECRET");
    w.press(0);
    w.until("it's marked", |m| m.tab().unwrap().marks.len() == 1);
    assert!(w.first().contains("secret"));
    // A click takes a mark away, a drag across the page makes one.
    w.run(Cmd::Use(Tool::Redact));
    let r = w.main.read_with(w.cx, |m, _| m.tab().unwrap().marks[0].1);
    let p = w.at(0, (r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
    w.click(p);
    assert!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().marks.is_empty()));
    let (a, b) = (w.at(0, r[0] - 1.0, r[1] - 12.0), w.at(0, r[2] + 1.0, r[3] + 4.0));
    w.drag(a, b);
    assert_eq!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().marks.len()), 1);
    w.run(Cmd::RedactApply);
    w.press(0);
    assert!(!w.first().contains("secret") && w.first().contains("alpha") && w.first().contains("bravo"), "{}", w.first());
    w.run(Cmd::Undo);
    assert!(w.first().contains("secret"));
    w.run(Cmd::Redo);
    w.run(Cmd::Save);
    let s = Session::open(&path, None).ok().unwrap();
    let t = s.document().text_page(0).unwrap();
    assert!(!t.text_range(0..t.chars.len()).contains("secret"));
}

#[gpui::test]
fn what_an_author_forbids_is_asked_about(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha"]);
    let mut s = Session::open(&path, None).ok().unwrap();
    s.save(None, SaveKind::Encrypt(documents_core::ops::edit::EncryptOptions { user_password: String::new(), owner_password: "master".into(), print: true, print_high_quality: true, modify: false, copy: false, annotate: true, fill_forms: true, accessibility: true, assemble: false, encrypt_metadata: true })).unwrap();
    let mut w = open(cx, dir.path(), vec![path]);
    w.run(Cmd::Use(Tool::Edit));
    assert!(w.main.read_with(w.cx, |m, _| m.dialog.is_some() && m.tool == Tool::Select));
    w.answer(0, "master");
    w.press(0);
    w.until("it opens again", |m| m.tabs.len() == 1 && matches!(m.tabs[0].state, State::Ready));
    w.run(Cmd::Use(Tool::Edit));
    assert!(w.main.read_with(w.cx, |m, _| m.dialog.is_none() && m.tool == Tool::Edit));
}

#[gpui::test]
fn a_drawn_signature_is_placed(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.facts(0);
    w.run(Cmd::FitPage);
    w.run(Cmd::PlaceSignature);
    w.until("the pad shows", |m| m.pad.is_some());
    let a = w.main.read_with(w.cx, |m, _| m.pad.as_ref().unwrap().area().origin);
    w.drag(a + point(px(40.), px(90.)), a + point(px(240.), px(60.)));
    w.main.update_in(w.cx, |m, w, cx| m.keep_pad(w, cx));
    assert!(w.main.read_with(w.cx, |m, _| m.pad.is_none() && m.tool == Tool::Sign), "the signature is ready");
    let p = w.at(0, 300.0, 500.0);
    w.click(p);
    w.until("it's on the page", |m| m.doc().unwrap().annots(0).iter().any(|a| a.subtype == "Stamp"));
    assert!(dir.path().join("signature.json").exists(), "kept for next time");
}

// ---- Converting, comparing, measuring ----

/// A page that is only a picture of one with these words.
fn scan_of(dir: &Path, words: &str) -> PathBuf {
    use documents_core::core::{CancelToken, RenderRequest};
    let made = file(dir, "words.pdf", &[words]);
    let s = Session::open(&made, None).ok().unwrap();
    let b = s.document().render_complete(&RenderRequest::page(0, 200.0 / 72.0), &CancelToken::new()).unwrap();
    let grey: Vec<u8> = b.data.chunks(4).map(|p| p[0]).collect();
    let mut png = std::io::Cursor::new(vec![]);
    image::GrayImage::from_raw(b.width as u32, b.height as u32, grey).unwrap().write_to(&mut png, image::ImageFormat::Png).unwrap();
    let mut s = Session::from_bytes(documents_core::convert::from_pictures(vec![("a.png".into(), png.into_inner())], true).unwrap()).unwrap();
    let path = dir.join("scan.pdf");
    s.save(Some(&path), SaveKind::Normal).unwrap();
    path
}

impl Win<'_> {
    fn toast(&self) -> String {
        self.main.read_with(self.cx, |m, _| m.toast.as_ref().map_or(String::new(), |t| t.0.to_string()))
    }
    fn press_after(&mut self, choose: impl Fn(&mut Vec<crate::dialog::Row>)) {
        self.main.update(self.cx, |m, _| choose(&mut m.dialog.as_mut().expect("a dialog").rows));
        self.cx.dispatch_action(crate::dialog::Press(0));
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn a_scan_is_recognised_and_undone(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = scan_of(dir.path(), "Quarterly report for March");
    let mut w = open(cx, dir.path(), vec![path]);
    w.run(Cmd::Recognise);
    w.press_after(|_| ());
    w.until("it begins or is refused", |m| m.task.is_some() || m.toast.is_some());
    if w.main.read_with(w.cx, |m, _| m.task.is_some()) {
        // The document is held meanwhile.
        w.cx.dispatch_action(Run(Cmd::RotateLeft));
        w.cx.run_until_parked();
    }
    // The first use of the system's recogniser can take long.
    w.within(9000, "it is done", |m| m.task.is_none() && m.tab().unwrap().busy.is_none());
    if cfg!(windows) && w.toast().contains("couldn't be recognised") { return }
    let words = |w: &Win| w.main.read_with(w.cx, |m, _| { let t = m.doc().unwrap().text_page(0).unwrap(); t.text_range(0..t.chars.len()) });
    assert!(words(&w).contains("Quarterly report"), "{} / {}", words(&w), w.toast());
    let size = w.main.read_with(w.cx, |m, _| m.tab().unwrap().layout.sizes()[0]);
    assert!(size.w < size.h, "it wasn't turned meanwhile");
    w.run(Cmd::Undo);
    assert!(words(&w).trim().is_empty());
    assert!(!dir.path().join("recognised").exists(), "nothing read is left behind");
}

#[gpui::test]
fn work_is_cancelled_and_the_document_stays(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["alpha", "bravo"]);
    let mut w = open(cx, dir.path(), vec![path]);
    let id = w.main.read_with(w.cx, |m, _| m.tab().unwrap().id);
    w.main.update(w.cx, |m, cx| m.start("Waiting", Some((id, true)), 0, |c, _| {
        while !c.is_cancelled() { std::thread::sleep(std::time::Duration::from_millis(2)) }
        Err::<(), _>(documents_core::core::Error::new(documents_core::core::ErrorKind::Cancelled, "cancelled"))
    }, |m, r, _, cx| m.failed("It failed", r.unwrap_err(), cx), cx));
    // A second is refused, and the window stays open.
    w.main.update(w.cx, |m, cx| assert!(m.task_runs(cx)));
    let quit = w.cx.update(|win, cx| w.main.update(cx, |m, cx| m.may_quit(win, cx)));
    assert!(!quit);
    w.main.update(w.cx, |m, cx| { m.task.as_ref().unwrap().cancel.cancel(); cx.notify() });
    w.idle();
    assert!(w.toast().contains("Stopped"));
    // Closing the document ends what is done for it.
    w.main.update(w.cx, |m, cx| m.start("Waiting", Some((id, true)), 0, |c, _| {
        while !c.is_cancelled() { std::thread::sleep(std::time::Duration::from_millis(2)) }
        Ok(())
    }, |_, _: documents_core::core::Result<()>, _, _| (), cx));
    w.run(Cmd::Close);
    assert!(w.main.read_with(w.cx, |m, _| m.tabs.is_empty()));
}

#[gpui::test]
fn two_versions_are_compared_side_by_side(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let a = file(dir.path(), "old.pdf", &["The price is 40 euros", "The same words here"]);
    let b = file(dir.path(), "new.pdf", &["The price is 55 euros", "The same words here"]);
    let mut w = open(cx, dir.path(), vec![a, b]);
    w.run(Cmd::Compare);
    w.press_after(|_| ());
    w.idle();
    assert!(w.main.read_with(w.cx, |m, _| m.comparing().is_some() && m.split.is_some() && m.panel == Panel::Differences), "{}", w.toast());
    w.run(Cmd::NextDifference);
    // A change to either makes the list out of date.
    w.run(Cmd::RotateLeft);
    assert!(w.main.read_with(w.cx, |m, _| m.diff.is_none()));
    // Documents that are the same.
    w.run(Cmd::Undo);
    let (id, n) = w.main.read_with(w.cx, |m, _| (m.tab().unwrap().id, m.tabs.len()));
    w.main.update(w.cx, |m, cx| m.compare(id, id, true, true, cx));
    w.idle();
    assert!(w.toast().contains("the same") && n == 2, "{}", w.toast());
}

#[gpui::test]
fn sizes_are_measured_at_a_scale(cx: &mut TestAppContext) {
    use crate::dialog::Row;
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["plan"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.run(Cmd::FitPage);
    w.run(Cmd::SetScale);
    w.press_after(|r| {
        if let Row::Choice(_, _, at) = &mut r[2] { *at = 8 }
        if let Row::Choice(_, _, at) = &mut r[4] { *at = 2 }
    });
    w.idle();
    w.run(Cmd::Use(Tool::Distance));
    let (a, b) = (w.at(0, 100.0, 300.0), w.at(0, 244.0, 300.0));
    w.drag(a, b);
    let said = |w: &Win| w.main.read_with(w.cx, |m, _| m.doc().unwrap().annots(0).iter().filter_map(|a| a.contents.clone()).collect::<Vec<_>>());
    // Two inches of paper at 1:100.
    assert!(said(&w)[0].starts_with("5.0"), "{:?}", said(&w));
    w.run(Cmd::Use(Tool::Area));
    for (x, y) in [(100.0, 400.0), (244.0, 400.0), (244.0, 544.0), (100.0, 544.0)] {
        let p = w.at(0, x, y);
        w.cx.simulate_mouse_move(p, None, Modifiers::default());
        w.cx.simulate_click(p, Modifiers::default());
    }
    assert!(w.main.read_with(w.cx, |m, _| m.measuring()).is_some_and(|t| t.contains("double-click")));
    w.cx.simulate_keystrokes("enter");
    w.idle();
    assert!(said(&w).iter().any(|s| s.contains("25.")), "{:?}", said(&w));
    // From a known length: the same line is really 10 m.
    w.run(Cmd::Use(Tool::Calibrate));
    let (a, b) = (w.at(0, 100.0, 300.0), w.at(0, 244.0, 300.0));
    w.drag(a, b);
    w.main.update(w.cx, |m, cx| if let Row::Text(_, f) = &m.dialog.as_ref().unwrap().rows[1] { f.clone().update(cx, |f, cx| f.set("10", cx)) });
    w.press_after(|_| ());
    w.idle();
    assert!(said(&w).iter().any(|s| s.starts_with("10")), "{:?}", said(&w));
}

#[gpui::test]
fn new_documents_are_made(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut w = open(cx, dir.path(), vec![]);
    w.run(Cmd::NewBlank);
    w.main.update(w.cx, |m, cx| if let crate::dialog::Row::Text(_, f) = &m.dialog.as_ref().unwrap().rows[2] { f.clone().update(cx, |f, cx| f.set("3", cx)) });
    w.press_after(|_| ());
    w.idle();
    assert!(w.main.read_with(w.cx, |m, _| { let t = m.tab().unwrap(); t.layout.pages() == 3 && t.snap.as_ref().unwrap().modified && t.path.is_none() }));
    w.run(Cmd::MakeSmaller);
    // Enter presses the main button of a dialog without text to type.
    w.cx.simulate_keystrokes("enter");
    w.idle();
    assert!(w.main.read_with(w.cx, |m, _| m.dialog.is_some() || m.toast.is_some()));
}

// ---- How long the window is held ----

/// Pages are centred in a strip as wide as the widest: where one lies on its side, the others start
/// in the middle of the view all the same, when the document opens and when the page is turned.
#[gpui::test]
fn a_page_on_its_side_leaves_the_others_in_view(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["one", "two", "three"]);
    let centred = |w: &mut Win, when: &str| {
        w.cx.refresh().unwrap();
        w.cx.run_until_parked();
        w.main.read_with(w.cx, |m, _| {
            let (t, v) = (m.tab().unwrap(), m.view_size());
            assert_eq!(t.page(), 0, "{when}");
            assert!(t.wide(v.0) > v.0 + 50.0, "{when}: the third page is wider than the view");
            let r = t.layout.place(0, t.zoom, t.wide(v.0));
            let (left, right) = (r.x - t.x, v.0 - (r.x + r.w - t.x));
            assert!((left - right).abs() < 3.0 && left > 0.0, "{when}: {left} on the left, {right} on the right");
        });
    };
    let mut w = open(cx, dir.path(), vec![path.clone()]);
    w.main.update_in(w.cx, |m, _, cx| m.op(documents_core::Changed::Pages(vec![2]), Op::Rotate { pages: vec![2], degrees: 90, absolute: false }, cx));
    w.idle();
    centred(&mut w, "turned");
    w.run(Cmd::Save);
    w.main.update_in(w.cx, |m, w, cx| { m.remove_tab(0, w, cx); m.open_files(vec![path], w, cx) });
    w.until("it opens again", |m| m.tabs.len() == 1 && matches!(m.tabs[0].state, State::Ready));
    centred(&mut w, "opened again");
    // Moved aside by hand, it stays there when something else changes.
    let x = w.main.update_in(w.cx, |m, _, cx| { let t = m.tab_mut().unwrap(); t.x += 40.0; cx.notify(); t.x });
    w.cx.refresh().unwrap();
    w.cx.run_until_parked();
    assert_eq!(w.main.read_with(w.cx, |m, _| m.tab().unwrap().x), x);
    w.run(Cmd::FitWidth);
    centred(&mut w, "Fit width");
}

/// A document opened from the desktop goes into a tab of the window that is there, and one that is
/// open already is shown; also when the first window has been closed since.
#[gpui::test]
fn files_asked_for_open_in_the_window_that_is_there(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (file(dir.path(), "a.pdf", &["one"]), file(dir.path(), "b.pdf", &["two"]));
    let mut w = open(cx, dir.path(), vec![a.clone()]);
    w.cx.cx.update(|cx| crate::app::open_asked(vec![b.clone()], cx));
    w.until("the second opens", |m| m.tabs.len() == 2 && matches!(m.tabs[1].state, State::Ready));
    assert_eq!(w.main.read_with(w.cx, |m, _| m.at), 1);
    w.cx.cx.update(|cx| crate::app::open_asked(vec![a], cx));
    w.idle();
    assert_eq!(w.main.read_with(w.cx, |m, _| (m.tabs.len(), m.at)), (2, 0));
    // Started again without a file: only the window comes forward.
    w.cx.cx.update(|cx| crate::app::open_asked(vec![], cx));
    w.idle();
    assert_eq!(w.main.read_with(w.cx, |m, _| (m.tabs.len(), m.at)), (2, 0));
    assert_eq!(w.cx.update(|_, cx| cx.windows().len()), 1);
}

/// Esc closes the search panel from any of its controls, not only from its fields.
#[gpui::test]
fn escape_closes_the_search_from_its_buttons(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["one word", "two word"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.run(Cmd::Replace);
    w.cx.simulate_input("word");
    w.until("both are found", |m| m.tab().unwrap().find.count == 2 && !m.tab().unwrap().find.running);
    w.main.update(w.cx, |m, cx| m.replace_field.update(cx, |f, cx| f.set("thing", cx)));
    // Back from the first field, round the window, is not the way: on from it, the last button.
    for _ in 0..8 { w.cx.simulate_keystrokes("tab"); w.cx.run_until_parked(); }
    assert!(w.cx.update(|win, cx| w.main.read(cx).find_bar.contains_focused(win, cx)), "Tab is still in the panel");
    w.tap("enter");
    w.until("both are replaced", |m| (0..2).all(|p| m.doc().unwrap().text_page(p).is_ok_and(|t| t.text_range(0..t.chars.len()).contains("thing"))));
    w.tap("escape");
    assert!(w.main.read_with(w.cx, |m, _| !m.tab().unwrap().find.open), "one Esc closes it");
    assert!(w.at_page());
}

/// Everything without a mouse: the parts of the window by F6, their controls by Tab, pressed with
/// Enter, lists by the arrow keys, dialogs that keep Tab inside, and Escape back to the page.
#[gpui::test]
fn the_keyboard_reaches_everything(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["one word", "two word", "three word"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.idle();
    assert!(w.at_page());
    // The ribbon: its first tab, then the second, pressed.
    w.tap("f6");
    assert!(!w.at_page());
    w.tap("tab");
    w.tap("enter");
    w.main.read_with(w.cx, |m, _| assert_eq!(m.ribbon, 1));
    w.tap("space");
    w.main.read_with(w.cx, |m, _| assert_eq!((m.ribbon, m.tab().unwrap().page()), (1, 0), "Space pressed the tab, and turned no page"));
    w.tap("escape");
    assert!(w.at_page());
    // Round through the side panel and the status bar.
    for (n, area) in ["ribbon", "side", "status"].into_iter().enumerate() {
        w.tap("f6");
        let a = w.main.read_with(w.cx, |m, _| [m.areas.ribbon.clone(), m.areas.side.clone(), m.areas.status.clone()][n].clone());
        assert!(w.cx.update(|w, cx| a.contains_focused(w, cx)), "F6 to {area}");
    }
    w.tap("f6");
    assert!(w.at_page());
    w.tap("shift-f6");
    let status = w.main.read_with(w.cx, |m, _| m.areas.status.clone());
    assert!(w.cx.update(|w, cx| status.contains_focused(w, cx)));
    w.tap("escape");
    // Tab goes through a good number of controls and round again, never stuck.
    let mut seen = std::collections::HashSet::new();
    for _ in 0..200 {
        w.cx.simulate_keystrokes("tab");
        w.cx.run_until_parked();
        let f = w.cx.update(|w, cx| w.focused(cx)).unwrap();
        if !seen.insert(format!("{f:?}")) { break }
    }
    assert!((25..200).contains(&seen.len()), "{} controls", seen.len());
    w.tap("escape");
    // A list: down to the third match and Enter shows it.
    w.run(Cmd::Find);
    w.cx.simulate_input("word");
    w.until("three matches", |m| m.tab().unwrap().find.count == 3 && !m.tab().unwrap().find.running);
    w.tap("f6");
    w.tap("f6");
    let rows = |w: &mut Win| { let f = w.main.read_with(w.cx, |m, _| m.areas.list(crate::access::List::Hits)); w.cx.update(|w, _| f.is_focused(w)) };
    for _ in 0..12 { if rows(&mut w) { break } w.cx.simulate_keystrokes("tab"); w.cx.run_until_parked(); }
    assert!(rows(&mut w), "Tab reaches the list of matches");
    for k in ["down", "down", "enter"] { w.tap(k) }
    w.main.read_with(w.cx, |m, _| assert_eq!(m.tab().unwrap().find.now, Some((2, 0))));
    w.tap("escape");
    // A dialog keeps Tab to itself; its Cancel is pressed with Enter.
    w.run(Cmd::Properties);
    for _ in 0..15 {
        w.cx.simulate_keystrokes("tab");
        w.cx.run_until_parked();
        let d = w.main.read_with(w.cx, |m, _| m.home());
        assert!(w.cx.update(|w, cx| d.contains_focused(w, cx)), "Tab left the dialog");
    }
    w.tap("escape");
    assert!(w.at_page());
}

/// What a screen reader is told. The interface library makes it only while one is running, so this
/// looks at nothing unless built with a copy that always does (`docs/testing-accessibility.md`).
#[gpui::test]
fn a_screen_reader_gets_names_and_the_pages_words(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["one word", "two"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.idle();
    w.facts(0);
    let tree = |w: &mut Win| { w.cx.refresh().unwrap(); w.cx.run_until_parked(); w.cx.update(|w, _| w.debug_a11y_tree_json()) };
    let Some(page) = tree(&mut w).filter(|t| t.contains("Ribbon")) else { return };
    let keep = |name: &str, t: &str| if let Some(d) = std::env::var_os("DOCUMENTS_TREES") { std::fs::write(Path::new(&d).join(name), t).unwrap() };
    keep("page.json", &page);
    for words in ["one word", "Page 1 of 2", "Save As", "Bookmarks", "Zoom in", "Page number", "Fit page"] {
        assert!(page.contains(words), "{words} isn't told");
    }
    for i in 0..10 {
        w.main.update(w.cx, |m, cx| { m.ribbon = i; cx.notify() });
        let t = tree(&mut w).unwrap();
        keep(&format!("ribbon-{i}.json"), &t);
    }
    w.run(Cmd::Find);
    w.cx.simulate_input("word");
    w.until("a match", |m| m.tab().unwrap().find.count == 1);
    let t = tree(&mut w).unwrap();
    keep("find.json", &t);
    assert!(t.contains("1 of 1") || t.contains("Matches"));
    w.run(Cmd::Escape);
    w.run(Cmd::Properties);
    let t = tree(&mut w).unwrap();
    keep("dialog.json", &t);
    assert!(t.contains("Document properties") && t.contains("Author"));
}

/// Pressing something with the mouse leaves the keyboard where it was.
#[gpui::test]
fn the_mouse_leaves_the_keyboard_on_the_page(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["one", "two"]);
    let mut w = open(cx, dir.path(), vec![path]);
    w.idle();
    w.cx.simulate_click(point(px(80.), px(45.)), Modifiers::default());
    w.idle();
    assert!(w.at_page());
    w.tap("right");
    w.main.read_with(w.cx, |m, _| assert_eq!(m.tab().unwrap().page(), 1));
}


/// Everything that shows whether a button did something.
fn looks(w: &mut Win) -> String {
    let windows = w.cx.windows().len();
    let url = w.cx.opened_url();
    let asked = (w.cx.did_prompt_for_paths(), w.cx.did_prompt_for_new_path());
    let full = w.cx.update(|w, _| w.is_fullscreen());
    let clip = w.cx.read_from_clipboard().and_then(|c| c.text());
    w.main.read_with(w.cx, |m, _| {
        let t = m.tab();
        let s = t.and_then(|t| t.snap.as_ref());
        format!("{windows} {url:?} {asked:?} {full} {clip:?} {:?} {:?} {:?} {} {} {} {:?} {:?} {:?} {:?} {:?}",
            m.dialog.as_ref().map(|d| d.title().clone()), m.tool, m.panel, m.grid, m.split.is_some(), m.tabs.len(),
            m.toast.as_ref().map(|t| (t.0.clone(), t.2)), m.pad.is_some(), (m.settings.mode, m.settings.dark_pages, m.settings.sidebar, m.settings.highlight_fields, m.replacing, m.filling.is_some()),
            t.map(|t| (t.zoom.to_string(), t.fit, t.page(), t.layout.spread(), t.find.open, t.marks.len(), t.busy, t.content.held.is_some())),
            s.map(|s| (s.modified, s.can_undo, s.can_redo, s.revision)))
    })
}

/// Every button of the ribbon, each where it can be pressed, does something that shows. What is
/// left out needs a printer, a scanner or a protected document.
#[gpui::test]
fn every_button_does_something(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    std::fs::copy(form_file(dir.path()), &path).unwrap();
    let mut s = Session::open(&path, None).ok().unwrap();
    s.apply(Op::InsertBlank { at: 1, count: 2, size: [595.0, 842.0] }).unwrap();
    s.apply(Op::AddText { page: 1, item: TextBox { text: "Some words. And more.".into(), rect: [72.0, 72.0, 500.0, 120.0], font: FontSpec::Standard(StandardFont::Helvetica), size: 24.0, ..Default::default() } }).unwrap();
    let mut png = std::io::Cursor::new(vec![]);
    image::GrayImage::from_pixel(20, 10, image::Luma([90])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    s.add_image(1, [100.0, 300.0, 300.0, 400.0], documents_core::ops::edit::picture::ImageData { name: "a.png".into(), bytes: std::sync::Arc::new(png.into_inner()) }).unwrap();
    use documents_core::ops::edit::draw::{DrawItem, PaintStyle, ShapeCmd};
    let style = PaintStyle { fill: Some([0.2, 0.4, 0.8]), ..Default::default() };
    s.apply(Op::Draw { page: 1, items: vec![DrawItem { shape: ShapeCmd::Rect { rect: [100.0, 500.0, 300.0, 600.0], radius: 0.0 }, style, rotate_deg: 0.0, clip_rect: None, under: false, ocg: None }] }).unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    let mut w = open(cx, dir.path(), vec![path]);
    w.facts(0);
    let mut idle = vec![];
    let mut n = 0;
    for (tab, name, c) in crate::ribbon::buttons() {
        if matches!(c, Cmd::Print | Cmd::Scan | Cmd::RemovePassword) { continue }
        n += 1;
        w.main.update(w.cx, |m, cx| { m.ribbon = crate::ribbon::place_of(tab); cx.notify() });
        // Where it can be pressed, and isn't on already.
        let held = |w: &mut Win, tool: Tool, y: f64| {
            w.run(Cmd::Use(tool));
            w.run(Cmd::FitPage);
            w.run(Cmd::First);
            if tool == Tool::Edit { w.run(Cmd::Next) }
            w.until("the parts are read", move |m| m.tab().is_some_and(|t| t.busy.is_none() && t.content.parts.contains_key(&usize::from(tool == Tool::Edit))));
            let at = if tool == Tool::Edit { w.at(1, 150.0, y) } else { w.at(0, 180.0, 160.0) };
            click(w, at);
            assert_eq!(w.main.read_with(w.cx, |m, _| m.held().len()), 1, "{name}: nothing to try it on");
        };
        match c {
            Cmd::Save | Cmd::Undo => w.run(Cmd::RotateLeft),
            Cmd::Redo => { w.run(Cmd::RotateLeft); w.run(Cmd::Undo) }
            Cmd::Bold | Cmd::Italic | Cmd::Bigger | Cmd::Smaller | Cmd::AlignLeft | Cmd::AlignCenter | Cmd::AlignRight | Cmd::SplitText | Cmd::JoinText | Cmd::Copy | Cmd::TextLook | Cmd::LineUp => held(&mut w, Tool::Edit, 86.0),
            Cmd::TurnPicture | Cmd::CropPicture | Cmd::ReplacePicture | Cmd::SavePicture => held(&mut w, Tool::Edit, 350.0),
            Cmd::ToFront | Cmd::ToBack => held(&mut w, Tool::Edit, 550.0),
            Cmd::FieldSetup | Cmd::DuplicateField => held(&mut w, Tool::Form, 0.0),
            Cmd::Use(Tool::Select) => w.run(Cmd::Use(Tool::Hand)),
            Cmd::FitWidth => w.run(Cmd::FitPage),
            Cmd::FitPage | Cmd::ActualSize => w.run(Cmd::FitWidth),
            Cmd::Spread(Spread::One) => w.run(Cmd::Spread(Spread::Two)),
            Cmd::Spread(_) => w.run(Cmd::Spread(Spread::One)),
            Cmd::First => w.run(Cmd::Last),
            Cmd::Last => w.run(Cmd::First),
            Cmd::Back => { w.run(Cmd::First); w.run(Cmd::Last) }
            Cmd::Forward => { w.run(Cmd::First); w.run(Cmd::Last); w.run(Cmd::Back) }
            Cmd::Theme(m) => w.run(Cmd::Theme(if m == crate::theme::Mode::Dark { crate::theme::Mode::Light } else { crate::theme::Mode::Dark })),
            Cmd::Show(_) => w.run(Cmd::Show(Panel::Pages)),
            Cmd::RedactApply | Cmd::RedactClear => w.main.update(w.cx, |m, _| m.tab_mut().unwrap().marks.push((1, [70.0, 70.0, 200.0, 100.0]))),
            Cmd::NewFromClipboard => w.cx.write_to_clipboard(ClipboardItem::new_string("Words copied elsewhere".into())),
            _ => {}
        }
        w.main.update(w.cx, |m, _| m.toast = None);
        assert!(w.main.read_with(w.cx, |m, _| m.state(c).0), "{tab}, {name}: can't be pressed");
        let before = looks(&mut w);
        w.cx.dispatch_action(Run(c));
        w.idle();
        // Some answer from a thread of their own, a little later.
        for _ in 0..500 {
            if looks(&mut w) != before { break }
            std::thread::sleep(std::time::Duration::from_millis(10));
            w.idle();
        }
        if looks(&mut w) == before { idle.push(format!("{tab}, {name}")) }
        // Back to how it was.
        if w.cx.did_prompt_for_paths() { w.cx.simulate_path_prompt_response(|_| None) }
        if w.cx.did_prompt_for_new_path() { w.cx.simulate_new_path_selection(|_| None) }
        for _ in 0..3 {
            while w.main.read_with(w.cx, |m, _| m.dialog.is_some()) { w.main.update_in(w.cx, |m, w, cx| m.close_dialog(w, cx)) }
            w.run(Cmd::Escape);
        }
        if w.cx.update(|w, _| w.is_fullscreen()) { w.run(Cmd::FullScreen) }
        for (on, c) in w.main.read_with(w.cx, |m, _| [(m.split.is_some(), Cmd::SplitView), (m.grid, Cmd::Organise)]) { if on { w.run(c) } }
        while w.main.read_with(w.cx, |m, _| m.tabs.len()) > 1 {
            w.main.update_in(w.cx, |m, w, cx| { let at = m.at; m.close_tab(at, w, cx); if m.dialog.is_some() { m.press(1, w, cx) } });
            w.idle();
        }
        w.main.update(w.cx, |m, _| m.tab_mut().unwrap().marks.clear());
        while w.main.read_with(w.cx, |m, _| m.tab().unwrap().snap.as_ref().unwrap().can_undo) { w.run(Cmd::Undo) }
    }
    assert!(n > 110, "{n}");
    assert!(idle.is_empty(), "nothing shows for {idle:#?}");
}

/// The longest single thing done on the window's thread, and what it was.
struct Held(std::time::Duration, &'static str);

impl Win<'_> {
    fn timed(&mut self, worst: &mut Held, what: &'static str, f: impl FnOnce(&mut Self)) {
        crate::task::ASIDE.take();
        let t = std::time::Instant::now();
        f(self);
        let held = t.elapsed().saturating_sub(crate::task::ASIDE.take());
        if held > worst.0 { *worst = Held(held, what) }
    }
    /// Until nothing is going on: each task by itself, and each drawing of the window.
    fn settle(&mut self, worst: &mut Held, most: std::time::Duration) {
        let began = std::time::Instant::now();
        let mut still = 0;
        while still < 8 && began.elapsed() < most {
            loop {
                let mut more = false;
                self.timed(worst, "a job", |w| more = w.cx.executor().tick());
                if !more { break }
            }
            self.timed(worst, "drawing", |w| w.cx.refresh().unwrap());
            let quiet = self.main.read_with(self.cx, |m, _| m.task.is_none() && m.tabs.iter().all(|t| t.busy.is_none() && !matches!(t.state, State::Opening)));
            still = if quiet { still + 1 } else { 0 };
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }
}

/// Every key and every button of the ribbon, on a large file: nothing may hold the window for
/// longer than 50 ms. Slow, so only when asked, and only worth anything with --release:
///
///   DOCUMENTS_HOLD=<file> cargo test --release -p documents nothing_holds_the_window -- --nocapture
///
/// `DOCUMENTS_ONLY=<name>` tries that one command thirty times, to look at with a profiler.
#[gpui::test]
fn nothing_holds_the_window(cx: &mut TestAppContext) {
    let Some(file) = std::env::var_os("DOCUMENTS_HOLD").map(PathBuf::from) else { return };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.pdf");
    std::fs::copy(&file, &path).unwrap();
    let mut w = open(cx, dir.path(), vec![path]);
    let second = std::time::Duration::from_secs(1);
    let (mut slow, mut n) = (vec![], 0);
    let all = KEYS.iter().map(|(k, c)| ("key", *k, *c)).chain(crate::ribbon::buttons());
    let only = std::env::var("DOCUMENTS_ONLY").ok();
    let all: Vec<_> = match &only {
        Some(o) => std::iter::repeat_n(all.filter(|a| a.1 == o).collect::<Vec<_>>(), 30).flatten().collect(),
        None => all.collect(),
    };
    for (tab, name, c) in all {
        // What needs a person, a printer, a scanner, or ends the program.
        if matches!(c, Cmd::Open | Cmd::Close | Cmd::Quit | Cmd::Print | Cmd::NewWindow | Cmd::Scan | Cmd::Updates | Cmd::NewBlank) { continue }
        n += 1;
        let mut worst = Held(std::time::Duration::ZERO, "");
        w.timed(&mut worst, "the command", |w| w.cx.dispatch_action(Run(c)));
        w.settle(&mut worst, second * 4);
        // A dialog is answered as it stands.
        if w.main.read_with(w.cx, |m, _| m.dialog.is_some()) {
            w.timed(&mut worst, "its dialog", |w| w.main.update_in(w.cx, |m, w, cx| m.press(0, w, cx)));
            w.settle(&mut worst, second * 4);
        }
        w.main.update(w.cx, |m, _| if let Some(t) = &m.task { t.cancel.cancel() });
        w.settle(&mut worst, second * 20);
        if w.main.read_with(w.cx, |m, _| m.task.is_some() || m.tabs.iter().any(|t| t.busy.is_some())) { println!("{tab}, {name}: still going on after 20 s") }
        for _ in 0..2 { w.timed(&mut worst, "Esc", |w| w.cx.dispatch_action(Run(Cmd::Escape))) }
        while w.main.read_with(w.cx, |m, _| m.dialog.is_some()) { w.main.update_in(w.cx, |m, w, cx| m.close_dialog(w, cx)) }
        if !matches!(c, Cmd::Undo | Cmd::Redo) && w.main.read_with(w.cx, |m, _| m.tab().and_then(|t| t.snap.as_ref()).is_some_and(|s| s.can_undo)) {
            w.timed(&mut worst, "undoing it", |w| w.cx.dispatch_action(Run(Cmd::Undo)));
            w.settle(&mut worst, second * 20);
        }
        if worst.0.as_millis() >= 20 { slow.push((worst.0, format!("{:>5} ms  {tab}, {name}: {}", worst.0.as_millis(), worst.1))) }
    }
    slow.sort_by_key(|s| std::cmp::Reverse(s.0));
    println!("{}: {n} commands, {} of them held the window for 20 ms or more", file.display(), slow.len());
    slow.iter().for_each(|s| println!("{}", s.1));
    assert!(slow.iter().all(|s| s.0.as_millis() <= 50));
}
