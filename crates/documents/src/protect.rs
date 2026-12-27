//! Redaction, hidden data, passwords and signatures in the window.

use crate::access::Control as _;
use crate::app::Main;
use crate::commands::{Cmd, Tool};
use crate::dialog::{Dialog, Said};
use crate::theme::Colors;
use crate::view::rgb3;
use documents_core::core::{Error, ErrorKind};
use documents_core::ops::edit::certificate::{Placement, TimestampServer};
use documents_core::ops::edit::sign::{self, Signature};
use documents_core::ops::edit::{EncryptOptions, Op, annots};
use documents_core::protect::{self, HiddenKind, Identity, Private, Signing, Source, Told, Verdict};
use documents_core::{Changed, SaveKind};
use gpui::{prelude::*, *};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type Box4 = [f64; 4];

/// Where a signature is made: drawn, typed or from a picture.
pub struct Pad {
    way: usize,
    strokes: Vec<Vec<[f32; 2]>>,
    drawing: bool,
    area: Bounds<Pixels>,
    name: Entity<crate::field::Field>,
    /// Which of this computer's handwriting fonts.
    font: usize,
    picture: Option<Signature>,
    shown: Option<Arc<RenderImage>>,
    keep: bool,
    wrong: Option<String>,
    pub focus: FocusHandle,
    _sub: Subscription,
}

#[cfg(test)]
impl Main {
    pub fn pad_type(&mut self, name: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.pad.as_mut() else { return };
        p.way = 1;
        p.name.clone().update(cx, |f, cx| f.set(name, cx));
        self.show_typed(cx);
    }
}

#[cfg(test)]
impl Pad {
    pub fn area(&self) -> Bounds<Pixels> {
        self.area
    }
}

/// A certificate chosen, waiting for its place on the page or its new file.
pub struct Plan {
    who: Arc<Mutex<Identity>>,
    reason: String,
    location: String,
    certify: bool,
    look: Option<Signature>,
    time: Option<String>,
}

/// Handwriting on Mac and Windows; the ones this computer has are offered.
const HANDS: [&str; 7] = ["Bradley Hand", "Brush Script MT", "Apple Chancery", "Segoe Script", "Ink Free", "Lucida Handwriting", "Segoe Print"];
const PAD: (f32, f32) = (440., 160.);

fn hands() -> Vec<(&'static str, documents_core::core::fonts::Face)> {
    HANDS.iter().filter_map(|n| Some((*n, documents_core::core::fonts::family(n, false, false).filter(|f| sign::typed("a", (*f.0).as_ref(), [0.0; 3]).is_ok())?))).collect()
}

fn picture_of(s: &Signature) -> Option<Arc<RenderImage>> {
    let (w, h, mut d) = sign::render(s, 160).ok()?;
    d.as_chunks_mut::<4>().0.iter_mut().for_each(|q| q.swap(0, 2));
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::from_raw(w, h, d)?)])))
}

fn io(e: impl ToString) -> Error {
    Error::new(ErrorKind::Io, e.to_string())
}

impl Main {
    /// Whether the document's author allows `c`; if not, says so and offers to unlock.
    pub fn may(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.doc() else { return true };
        let r = d.rights();
        if r.unrestricted() {
            return true;
        }
        let p = r.permissions.unwrap_or(0);
        let bit = |n: u32| p & (1 << (n - 1)) != 0;
        let (ok, what) = match c {
            Cmd::Print => (bit(3), "printing"),
            Cmd::Copy | Cmd::Cut | Cmd::Use(Tool::Snapshot) | Cmd::SavePicture | Cmd::Export(_) | Cmd::ExportPictures => (bit(5), "copying"),
            Cmd::UseField | Cmd::ClearForm | Cmd::ImportForm => (bit(9) || bit(6), "filling in its fields"),
            Cmd::ChooseStamp | Cmd::ImportComments | Cmd::MySignature => (bit(6), "comments"),
            Cmd::Use(t) if t.comments() => (bit(6), "comments"),
            Cmd::RotateLeft | Cmd::RotateRight | Cmd::DeletePages | Cmd::InsertBlank | Cmd::InsertFile | Cmd::ReplacePages | Cmd::AddBookmark | Cmd::RenameBookmark | Cmd::DeleteBookmark | Cmd::IndentBookmark | Cmd::OutdentBookmark => (bit(11) || bit(4), "changing its pages"),
            Cmd::Extract | Cmd::Split => (bit(11) && bit(5), "taking pages out"),
            c if c.changes() => (bit(4), "changes"),
            _ => (true, ""),
        };
        if ok {
            return true;
        }
        let d = Dialog::new("Protected by its author", &["Unlock", "Cancel"], |m, b, v, w, cx| {
            if b == 0 {
                let Some(t) = m.tab() else { return Said::Close };
                if t.snap.as_ref().is_some_and(|s| s.modified) {
                    return Said::Wrong("Save your changes first: unlocking opens the document again.".into());
                }
                let Some(path) = t.path.clone() else { return Said::Close };
                let i = m.at;
                m.remove_tab(i, w, cx);
                m.open_path(path, Some(v[1].text().to_string()), w, cx);
            }
            Said::Close
        }, cx).note(format!("This document's author doesn't allow {what}. The password for changing permissions lifts that.")).secret("Permissions password", cx);
        self.show(d, window, cx);
        false
    }

