//! Pictures of the real window, drawn off screen, for a person to look at:
//!
//!   AXPDF_PICTURES=<folder> cargo test -p axpdf pictures
//!
//! `AXPDF_FILE` names the document to show; the sample in docs/ is used otherwise.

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
                m.tabs.iter().any(|t| t.busy.is_some() || m.editing() && t.content.parts.is_empty() || matches!(t.state, State::Opening) || t.find.running)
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
    let Some(dir) = std::env::var_os("AXPDF_PICTURES").map(|d| PathBuf::from(d).join(part)) else { return None };
    std::fs::create_dir_all(&dir).unwrap();
    let own = tempfile::tempdir().unwrap();
    crate::settings::TEST_FILE.set(Some(own.path().join("settings.json")));
    let file = std::env::var_os("AXPDF_FILE").map_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/sample.pdf")), PathBuf::from);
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
    c.run(Cmd::Organise);
    c.shoot("page-grid");
    c.run(Cmd::Organise);
    c.act(|m, w, cx| { m.ribbon = 1; m.place_stamp(0, [400.0, 260.0], cx); let _ = w; });
    c.act(|m, w, cx| { m.tool = Tool::Note; m.start_draft(0, axpdf_document::core::Point::new(300.0, 120.0), w, cx) });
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
    let png = include_bytes!("../../../assets/icon/axpdf-1024.png").to_vec();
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
