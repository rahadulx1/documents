//! Pictures of the real window, drawn off screen, for a person to look at:
//!
//!   DOCUMENTS_PICTURES=<folder> cargo test -p documents pictures
//!
//! `DOCUMENTS_FILE` names the document to show; the sample in docs/ is used otherwise.

use crate::app::{Main, State};
use crate::commands::{Cmd, Panel, Tool};
use crate::edit::Part;
use crate::theme::Mode;
use core::prelude::v1::test;
use gpui::*;
use std::path::PathBuf;
use std::sync::Arc;

struct Camera {
    cx: HeadlessAppContext,
    window: WindowHandle<Main>,
    dir: PathBuf,
    n: usize,
}

impl Camera {
    fn settle(&mut self) {
        // Until nothing is being read, drawn or worked on, for a while.
        let mut calm = 0;
        for _ in 0..1500 {
            self.cx.run_until_parked();
            let busy = self.window.update(&mut self.cx, |m, w, _| {
                w.refresh();
                m.task.as_ref().is_some_and(|t| !t.pictured()) || m.tabs.iter().any(|t| t.busy.is_some() || m.editing() && t.content.parts.is_empty() || matches!(t.state, State::Opening) || t.find.running)
            }).unwrap();
            self.cx.update_window(self.window.into(), |_, w, cx| w.draw(cx).clear(cx)).unwrap();
            calm = if busy { 0 } else { calm + 1 };
            if calm > 12 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        panic!("never finished");
    }
    fn act(&mut self, f: impl FnOnce(&mut Main, &mut Window, &mut Context<Main>)) {
        self.window.update(&mut self.cx, f).unwrap();
        self.settle();
    }
    fn run(&mut self, c: Cmd) {
        self.act(|m, w, cx| m.run(c, w, cx));
    }
    fn shoot(&mut self, name: &str) {
        self.settle();
        self.n += 1;
        self.cx.capture_screenshot(self.window.into()).unwrap().save(self.dir.join(format!("{:02}-{name}.png", self.n))).unwrap();
    }
}

/// The window with a copy of the document to open, if pictures are asked for.
fn camera(part: &str) -> Option<(Camera, PathBuf, tempfile::TempDir)> {
    let Some(dir) = std::env::var_os("DOCUMENTS_PICTURES").map(|d| PathBuf::from(d).join(part)) else { return None };
    std::fs::create_dir_all(&dir).unwrap();
    let own = tempfile::tempdir().unwrap();
    crate::settings::TEST_FILE.set(Some(own.path().join("settings.json")));
    let file = std::env::var_os("DOCUMENTS_FILE").map_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/sample.pdf")), PathBuf::from);
    let copy = own.path().join(file.file_name().unwrap());
    std::fs::copy(&file, &copy).unwrap();
    let text = Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = HeadlessAppContext::with_platform(text, Arc::new(crate::theme::Assets), gpui_platform::current_headless_renderer);
    cx.allow_parking();
    cx.update(|cx| {
        crate::field::bind(cx);
        crate::commands::bind(cx);
    });
    let window = cx.open_window(size(px(1280.), px(820.)), |w, cx| cx.new(|cx| Main::new(w, cx))).unwrap();
    Some((Camera { cx, window, dir, n: 0 }, copy, own))
}

#[test]
fn pictures() {
    let Some((mut c, copy, _own)) = camera("main") else { return };
    c.act(|m, _, _| m.settings.mode = Mode::Dark);
    c.shoot("welcome");
    c.act(|m, w, cx| m.open_files(vec![copy], w, cx));
    c.shoot("home-dark");
    for (i, name) in ["home", "comment", "organise", "view", "help"].into_iter().enumerate() {
        c.act(|m, _, cx| { m.ribbon = i; m.settings.mode = Mode::Light; cx.notify() });
        c.shoot(&format!("{name}-light"));
    }
    for (c_, name) in [(Cmd::ViewRight, "view-right"), (Cmd::ViewRight, "view-over"), (Cmd::ViewRight, "view-left"), (Cmd::ViewRight, "view-straight")] {
        c.run(c_);
        c.act(|m, _, _| m.toast = None);
        c.shoot(name);
    }
    c.run(Cmd::Organise);
    c.shoot("page-grid");
    c.run(Cmd::Organise);
    c.act(|m, w, cx| { m.ribbon = 1; m.place_stamp(0, [400.0, 260.0], cx); let _ = w; });
    c.act(|m, w, cx| { m.tool = Tool::Note; m.start_draft(0, documents_core::core::Point::new(300.0, 120.0), w, cx) });
    c.act(|m, w, cx| { m.note_field.clone().update(cx, |f, cx| f.set("Is this the right heading?", cx)); let _ = w; });
    c.shoot("writing-a-note");
    c.act(|m, w, cx| m.keep_card(w, cx));
    c.run(Cmd::Show(Panel::Comments));
    c.act(|m, _, cx| { let a = m.doc().unwrap().annots(0).iter().find(|a| a.subtype == "Text").unwrap().clone(); m.pick_index(0, a, cx) });
    c.shoot("comment-picked");
    c.run(Cmd::Escape);
    for (cmd, name) in [(Cmd::HeaderFooter, "header-dialog"), (Cmd::PageNumbers, "numbers-dialog"), (Cmd::Watermark, "watermark-dialog"), (Cmd::Split, "split-dialog"), (Cmd::Properties, "properties"), (Cmd::Print, "print"), (Cmd::Shortcuts, "shortcuts")] {
        c.run(cmd);
        c.shoot(name);
        c.act(|m, w, cx| m.close_dialog(w, cx));
    }
    c.run(Cmd::Watermark);
    c.act(|m, w, cx| m.press(0, w, cx));
    c.act(|m, _, _| m.settings.mode = Mode::Dark);
    c.run(Cmd::DarkPages);
    c.run(Cmd::SplitView);
    c.shoot("dark-pages-split");
    c.run(Cmd::Find);
    c.act(|m, _, cx| { m.find_field.clone().update(cx, |f, cx| f.set("the", cx)); m.search(cx) });
    c.shoot("find");
}

#[test]
fn pictures_of_editing() {
    let Some((mut c, copy, _own)) = camera("edit") else { return };
    c.act(|m, _, cx| { m.settings.mode = Mode::Light; m.ribbon = 1; cx.notify() });
    c.act(|m, w, cx| m.open_files(vec![copy], w, cx));
    c.run(Cmd::Use(Tool::Edit));
    c.shoot("outlines");
    let hold = |m: &mut Main, p: Part| m.tab_mut().unwrap().content.held = Some((0, vec![p]));
    c.act(|m, w, cx| { hold(m, Part::Text(0)); m.open_held(w, cx) });
    c.act(|m, _, cx| m.words_field.clone().update(cx, |f, cx| f.set("Welcome, typed on the page", cx)));
    c.shoot("typing");
    c.run(Cmd::Save);
    c.act(|m, _, _| hold(m, Part::Text(0)));
    c.run(Cmd::Bold);
    c.shoot("bold");
    let png = include_bytes!("../../../assets/icon/documents-1024.png").to_vec();
    c.act(|m, _, cx| m.add_picture("icon.png".into(), png, cx));
    c.shoot("picture");
    c.run(Cmd::TextLook);
    c.shoot("text-dialog");
    c.act(|m, w, cx| m.close_dialog(w, cx));
    c.run(Cmd::Escape);
    c.act(|m, w, cx| m.ask_link(Some((0, [72.0, 100.0, 200.0, 120.0])), None, w, cx));
    c.shoot("link-dialog");
    c.act(|m, w, cx| m.close_dialog(w, cx));
    c.act(|m, _, _| m.settings.mode = Mode::Dark);
    c.run(Cmd::Replace);
    c.act(|m, _, cx| { m.find_field.clone().update(cx, |f, cx| f.set("the", cx)); m.replace_field.clone().update(cx, |f, cx| f.set("this", cx)); m.search(cx) });
    c.shoot("replace");
    c.act(|m, _, cx| m.replace_hits(true, cx));
    c.shoot("replaced");
    c.run(Cmd::Spelling);
    c.shoot("spelling");
}

#[test]
fn pictures_of_forms_and_protection() {
    use crate::forms::NewField;
    let Some((mut c, copy, own)) = camera("protect") else { return };
    let ribbon = |c: &mut Camera, n: usize| c.act(|m, _, cx| { m.ribbon = n; cx.notify() });
    c.act(|m, _, _| m.settings.mode = Mode::Light);
    let form = crate::window_tests::form_file(own.path());
    c.act(|m, w, cx| m.open_files(vec![form], w, cx));
    ribbon(&mut c, 4);
    c.shoot("form");
    c.run(Cmd::NextField);
    c.act(|m, w, cx| { let _ = w; m.typed_field().unwrap().update(cx, |f, cx| f.set("Ann Example", cx)) });
    c.shoot("typing-in-a-field");
    c.run(Cmd::NextField);
    c.run(Cmd::UseField);
    c.run(Cmd::NextField);
    c.run(Cmd::UseField);
    c.shoot("choices");
    c.run(Cmd::Escape);
    c.run(Cmd::Use(Tool::Form));
    c.act(|m, _, _| m.tab_mut().unwrap().content.held = Some((0, vec![Part::Field(0)])));
    c.shoot("designing");
    c.act(|m, w, cx| m.ask_field(Some((NewField::Combo, 0, [100.0, 300.0, 260.0, 320.0])), w, cx));
    c.shoot("new-field");
    c.act(|m, w, cx| m.close_dialog(w, cx));
    c.act(|m, _, _| m.settings.mode = Mode::Dark);
    c.run(Cmd::DarkPages);
    c.shoot("form-dark");
    c.run(Cmd::DarkPages);
    c.act(|m, _, _| m.settings.mode = Mode::Light);
    c.act(|m, w, cx| m.open_files(vec![copy], w, cx));
    ribbon(&mut c, 5);
    c.run(Cmd::RedactFind);
    c.shoot("find-private");
    c.act(|m, _, cx| if let Some(crate::dialog::Row::Text(_, f)) = m.dialog.as_ref().map(|d| &d.rows[0]) { f.clone().update(cx, |f, cx| f.set("the", cx)) });
    c.act(|m, w, cx| m.press(0, w, cx));
    c.shoot("marked");
    c.run(Cmd::RedactApply);
    c.shoot("apply");
    c.act(|m, w, cx| m.press(0, w, cx));
    c.shoot("redacted");
    c.run(Cmd::HiddenData);
    c.shoot("hidden");
    c.act(|m, w, cx| m.close_dialog(w, cx));
    c.run(Cmd::Password);
    c.shoot("password");
    c.act(|m, w, cx| m.close_dialog(w, cx));
    c.run(Cmd::MySignature);
    c.shoot("pad");
    c.act(|m, w, cx| m.pad_type("Robin Example", w, cx));
    c.shoot("pad-typed");
    c.act(|m, w, cx| m.keep_pad(w, cx));
    c.act(|m, _, cx| m.place_signature(0, [400.0, 330.0], cx));
    c.shoot("signature-placed");
    // A document signed with a certificate made for this.
    let (id, to) = (own.path().join("id.pem"), own.path().join("signed.pdf"));
    std::fs::write(&id, &*documents_core::protect::create_local("Robin Example", "secret").unwrap()).unwrap();
    let ids = documents_core::protect::Source::Pem { certificates: id, key: None }.identities("secret").unwrap();
    let mut s = documents_core::Session::from_bytes(documents_core::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    let look = c.window.update(&mut c.cx, |m, _, _| m.signature.clone()).unwrap();
    let how = documents_core::protect::Signing { identity: &ids[0], place: documents_core::ops::edit::certificate::Placement::New { page: 0, rect: [72.0, 120.0, 320.0, 190.0] }, look: look.as_ref(), reason: "I agree", location: "", time: None, certify: false };
    s.sign_copy(&to, &how).unwrap();
    c.act(|m, w, cx| m.open_files(vec![to], w, cx));
    c.shoot("signed");
    c.run(Cmd::CheckSignatures);
    c.shoot("signatures");
    c.act(|m, w, cx| m.close_dialog(w, cx));
    c.run(Cmd::Certificate);
    c.shoot("certificate");
    c.act(|m, w, cx| { m.close_dialog(w, cx); m.ask_signing(ids, None, w, cx) });
    c.shoot("signing");
}

#[test]
fn pictures_of_converting_and_measuring() {
    let Some((mut c, copy, own)) = camera("convert") else { return };
    // An older version with other words.
    let old = own.path().join("older.pdf");
    let mut s = documents_core::Session::open(&copy, None).ok().unwrap();
    let parts = s.parts(0, &[]).unwrap();
    for t in parts.text.iter().rev().take(2) {
        let words = t.text.split(' ').map(|w| if w.len() > 6 { "different" } else { w }).collect::<Vec<_>>().join(" ");
        s.set_words(0, t, &words).unwrap();
    }
    s.save(Some(&old), documents_core::SaveKind::Normal).unwrap();
    c.act(|m, w, cx| { m.settings.mode = Mode::Light; m.open_files(vec![old, copy], w, cx) });
    c.act(|m, _, cx| { m.ribbon = 6; cx.notify() });
    for (cmd, name) in [(Cmd::Recognise, "recognise"), (Cmd::Export(documents_core::convert::FileKind::Word), "word"), (Cmd::MakeSmaller, "smaller"), (Cmd::NewBlank, "new"), (Cmd::Compare, "ask-compare")] {
        c.run(cmd);
        c.shoot(name);
        c.run(Cmd::Escape);
    }
    let (a, b) = c.window.update(&mut c.cx, |m, _, _| (m.tabs[0].id, m.tabs[1].id)).unwrap();
    c.act(|m, _, cx| m.compare(a, b, true, false, cx));
    c.shoot("compared");
    c.act(|m, _, _| m.settings.mode = Mode::Dark);
    c.run(Cmd::NextDifference);
    c.shoot("compared-dark");
    c.run(Cmd::EndCompare);
    c.act(|m, _, cx| {
        (m.ribbon, m.settings.mode) = (7, Mode::Light);
        let far = m.task.is_none();
        assert!(far);
        m.start("Recognising text", None, 1000, |go, far| {
            far.at(412);
            while !go.is_cancelled() { std::thread::sleep(std::time::Duration::from_millis(5)) }
            Ok(())
        }, |_, _: documents_core::core::Result<()>, _, _| (), cx);
        // Pictured while it goes on, which `settle` would wait out.
        cx.notify();
    });
    c.shoot("task");
}
