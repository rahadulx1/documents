//! Arranging pages, and what goes on many pages at once: headers, watermarks, stamps, bookmarks.

use crate::access::Control as _;
use crate::app::Main;
use crate::commands::{Cmd, Run, Tool};
use crate::dialog::{Dialog, Said};
use crate::theme::{Colors, icon};
use documents_core::core::outline::PageAnnot;
use documents_core::core::parse_page_range;
use documents_core::ops::edit::outline::{self, Entry, Target, View};
use documents_core::ops::edit::picture::ImageData;
use documents_core::ops::edit::stamps::{self, Border, Design, Fill, Look, Standard};
use documents_core::ops::edit::{Anchor, HeaderFooterSlot, HeaderFooterSpec, ImageStampSpec, Numbering, Op, StampFont, StampSpec, annots, crop, number_labels, watermarks};
use documents_core::pages::{SplitMode, merge};
use documents_core::{Changed, Session};
use gpui::{prelude::*, *};
use std::collections::BTreeSet;

/// Pages being dragged to another place.
#[derive(Clone)]
pub struct PagesDrag(pub u64, pub Vec<usize>);

struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = crate::theme::colors(cx);
        div().px_3().py_1().rounded_md().shadow_md().bg(c.brand).text_color(c.on_brand).text_size(px(12.)).child(self.0.clone())
    }
}

const THUMB: f32 = 128.;
pub const ROW: f32 = THUMB + 32.;
const CELL: f32 = 156.;
const STAMPS: [(&str, Standard); 8] = [("Approved", Standard::Approved), ("Rejected", Standard::Rejected), ("Draft", Standard::Draft), ("Final", Standard::Final), ("Confidential", Standard::Confidential), ("Received", Standard::Received), ("Reviewed", Standard::Reviewed), ("For comment", Standard::ForComment)];
const WHERE: [&str; 3] = ["All pages", "Chosen pages", "These pages"];

fn count_of(n: usize) -> String {
    if n == 1 { "1 page".into() } else { format!("{n} pages") }
}

fn text_spec(size: f64, color: [f64; 3], margin: f64) -> StampSpec {
    StampSpec { font: StampFont::Helvetica, size, color, opacity: 1.0, rotate: 0.0, anchor: Anchor::Center, margin, offset: (0.0, 0.0), under: false, face: None, origin: None, invisible: false, letter_spacing: 0.0, ocg: None, artifact_subtype: None }
}

impl Main {
    /// The pages a page command is for: those chosen in the page list, or the one being read.
    pub fn chosen(&self) -> Vec<usize> {
        self.tab().map_or(vec![], |t| if t.chosen.is_empty() { vec![t.page()] } else { t.chosen.iter().copied().collect() })
    }

    /// The chooser rows shared by everything that can go on some pages only.
    pub fn where_rows(&self, d: Dialog, cx: &mut Context<Self>) -> Dialog {
        let several = self.tab().is_some_and(|t| !t.chosen.is_empty());
        d.choice("On", &WHERE, several as usize).text("These pages, such as 1-3, 5", "", cx)
    }
    pub fn where_of(&self, pick: usize, typed: &str) -> Result<Vec<usize>, String> {
        let n = self.tab().map_or(0, |t| t.layout.pages());
        match pick {
            0 => Ok((0..n).collect()),
            1 => Ok(self.chosen()),
            _ if typed.trim().is_empty() => Err("Type the pages, such as 1-3, 5.".into()),
            _ => parse_page_range(typed, n).map_err(|e| e.message),
        }
    }

    pub fn op(&mut self, changed: Changed, op: Op, cx: &mut Context<Self>) {
        self.edit(changed, move |s| s.apply(op).map(drop), cx);
    }