    // ---- Redaction ----

    pub fn mark_redaction(&mut self, page: usize, rects: Vec<Box4>, cx: &mut Context<Self>) {
        if let Some(t) = self.tab_mut() {
            for r in rects {
                if !t.marks.contains(&(page, r)) { t.marks.push((page, r)) }
            }
            cx.notify();
        }
    }
    /// Mark the words selected. They can lie on thousands of pages, so they are read in the
    /// background.
    pub fn mark_selection(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.tab_mut() else { return };
        let Some((sel, snap)) = t.sel.take().filter(|s| !s.is_empty()).zip(t.snap.as_ref()) else { return };
        let (id, revision, doc) = (t.id, snap.revision, snap.doc.clone());
        let had: std::collections::HashSet<_> = t.marks.iter().map(|(p, r)| (*p, r.map(f64::to_bits))).collect();
        let read = crate::task::aside(cx.background_executor(), async move {
            let (a, b) = sel.range();
            let mut new = vec![];
            for page in a.page..=b.page {
                let Ok(text) = doc.text_page(page) else { continue };
                let Some(range) = sel.page_range(page, text.chars.len()) else { continue };
                let rects = text.range_rects(range).into_iter().map(|r| [r.x0, r.y0, r.x1, r.y1].map(f64::from));
                new.extend(rects.filter(|r| !had.contains(&(page, r.map(f64::to_bits)))).map(|r| (page, r)));
            }
            new
        });
        cx.spawn(async move |this, cx| {
            let new = read.await;
            let _ = this.update(cx, |m, cx| {
                // A document changed meanwhile may have its words elsewhere.
                if let Some(t) = m.by_id(id).filter(|t| t.snap.as_ref().is_some_and(|s| s.revision == revision)) {
                    t.marks.extend(new);
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }
    /// Take away the mark under a point. False when there is none.
    pub fn unmark(&mut self, page: usize, p: [f64; 2]) -> bool {
        let Some(t) = self.tab_mut() else { return false };
        let at = t.marks.iter().rposition(|(q, r)| *q == page && p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3]);
        at.map(|i| t.marks.remove(i)).is_some()
    }
    pub fn paint_marks(&self, page: usize, place: &dyn Fn(Box4) -> Bounds<Pixels>, c: Colors, window: &mut Window) {
        let Some(t) = self.tab() else { return };
        for (_, r) in t.marks.iter().filter(|m| m.0 == page) {
            window.paint_quad(fill(place(*r), c.danger.opacity(0.28)));
            window.paint_quad(outline(place(*r), c.danger, BorderStyle::Solid).border_widths(px(1.5)));
        }
    }

    fn ask_find_private(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut d = Dialog::new("Find and mark", &["Mark", "Cancel"], |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let words = v[0].text().trim().to_string();
            let kinds: Vec<Private> = Private::ALL.iter().zip(&v[1..]).filter(|(_, v)| v.yes()).map(|(k, _)| k.0).collect();
            if words.is_empty() && kinds.is_empty() {
                return Said::Wrong("Type words or tick what to look for.".into());
            }
            let Some(t) = m.tab() else { return Said::Close };
            let (id, count, post) = (t.id, t.layout.pages(), m.post.clone());
            m.work("Looking", move |s| {
                let (mut marks, mut blank) = (vec![], 0);
                for p in 0..count {
                    match protect::find_private(s.document(), p, &kinds, &words)? {
                        Some(r) => marks.extend(r.into_iter().map(|r| (p, r))),
                        None => blank += 1,
                    }
                }
                let n = marks.len();
                let _ = post.try_send(Box::new(move |m, _, cx| if let Some(t) = m.by_id(id) {
                    marks.retain(|k| !t.marks.contains(k));
                    let first = marks.first().copied();
                    t.marks.extend(marks);
                    if let Some((p, r)) = first { m.reveal(p, r, cx) }
                }));
                let mut said = match n { 0 => "Nothing was found".to_string(), 1 => "Marked 1 place".into(), n => format!("Marked {n} places. Look them over before you apply.") };
                if blank > 0 {
                    said += &format!(" {blank} pages have no text to search, such as scans: check those yourself.");
                }
                Ok(said)
            }, cx);
            Said::Close
        }, cx).text("Words", "", cx);
        for (_, name) in Private::ALL {
            d = d.check(name, false);
        }
        d = d.note("Marks show what will be taken out. Nothing changes until you apply them.");
        self.show(d, window, cx);
    }

    fn ask_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tab() else { return };
        if t.marks.is_empty() {
            return self.say("Mark what to take out first, with Mark or Find and mark", false, cx);
        }
        let mut areas: protect::Areas = vec![];
        for (p, r) in &t.marks {
            match areas.iter_mut().find(|a| a.0 == *p) { Some(a) => a.1.push(*r), None => areas.push((*p, vec![*r])) }
        }
        let files = t.files.as_ref().map_or(0, |f| f.len());
        let mut d = Dialog::new("Apply redaction?", &["Apply", "Cancel"], move |m, b, _, _, cx| {
            if b == 0 {
                let (areas, post) = (areas.clone(), m.post.clone());
                m.edit(Changed::All, move |s| {
                    let r = s.redact(&areas)?;
                    let mut parts = vec![];
                    for (n, w) in [(r.letters, "letters"), (r.pictures, "pictures"), (r.drawings, "drawings"), (r.others, "comments or fields"), (r.elsewhere, "copies out of sight")] {
                        if n > 0 { parts.push(format!("{n} {w}")) }
                    }
                    let what = if parts.is_empty() { "Nothing was under the marks; they are covered in black".to_string() } else { format!("Taken out: {}", parts.join(", ")) };
                    let what = if r.short.is_empty() { what } else { format!("{what}. Too short to look for outside the pages: {}", r.short.iter().take(5).map(|w| format!("“{w}”")).collect::<Vec<_>>().join(", ")) };
                    let _ = post.try_send(Box::new(move |m, _, cx| m.say(format!("{what}. Save to make it final."), false, cx)));
                    Ok(())
                }, cx);
            }
            Said::Close
        }, cx)
        .note(format!("Everything under the {} marked is taken out for good and covered in black: words, parts of pictures, comments, and the same words out of sight, such as in properties, bookmarks and links. The same words elsewhere on the pages stay unless you mark them too.", if t.marks.len() == 1 { "place".to_string() } else { format!("{} places", t.marks.len()) }))
        .note("You can undo it until you save. After that it can't be brought back from this file, so use Save As if you need the original.");
        if files > 0 {
            d = d.note(format!("{} attached to this document and may hold the same things. Documents doesn't look inside: remove them with Hidden data.", if files == 1 { "A file is".to_string() } else { format!("{files} files are") }));
        }
        self.show(d, window, cx);
    }

    fn ask_hidden(&mut self, cx: &mut Context<Self>) {
        let post = self.post.clone();
        self.work("Looking", move |s| {
            let found = s.hidden_data()?;
            if found.is_empty() {
                return Ok("Nothing hidden was found in this document".into());
            }
            let _ = post.try_send(Box::new(move |m, w, cx| {
                let kinds: Vec<HiddenKind> = found.iter().filter(|h| h.kind != HiddenKind::HiddenLayers).map(|h| h.kind).collect();
                let mut d = Dialog::new("Hidden data", &["Remove", "Cancel"], move |m, b, v, _, cx| {
                    let gone: Vec<HiddenKind> = kinds.iter().zip(&v[1..]).filter(|(_, v)| v.yes()).map(|(k, _)| *k).collect();
                    if b == 0 && !gone.is_empty() {
                        let post = m.post.clone();
                        m.edit(Changed::All, move |s| {
                            s.remove_hidden(&gone)?;
                            let _ = post.try_send(Box::new(|m, _, cx| m.say("Removed. Save to make it final.", false, cx)));
                            Ok(())
                        }, cx);
                    }
                    Said::Close
                }, cx).note("This document also holds what its pages don't show. Choose what to remove:");
                for h in found.iter().filter(|h| h.kind != HiddenKind::HiddenLayers) {
                    d = d.check(h.what.clone(), h.usual);
                }
                for h in found.iter().filter(|h| h.kind == HiddenKind::HiddenLayers) {
                    d = d.note(h.what.clone());
                }
                m.show(d, w, cx);
            }));
            Ok("Done looking".into())
        }, cx);
    }

    // ---- Passwords ----

    fn ask_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = Dialog::new("Protect with a password", &["Save", "Save as a new file", "Cancel"], |m, b, v, w, cx| {
            if b == 2 {
                return Said::Close;
            }
            let (open, again, owner) = (v[0].text(), v[1].text(), v[2].text());
            let may: Vec<bool> = v[3..7].iter().map(|v| v.yes()).collect();
            let limited = may.iter().any(|m| !m);
            if open.is_empty() && owner.is_empty() {
                return Said::Wrong("Type a password.".into());
            }
            if open != again {
                return Said::Wrong("The two passwords to open it aren't the same.".into());
            }
            if limited && owner.is_empty() {
                return Said::Wrong("To limit what people can do, type a permissions password too.".into());
            }
            if limited && owner == open {
                return Said::Wrong("The permissions password must be another one, or everybody who opens the document could lift the limits.".into());
            }
            let o = EncryptOptions {
                user_password: open.into(), owner_password: if owner.is_empty() { open.into() } else { owner.into() },
                print: may[0], print_high_quality: may[0], copy: may[1], modify: may[2], assemble: may[2], annotate: may[3], fill_forms: may[3], accessibility: true, encrypt_metadata: true,
            };
            if b == 0 { m.save(None, SaveKind::Encrypt(o), false, w, cx) } else { m.save_as(SaveKind::Encrypt(o), false, w, cx) }
            Said::Close
        }, cx)
        .secret("Password to open the document", cx).secret("The same again", cx).secret("Permissions password, to change the choices below", cx)
        .check("People can print", true).check("People can copy text and pictures", true).check("People can change it", true).check("People can comment and fill in forms", true)
        .note("The document is locked with AES-256. A forgotten password can't be found again, by Documents or anyone. The limits rely on other programs keeping to them; only the password to open it keeps people out.");
        self.show(d, window, cx);
    }

    // ---- A signature as ink ----

    fn open_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let author = self.settings.author.clone();
        let name = cx.new(|cx| { let mut f = crate::field::Field::new(cx, "Your name"); f.set(author, cx); f });
        let sub = cx.subscribe(&name, |m, _, _, cx| m.show_typed(cx));
        self.pad = Some(Pad { way: 0, strokes: vec![], drawing: false, area: Bounds::default(), name, font: 0, picture: None, shown: None, keep: true, wrong: None, focus: cx.focus_handle(), _sub: sub });
        let home = self.home();
        window.focus(&home, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }
    fn show_typed(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.pad.as_mut().filter(|p| p.way == 1) else { return };
        let text = p.name.read(cx).text().to_string();
        p.picture = hands().get(p.font).and_then(|(_, f)| sign::typed(&text, (*f.0).as_ref(), INK).ok());
        p.shown = p.picture.as_ref().and_then(picture_of);
        cx.notify();
    }
    pub fn keep_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.pad.as_mut() else { return };
        let made = if p.way == 0 { sign::drawn(&p.strokes, 2.2, INK).ok() } else { p.picture.clone() };
        let Some(s) = made else {
            p.wrong = Some(["Draw your signature first.", "Type your name first.", "Choose a picture first."][p.way].into());
            return cx.notify();
        };
        if p.keep { keep_signature(&s) }
        self.signature = Some(s);
        self.pad = None;
        window.focus(&self.focus, cx);
        self.tool = Tool::Sign;
        self.say("Click a page to place your signature", false, cx);
    }
    fn my_signature(&mut self) -> Option<Signature> {
        if self.signature.is_none() { self.signature = kept_signature() }
        self.signature.clone()
    }
    pub fn place_signature(&mut self, page: usize, at: [f64; 2], cx: &mut Context<Self>) {
        let Some(sig) = self.my_signature() else { return };
        let w = 150.0f64.min(sig.size[0] as f64 / sig.size[1].max(1.0) as f64 * 60.0).max(20.0);
        let h = w * sig.size[1] as f64 / sig.size[0].max(1.0) as f64;
        let (id, date) = annots::stamp();
        let rect = [at[0] - w / 2.0, at[1] - h / 2.0, at[0] + w / 2.0, at[1] + h / 2.0];
        self.edit(Changed::Pages(vec![page]), move |s| s.apply(Op::AddSignature { page, rect, sig, id, date }).map(drop), cx);
        self.tool = Tool::Select;
    }

