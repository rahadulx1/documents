//! The comment tools: marking text, drawing, notes and text boxes; picking, moving and deleting
//! what is there.

use crate::access::Control as _;
use crate::app::Main;
use crate::commands::{Cmd, Tool};
use documents_core::core::measure::AnnotStatus;
use crate::theme::Colors;
use crate::view::rgb3;
use documents_core::Changed;
use documents_core::core::{Error, ErrorKind, Point as PagePoint, Rect, Result as Done};
use documents_core::core::outline::PageAnnot;
use documents_core::ops::edit::annots::{self, LineEnding, Markup, Shape, stamp};
use documents_core::ops::edit::{EditDoc, Op};
use gpui::{prelude::*, *};

/// A shape being drawn.
pub struct Draft {
    pub page: usize,
    pub tool: Tool,
    pub points: Vec<[f64; 2]>,
    color: [f64; 3],
    width: f64,
}

/// The comment chosen by a click.
#[derive(Clone)]
pub struct Picked {
    pub page: usize,
    pub index: usize,
    pub annot: PageAnnot,
    from: PagePoint,
    by: [f64; 2],
}

pub enum What {
    Note,
    Box([f64; 4]),
    /// Change the words of the comment picked.
    Words(usize),
    Reply(usize),
}

/// The small card a comment's words are typed in.
pub struct Card {
    page: usize,
    at: [f64; 2],
    what: What,
}

fn corners(a: [f64; 2], b: [f64; 2]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
}

impl Picked {
    pub fn rect_now(&self) -> Rect {
        let [a, b, c, d] = self.annot.rect;
        let (x, y) = (self.by[0] as f32, self.by[1] as f32);
        Rect::new(a + x, b + y, c + x, d + y)
    }
    fn moved(&self) -> bool {
        self.by[0].hypot(self.by[1]) > 2.0
    }
}

impl Draft {
    /// The shape, once it's big enough to have been meant.
    fn shape(&self) -> Option<Shape> {
        let (a, b) = (*self.points.first()?, *self.points.last()?);
        let far = (a[0] - b[0]).hypot(a[1] - b[1]) > 3.0;
        Some(match self.tool {
            Tool::Ink if self.points.len() > 1 => Shape::Ink(vec![self.points.clone()]),
            Tool::Line if far => Shape::Line { from: a, to: b, start_end: LineEnding::None, end_end: LineEnding::None },
            Tool::Arrow if far => Shape::Arrow(a, b),
            Tool::Rect if far => Shape::Square(corners(a, b)),
            Tool::Ellipse if far => Shape::Circle(corners(a, b)),
            _ => return None,
        })
    }