    /// Commands about pages. False when `c` isn't one.
    pub fn organise(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(t) = self.tab() else { return false };
        let (page, count) = (t.page(), t.layout.pages());
        let chosen = self.chosen();
        match c {
            Cmd::Organise => self.grid = !self.grid,
            Cmd::RotateLeft | Cmd::RotateRight => {
                let degrees = if c == Cmd::RotateLeft { -90 } else { 90 };
                self.op(Changed::Pages(chosen.clone()), Op::Rotate { pages: chosen, degrees, absolute: false }, cx);
            }
            Cmd::DeletePages if chosen.len() >= count => self.say("A document needs at least one page.", true, cx),
            Cmd::DeletePages => {
                self.say(format!("Deleted {}. Undo brings them back.", count_of(chosen.len())), false, cx);
                self.edit(Changed::All, move |s| s.delete_pages(&chosen), cx);
            }
            Cmd::InsertBlank => {
                let at = chosen.last().map_or(count, |p| p + 1);
                let s = self.tab().and_then(|t| t.layout.sizes().get(at - 1)).map_or([595.0, 842.0], |s| [s.w as f64, s.h as f64]);
                self.op(Changed::All, Op::InsertBlank { at, count: 1, size: s }, cx);
            }
            Cmd::InsertFile => {
                let at = chosen.last().map_or(count, |p| p + 1);
                self.ask_files("Insert", true, window, cx, move |m, files, _, cx| m.insert_files(files, at, cx));
            }
            Cmd::ReplacePages => self.ask_files("Replace", false, window, cx, move |m, mut f, _, cx| {
                let Some(f) = f.pop() else { return };
                m.say("The chosen pages were replaced. Undo brings them back.", false, cx);
                m.edit(Changed::All, move |s| {
                    let n = s.insert_file(&f, None, chosen[0])?;
                    s.delete_pages(&chosen.iter().map(|p| p + n).collect::<Vec<_>>())
                }, cx);
            }),
            Cmd::Extract => {
                let name = self.tab().map_or(String::new(), |t| t.name.trim_end_matches(".pdf").to_string());
                self.ask_where(format!("{name} pages.pdf"), window, cx, move |m, to, _, cx| {
                    let n = count_of(chosen.len());
                    m.work("Extracting", move |s| s.extract(&chosen, &to).map(|_| format!("Saved {n} to a new file")), cx);
                });
            }
            Cmd::Split => self.ask_split(window, cx),
            Cmd::Merge => self.ask_files("Join", true, window, cx, |m, files, w, cx| m.ask_merge(files, w, cx)),
            Cmd::Uncrop => self.op(Changed::Pages(chosen.clone()), Op::Uncrop { pages: chosen }, cx),
            Cmd::HeaderFooter => self.ask_header(window, cx),
            Cmd::PageNumbers => self.ask_numbers(window, cx),
            Cmd::Watermark => self.ask_watermark(window, cx),
            Cmd::ImageMark => self.ask_files("Choose", false, window, cx, |m, mut f, w, cx| if let Some(f) = f.pop() { m.ask_image_mark(f, w, cx) }),
            Cmd::RemoveMarks => self.find_marks(cx),
            Cmd::PaperSize => self.ask_paper(window, cx),
            Cmd::ChooseStamp => self.ask_stamp(window, cx),
            Cmd::AddBookmark => {
                let d = Dialog::new("Add bookmark", &["Add", "Cancel"], move |m, b, v, _, cx| {
                    let title = v[0].text().trim().to_string();
                    if b == 0 && !title.is_empty() {
                        let after = m.tab().and_then(|t| t.mark);
                        m.outline_edit(move |o| {
                            let e = Entry { title: title.clone(), target: Target::Page(View { page, ..View::default() }), open: true, ..Entry::default() };
                            let at = after.map_or(outline::flatten(o).len(), |n| n + 1);
                            outline::insert(o, at, e);
                        }, cx);
                    }
                    Said::Close
                }, cx).text(format!("Name for page {}", page + 1), &format!("Page {}", page + 1), cx);
                self.show(d, window, cx);
            }
            Cmd::RenameBookmark => {
                let Some((n, was)) = self.marked() else { return true };
                let d = Dialog::new("Rename bookmark", &["Rename", "Cancel"], move |m, b, v, _, cx| {
                    let title = v[0].text().trim().to_string();
                    if b == 0 && !title.is_empty() {
                        m.outline_edit(move |o| if let Some(e) = outline::path(o, n).and_then(|p| outline::at_mut(o, &p)) { e.title = title }, cx);
                    }
                    Said::Close
                }, cx).text("Name", &was, cx);
                self.show(d, window, cx);
            }
            Cmd::DeleteBookmark => if let Some((n, _)) = self.marked() {
                self.outline_edit(move |o| drop(outline::remove(o, n)), cx);
            },
            Cmd::IndentBookmark => if let Some((n, _)) = self.marked() {
                self.outline_edit(move |o| _ = outline::indent(o, n), cx);
            },
            Cmd::OutdentBookmark => if let Some((n, _)) = self.marked() {
                self.outline_edit(move |o| _ = outline::outdent(o, n), cx);
            },
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Long work that changes nothing here: shows what it does, then what came of it.
    pub fn work(&mut self, doing: &'static str, f: impl FnOnce(&mut Session) -> documents_core::core::Result<String> + Send + 'static, cx: &mut Context<Self>) {
        let post = self.post.clone();
        let Some(t) = self.tab_mut() else { return };
        let id = t.id;
        t.busy = Some(doing);
        t.handle.send(move |s| {
            let r = crate::app::guarded(|| f(s));
            let _ = post.try_send(Box::new(move |m, _, cx| {
                if let Some(t) = m.by_id(id) {
                    t.busy = None;
                }
                match r {
                    Ok(t) => m.say(t, false, cx),
                    Err(e) => m.say(format!("That couldn't be done: {}", e.message), true, cx),
                }
            }));
        });
        cx.notify();
    }

    pub fn insert_files(&mut self, files: Vec<std::path::PathBuf>, at: usize, cx: &mut Context<Self>) {
        self.edit(Changed::All, move |s| {
            let mut at = at;
            for f in &files {
                at += s.insert_file(f, None, at)?;
            }
            Ok(())
        }, cx);
    }

    fn ask_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = Dialog::new("Split into files", &["Choose folder…", "Cancel"], |m, b, v, w, cx| {
            if b != 0 {
                return Said::Close;
            }
            let mode = match v[0].pick() {
                0 => match v[1].text().trim().parse::<usize>() {
                    Ok(n) if n > 0 => SplitMode::Every(n),
                    _ => return Said::Wrong("Type how many pages each file should have.".into()),
                },
                1 => SplitMode::ByOutline,
                _ => match v[2].text().split([',', ' ']).filter(|p| !p.is_empty()).map(str::parse).collect::<Result<Vec<usize>, _>>() {
                    Ok(p) if !p.is_empty() => SplitMode::At(p),
                    _ => return Said::Wrong("Type the pages where a new file starts, such as 5, 9.".into()),
                },
            };
            let stem = m.tab().map_or(String::new(), |t| t.name.trim_end_matches(".pdf").to_string());
            let asked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Split here".into()) });
            cx.spawn_in(w, async move |this, cx| {
                if let Ok(Ok(Some(dirs))) = asked.await
                    && let Some(dir) = dirs.into_iter().next()
                {
                    let _ = this.update(cx, |m, cx| m.work("Splitting", move |s| s.split(&mode, &dir, &stem).map(|f| format!("Made {} files", f.len())), cx));
                }
            }).detach();
            Said::Close
        }, cx)
        .choice("New file", &["Every few pages", "At each bookmark", "At these pages"], 0)
        .text("Pages in each file", "10", cx)
        .text("Pages where a new file starts", "", cx);
        self.show(d, window, cx);
    }

    fn ask_merge(&mut self, mut files: Vec<std::path::PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        // Names in counting order: "2" before "10".
        files.sort_by_key(|f| {
            let n = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            let mut key = vec![];
            for c in n.chars() {
                match (c.to_digit(10), key.last_mut()) {
                    (Some(d), Some((0, v, _))) => *v = *v * 10 + d as u64,
                    (Some(d), _) => key.push((0, d as u64, ' ')),
                    _ => key.push((1, 0, c)),
                }
            }
            key
        });
        if files.len() < 2 {
            return self.say("Choose at least two files to join.", true, cx);
        }
        let list = files.clone();
        let mut d = Dialog::new("Join files", &["Join…", "Cancel"], move |m, b, _, w, cx| {
            if b == 0 {
                let list = list.clone();
                m.ask_where("Joined.pdf".into(), w, cx, move |m, to, _, cx| {
                    let post = m.post.clone();
                    m.say("Joining…", false, cx);
                    std::thread::spawn(move || {
                        let r = crate::app::guarded(|| merge(&list, &to));
                        let _ = post.try_send(Box::new(move |m, w, cx| match r {
                            Ok(_) => m.open_files(vec![to], w, cx),
                            Err(e) => m.say(format!("The files couldn't be joined: {}", e.message), true, cx),
                        }));
                    });
                });
            }
            Said::Close
        }, cx)
        .note("The files are joined in this order into a new file. The originals stay as they are, and you can drag pages afterwards.");
        for (i, f) in files.iter().enumerate() {
            d = d.fact((i + 1).to_string(), f.file_name().unwrap_or_default().to_string_lossy().into_owned());
        }
        self.show(d, window, cx);
    }

    pub fn ask_crop(&mut self, page: usize, r: [f64; 4], window: &mut Window, cx: &mut Context<Self>) {
        let d = Dialog::new("Crop pages", &["Crop", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let pages = match v[1].pick() {
                0 => vec![page],
                n => match m.where_of(n - 1, v[2].text()) {
                    Ok(p) => p,
                    Err(e) => return Said::Wrong(e),
                },
            };
            let boxes: Vec<_> = pages.iter().map(|p| (*p, r)).collect();
            m.op(Changed::All, Op::Crop { boxes }, cx);
            m.tool = Tool::Select;
            Said::Close
        }, cx)
        .note("What is outside the area is hidden, not removed: anyone can bring it back. Use Redact to remove something for good.")
        .choice("Crop", &["This page", "All pages", "Chosen pages", "These pages"], 0)
        .text("These pages, such as 1-3, 5", "", cx);
        self.show(d, window, cx);
    }

    fn ask_header(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const SLOTS: [(&str, Anchor); 6] = [("Top left", Anchor::TopLeft), ("Top middle", Anchor::Top), ("Top right", Anchor::TopRight), ("Bottom left", Anchor::BottomLeft), ("Bottom middle", Anchor::Bottom), ("Bottom right", Anchor::BottomRight)];
        let mut d = Dialog::new("Header and footer", &["Add", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let slots: Vec<_> = SLOTS.iter().enumerate().filter(|(i, _)| !v[1 + i].text().trim().is_empty()).map(|(i, s)| HeaderFooterSlot { anchor: s.1, text: v[1 + i].text().to_string() }).collect();
            if slots.is_empty() {
                return Said::Wrong("Type something for at least one place.".into());
            }
            if let Some(u) = slots.iter().find_map(|s| documents_core::ops::edit::unknown_macro(&s.text)) {
                return Said::Wrong(format!("{u} isn't something that can be filled in."));
            }
            let Some(size) = v[7].text().trim().parse::<f64>().ok().filter(|s| (4.0..=72.0).contains(s)) else { return Said::Wrong("The text size must be from 4 to 72.".into()) };
            let pages = match m.where_of(v[9].pick(), v[10].text()) {
                Ok(p) => p,
                Err(e) => return Said::Wrong(e),
            };
            let file = m.tab().map_or(String::new(), |t| t.name.to_string());
            let title = m.doc().and_then(|d| d.info().title).unwrap_or_default();
            let spec = HeaderFooterSpec { slots, spec: text_spec(size, [0.0; 3], 28.0), date: stamps::today(), file, title, skip_first: v[8].yes(), pages: Some(pages.clone()) };
            m.op(Changed::Pages(pages), Op::HeaderFooter { spec }, cx);
            Said::Close
        }, cx)
        .note("These are filled in on each page: {page}, {pages}, {date}, {title}, {file}");
        for (name, _) in SLOTS {
            d = d.text(name, "", cx);
        }
        d = d.text("Text size", "10", cx).check("Not on the first page", false);
        let d = self.where_rows(d, cx);
        self.show(d, window, cx);
    }

    fn ask_numbers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const AT: [(&str, Anchor); 6] = [("Bottom middle", Anchor::Bottom), ("Bottom right", Anchor::BottomRight), ("Bottom left", Anchor::BottomLeft), ("Top middle", Anchor::Top), ("Top right", Anchor::TopRight), ("Top left", Anchor::TopLeft)];
        const LOOK: [(&str, &str); 4] = [("1", "{n}"), ("Page 1", "Page {n}"), ("1 of 9", "{n} of {pages}"), ("Bates", "{n}")];
        let d = Dialog::new("Page numbers", &["Add", "Cancel"], |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let Ok(start) = v[1].text().trim().parse::<u64>() else { return Said::Wrong("The first number must be a whole number.".into()) };
            let Some(digits) = v[4].text().trim().parse::<usize>().ok().filter(|d| (1..=15).contains(d)) else { return Said::Wrong("Digits must be from 1 to 15.".into()) };
            let pages = match m.where_of(v[5].pick(), v[6].text()) {
                Ok(p) => p,
                Err(e) => return Said::Wrong(e),
            };
            let bates = (v[0].pick() == 3).then(|| (v[3].text().to_string(), digits));
            let n = Numbering { format: LOOK[v[0].pick()].1.into(), start, bates };
            let count = m.tab().map_or(0, |t| t.layout.pages());
            let items = number_labels(&n, &pages, count);
            let spec = StampSpec { anchor: AT[v[2].pick()].1, artifact_subtype: Some("Footer".into()), ..text_spec(10.0, [0.0; 3], 28.0) };
            m.op(Changed::Pages(pages), Op::Stamp { items, spec }, cx);
            Said::Close
        }, cx)
        .choice("Looks like", &LOOK.map(|l| l.0), 0)
        .text("First number", "1", cx)
        .choice("Place", &AT.map(|a| a.0), 0)
        .text("Bates: text before the number", "", cx)
        .text("Bates: digits", "6", cx);
        let d = self.where_rows(d, cx);
        self.show(d, window, cx);
    }

    fn ask_watermark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let color = self.settings.color;
        let d = Dialog::new("Watermark", &["Add", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let text = v[0].text().trim().to_string();
            if text.is_empty() {
                return Said::Wrong("Type the words of the watermark.".into());
            }
            let Some(size) = v[1].text().trim().parse::<f64>().ok().filter(|s| (6.0..=400.0).contains(s)) else { return Said::Wrong("The text size must be from 6 to 400.".into()) };
            let pages = match m.where_of(v[5].pick(), v[6].text()) {
                Ok(p) => p,
                Err(e) => return Said::Wrong(e),
            };
            let spec = StampSpec {
                font: StampFont::HelveticaBold,
                rotate: [45.0, 0.0, 90.0][v[2].pick()],
                opacity: [0.15, 0.3, 0.6, 1.0][v[3].pick()],
                under: v[4].yes(),
                artifact_subtype: Some("Watermark".into()),
                ..text_spec(size, color, 28.0)
            };
            let items = pages.iter().map(|p| (*p, text.clone())).collect();
            m.op(Changed::Pages(pages), Op::Stamp { items, spec }, cx);
            Said::Close
        }, cx)
        .text("Words", "CONFIDENTIAL", cx)
        .text("Text size", "64", cx)
        .choice("Direction", &["Slanting", "Level", "Upright"], 0)
        .choice("Strength", &["Faint", "Light", "Strong", "Solid"], 1)
        .check("Behind the page's own content", false);
        let d = self.where_rows(d, cx).note("The colour is the one chosen on the Comment tab.");
        self.show(d, window, cx);
    }

    fn ask_image_mark(&mut self, file: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let bytes = match std::fs::read(&file) {
            Ok(b) => std::sync::Arc::new(b),
            Err(e) => return self.say(format!("The picture couldn't be read: {e}"), true, cx),
        };
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let d = Dialog::new("Picture on pages", &["Add", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let pages = match m.where_of(v[4].pick(), v[5].text()) {
                Ok(p) => p,
                Err(e) => return Said::Wrong(e),
            };
            let spec = ImageStampSpec {
                scale: [0.25, 0.5, 1.0][v[1].pick()],
                opacity: [0.15, 0.3, 0.6, 1.0][v[2].pick()],
                rotate: 0.0,
                anchor: [Anchor::Center, Anchor::TopLeft, Anchor::TopRight, Anchor::BottomLeft, Anchor::BottomRight][v[0].pick()],
                margin: 24.0,
                offset: (0.0, 0.0),
                origin: None,
                under: v[3].yes(),
                ocg: None,
                artifact_subtype: Some("Watermark".into()),
            };
            m.op(Changed::Pages(pages.clone()), Op::StampImage { pages, image: ImageData { name: name.clone(), bytes: bytes.clone() }, spec }, cx);
            Said::Close
        }, cx)
        .choice("Place", &["Middle", "Top left", "Top right", "Bottom left", "Bottom right"], 0)
        .choice("Size", &["Quarter", "Half", "Whole page"], 1)
        .choice("Strength", &["Faint", "Light", "Strong", "Solid"], 1)
        .check("Behind the page's own content", true);
        let d = self.where_rows(d, cx);
        self.show(d, window, cx);
    }

    fn find_marks(&mut self, cx: &mut Context<Self>) {
        let post = self.post.clone();
        let Some(t) = self.tab_mut() else { return };
        let id = t.id;
        t.busy = Some("Looking for watermarks");
        t.handle.send(move |s| {
            let found = crate::app::guarded(|| watermarks::scan_watermarks(s.editor()?, &Default::default()));
            let _ = post.try_send(Box::new(move |m, w, cx| {
                if let Some(t) = m.by_id(id) {
                    t.busy = None;
                }
                let items = match found {
                    Ok(i) if i.is_empty() => return m.say("No watermarks were found.", false, cx),
                    Ok(i) => i,
                    Err(e) => return m.say(e.message, true, cx),
                };
                let ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
                let mut d = Dialog::new("Remove watermarks", &["Remove", "Cancel"], move |m, b, v, _, cx| {
                    let ids: Vec<String> = ids.iter().zip(&v[1..]).filter(|(_, v)| v.yes()).map(|(i, _)| i.clone()).collect();
                    if b == 0 && !ids.is_empty() {
                        m.op(Changed::All, Op::RemoveWatermarks { ids }, cx);
                    }
                    Said::Close
                }, cx).note("These look like watermarks. Tick the ones to remove.");
                for i in items.iter().take(40) {
                    d = d.check(format!("{} ({})", i.label, count_of(i.pages.len())), i.default_checked);
                }
                m.show(d, w, cx);
            }));
        });
        cx.notify();
    }

    fn ask_paper(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const PAPER: [(&str, [f64; 2]); 5] = [("A4", [595.28, 841.89]), ("A3", [841.89, 1190.55]), ("A5", [419.53, 595.28]), ("Letter", [612.0, 792.0]), ("Legal", [612.0, 1008.0])];
        let d = Dialog::new("Page size", &["Change", "Cancel"], |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            match m.where_of(v[2].pick(), v[3].text()) {
                Ok(pages) => m.op(Changed::All, Op::Resize { pages, size: PAPER[v[0].pick()].1, fit: if v[1].pick() == 0 { crop::Fit::Scale } else { crop::Fit::Centre } }, cx),
                Err(e) => return Said::Wrong(e),
            }
            Said::Close
        }, cx)
        .choice("Size", &PAPER.map(|p| p.0), 0)
        .choice("What is on the page", &["Scale to fit", "Keep its size"], 0);
        let d = self.where_rows(d, cx);
        self.show(d, window, cx);
    }

    // ---- Stamps ----

    fn ask_stamp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut names: Vec<&str> = STAMPS.iter().map(|s| s.0).collect();
        names.push("My own words");
        let own = self.settings.stamp_words.clone();
        let at = self.settings.stamp.min(names.len() - 1);
        let d = Dialog::new("Stamp", &["Use", "Cancel"], |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            if v[0].pick() == STAMPS.len() && v[1].text().trim().is_empty() {
                return Said::Wrong("Type the words of your stamp.".into());
            }
            m.settings.stamp = v[0].pick();
            m.settings.stamp_words = v[1].text().trim().to_string();
            m.settings.save();
            m.tool = Tool::Stamp;
            m.say("Click a page to place the stamp", false, cx);
            Said::Close
        }, cx)
        .choice("Stamp", &names, at)
        .text("My own words ({date} and {name} are filled in)", &own, cx);
        self.show(d, window, cx);
    }

    fn stamp_look(&self, page: usize) -> Look {
        let s = &self.settings;
        let (design, word) = match STAMPS.get(s.stamp) {
            Some((n, d)) => (Design::Standard(*d), n.to_uppercase()),
            None => (Design::Words { text: s.stamp_words.clone(), color: s.color.map(|c| c as f32), border: Border::Box }, String::new()),
        };
        let pages = self.tab().map_or(0, |t| t.layout.pages());
        stamps::resolve(&design, &Fill { word, name: self.author().unwrap_or_default(), date: stamps::today(), page: page + 1, pages })
    }
    pub fn place_stamp(&mut self, page: usize, center: [f64; 2], cx: &mut Context<Self>) {
        let (id, date) = annots::stamp();
        let op = Op::AddStamp { page, center, width: 170.0, angle: 0.0, look: self.stamp_look(page), author: self.author().unwrap_or_default(), id, date };
        self.op(Changed::Pages(vec![page]), op, cx);
        self.tool = Tool::Select;
    }

    /// The pencil strokes under a point, for the eraser.
    pub fn erase_at(&mut self, page: usize, p: documents_core::core::Point, cx: &mut Context<Self>) {
        let hit = self.comment_at(page, p).filter(|a: &&PageAnnot| a.subtype == "Ink").map(|a| a.index);
        if let Some(i) = hit.filter(|_| self.tab().is_some_and(|t| t.busy.is_none())) {
            self.delete_comment(page, i, cx);
        }
    }

    // ---- Bookmarks ----

    fn marked(&self) -> Option<(usize, String)> {
        let t = self.tab()?;
        let n = t.mark?;
        let mut all = vec![];
        documents_core::core::OutlineItem::walk(t.outline.as_ref()?, &mut all, 0);
        Some((n, all.get(n)?.1.title.clone()))
    }
    fn outline_edit(&mut self, f: impl FnOnce(&mut Vec<Entry>) + Send + 'static, cx: &mut Context<Self>) {
        self.edit(Changed::Nothing, move |s| {
            let mut items = outline::read(s.editor()?);
            f(&mut items);
            s.apply(Op::SetOutline { items }).map(drop)
        }, cx);
    }
    pub fn bookmark_tools(&self, c: Colors) -> Div {
        let some = self.tab().is_some_and(|t| t.mark.is_some());
        let b = |id: &'static str, pic: &'static str, tip: &'static str, cmd: Cmd, on: bool| {
            div().id(id).role(Role::Button).aria_label(tip).when(on, |d| d.button(tip, c)).p_1().rounded_sm().child(icon(pic, 14., if on { c.text } else { c.faint })).tooltip(crate::ribbon::tip(tip.into(), None))
                .when(on, |d| d.cursor_pointer().hover(|s| s.bg(c.hover)).on_click(move |_, w, cx| w.dispatch_action(Box::new(Run(cmd)), cx)))
        };
        div().flex().gap_1().px_2().pb_1()
            .child(b("mark-add", "add_16", "Add bookmark for this page", Cmd::AddBookmark, true))
            .child(b("mark-name", "ax_pencil", "Rename", Cmd::RenameBookmark, some))
            .child(b("mark-in", "chevron_right_12", "Move under the one above", Cmd::IndentBookmark, some))
            .child(b("mark-out", "chevron_left_12", "Move out one level", Cmd::OutdentBookmark, some))
            .child(b("mark-delete", "dismiss_16", "Delete", Cmd::DeleteBookmark, some))
    }

    // ---- The page list ----

    fn choose(&mut self, page: usize, e: &ClickEvent, cx: &mut Context<Self>) {
        let m = e.modifiers();
        let toggle = m.secondary(cx);
        let Some(t) = self.tab_mut() else { return };
        if m.shift {
            let from = t.chosen_from.unwrap_or_else(|| t.page());
            t.chosen = (from.min(page)..=from.max(page)).collect();
        } else if toggle {
            if t.chosen.is_empty() {
                let now = t.page();
                t.chosen.insert(now);
            }
            if !t.chosen.remove(&page) {
                t.chosen.insert(page);
            }
            t.chosen_from = Some(page);
        } else {
            t.chosen = BTreeSet::from([page]);
            t.chosen_from = Some(page);
            self.go_to(page, None, true, cx);
        }
        cx.notify();
    }

    /// One page of the page list: a picture to click, choose and drag.
    pub fn thumb_cell(&self, p: usize, c: Colors, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some(t) = self.tab() else { return div().id("none") };
        let s = t.layout.sizes()[p];
        let (id, now, on) = (t.id, p == t.page(), t.chosen.contains(&p));
        let k = THUMB / s.w.max(s.h).max(1.0);
        let label = self.doc().and_then(|d| d.page_label(p)).unwrap_or_else(|| (p + 1).to_string());
        let this = cx.entity();
        let dragged = if on { t.chosen.iter().copied().collect() } else { vec![p] };
        div().id(("thumb", p)).role(Role::ListItem).aria_label(format!("Page {label}")).aria_selected(on || now).w(px(CELL)).h(px(ROW)).flex().flex_col().items_center().justify_center().gap_1().cursor_pointer().rounded_md().border_l_2().border_color(transparent_black())
            .when(on, |d| d.bg(c.brand_soft))
            .drag_over::<PagesDrag>(move |s, _, _, _| s.border_color(c.brand))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(c.brand))
            .child(div().p(px(3.)).rounded_sm().bg(if now { c.brand } else { transparent_black() })
                .child(div().w(px(s.w * k)).h(px(s.h * k)).bg(c.field).border_1().border_color(c.line).child(canvas(|_, _, _| (), move |b, _, window, cx| {
                    this.update(cx, |m, _| {
                        let Some(doc) = m.doc().cloned() else { return };
                        let theme = m.page_theme();
                        let mut jobs = std::mem::take(&mut m.thumbs);
                        m.tiles.thumb(&doc, p, (s.w, s.h), b, theme, window, &mut jobs);
                        m.thumbs = jobs;
                    });
                }).size_full())))
            .child(div().text_color(if now { c.brand } else { c.muted }).child(label))
            .on_click(cx.listener(move |m, e: &ClickEvent, _, cx| m.choose(p, e, cx)))
            .on_drag(PagesDrag(id, dragged), |d, _, _, cx| {
                let n = count_of(d.1.len());
                cx.new(|_| DragLabel(n))
            })
            .on_drop(cx.listener(move |m, d: &PagesDrag, _, cx| {
                if m.tab().is_none_or(|t| t.id != d.0) || d.1.contains(&p) {
                    return;
                }
                // Dragged down, they go after the page they're dropped on; up, before it.
                let to = if d.1.first().is_some_and(|f| *f < p) { p + 1 } else { p };
                let pages = d.1.clone();
                m.edit(Changed::All, move |s| s.move_pages(&pages, to), cx);
            }))
            .on_drop(cx.listener(move |m, f: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                m.insert_files(f.paths().to_vec(), p + 1, cx);
            }))
    }

    /// All pages side by side, in place of the page being read.
    pub fn page_grid(&mut self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        let n = self.tab().map_or(0, |t| t.layout.pages());
        let wide = f32::from(self.grid_width);
        let cols = ((wide - 24.0) / CELL).floor().max(1.0) as usize;
        let this = cx.entity();
        div().flex_1().min_w_0().h_full().relative().pt_2().bg(c.canvas)
            .child(uniform_list("grid", n.div_ceil(cols), cx.processor(move |m, rows: std::ops::Range<usize>, _, cx| {
                let n = m.tab().map_or(0, |t| t.layout.pages());
                rows.map(|r| div().px_3().h(px(ROW)).flex().children((r * cols..((r + 1) * cols).min(n)).map(|p| m.thumb_cell(p, c, cx)).collect::<Vec<_>>())).collect()
            })).size_full())
            // The page view, which asks for what is drawn, isn't there to do it.
            .child(canvas(|_, _, _| (), move |b, _, window, cx| this.update(cx, |m, cx| {
                if m.grid_width != b.size.width {
                    m.grid_width = b.size.width;
                    cx.notify();
                }
                m.tiles.begin(window);
                let jobs = std::mem::take(&mut m.thumbs);
                m.tiles.end(jobs);
            })).absolute().top_0().left_0().w_full().h_0())
            .into_any_element()
    }
}