    pub fn pad_view(&self, c: Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.pad.as_ref()?;
        let this = cx.entity();
        let button = |id: &'static str, name: &'static str, main: bool| div().id(id).button(name, c).px_4().py_1().rounded_md().cursor_pointer().border_1()
            .map(|d| if main { d.bg(c.brand).border_color(c.brand).text_color(c.on_brand) } else { d.bg(c.field).border_color(c.line).hover(|s| s.bg(c.hover)) }).child(name);
        let pick = |id: usize, name: &'static str, on: bool| div().id(("pad-way", id)).one_of(name, on, c).px_2().py_1().rounded_md().border_1().cursor_pointer().border_color(if on { c.brand } else { c.line }).bg(if on { c.brand_soft } else { c.field }).child(name);
        let ways = ["Draw", "Type", "Picture"].into_iter().enumerate().map(|(i, n)| pick(i, n, p.way == i).on_click(cx.listener(move |m, _, w, cx| {
            if let Some(p) = m.pad.as_mut() { (p.way, p.picture, p.shown, p.wrong) = (i, None, None, None) }
            if i == 1 {
                if let Some(f) = m.pad.as_ref().map(|p| p.name.read(cx).focus.clone()) { w.focus(&f, cx) }
                m.show_typed(cx);
            }
            cx.notify();
        }))).collect::<Vec<_>>();
        let strokes = p.strokes.clone();
        let sheet = div().id("pad").w(px(PAD.0)).h(px(PAD.1)).relative().rounded_md().border_1().border_color(c.line).bg(white()).overflow_hidden().flex().items_center().justify_center()
            .when(p.way == 0, |d| d.cursor(CursorStyle::Crosshair)
                .on_mouse_down(MouseButton::Left, cx.listener(|m, e: &MouseDownEvent, _, cx| if let Some(p) = m.pad.as_mut() { let q = e.position - p.area.origin; p.strokes.push(vec![[q.x.into(), q.y.into()]]); p.drawing = true; cx.notify() }))
                .on_mouse_move(cx.listener(|m, e: &MouseMoveEvent, _, cx| if let Some(p) = m.pad.as_mut().filter(|p| p.drawing) {
                    if e.pressed_button.is_none() { p.drawing = false; return }
                    let q = e.position - p.area.origin;
                    if let Some(s) = p.strokes.last_mut() { s.push([f32::from(q.x).clamp(0., PAD.0), f32::from(q.y).clamp(0., PAD.1)]) }
                    cx.notify();
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|m, _: &MouseUpEvent, _, _| if let Some(p) = m.pad.as_mut() { p.drawing = false }))
                .child(canvas(move |b, _, cx| this.update(cx, |m, _| if let Some(p) = m.pad.as_mut() { p.area = b }), move |b, _, window, _| {
                    let line = Bounds::new(b.origin + point(px(24.), b.size.height * 0.75), size(b.size.width - px(48.), px(1.)));
                    window.paint_quad(fill(line, rgb(0xC8CCD4)));
                    for s in &strokes {
                        let mut path = PathBuilder::stroke(px(2.4));
                        path.move_to(b.origin + point(px(s[0][0]), px(s[0][1])));
                        s[1..].iter().for_each(|q| path.line_to(b.origin + point(px(q[0]), px(q[1]))));
                        if s.len() > 1 && let Ok(path) = path.build() { window.paint_path(path, rgb3(INK.map(f64::from))) }
                    }
                }).size_full().absolute().inset_0()))
            .when(p.way != 0, |d| match &p.shown {
                Some(i) => d.child(img(ImageSource::Render(i.clone())).max_w(px(PAD.0 - 40.)).max_h(px(PAD.1 - 30.)).object_fit(ObjectFit::Contain)),
                None => d.text_color(rgb(0x767676)).child(if p.way == 1 { "Your name appears here" } else { "A photo or scan of your signature; its paper is taken out" }),
            });
        let fonts = (p.way == 1).then(|| div().flex().flex_wrap().gap_1().children(hands().iter().enumerate().map(|(i, (n, _))| pick(10 + i, n, p.font == i).on_click(cx.listener(move |m, _, _, cx| { if let Some(p) = m.pad.as_mut() { p.font = i } m.show_typed(cx) }))).collect::<Vec<_>>()));
        let keep = p.keep;
        Some(div().id("pad-back").occlude().absolute().inset_0().bg(c.shade).flex().items_center().justify_center()
            .child(div().id("pad-box").role(Role::Dialog).aria_label("Your signature").track_focus(&p.focus).p_5().rounded_lg().bg(c.surface).border_1().border_color(c.line).shadow_lg().flex().flex_col().gap_3()
                .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child("Your signature"))
                .child(div().flex().gap_1().children(ways))
                .children((p.way == 1).then(|| div().px_2().py_1().rounded_md().border_1().border_color(c.line).bg(c.field).child(p.name.clone())))
                .children(fonts)
                .child(sheet)
                .child(div().id("pad-keep").tick("Keep it on this computer for next time", keep, c).flex().items_center().gap_2().cursor_pointer()
                    .child(div().size(px(16.)).rounded_sm().border_1().border_color(if keep { c.brand } else { c.muted }).bg(if keep { c.brand } else { c.field }).flex().items_center().justify_center().when(keep, |d| d.child(crate::theme::icon("checkmark_16", 12., c.on_brand))))
                    .child("Keep it on this computer for next time").on_click(cx.listener(|m, _, _, cx| if let Some(p) = m.pad.as_mut() { p.keep = !p.keep; cx.notify() })))
                .child(div().w(px(PAD.0)).text_color(c.muted).child("This puts your signature on the page as ink would. To prove who signed and that nothing changed since, use Sign with certificate."))
                .children(p.wrong.clone().map(|w| div().text_color(c.danger).child(w)))
                .child(div().flex().flex_row_reverse().gap_2()
                    .child(button("pad-use", "Use", true).on_click(cx.listener(|m, _, w, cx| m.keep_pad(w, cx))))
                    .child(button("pad-cancel", "Cancel", false).on_click(cx.listener(|m, _, w, cx| m.close_pad(w, cx))))
                    .when(p.way == 0, |d| d.child(button("pad-clear", "Clear", false).on_click(cx.listener(|m, _, _, cx| if let Some(p) = m.pad.as_mut() { p.strokes.clear(); cx.notify() }))))
                    .when(p.way == 2, |d| d.child(button("pad-file", "Choose picture", false).on_click(cx.listener(|m, _, w, cx| m.ask_files("Choose", false, w, cx, |m, mut f, _, cx| {
                        let Some(f) = f.pop() else { return };
                        let got = std::fs::read(&f).map_err(io).and_then(|b| sign::image(&f.file_name().unwrap_or_default().to_string_lossy(), &b));
                        if let Some(p) = m.pad.as_mut() {
                            match got { Ok(s) => { p.shown = picture_of(&s); p.picture = Some(s); p.wrong = None } Err(e) => p.wrong = Some(format!("The picture can't be used: {}", e.message)) }
                            cx.notify();
                        }
                    })))))))
            .into_any_element())
    }
    pub fn close_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pad.take().is_some() { window.focus(&self.focus, cx); cx.notify() }
    }

    // ---- Certificates ----

    /// Sign into a field of the document.
    pub fn sign_field(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_source(Some(name), window, cx);
    }
    fn ask_source(&mut self, field: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let d = Dialog::new("Sign with a certificate", &["Next", "Cancel"], move |m, b, v, w, cx| {
            let field = field.clone();
            match (b, v[1].pick()) {
                (0, 0) => m.ask_files("Choose", false, w, cx, move |m, mut f, w, cx| if let Some(f) = f.pop() { m.ask_unlock(f, field, w, cx) }),
                (0, 1) => m.read_identities(Source::System, String::new(), field, cx),
                (0, _) => m.ask_new_identity(field, w, cx),
                _ => {}
            }
            Said::Close
        }, cx)
        .note("A certificate proves who signed, and shows if anything changed afterwards.")
        .choice("Your certificate is", &["A file (.pfx, .p12, .pem)", "On this computer", "Not made yet"], 0);
        self.show(d, window, cx);
    }
    fn ask_unlock(&mut self, f: PathBuf, field: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let d = Dialog::new("Certificate password", &["Open", "Cancel"], move |m, b, v, _, cx| {
            if b == 0 {
                let pem = std::fs::read(&f).is_ok_and(|b| b.windows(10).any(|w| w == b"-----BEGIN"));
                let s = if pem { Source::Pem { certificates: f.clone(), key: None } } else { Source::Pkcs12(f.clone()) };
                m.read_identities(s, v[1].text().to_string(), field.clone(), cx);
            }
            Said::Close
        }, cx).note(format!("Password for {name}, if it has one:")).secret("Password", cx);
        self.show(d, window, cx);
    }
    fn ask_new_identity(&mut self, field: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let author = self.settings.author.clone();
        let d = Dialog::new("New certificate", &["Make", "Cancel"], move |m, b, v, w, cx| {
            if b != 0 {
                return Said::Close;
            }
            let (name, word) = (v[1].text().trim().to_string(), v[2].text().to_string());
            if word.chars().count() < 6 { return Said::Wrong("The password needs at least 6 characters.".into()) }
            if word != v[3].text() { return Said::Wrong("The two passwords aren't the same.".into()) }
            let made = match protect::create_local(&name, &word) { Ok(p) => p, Err(e) => return Said::Wrong(format!("{e}.")) };
            let field = field.clone();
            m.ask_where(format!("{name} certificate.pem"), w, cx, move |m, to, _, cx| match write_private(&to, &made) {
                Ok(()) => m.read_identities(Source::Pem { certificates: to, key: None }, word, field, cx),
                Err(e) => m.say(format!("The certificate couldn't be saved: {e}"), true, cx),
            });
            Said::Close
        }, cx)
        .note("A certificate you make yourself shows that nothing changed since you signed. Other people's programs will say they don't know who made it; for one they trust, buy it from a certificate company.")
        .text("Your name", &author, cx).secret("Password for the certificate", cx).secret("The same again", cx);
        self.show(d, window, cx);
    }
    fn read_identities(&mut self, from: Source, password: String, field: Option<String>, cx: &mut Context<Self>) {
        let post = self.post.clone();
        // The system may ask the person something first.
        crate::task::aside(cx.background_executor(), async move {
            let got = from.identities(&password).map_err(|e| e.to_string());
            let _ = post.try_send(Box::new(move |m, w, cx| match got {
                Ok(ids) => m.ask_signing(ids, field, w, cx),
                Err(e) => m.say(format!("No certificate to sign with: {e}"), true, cx),
            }));
        }).detach();
    }
    pub fn ask_signing(&mut self, ids: Vec<Identity>, field: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let names: Vec<String> = ids.iter().map(|i| format!("{} (until {})", protect::person(&i.subject), i.expires.split('T').next().unwrap_or(&i.expires))).collect();
        let ids: Vec<Arc<Mutex<Identity>>> = ids.into_iter().map(|i| Arc::new(Mutex::new(i))).collect();
        let look = self.my_signature();
        let has = look.is_some();
        let in_field = field.is_some();
        let mut d = Dialog::new("Sign", &["Sign", "Cancel"], move |m, b, v, w, cx| {
            if b != 0 {
                return Said::Close;
            }
            let time = v[4].yes().then(|| v[5].text().trim().to_string());
            if time.as_ref().is_some_and(|t| !TimestampServer::valid_url(t)) {
                return Said::Wrong("The time service's address isn't a web address.".into());
            }
            let plan = Plan { who: ids[v[0].pick()].clone(), reason: v[1].text().trim().into(), location: v[2].text().trim().into(), certify: v[3].yes(), time, look: if has && v[6].yes() { look.clone() } else { None } };
            let show = v[if has { 7 } else { 6 }..].first().is_none_or(|v| v.yes());
            match &field {
                Some(f) => m.sign_with(plan, Placement::Field(f.clone()), w, cx),
                None if show => {
                    m.plan = Some(plan);
                    m.tool = Tool::SignBox;
                    m.say("Drag a box where the signature should show", false, cx);
                }
                None => m.sign_with(plan, Placement::Invisible, w, cx),
            }
            Said::Close
        }, cx)
        .choice("Sign as", &names, 0).text("Reason, if you want to give one", "", cx).text("Place, if you want to give one", "", cx)
        .check("After this, allow only filling in forms and further signatures", false)
        .check("Have the time confirmed by a time service (goes online)", false).text("Time service", TimestampServer::DIGICERT_URL, cx);
        if has { d = d.check("Show my own signature in it", true) }
        if !in_field { d = d.check("Show it on the page", true) }
        d = d.note("The time service gets a fingerprint of the signature, never the document.");
        self.show(d, window, cx);
    }
    pub fn sign_in_box(&mut self, page: usize, rect: Box4, window: &mut Window, cx: &mut Context<Self>) {
        self.tool = Tool::Select;
        if let Some(p) = self.plan.take() { self.sign_with(p, Placement::New { page, rect }, window, cx) }
    }
    /// Signing always makes a new file, so the one signed is never at risk.
    fn sign_with(&mut self, plan: Plan, place: Placement, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tab() else { return };
        let name = format!("{} signed.pdf", t.name.trim_end_matches(".pdf"));
        self.ask_where(name, window, cx, move |m, to, _, cx| {
            if m.tabs.iter().any(|t| t.path.as_ref() == Some(&to)) {
                return m.say("That document is open. Choose another name for the signed one.", true, cx);
            }
            let post = m.post.clone();
            m.work("Signing", move |s| {
                // Beside it first: signing never writes over a file.
                let part = to.with_extension(format!("{}.signing", std::process::id()));
                let who = plan.who.lock().map_err(io)?;
                let how = Signing { identity: &who, place, look: plan.look.as_ref(), reason: &plan.reason, location: &plan.location, time: plan.time.as_deref(), certify: plan.certify };
                let made = s.sign_copy(&part, &how).and_then(|_| std::fs::rename(&part, &to).map_err(io));
                if made.is_err() { let _ = std::fs::remove_file(&part); }
                made?;
                let _ = post.try_send(Box::new(move |m, w, cx| m.open_files(vec![to], w, cx)));
                Ok("Signed. The signed copy is open.".into())
            }, cx);
        });
    }

    /// Check a newly opened document's signatures without being asked.
    pub fn check_quietly(&mut self, id: u64) {
        let post = self.post.clone();
        let Some(t) = self.by_id(id) else { return };
        t.handle.send(move |s| {
            let told: Option<Vec<Told>> = crate::app::guarded(|| s.signatures()).ok().map(|r| r.iter().filter(|r| !r.document_timestamp).map(protect::tell).collect());
            let _ = post.try_send(Box::new(move |m, _, cx| {
                let Some(told) = told.filter(|t| !t.is_empty()) else { return };
                let worst = told.iter().max_by_key(|t| match t.verdict { Verdict::Good => 0, Verdict::Unknown => 1, Verdict::Bad => 2 });
                let said = worst.map(|t| (format!("Signed by {}. {}", t.who, t.lines[0]), t.verdict == Verdict::Bad));
                if let Some(t) = m.by_id(id) { t.signed = Some(told) }
                if let Some((said, bad)) = said { m.say(said, bad, cx) }
                cx.notify();
            }));
        });
    }
    fn show_signatures(&mut self, cx: &mut Context<Self>) {
        let (post, changed) = (self.post.clone(), self.tab().and_then(|t| t.snap.as_ref()).is_some_and(|s| s.modified));
        self.work("Checking signatures", move |s| {
            let told: Vec<Told> = s.signatures()?.iter().map(protect::tell).collect();
            if told.is_empty() {
                return Ok("This document has no certificate signatures".into());
            }
            let n = told.len();
            let _ = post.try_send(Box::new(move |m, w, cx| {
                let mut d = Dialog::new("Signatures", &["Close"], |_, _, _, _, _| Said::Close, cx);
                if changed { d = d.note("Changes you haven't saved aren't part of this.") }
                for t in &told {
                    let word = match t.verdict { Verdict::Good => "Valid", Verdict::Unknown => "Not confirmed", Verdict::Bad => "Not valid" };
                    d = d.fact(word, t.who.clone());
                    for l in &t.lines { d = d.fact("", l.clone()) }
                }
                if let Some(t) = m.tab_mut() { t.signed = Some(told) }
                m.show(d, w, cx);
            }));
            Ok(if n == 1 { "Checked 1 signature".into() } else { format!("Checked {n} signatures") })
        }, cx);
    }
    /// A word on the document's signatures for the status bar.
    pub fn signed_chip(&self, c: Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let told = self.tab()?.signed.as_ref()?;
        let bad = told.iter().any(|t| t.verdict == Verdict::Bad);
        let good = told.iter().all(|t| t.verdict == Verdict::Good);
        let (word, color) = if bad { ("Signature not valid", c.danger) } else if good { ("Signed, valid", c.brand) } else { ("Signed, not confirmed", c.muted) };
        Some(div().id("signed").button(word, c).px_2().rounded_sm().cursor_pointer().hover(|s| s.bg(c.hover)).flex().items_center().gap_1().text_color(color).child(crate::theme::icon("signature_32", 14., color)).child(word)
            .on_click(cx.listener(|m, _, w, cx| m.run(Cmd::CheckSignatures, w, cx))).into_any_element())
    }

    /// Commands that protect. False when `c` isn't one.
    pub fn protect_command(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match c {
            Cmd::RedactFind => self.ask_find_private(window, cx),
            Cmd::RedactPages => for p in self.chosen() {
                if let Some(s) = self.tab().and_then(|t| t.layout.sizes().get(p).copied()) { self.mark_redaction(p, vec![[0.0, 0.0, s.w as f64, s.h as f64]], cx) }
            },
            Cmd::RedactClear => if let Some(t) = self.tab_mut() { t.marks.clear() },
            Cmd::RedactApply => self.ask_apply(window, cx),
            Cmd::HiddenData => self.ask_hidden(cx),
            Cmd::Password => self.ask_password(window, cx),
            Cmd::RemovePassword => {
                let r = self.doc().map(|d| d.rights());
                if !r.is_some_and(|r| r.encrypted) { self.say("This document has no password", false, cx) } else { self.save(None, SaveKind::Unprotect, false, window, cx) }
            }
            Cmd::MySignature => self.open_pad(window, cx),
            Cmd::PlaceSignature => if self.my_signature().is_some() {
                self.tool = Tool::Sign;
                self.say("Click a page to place your signature", false, cx);
            } else { self.open_pad(window, cx) },
            Cmd::Certificate => self.ask_source(None, window, cx),
            Cmd::CheckSignatures => self.show_signatures(cx),
            _ => return false,
        }
        cx.notify();
        true
    }
}

const INK: [f32; 3] = [0.05, 0.13, 0.42];

/// Written for this person's eyes only.
fn write_private(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(to)?;
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    f.write_all(bytes)?;
    f.sync_all()
}

fn keep_signature(s: &Signature) {
    let Some(f) = crate::settings::beside("signature.json") else { return };
    let picture = if let sign::Ink::Image { png } = &s.ink { png.clone() } else { vec![] };
    let _ = f.parent().map(std::fs::create_dir_all);
    let _ = serde_json::to_vec(s).map(|j| write_private(&f, &j));
    let _ = if picture.is_empty() { std::fs::remove_file(f.with_extension("png")) } else { write_private(&f.with_extension("png"), &picture) };
}
fn kept_signature() -> Option<Signature> {
    let f = crate::settings::beside("signature.json")?;
    let mut s: Signature = serde_json::from_slice(&std::fs::read(&f).ok()?).ok()?;
    if let sign::Ink::Image { png } = &mut s.ink { *png = std::fs::read(f.with_extension("png")).ok()? }
    Some(s)
}