    pub fn paint(&self, o: Point<Pixels>, zoom: f32, window: &mut Window) {
        let at = |p: &[f64; 2]| o + point(px(p[0] as f32 * zoom), px(p[1] as f32 * zoom));
        let color = rgb3(self.color);
        let width = px((self.width as f32 * zoom).max(1.0));
        let (Some(a), Some(b)) = (self.points.first(), self.points.last()) else { return };
        let mut path = PathBuilder::stroke(width);
        match self.tool {
            Tool::Rect | Tool::TextBox | Tool::Crop | Tool::Snapshot | Tool::CropPicture | Tool::Link | Tool::Redact | Tool::SignBox | Tool::NewField(_) => {
                let r = corners(*a, *b);
                let r = Bounds::from_corners(at(&[r[0], r[1]]), at(&[r[2], r[3]]));
                return window.paint_quad(outline(r, color, BorderStyle::Solid).border_widths(if self.tool == Tool::Rect { width } else { px(1.) }));
            }
            Tool::Ellipse => {
                let r = corners(*a, *b);
                let (c, h) = ([(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0], [(r[2] - r[0]) / 2.0, (r[3] - r[1]) / 2.0]);
                for i in 0..=64 {
                    let (s, k) = (i as f64 / 64.0 * std::f64::consts::TAU).sin_cos();
                    let p = at(&[c[0] + h[0] * k, c[1] + h[1] * s]);
                    if i == 0 { path.move_to(p) } else { path.line_to(p) }
                }
            }
            Tool::Ink | Tool::Path | Tool::Area => {
                path.move_to(at(a));
                self.points[1..].iter().for_each(|p| path.line_to(at(p)));
                if self.tool == Tool::Area && self.points.len() > 2 { path.line_to(at(a)) }
            }
            _ => {
                path.move_to(at(a));
                path.line_to(at(b));
                if self.tool == Tool::Arrow {
                    let turn = (b[1] - a[1]).atan2(b[0] - a[0]);
                    for side in [2.6f64, -2.6] {
                        let l = 4.0 + self.width * 3.0;
                        path.move_to(at(b));
                        path.line_to(at(&[b[0] + l * (turn + side).cos(), b[1] + l * (turn + side).sin()]));
                    }
                }
            }
        }
        if let Ok(p) = path.build() {
            window.paint_path(p, color);
        }
    }
}

/// The comment at `index` of a page, as the editor holds it.
fn comment(d: &EditDoc, page: usize, index: usize) -> Done<annots::PageAnnot> {
    let gone = || Error::new(ErrorKind::InvalidArgument, "the comment is no longer there");
    let r = annots::at(d, page, index).ok_or_else(gone)?;
    annots::list(d, page)?.into_iter().find(|a| a.annot == r).ok_or_else(gone)
}

fn is_comment(a: &PageAnnot) -> bool {
    documents_core::protect::is_comment(&a.subtype) && a.reply_to.is_none()
}

/// A line of the comment list.
pub struct Line {
    pub page: usize,
    pub annot: PageAnnot,
    pub reply: bool,
    pub status: Option<String>,
}

pub const SORT: [&str; 3] = ["Page", "Newest", "Author"];
pub const SHOW: [&str; 3] = ["All", "Open", "Settled"];

/// What reviewers last said of comment `a`: on itself, or as a reply that only carries a verdict.
pub fn status_of(a: &PageAnnot, all: &[PageAnnot]) -> Option<String> {
    let said = all.iter().filter(|r| r.reply_to == Some(a.index)).filter_map(|r| r.state.clone()).next_back();
    said.or_else(|| a.state.clone()).filter(|s| matches!(s.as_str(), "Accepted" | "Rejected" | "Completed" | "Cancelled"))
}

/// The words answering comment `index`, replies to replies included.
pub fn replies_to(index: usize, all: &[PageAnnot]) -> Vec<&PageAnnot> {
    let root = |a: &PageAnnot| {
        let mut to = a.reply_to;
        // A damaged file can have them answer each other in a ring.
        for _ in 0..50 {
            match to.and_then(|i| all.iter().find(|b| b.index == i)).and_then(|b| b.reply_to) {
                Some(up) => to = Some(up),
                None => break,
            }
        }
        to
    };
    all.iter().filter(|a| a.reply_to.is_some() && a.state.is_none() && root(a) == Some(index)).collect()
}

fn lines(pages: Vec<(usize, std::sync::Arc<[PageAnnot]>)>, by: usize, show: usize) -> Vec<Line> {
    let mut roots: Vec<(usize, &[PageAnnot], &PageAnnot, Option<String>)> = pages.iter().flat_map(|(p, all)| all.iter().filter(|a| is_comment(a)).map(|a| (*p, &**all, a, status_of(a, all)))).filter(|r| show == 0 || (show == 2) == r.3.is_some()).collect();
    match by {
        1 => roots.sort_by(|a, b| b.2.modified.cmp(&a.2.modified)),
        2 => roots.sort_by_key(|r| r.2.author.as_ref().map(|a| a.to_lowercase())),
        _ => roots.sort_by(|a, b| (a.0, a.2.rect[1] as i32, a.2.rect[0] as i32).cmp(&(b.0, b.2.rect[1] as i32, b.2.rect[0] as i32))),
    }
    let mut out = vec![];
    for (page, all, a, status) in roots {
        out.push(Line { page, annot: a.clone(), reply: false, status });
        out.extend(replies_to(a.index, all).into_iter().map(|r| Line { page, annot: r.clone(), reply: true, status: None }));
    }
    out
}

impl Main {
    pub fn author(&self) -> Option<String> {
        Some(self.settings.author.clone()).filter(|a| !a.is_empty())
    }
    pub fn markup(&self, shape: Shape) -> Markup {
        Markup { shape, color: self.settings.color, width: self.settings.width, author: self.author(), ..Default::default() }
    }
    fn add_markup(&mut self, page: usize, markup: Markup, cx: &mut Context<Self>) {
        let (id, date) = stamp();
        self.edit(Changed::Pages(vec![page]), move |s| s.apply(Op::AddMarkup { page, markup, id, date }).map(drop), cx);
    }

