//! The comment tools: marking text, drawing, notes and text boxes; picking, moving and deleting
//! what is there.

use crate::app::Main;
use crate::commands::Tool;
use crate::theme::Colors;
use crate::view::rgb3;
use axpdf_document::Changed;
use axpdf_document::core::{Error, ErrorKind, Point as PagePoint, Rect, Result as Done};
use axpdf_document::core::outline::PageAnnot;
use axpdf_document::ops::edit::annots::{self, LineEnding, Markup, Shape, stamp};
use axpdf_document::ops::edit::{EditDoc, Op};
use gpui::{prelude::*, *};

/// A shape being drawn.
pub struct Draft {
    pub page: usize,
    tool: Tool,
    points: Vec<[f64; 2]>,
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
            Tool::Rect | Tool::TextBox => {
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
            Tool::Ink => {
                path.move_to(at(a));
                self.points[1..].iter().for_each(|p| path.line_to(at(p)));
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
    !matches!(a.subtype.as_str(), "Link" | "Widget" | "Popup" | "TrapNet" | "PrinterMark") && a.reply_to.is_none()
}

impl Main {
    pub fn author(&self) -> Option<String> {
        Some(self.settings.author.clone()).filter(|a| !a.is_empty())
    }
    fn markup(&self, shape: Shape) -> Markup {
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
        let Some(t) = self.tab_mut().filter(|t| t.comments.is_none() && !t.gathering) else { return };
        let Some(s) = &t.snap else { return };
        t.gathering = true;
        let (id, revision, doc, n) = (t.id, s.revision, s.doc.clone(), t.layout.pages());
        let read = cx.background_executor().spawn(async move { (0..n).flat_map(|p| doc.annots(p).iter().filter(|a| is_comment(a)).map(|a| (p, a.clone())).collect::<Vec<_>>()).collect::<Vec<_>>() });
        cx.spawn(async move |this, cx| {
            let list = std::sync::Arc::new(read.await);
            let _ = this.update(cx, |m, cx| {
                if let Some(t) = m.by_id(id).filter(|t| t.snap.as_ref().is_some_and(|s| s.revision == revision)) {
                    t.comments = Some(list);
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
        // The highlighter's yellow would be no use for a line: shapes have a colour of their own.
        self.draft = Some(Draft { page, tool: self.tool, points: vec![at], color: self.settings.color, width: self.settings.width });
    }

    pub fn move_draft(&mut self, at: Point<Pixels>, straight: bool) {
        let v = self.view_size();
        if let Some(d) = self.draft.as_ref() {
            let page = d.page;
            let Some(t) = self.tab() else { return };
            let (r, size) = (t.layout.place(page, t.zoom, t.wide(v.0)), t.layout.sizes()[page]);
            let q = [
                ((f32::from(at.x - self.view.left()) as f64 + t.x - r.x) / t.zoom).clamp(0.0, size.w as f64),
                ((f32::from(at.y - self.view.top()) as f64 + t.y - r.y) / t.zoom).clamp(0.0, size.h as f64),
            ];
            let d = self.draft.as_mut().expect("just seen");
            if d.tool == Tool::Ink {
                return d.points.push(q);
            }
            let (a, mut b) = (d.points[0], q);
            if straight {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                b = if matches!(d.tool, Tool::Line | Tool::Arrow) {
                    let turn = (dy.atan2(dx) / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
                    let l = dx.hypot(dy);
                    [a[0] + l * turn.cos(), a[1] + l * turn.sin()]
                } else {
                    let side = dx.abs().max(dy.abs());
                    [a[0] + side.copysign(dx), a[1] + side.copysign(dy)]
                };
            }
            d.points.truncate(1);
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
            let (x, y) = (r.x + at[0] * t.zoom - t.x, r.y + at[1] * t.zoom - t.y + 8.0);
            (px(x.clamp(4.0, (v.0 - 300.0).max(4.0)) as f32), px(y.clamp(4.0, (v.1 - 160.0).max(4.0)) as f32))
        };
        let button = |id: &'static str, name: &'static str, main: bool| {
            div().id(id).px_3().py(px(3.)).rounded_md().cursor_pointer().border_1()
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
        Some(
            frame(place(page, [k.annot.rect[0] as f64, k.annot.rect[3] as f64]))
                .children(k.annot.author.clone().map(|a| div().text_color(c.muted).child(a)))
                .when(!words.is_empty(), |d| d.child(div().id("words").max_h(px(160.)).overflow_y_scroll().child(words)))
                .child(div().flex().gap_2()
                    .child(button("words-edit", "Edit text", false).on_click(cx.listener(move |m, _, w, cx| m.edit_words(page, index, w, cx))))
                    .child(button("comment-delete", "Delete", false).on_click(cx.listener(move |m, _, _, cx| m.delete_comment(page, index, cx)))))
                .into_any_element(),
        )
    }
}