    pub fn comment_at(&self, page: usize, p: PagePoint) -> Option<&PageAnnot> {
        let f = self.tab()?.facts.get(&page)?;
        PageAnnot::under(&f.annots, [p.x, p.y]).filter(|a| is_comment(a))
    }

    /// Choose the comment under the pointer. False when there is none.
    pub fn pick(&mut self, page: usize, p: PagePoint, cx: &mut Context<Self>) -> bool {
        let found = self.comment_at(page, p).cloned();
        let Some(t) = self.tab_mut() else { return false };
        t.picked = found.map(|annot| Picked { page, index: annot.index, annot, from: p, by: [0.0; 2] });
        cx.notify();
        t.picked.is_some()
    }

    pub fn pick_index(&mut self, page: usize, annot: PageAnnot, cx: &mut Context<Self>) {
        if let Some(t) = self.tab_mut() {
            t.picked = Some(Picked { page, index: annot.index, annot, from: PagePoint::new(0.0, 0.0), by: [0.0; 2] });
            cx.notify();
        }
    }

    /// Read every comment of the document for the panel, once for each change.
    pub fn gather(&mut self, cx: &mut Context<Self>) {
        let (by, show) = (self.settings.comments_by, self.settings.comments_show);
        let Some(t) = self.tab_mut().filter(|t| t.comments.is_none() && !t.gathering) else { return };
        let Some(s) = &t.snap else { return };
        t.gathering = true;
        let (id, revision, doc, n) = (t.id, s.revision, s.doc.clone(), t.layout.pages());
        let read = crate::task::aside(cx.background_executor(), async move { lines((0..n).map(|p| (p, doc.annots(p))).filter(|a| !a.1.is_empty()).collect(), by, show) });
        cx.spawn(async move |this, cx| {
            let list = std::sync::Arc::new(read.await);
            let _ = this.update(cx, |m, cx| {
                let same = (m.settings.comments_by, m.settings.comments_show) == (by, show);
                if let Some(t) = m.by_id(id).filter(|t| t.snap.as_ref().is_some_and(|s| s.revision == revision)) {
                    t.comments = same.then_some(list);
                    t.gathering = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn start_draft(&mut self, page: usize, p: PagePoint, window: &mut Window, cx: &mut Context<Self>) {
        let at = [p.x as f64, p.y as f64];
        if self.tool == Tool::Note {
            return self.open_card(Card { page, at, what: What::Note }, "", window, cx);
        }
        if self.tool.measures().is_some() { self.read_scale(page) }
        // The highlighter's yellow would be no use for a line: shapes have a colour of their own.
        self.draft = Some(Draft { page, tool: self.tool, points: vec![at], color: self.settings.color, width: self.settings.width });
    }

    /// Copy a part of a page as a picture, as sharp as print, whatever the zoom.
    fn snapshot(&mut self, page: usize, r: [f64; 4], cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else { return };
        let read = crate::task::aside(cx.background_executor(), async move {
            crate::app::guarded(|| {
                // A plan metres wide would otherwise be hundreds of megabytes.
                let dpi = (6000.0 * 72.0 / (r[2] - r[0]).max(r[3] - r[1])).min(200.0);
                let (png, w, h) = documents_core::export::images::render_page_image(&doc, page, dpi as f32, Some(r.map(|v| v as f32)), documents_core::export::images::PageImageFormat::Png, 100, &Default::default())?;
                Ok::<_, documents_core::core::Error>((png, w, h))
            })
        });
        cx.spawn(async move |this, cx| {
            let got = read.await;
            let _ = this.update(cx, |m, cx| match got {
                Ok((png, w, h)) => {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, png)));
                    m.say(format!("Copied as a picture, {w} × {h}"), false, cx);
                }
                Err(e) => m.say(format!("The picture couldn't be copied: {}", e.message), true, cx),
            });
        })
        .detach();
    }

    pub fn move_draft(&mut self, at: Point<Pixels>, straight: bool) {
        let v = self.view_size();
        if let Some(d) = self.draft.as_ref() {
            let page = d.page;
            let Some(t) = self.tab() else { return };
            let (r, size) = (t.layout.place(page, t.zoom, t.wide(v.0)), t.layout.sizes()[page]);
            let q = t.layout.off(page, [(f32::from(at.x - self.view.left()) as f64 + t.x - r.x) / t.zoom, (f32::from(at.y - self.view.top()) as f64 + t.y - r.y) / t.zoom]);
            let q = [q[0].clamp(0.0, size.w as f64), q[1].clamp(0.0, size.h as f64)];
            let d = self.draft.as_mut().expect("just seen");
            if d.tool == Tool::Ink {
                return d.points.push(q);
            }
            let last = if d.tool.by_points() { d.points.len() - 1 } else { 1 };
            let (a, mut b) = (d.points[last.saturating_sub(1).min(d.points.len() - 1)], q);
            if straight {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                b = if matches!(d.tool, Tool::Line | Tool::Arrow | Tool::Distance | Tool::Path | Tool::Area | Tool::Calibrate) {
                    let turn = (dy.atan2(dx) / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
                    let l = dx.hypot(dy);
                    [a[0] + l * turn.cos(), a[1] + l * turn.sin()]
                } else {
                    let side = dx.abs().max(dy.abs());
                    [a[0] + side.copysign(dx), a[1] + side.copysign(dy)]
                };
            }
            d.points.truncate(last);
            d.points.push(b);
        } else if let Some((page, p)) = self.page_point(at)
            && let Some(k) = self.tab_mut().and_then(|t| t.picked.as_mut()).filter(|k| k.page == page && !k.annot.text_mark())
        {
            k.by = [(p.x - k.from.x) as f64, (p.y - k.from.y) as f64];
        }
    }

    pub fn finish_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.draft.take() {
            if d.tool == Tool::TextBox {
                let (a, b) = (d.points[0], *d.points.last().expect("one at least"));
                let mut r = corners(a, b);
                // A click makes a box of a usual size.
                if r[2] - r[0] < 20.0 || r[3] - r[1] < 12.0 {
                    r = [a[0], a[1], a[0] + 200.0, a[1] + 40.0];
                }
                return self.open_card(Card { page: d.page, at: [r[0], r[3]], what: What::Box(r) }, "", window, cx);
            }
            if matches!(d.tool, Tool::Distance | Tool::Calibrate) {
                let (a, b) = (d.points[0], *d.points.last().expect("one at least"));
                let far = (a[0] - b[0]).hypot(a[1] - b[1]);
                match crate::measure::shape_of(d.tool, &d.points).filter(|_| far > 3.0) {
                    Some(_) if d.tool == Tool::Calibrate => self.ask_known(d.page, far, window, cx),
                    Some(s) => self.add_measure(d.tool, d.page, s, cx),
                    None => {}
                }
                return;
            }
            if d.tool == Tool::Snapshot {
                let r = corners(d.points[0], *d.points.last().expect("one at least"));
                if r[2] - r[0] > 2.0 && r[3] - r[1] > 2.0 { self.snapshot(d.page, r, cx) }
                return;
            }
            if d.tool == Tool::Crop {
                let r = corners(d.points[0], *d.points.last().expect("one at least"));
                if r[2] - r[0] > 10.0 && r[3] - r[1] > 10.0 {
                    self.ask_crop(d.page, r, window, cx);
                }
                return;
            }
            if let Tool::NewField(k) = d.tool {
                let mut r = corners(d.points[0], *d.points.last().expect("one at least"));
                // A click makes one of a usual size.
                if r[2] - r[0] < 6.0 || r[3] - r[1] < 6.0 {
                    let [w, h] = match k { crate::forms::NewField::Check => [14.0, 14.0], crate::forms::NewField::Radio => [14.0, 54.0], crate::forms::NewField::List => [150.0, 60.0], crate::forms::NewField::Signature => [180.0, 50.0], _ => [150.0, 20.0] };
                    r = [r[0], r[1], r[0] + w, r[1] + h];
                }
                return self.ask_field(Some((k, d.page, r)), window, cx);
            }
            if matches!(d.tool, Tool::Redact | Tool::SignBox) {
                let r = corners(d.points[0], *d.points.last().expect("one at least"));
                if r[2] - r[0] > 2.0 && r[3] - r[1] > 2.0 {
                    if d.tool == Tool::Redact { self.mark_redaction(d.page, vec![r], cx) } else { self.sign_in_box(d.page, r, window, cx) }
                }
                return;
            }
            if matches!(d.tool, Tool::CropPicture | Tool::Link) {
                let r = corners(d.points[0], *d.points.last().expect("one at least"));
                if r[2] - r[0] > 4.0 && r[3] - r[1] > 4.0 {
                    if d.tool == Tool::Link { self.ask_link(Some((d.page, r)), None, window, cx) } else { self.crop_held(d.page, r, cx) }
                }
                return;
            }
            if let Some(shape) = d.shape() {
                let m = self.markup(shape);
                self.add_markup(d.page, m, cx);
            }
            return;
        }
        let Some(k) = self.tab().and_then(|t| t.picked.clone()).filter(Picked::moved) else { return };
        let to = k.rect_now();
        let (page, index) = (k.page, k.index);
        let to = [to.x0 as f64, to.y0 as f64, to.x1 as f64, to.y1 as f64];
        let from = k.annot.rect.map(f64::from);
        self.edit(Changed::Pages(vec![page]), move |s| {
            let (_, date) = stamp();
            let a = comment(s.editor()?, page, index)?;
            let shape = a.markup.as_ref().and_then(|m| match m.shape {
                Shape::Note([x, y]) => Some(Shape::Note([x + to[0] - from[0], y + to[1] - from[1]])),
                _ => m.shape.fitted(from, to),
            });
            let op = match (a.markup, shape) {
                (Some(m), Some(shape)) => Op::EditMarkup { page, annot: a.annot, markup: Markup { shape, ..m }, date },
                _ => Op::SetAnnotRect { page, annot: a.annot, rect: to, date },
            };
            s.apply(op).map(drop)
        }, cx);
    }

    /// Mark the text selected with the marking tool in use.
    pub fn use_on_selection(&mut self, cx: &mut Context<Self>) {
        if self.tool == Tool::Redact {
            self.mark_selection(cx);
            return;
        }
        let make = match self.tool {
            Tool::Highlight => Shape::Highlight,
            Tool::Underline => Shape::Underline,
            Tool::Strike => Shape::StrikeOut,
            Tool::Squiggly => Shape::Squiggly,
            _ => return,
        };
        let Some(t) = self.tab_mut() else { return };
        let Some(sel) = t.sel.take().filter(|s| !s.is_empty()) else { return };
        let (a, b) = sel.range();
        let (color, author) = (if self.tool == Tool::Highlight { [1.0, 0.85, 0.2] } else { self.settings.color }, self.author());
        let doc = self.doc().cloned();
        self.edit(Changed::Pages((a.page..=b.page).collect()), move |s| {
            let Some(doc) = doc else { return Ok(()) };
            // One mark on each page the selection covers, undone together.
            let mut ops = vec![];
            for page in a.page..=b.page {
                let text = doc.text_page(page)?;
                let Some(range) = sel.page_range(page, text.chars.len()) else { continue };
                let rects: Vec<_> = text.range_rects(range).iter().map(|r| [r.x0, r.y0, r.x1, r.y1].map(f64::from)).collect();
                if !rects.is_empty() {
                    let (id, date) = stamp();
                    ops.push(Op::AddMarkup { page, markup: Markup { shape: make(rects), color, author: author.clone(), ..Default::default() }, id, date });
                }
            }
            s.apply_all(ops)
        }, cx);
    }

    /// Show the comment list another way.
    pub fn arrange_comments(&mut self, by: usize, show: usize, cx: &mut Context<Self>) {
        (self.settings.comments_by, self.settings.comments_show) = (by, show);
        self.settings.save();
        self.tabs.iter_mut().for_each(|t| t.comments = None);
        cx.notify();
    }
    pub fn set_status(&mut self, page: usize, index: usize, status: AnnotStatus, cx: &mut Context<Self>) {
        self.edit(Changed::Pages(vec![page]), move |s| {
            let a = comment(s.editor()?, page, index)?;
            let (_, date) = stamp();
            s.apply(Op::SetAnnotMeta { page, annot: a.annot, status: Some(status), subject: None, contents: None, date }).map(drop)
        }, cx);
    }
    pub fn reply(&mut self, page: usize, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.tab().and_then(|t| t.picked.as_ref()).map(|k| k.annot.clone()) else { return };
        self.open_card(Card { page, at: [a.rect[0] as f64, a.rect[3] as f64], what: What::Reply(index) }, "", window, cx);
    }

    pub fn share_comments(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let name = self.tab().map_or(String::new(), |t| t.name.trim_end_matches(".pdf").to_string());
        let write = |to: &std::path::Path, b: &[u8]| documents_core::ops::pdf::durable::write(to, b).map_err(|e| Error::new(ErrorKind::Io, e.to_string()));
        match c {
            _ if self.tab().is_none() => return false,
            Cmd::ExportComments => self.ask_where(format!("{name} comments.xfdf"), window, cx, move |m, to, _, cx| m.work("Exporting comments", move |s| {
                let (xml, n) = s.comments_out()?;
                write(&to, xml.as_bytes())?;
                Ok(format!("Saved {n} comments. Stamps and attached files aren't included."))
            }, cx)),
            Cmd::ImportComments => self.ask_files("Import", false, window, cx, |m, mut f, _, cx| {
                let (Some(f), post) = (f.pop(), m.post.clone()) else { return };
                m.edit(Changed::All, move |s| {
                    let xml = std::fs::read_to_string(&f).map_err(|e| Error::new(ErrorKind::Io, e.to_string()))?;
                    let (n, skipped) = s.comments_in(&xml)?;
                    let _ = post.try_send(Box::new(move |m, _, cx| m.say(if skipped > 0 { format!("Added {n} comments. {skipped} couldn't be added: their page isn't here, or their kind isn't known.") } else { format!("Added {n} comments") }, skipped > 0, cx)));
                    Ok(())
                }, cx);
            }),
            Cmd::CommentSummary => self.ask_where(format!("{name} comments.pdf"), window, cx, move |m, to, _, cx| m.work("Making the summary", move |s| {
                use documents_core::ops::edit::markup_summary::{export_markup_summary_pdf, extract_all_markups, write_markups_csv};
                let rows = extract_all_markups(s.editor()?)?;
                let table = to.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
                write(&to, &if table { write_markups_csv(&rows).into_bytes() } else { export_markup_summary_pdf(&rows, &name)? })?;
                Ok(format!("Saved a summary of {} comments", rows.len()))
            }, cx)),
            _ => return false,
        }
        true
    }

    pub fn delete_picked(&mut self, cx: &mut Context<Self>) {
        if let Some(k) = self.tab().and_then(|t| t.picked.clone()) {
            self.delete_comment(k.page, k.index, cx);
        }
    }
    pub fn delete_comment(&mut self, page: usize, index: usize, cx: &mut Context<Self>) {
        self.edit(Changed::Pages(vec![page]), move |s| {
            let a = comment(s.editor()?, page, index)?;
            s.apply(Op::DeleteAnnots { items: vec![(page, a.annot)] }).map(drop)
        }, cx);
    }

    // ---- The card ----

    fn open_card(&mut self, card: Card, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.card = Some(card);
        self.note_field.update(cx, |f, cx| {
            f.set(words, cx);
            f.to_end();
        });
        window.focus(&self.note_field.read(cx).focus.clone(), cx);
        cx.notify();
    }
    pub fn edit_words(&mut self, page: usize, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.tab().and_then(|t| t.facts.get(&page)?.annots.iter().find(|a| a.index == index).cloned()) else { return };
        let at = [a.rect[0] as f64, a.rect[3] as f64];
        self.open_card(Card { page, at, what: What::Words(index) }, a.contents.as_deref().unwrap_or(""), window, cx);
    }
    pub fn keep_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.card.take() else { return };
        let words = self.note_field.read(cx).text().trim_end().to_string();
        window.focus(&self.focus, cx);
        cx.notify();
        let page = c.page;
        match c.what {
            What::Words(index) => self.edit(Changed::Pages(vec![page]), move |s| {
                let a = comment(s.editor()?, page, index)?;
                let (_, date) = stamp();
                let contents = Some(words);
                s.apply(match a.markup {
                    Some(m) => Op::EditMarkup { page, annot: a.annot, markup: Markup { contents, ..m }, date },
                    None => Op::SetAnnotMeta { page, annot: a.annot, status: None, subject: None, contents, date },
                }).map(drop)
            }, cx),
            _ if words.is_empty() => {}
            What::Reply(index) => {
                let m = Markup { contents: Some(words), flags: Some(documents_core::xfdf::REPLY), ..self.markup(Shape::Note(c.at)) };
                self.edit(Changed::Pages(vec![page]), move |s| {
                    let a = comment(s.editor()?, page, index)?;
                    let (id, date) = stamp();
                    let markup = Markup { shape: Shape::Note([a.rect[0], a.rect[1]]), in_reply_to: Some(a.annot), ..m };
                    s.apply(Op::AddMarkup { page, markup, id, date }).map(drop)
                }, cx);
            }
            What::Note => {
                let m = Markup { contents: Some(words), color: [1.0, 0.8, 0.2], ..self.markup(Shape::Note(c.at)) };
                self.add_markup(page, m, cx);
                self.tool = Tool::Select;
            }
            What::Box(rect) => {
                let size = 12.0;
                // As tall as its words need.
                let need = annots::text_box_preview(&words, rect, size).map(|p| p.lines.len() as f64 * size * 1.25 + 8.0).unwrap_or(0.0);
                let rect = [rect[0], rect[1], rect[2], rect[3].max(rect[1] + need)];
                let shape = Shape::FreeText { rect, size, align: None, border_color: None, fill_color: None, font: None, fit: false };
                let m = Markup { contents: Some(words), ..self.markup(shape) };
                self.add_markup(page, m, cx);
                self.tool = Tool::Select;
            }
        }
    }

    pub fn tool_overlay(&self, c: Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.tab()?;
        let v = self.view_size();
        let place = |page: usize, at: [f64; 2]| {
            let r = t.layout.place(page, t.zoom, t.wide(v.0));
            let at = t.layout.on(page, [at[0], at[1], at[0], at[1]]);
            let (x, y) = (r.x + at[0] * t.zoom - t.x, r.y + at[1] * t.zoom - t.y + 8.0);
            (px(x.clamp(4.0, (v.0 - 300.0).max(4.0)) as f32), px(y.clamp(4.0, (v.1 - 160.0).max(4.0)) as f32))
        };
        let button = |id: &'static str, name: &'static str, main: bool| {
            div().id(id).button(name, c).px_3().py(px(3.)).rounded_md().cursor_pointer().border_1()
                .map(|d| if main { d.bg(c.brand).border_color(c.brand).text_color(c.on_brand) } else { d.bg(c.field).border_color(c.line).hover(|s| s.bg(c.hover)) })
                .child(name)
        };
        let frame = |(x, y): (Pixels, Pixels)| div().id("card").occlude().absolute().left(x).top(y).w(px(280.)).p_3().rounded_lg().bg(c.surface).border_1().border_color(c.line).shadow_lg().flex().flex_col().gap_2();
        if let Some(card) = &self.card {
            return Some(
                frame(place(card.page, card.at))
                    .child(div().id("card-text").max_h(px(200.)).overflow_y_scroll().p_2().rounded_md().border_1().border_color(c.line).bg(c.field).child(div().min_h(px(54.)).child(self.note_field.clone())))
                    .child(div().flex().gap_2().child(button("keep", "Done", true).on_click(cx.listener(|m, _, w, cx| m.keep_card(w, cx))))
                        .child(button("drop", "Cancel", false).on_click(cx.listener(|m, _, w, cx| { m.card = None; w.focus(&m.focus, cx); cx.notify() }))))
                    .into_any_element(),
            );
        }
        let k = t.picked.as_ref().filter(|k| !k.moved() && self.drag.is_none())?;
        let (page, index) = (k.page, k.index);
        let words = k.annot.contents.clone().unwrap_or_default();
        let (replies, status) = t.facts.get(&page).map_or((vec![], None), |f| (replies_to(index, &f.annots).into_iter().cloned().collect(), status_of(&k.annot, &f.annots)));
        let verdicts = [("Open", AnnotStatus::None), ("Accepted", AnnotStatus::Accepted), ("Rejected", AnnotStatus::Rejected), ("Completed", AnnotStatus::Completed)].map(|(name, s)| {
            let on = status.as_deref().unwrap_or("Open") == name;
            div().id(name).one_of(name, on, c).px_2().rounded_md().cursor_pointer().text_size(px(11.)).border_1().border_color(if on { c.brand } else { c.line }).bg(if on { c.brand_soft } else { c.field }).child(name)
                .on_click(cx.listener(move |m, _, _, cx| if !on { m.set_status(page, index, s, cx) }))
        });
        Some(
            frame(place(page, [k.annot.rect[0] as f64, k.annot.rect[3] as f64]))
                .children(k.annot.author.clone().map(|a| div().text_color(c.muted).child(a)))
                .when(!words.is_empty(), |d| d.child(div().id("words").max_h(px(160.)).overflow_y_scroll().child(words)))
                .when(!replies.is_empty(), |d| d.child(div().id("replies").max_h(px(140.)).overflow_y_scroll().flex().flex_col().gap_1().children(replies.into_iter().map(|r| {
                    div().pl_2().border_l_2().border_color(c.line).children(r.author.map(|a| div().text_color(c.muted).text_size(px(11.)).child(a))).child(r.contents.unwrap_or_default())
                }))))
                .child(div().flex().flex_wrap().gap_1().children(verdicts))
                .child(div().flex().gap_2()
                    .child(button("reply", "Reply", true).on_click(cx.listener(move |m, _, w, cx| m.reply(page, index, w, cx))))
                    .child(button("words-edit", "Edit text", false).on_click(cx.listener(move |m, _, w, cx| m.edit_words(page, index, w, cx))))
                    .child(button("comment-delete", "Delete", false).on_click(cx.listener(move |m, _, _, cx| m.delete_comment(page, index, cx)))))
                .into_any_element(),
        )
    }
}
