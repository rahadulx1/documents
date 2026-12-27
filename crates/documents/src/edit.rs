//! Changing what a page says and shows: choosing its paragraphs, pictures, shapes and links,
//! typing in them, moving and resizing them.

use crate::app::Main;
use crate::commands::{Cmd, Tool};
use crate::dialog::{Dialog, Said};
use crate::field::Field;
use crate::theme::Colors;
use crate::view::rgb3;
use documents_core::content::{Look, Parts, Restyle, Set, TextPart};
use documents_core::core::{Error, ErrorKind, Point as PagePoint, Result as Done};
use documents_core::ops::edit::form_author::FieldPatch;
use documents_core::ops::edit::links::{DestFit, LinkSpec, LinkTarget};
use documents_core::ops::edit::page_shapes::ShapeChange;
use documents_core::ops::edit::picture::{ImageData, natural_size};
use documents_core::ops::edit::text::{Grow, Manual, TextTarget};
use documents_core::ops::edit::{Align, Op};
use documents_core::{Changed, Session};
use gpui::{prelude::*, *};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

type Box4 = [f64; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Text(usize),
    Image(usize),
    Shape(usize),
    Link(usize),
    Field(usize),
}

impl Part {
    fn rect(self, p: &Parts) -> Option<Box4> {
        match self {
            Part::Text(i) => p.text.get(i).map(|t| t.rect),
            Part::Image(i) => p.images.get(i).map(|t| t.rect),
            Part::Shape(i) => p.shapes.get(i).map(|t| t.rect),
            Part::Link(i) => p.links.get(i).map(|t| t.rect),
            Part::Field(i) => p.fields.get(i).map(|t| t.rect),
        }
    }
    fn kind(self) -> std::mem::Discriminant<Part> {
        std::mem::discriminant(&self)
    }
}

/// What a tab knows of its pages' parts.
#[derive(Default)]
pub struct Content {
    pub parts: HashMap<usize, Arc<Parts>>,
    reading: HashSet<usize>,
    /// Paragraphs split and joined by hand.
    manual: HashMap<usize, Vec<Manual>>,
    /// The parts chosen, all on one page.
    pub held: Option<(usize, Vec<Part>)>,
    /// What to choose again once the page is read anew: a change numbers its parts afresh.
    again: Option<(usize, Vec<(Part, Box4)>)>,
    /// A page being read again with a paragraph joined to the one above, and how many it had.
    joining: Option<(usize, usize)>,
}

impl Content {
    /// Its document changed.
    pub fn stale(&mut self, changed: &Changed) {
        match changed {
            Changed::Nothing => {
                // Pages asked for before are answered for a document no longer shown.
                self.reading.clear();
                return;
            }
            Changed::Pages(p) => p.iter().for_each(|p| drop(self.parts.remove(p))),
            Changed::All => {
                self.parts.clear();
                self.manual.clear();
            }
        }
        self.reading.clear();
        self.held = None;
    }
}

/// Moving or resizing the parts held.
#[derive(Clone, Copy)]
pub struct Grab {
    /// The edges taken (1 left, 2 top, 4 right, 8 bottom); none moves the whole.
    edges: u8,
    from: [f64; 2],
    by: [f64; 2],
    /// It was already chosen when pressed: letting go without moving starts typing.
    second: bool,
}

/// Text being typed on the page.
pub struct Typing {
    pub page: usize,
    /// The text it changes; none for new text.
    part: Option<TextPart>,
    rect: Box4,
    look: Look,
    how: Restyle,
}

fn moved(r: Box4, g: &Grab) -> Box4 {
    let (dx, dy) = (g.by[0], g.by[1]);
    if g.edges == 0 {
        return [r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy];
    }
    let on = |bit: u8, v: f64, d: f64| if g.edges & bit != 0 { v + d } else { v };
    let q = [on(1, r[0], dx), on(2, r[1], dy), on(4, r[2], dx), on(8, r[3], dy)];
    // Never turned inside out.
    [q[0].min(r[2] - 4.0), q[1].min(r[3] - 4.0), q[2].max(r[0] + 4.0), q[3].max(r[1] + 4.0)]
}

fn union(rects: impl Iterator<Item = Box4>) -> Option<Box4> {
    rects.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}
fn holds(r: &Box4, p: [f64; 2], slack: f64) -> bool {
    p[0] >= r[0] - slack && p[1] >= r[1] - slack && p[0] <= r[2] + slack && p[1] <= r[3] + slack
}
fn gone() -> Error {
    Error::new(ErrorKind::InvalidArgument, "it is no longer there")
}

/// The handles of a box: its edges, and where each is.
fn handles(r: Box4, text: bool) -> Vec<(u8, [f64; 2])> {
    let (x, y) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
    if text {
        // A paragraph is as tall as its words: only its width is set.
        return vec![(4, [r[2], y])];
    }
    vec![(3, [r[0], r[1]]), (2, [x, r[1]]), (6, [r[2], r[1]]), (4, [r[2], y]), (12, [r[2], r[3]]), (8, [x, r[3]]), (9, [r[0], r[3]]), (1, [r[0], y])]
}

impl Main {
    pub fn editing(&self) -> bool {
        matches!(self.tool, Tool::Edit | Tool::Link | Tool::Form)
    }
    /// Read the parts of the pages on screen, on the document's thread.
    pub fn read_parts(&mut self, pages: std::ops::Range<usize>, _: &mut Context<Self>) {
        let post = self.post.clone();
        let Some(t) = self.tab_mut() else { return };
        let Some(revision) = t.snap.as_ref().map(|s| s.revision) else { return };
        if t.busy.is_some() {
            return;
        }
        for page in pages {
            if t.content.parts.contains_key(&page) || !t.content.reading.insert(page) {
                continue;
            }
            let (id, post, manual) = (t.id, post.clone(), t.content.manual.get(&page).cloned().unwrap_or_default());
            t.handle.send(move |s| {
                let parts = crate::app::guarded(|| s.parts(page, &manual));
                let _ = post.try_send(Box::new(move |m, _, cx| m.parts_read(id, revision, page, parts, cx)));
            });
        }
    }
    fn parts_read(&mut self, id: u64, revision: u64, page: usize, parts: Done<Parts>, cx: &mut Context<Self>) {
        let Some(t) = self.by_id(id).filter(|t| t.snap.as_ref().is_some_and(|s| s.revision == revision)) else { return };
        t.content.reading.remove(&page);
        let why = parts.as_ref().err().map(|e| e.message.clone());
        let parts = Arc::new(parts.unwrap_or_default());
        if let Some((_, old)) = t.content.again.take_if(|a| a.0 == page) {
            let held: Vec<Part> = old.iter().filter_map(|(kind, r)| {
                let all: Vec<Part> = match kind {
                    Part::Text(_) => (0..parts.text.len()).map(Part::Text).collect(),
                    Part::Image(_) => (0..parts.images.len()).map(Part::Image).collect(),
                    Part::Shape(_) => (0..parts.shapes.len()).map(Part::Shape).collect(),
                    Part::Link(_) => (0..parts.links.len()).map(Part::Link).collect(),
                    Part::Field(_) => (0..parts.fields.len()).map(Part::Field).collect(),
                };
                let far = |p: &Part| p.rect(&parts).map_or(f64::MAX, |q| (q[0] - r[0]).hypot(q[1] - r[1]) + ((q[2] - r[2]).hypot(q[3] - r[3])) * 0.2);
                all.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|p| far(p) < 40.0)
            }).collect();
            t.content.held = (!held.is_empty()).then_some((page, held));
        }
        let alone = t.content.joining.take_if(|j| j.0 == page).is_some_and(|j| parts.text.len() >= j.1);
        if alone && let Some(all) = t.content.manual.get_mut(&page) { all.pop(); }
        t.content.parts.insert(page, parts);
        if alone { self.say("There is no paragraph above it to join it to", false, cx) }
        if let Some(why) = why {
            self.say(format!("This page can't be edited: {why}"), true, cx);
        }
        cx.notify();
    }

    /// The part under a point.
    fn part_at(&self, page: usize, p: PagePoint) -> Option<Part> {
        let t = self.tab()?;
        let parts = t.content.parts.get(&page)?;
        let (at, slack) = ([p.x as f64, p.y as f64], 3.0 / t.zoom);
        let top = |n: usize, r: &dyn Fn(usize) -> Box4| (0..n).rev().find(|i| holds(&r(*i), at, slack));
        if self.tool == Tool::Link {
            return top(parts.links.len(), &|i| parts.links[i].rect).map(Part::Link);
        }
        if self.tool == Tool::Form {
            return top(parts.fields.len(), &|i| parts.fields[i].rect).map(Part::Field);
        }
        let s = t.layout.sizes().get(page)?;
        let whole = s.w as f64 * s.h as f64;
        let area = |i: usize| { let r = parts.shapes[i].rect; (r[2] - r[0]).max(1.0) * (r[3] - r[1]).max(1.0) };
        top(parts.text.len(), &|i| parts.text[i].rect).map(Part::Text)
            .or_else(|| top(parts.images.len(), &|i| parts.images[i].rect).map(Part::Image))
            // The smallest there, and never the page's own background.
            .or_else(|| (0..parts.shapes.len()).filter(|i| holds(&parts.shapes[*i].rect, at, slack) && area(*i) < whole * 0.9).min_by(|a, b| area(*a).total_cmp(&area(*b)).then(b.cmp(a))).map(Part::Shape))
    }

    pub fn held(&self) -> Vec<Part> {
        self.tab().and_then(|t| t.content.held.as_ref()).map_or(vec![], |h| h.1.clone())
    }
    fn held_boxes(&self) -> Option<(usize, Vec<(Part, Box4)>)> {
        let c = &self.tab()?.content;
        let (page, held) = c.held.as_ref()?;
        let parts = c.parts.get(page)?;
        Some((*page, held.iter().filter_map(|h| Some((*h, h.rect(parts)?))).collect()))
    }
    fn held_text(&self) -> Option<(usize, TextPart)> {
        let c = &self.tab()?.content;
        let (page, held) = c.held.as_ref()?;
        let [Part::Text(i)] = held.as_slice() else { return None };
        Some((*page, c.parts.get(page)?.text.get(*i)?.clone()))
    }

    pub fn edit_down(&mut self, page: usize, p: PagePoint, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = [p.x as f64, p.y as f64];
        if self.tab().is_some_and(|t| t.busy.is_some()) {
            return;
        }
        let zoom = self.tab().map_or(1.0, |t| t.zoom);
        if let Some((on, held)) = self.held_boxes().filter(|h| h.0 == page && h.1.len() == 1) {
            let (part, r) = held[0];
            let near = |q: &[f64; 2]| (q[0] - at[0]).abs().max((q[1] - at[1]).abs()) * zoom < 7.0;
            let one_line = self.held_text().is_some_and(|(_, t)| matches!(t.target, TextTarget::Run(_)));
            if on == page && !one_line && let Some((edges, _)) = handles(r, matches!(part, Part::Text(_))).into_iter().find(|h| near(&h.1)) {
                self.grab = Some(Grab { edges, from: at, by: [0.0; 2], second: false });
                return self.drag = Some(crate::view::Drag::Part);
            }
        }
        let hit = self.part_at(page, p);
        let Some(t) = self.tab_mut() else { return };
        let Some(hit) = hit else {
            t.content.held = None;
            if self.tool == Tool::Link {
                self.start_draft(page, p, window, cx);
                self.drag = Some(crate::view::Drag::Tool);
            }
            return;
        };
        let was = t.content.held.as_ref().is_some_and(|h| h.0 == page && h.1.contains(&hit));
        match &mut t.content.held {
            Some((on, held)) if e.modifiers.shift && *on == page => {
                if was { held.retain(|h| *h != hit) } else { held.push(hit) }
            }
            // Several held are moved together.
            _ if was => {}
            _ => t.content.held = Some((page, vec![hit])),
        }
        let again = was && !e.modifiers.shift && self.held().len() == 1;
        self.grab = Some(Grab { edges: 0, from: at, by: [0.0; 2], second: again || e.click_count == 2 });
        self.drag = Some(crate::view::Drag::Part);
    }

    pub fn edit_moved(&mut self, at: Point<Pixels>, straight: bool) {
        let (page, p) = match self.page_point(at) {
            Some(p) => p,
            None => return,
        };
        let held = self.tab().and_then(|t| t.content.held.as_ref()).map(|h| h.0);
        let picture = matches!(self.held()[..], [Part::Image(_)]);
        let shape = self.held_boxes().and_then(|h| h.1.first().map(|b| b.1));
        let Some(g) = self.grab.as_mut().filter(|_| held == Some(page)) else { return };
        g.by = [p.x as f64 - g.from[0], p.y as f64 - g.from[1]];
        if g.edges == 0 && straight {
            // Along one axis only.
            if g.by[0].abs() > g.by[1].abs() { g.by[1] = 0.0 } else { g.by[0] = 0.0 }
        }
        // A picture keeps its proportions from a corner, unless Shift is held.
        if picture && !straight && g.edges.count_ones() == 2 && let Some(r) = shape {
            let ratio = (r[3] - r[1]) / (r[2] - r[0]).max(0.1);
            let down = if matches!(g.edges, 3 | 12) { 1.0 } else { -1.0 };
            g.by[1] = g.by[0] * ratio * down;
        }
    }

    pub fn edit_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.grab.take() else { return };
        let zoom = self.tab().map_or(1.0, |t| t.zoom);
        if g.by[0].hypot(g.by[1]) * zoom < 3.0 {
            if g.second && g.edges == 0 {
                self.open_held(window, cx);
            }
            return;
        }
        let Some((page, held)) = self.held_boxes() else { return };
        let to = held.into_iter().map(|(p, r)| (p, moved(r, &g))).collect();
        self.place(page, to, g.edges == 0, cx);
    }

    /// Start on what is held: type in text, or change a link.
    pub fn open_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.held()[..] {
            [Part::Text(_)] => {
                let Some((page, part)) = self.held_text() else { return };
                if let Some(why) = part.fixed {
                    return self.say(format!("This text can't be changed: {why}"), true, cx);
                }
                let (rect, look, words) = (part.rect, part.look.clone(), part.text.clone());
                // A line of its own never wraps: it's typed in as far as the page goes.
                let wide = self.tab().and_then(|t| t.layout.sizes().get(page)).map_or(0.0, |s| s.w as f64);
                let rect = if matches!(part.target, TextTarget::Run(_)) { [rect[0], rect[1], wide.max(rect[2]), rect[3]] } else { rect };
                self.type_in(Typing { page, part: Some(part), rect, look, how: Restyle::default() }, &words, window, cx);
            }
            [Part::Link(i)] => self.ask_link(None, Some(i), window, cx),
            [Part::Field(_)] => self.ask_field(None, window, cx),
            _ => {}
        }
    }

    /// Put parts at new places. The page is read again after, and the same parts held.
    fn place(&mut self, page: usize, to: Vec<(Part, Box4)>, moving: bool, cx: &mut Context<Self>) {
        let Some(parts) = self.tab().and_then(|t| t.content.parts.get(&page).cloned()) else { return };
        self.change_parts(page, to.clone(), move |s| {
            // Shapes and pictures keep their numbers when they move; text by its lines too.
            for (part, r) in to {
                let old = part.rect(&parts).ok_or_else(gone)?;
                match part {
                    Part::Text(i) if moving => {
                        let t = &parts.text[i];
                        s.apply(Op::MoveText { page, target: t.target.clone(), delta: [r[0] - old[0], r[1] - old[1]] })?;
                    }
                    Part::Text(i) => if let TextTarget::Block(lines) = &parts.text[i].target {
                        s.apply(Op::ReflowText { page, lines: lines.clone(), x: [r[0], r[2]], grow: Grow::Push })?;
                    },
                    Part::Image(index) => drop(s.apply(Op::MovePageImage { page, index, rect: r })?),
                    Part::Shape(index) => s.change_shape(page, index, ShapeChange::To(r))?,
                    Part::Link(i) => {
                        let spec = LinkSpec { rect: r, ..s.link_spec(page, i)? };
                        s.set_link(page, Some(i), spec)?;
                    }
                    Part::Field(i) => {
                        let f = &parts.fields[i];
                        let op = if f.field.widgets.len() == 1 {
                            Op::EditField { name: f.field.name.clone(), patch: FieldPatch { rect: Some(r), ..Default::default() } }
                        } else {
                            Op::SetAnnotRect { page, annot: f.field.widgets[f.widget].annot, rect: r, date: documents_core::ops::edit::annots::stamp().1 }
                        };
                        s.apply(op)?;
                    }
                }
            }
            Ok(())
        }, cx);
    }

    /// A change to a page's parts, `hold` being held again after it.
    pub fn change_parts(&mut self, page: usize, hold: Vec<(Part, Box4)>, f: impl FnOnce(&mut Session) -> Done<()> + Send + 'static, cx: &mut Context<Self>) {
        let Some(t) = self.tab_mut().filter(|t| t.busy.is_none()) else { return };
        t.content.again = (!hold.is_empty()).then_some((page, hold));
        self.edit(Changed::Pages(vec![page]), f, cx);
    }
    /// The same, for one that has something to say when it's done.
    fn change_told(&mut self, page: usize, hold: Vec<(Part, Box4)>, f: impl FnOnce(&mut Session) -> Done<Option<String>> + Send + 'static, cx: &mut Context<Self>) {
        let post = self.post.clone();
        self.change_parts(page, hold, move |s| {
            if let Some(said) = f(s)? {
                let _ = post.try_send(Box::new(move |m, _, cx| m.say(said, false, cx)));
            }
            Ok(())
        }, cx);
    }

    // ---- Typing ----

    fn type_in(&mut self, t: Typing, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.typing = Some(t);
        self.words_field.update(cx, |f, cx| {
            f.set(words, cx);
            f.to_end();
        });
        window.focus(&self.words_field.read(cx).focus.clone(), cx);
        cx.notify();
    }

    /// New text where the page was clicked.
    pub fn start_text(&mut self, page: usize, p: PagePoint, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.tab().and_then(|t| t.layout.sizes().get(page).copied()) else { return };
        let k = &self.settings;
        let look = Look { family: k.font.clone(), size: k.size, bold: false, italic: false, color: [0.0; 3], align: Set::Left, leading: 1.2 };
        let (x, y) = (p.x as f64, p.y as f64);
        // As wide as the page allows, with the same margin on its right.
        let right = (s.w as f64 - x.min(72.0)).max(x + 40.0);
        self.type_in(Typing { page, part: None, rect: [x, y, right, y + look.size * 1.2], look, how: Restyle::default() }, words, window, cx);
    }

    /// Put what was typed on the page.
    pub fn keep_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.typing.take() else { return };
        window.focus(&self.focus, cx);
        cx.notify();
        let words = self.words_field.read(cx).text().to_string();
        let page = t.page;
        let same = t.part.as_ref().is_some_and(|p| p.text == words);
        if words.trim().is_empty() && t.part.is_none() || same && t.how == Restyle::default() {
            return;
        }
        // So that Save and Close, sent right after, know there is something to keep.
        if let Some(s) = self.tab_mut().and_then(|t| t.snap.as_mut()) {
            s.modified = true;
        }
        let r = t.rect;
        let manual = self.tab().and_then(|t| t.content.manual.get(&page).cloned()).unwrap_or_default();
        self.change_told(page, vec![(Part::Text(0), r)], move |s| match t.part {
            None => s.add_words(page, r, &words, &t.look, 0.0),
            Some(p) => {
                let said = if same { None } else { s.set_words(page, &p, &words)? };
                if t.how == Restyle::default() || words.trim().is_empty() {
                    return Ok(said);
                }
                // Its place among the page's text may be another now.
                let p = if same { p } else {
                    let far = |t: &TextPart| (t.rect[0] - r[0]).hypot(t.rect[1] - r[1]);
                    s.parts(page, &manual)?.text.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).ok_or_else(gone)?
                };
                Ok(s.restyle(page, &p, &t.how)?.or(said))
            }
        }, cx);
    }

    /// Where the page's text is typed, over the page.
    pub fn typing_view(&self, c: Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (k, t) = (self.typing.as_ref()?, self.tab()?);
        let v = self.view_size();
        let r = t.layout.place(k.page, t.zoom, t.wide(v.0));
        let z = t.zoom;
        let lh = k.look.size * k.look.leading * z;
        let (x, y) = (r.x + k.rect[0] * z - t.x, r.y + k.rect[1] * z - t.y);
        let w = ((k.rect[2] - k.rect[0]) * z + 6.0).max(if k.part.is_some() { 60.0 } else { 160.0 });
        let (paper, ink) = if self.settings.dark_pages { (rgb(0x1E1E1E).into(), c.text) } else { (Hsla::white(), rgb3(k.look.color)) };
        self.words_field.update(cx, |f, _| {
            f.size = Some(px((k.look.size * z) as f32));
            f.color = Some(ink);
        });
        // The system's name for the family, or its closest.
        let family: SharedString = match k.look.family.as_str() {
            "Times" => "Times New Roman".into(),
            "Courier" => "Courier New".into(),
            "Helvetica" if cfg!(windows) => "Arial".into(),
            f => f.to_string().into(),
        };
        Some(
            div().id("typing").occlude().absolute().left(px(x as f32 - 3.)).top(px(y as f32 - 2.)).w(px(w as f32 + 6.)).px(px(2.)).py(px(1.))
                .bg(paper).border_1().border_color(c.brand).cursor(CursorStyle::IBeam)
                .font_family(family).line_height(px(lh as f32)).text_size(px((k.look.size * z) as f32)).text_color(ink)
                .when(k.look.bold, |d| d.font_weight(FontWeight::BOLD)).when(k.look.italic, |d| d.italic())
                .child(self.words_field.clone())
                .into_any_element(),
        )
    }

    // ---- Drawing what is held ----

    pub fn paint_parts(&self, page: usize, place: &dyn Fn(Box4) -> Bounds<Pixels>, c: Colors, over: Option<(usize, PagePoint)>, window: &mut Window) {
        let Some(t) = self.tab() else { return };
        let Some(parts) = t.content.parts.get(&page) else { return };
        let (link, form) = (self.tool == Tool::Link, self.tool == Tool::Form);
        let mut line = |r: Box4, k: Hsla| window.paint_quad(outline(place(r).dilate(px(1.)), k, BorderStyle::Solid));
        if link {
            parts.links.iter().for_each(|l| line(l.rect, c.brand.opacity(0.7)));
        } else if form {
            parts.fields.iter().for_each(|f| line(f.rect, c.brand.opacity(0.7)));
        } else {
            parts.text.iter().map(|t| t.rect).chain(parts.images.iter().map(|i| i.rect)).for_each(|r| line(r, c.brand.opacity(0.35)));
        }
        if let Some(r) = over.filter(|o| o.0 == page && self.drag.is_none()).and_then(|(_, p)| self.part_at(page, p)).and_then(|h| h.rect(parts)) {
            line(r, c.brand);
        }
        let Some((_, held)) = self.held_boxes().filter(|h| h.0 == page) else { return };
        let one = held.len() == 1;
        let one_line = self.held_text().is_some_and(|(_, t)| matches!(t.target, TextTarget::Run(_)));
        for (part, r) in held {
            let r = self.grab.as_ref().map_or(r, |g| moved(r, g));
            let b = place(r).dilate(px(1.));
            window.paint_quad(fill(b, c.brand.opacity(0.08)));
            window.paint_quad(outline(b, c.brand, BorderStyle::Solid).border_widths(px(1.5)));
            if one && !one_line {
                for (_, [x, y]) in handles(r, matches!(part, Part::Text(_))) {
                    let p = place([x, y, x, y]).origin;
                    let h = Bounds::centered_at(p, size(px(8.), px(8.)));
                    window.paint_quad(quad(h, px(2.), Hsla::white(), px(1.5), c.brand, BorderStyle::Solid));
                }
            }
        }
    }

    // ---- Commands ----

    /// Change how the text held, or being typed, looks; shapes take the colour.
    pub fn restyle(&mut self, how: Restyle, cx: &mut Context<Self>) {
        if let Some(t) = self.typing.as_mut() {
            let (l, h) = (&mut t.look, &mut t.how);
            if let Some(f) = how.family { l.family = f.clone(); h.family = Some(f) }
            if let Some(v) = how.size { l.size = v; h.size = Some(v) }
            if let Some(v) = how.bold { l.bold = v; h.bold = Some(v) }
            if let Some(v) = how.italic { l.italic = v; h.italic = Some(v) }
            if let Some(v) = how.color { l.color = v; h.color = Some(v) }
            if let Some(v) = how.leading { l.leading = v; h.leading = Some(v) }
            if let Some(v) = how.spacing { h.spacing = Some(v) }
            if let Some(v) = how.align {
                l.align = match v { Align::Left => Set::Left, Align::Center => Set::Center, Align::Right => Set::Right };
                h.align = Some(v);
            }
            return cx.notify();
        }
        let Some((page, held)) = self.held_boxes() else { return self.say("Choose some text first: click it with Edit content", false, cx) };
        let Some(parts) = self.tab().and_then(|t| t.content.parts.get(&page).cloned()) else { return };
        if !held.iter().any(|h| matches!(h.0, Part::Text(_)) || matches!(h.0, Part::Shape(_)) && how.color.is_some()) {
            return self.say("That works on text", false, cx);
        }
        self.change_told(page, held.clone(), move |s| {
            let mut said = None;
            // Setting one anew numbers the page's text afresh: each next one is found by its place.
            let mut first = true;
            for (part, r) in held {
                match part {
                    Part::Text(i) => {
                        let old = &parts.text[i];
                        let now = if first { old.clone() } else {
                            let far = |t: &TextPart| (t.rect[0] - r[0]).hypot(t.rect[1] - r[1]) + if t.text == old.text { 0.0 } else { 50.0 };
                            s.parts(page, &[])?.text.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).ok_or_else(gone)?
                        };
                        first = false;
                        said = s.restyle(page, &now, &how)?.or(said);
                    }
                    Part::Shape(i) => if let Some(k) = how.color {
                        let p = &parts.shapes[i];
                        s.change_shape(page, i, ShapeChange::Color { fill: p.fill.map(|_| k), stroke: p.stroke.map(|_| k) })?;
                    },
                    _ => {}
                }
            }
            Ok(said)
        }, cx);
    }

    fn look_now(&self) -> Option<Look> {
        self.typing.as_ref().map(|t| t.look.clone()).or_else(|| self.held_text().map(|t| t.1.look))
    }
    /// Whether a look command is on for the text held.
    pub fn look_is(&self, c: Cmd) -> bool {
        self.look_now().is_some_and(|l| match c {
            Cmd::Bold => l.bold,
            Cmd::Italic => l.italic,
            Cmd::AlignLeft => l.align == Set::Left,
            Cmd::AlignCenter => l.align == Set::Center,
            Cmd::AlignRight => l.align == Set::Right,
            _ => false,
        })
    }

    pub fn delete_held(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((page, mut held)) = self.held_boxes() else { return false };
        let Some(parts) = self.tab().and_then(|t| t.content.parts.get(&page).cloned()) else { return false };
        // From the last, so that those still to go keep their numbers.
        let n = |p: &Part| match p { Part::Text(i) => parts.text[*i].runs.first().copied().unwrap_or(0), Part::Image(i) | Part::Shape(i) | Part::Link(i) | Part::Field(i) => *i };
        held.sort_by_key(|h| std::cmp::Reverse(n(&h.0)));
        let parts = parts.clone();
        self.change_parts(page, vec![], move |s| {
            let mut names: Vec<String> = held.iter().filter_map(|(p, _)| if let Part::Field(i) = p { Some(parts.fields[*i].field.name.clone()) } else { None }).collect();
            names.sort();
            names.dedup();
            if !names.is_empty() {
                s.apply(Op::DeleteFields { names })?;
            }
            for (p, _) in held {
                match p {
                    Part::Text(i) => drop(s.apply(Op::DeleteText { page, target: parts.text[i].target.clone() })?),
                    Part::Image(index) => drop(s.apply(Op::RemovePageImage { page, index })?),
                    Part::Shape(i) => s.change_shape(page, i, ShapeChange::Remove)?,
                    Part::Link(i) => s.delete_link(page, i)?,
                    Part::Field(_) => {}
                }
            }
            Ok(())
        }, cx);
        true
    }

    /// Commands about a page's content. False when `c` isn't one.
    pub fn edit_command(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let look = self.look_now();
        let set = |m: &mut Main, how: Restyle, cx: &mut Context<Main>| m.restyle(how, cx);
        match c {
            Cmd::Bold => set(self, Restyle { bold: Some(!look.is_some_and(|l| l.bold)), ..Default::default() }, cx),
            Cmd::Italic => set(self, Restyle { italic: Some(!look.is_some_and(|l| l.italic)), ..Default::default() }, cx),
            Cmd::Bigger | Cmd::Smaller => {
                let now = look.map_or(12.0, |l| l.size);
                let step = if now < 12.0 { 1.0 } else if now < 30.0 { 2.0 } else { 6.0 };
                let to = if c == Cmd::Bigger { now + step } else { (now - step).max(4.0) };
                set(self, Restyle { size: Some((to * 2.0).round() / 2.0), ..Default::default() }, cx);
            }
            Cmd::AlignLeft | Cmd::AlignCenter | Cmd::AlignRight => set(self, Restyle { align: Some(match c { Cmd::AlignLeft => Align::Left, Cmd::AlignCenter => Align::Center, _ => Align::Right }), ..Default::default() }, cx),
            Cmd::TextLook => self.ask_look(look, window, cx),
            Cmd::SplitText | Cmd::JoinText => self.regroup(c == Cmd::JoinText, cx),
            Cmd::AddPicture => self.ask_files("Add", false, window, cx, |m, f, _, cx| if let Some(f) = f.into_iter().next() { m.add_picture_file(f, cx) }),
            Cmd::TurnPicture | Cmd::ReplacePicture | Cmd::SavePicture | Cmd::CropPicture => {
                let Some((page, held)) = self.held_boxes() else { self.say("Choose a picture first: click it with Edit content", false, cx); return true };
                let [(Part::Image(i), r)] = held[..] else { self.say("Choose one picture first", false, cx); return true };
                let hold = vec![(Part::Image(i), r)];
                match c {
                    Cmd::TurnPicture => self.change_parts(page, hold, move |s| s.reshape_image(page, i, None), cx),
                    Cmd::CropPicture => {
                        self.tool = Tool::CropPicture;
                        self.say("Drag over the part of the picture to keep", false, cx);
                    }
                    Cmd::ReplacePicture => self.ask_files("Replace", false, window, cx, move |m, f, _, cx| if let Some(f) = f.into_iter().next() {
                        m.change_parts(page, hold.clone(), move |s| {
                            let bytes = std::fs::read(&f).map_err(|e| Error::new(ErrorKind::Io, e.to_string()))?;
                            let image = ImageData { name: f.file_name().unwrap_or_default().to_string_lossy().into_owned(), bytes: Arc::new(bytes) };
                            s.apply(Op::ReplacePageImage { page, index: i, image }).map(drop)
                        }, cx);
                    }),
                    _ => {
                        let post = self.post.clone();
                        let Some(t) = self.tab() else { return true };
                        t.handle.send(move |s| {
                            let got = crate::app::guarded(|| s.image_file(page, i));
                            let _ = post.try_send(Box::new(move |m, w, cx| match got {
                                Ok((bytes, ext)) => m.ask_where(format!("picture.{ext}"), w, cx, move |m, to, _, cx| match std::fs::write(&to, &bytes) {
                                    Ok(()) => m.say("Picture saved", false, cx),
                                    Err(e) => m.say(format!("The picture couldn't be saved: {e}"), true, cx),
                                }),
                                Err(e) => m.say(format!("The picture couldn't be saved: {}", e.message), true, cx),
                            }));
                        });
                    }
                }
            }
            Cmd::ToFront | Cmd::ToBack => {
                let Some((page, held)) = self.held_boxes() else { self.say("Choose a shape first", false, cx); return true };
                let [(Part::Shape(i), r)] = held[..] else { self.say("Only shapes can change their order so far", false, cx); return true };
                self.change_parts(page, vec![(Part::Shape(i), r)], move |s| s.change_shape(page, i, if c == Cmd::ToFront { ShapeChange::Front } else { ShapeChange::Back }), cx);
            }
            Cmd::LineUp => {
                if self.held_boxes().is_none() {
                    self.say("Choose what to line up first; Shift-click chooses several", false, cx);
                    return true;
                }
                let d = Dialog::new("Line up", &["Line up", "Cancel"], |m, b, v, _, cx| {
                    if b == 0 { m.line_up(v[0].pick(), v[1].pick() == 1, cx) }
                    Said::Close
                }, cx).choice("By their", &["Left edges", "Middles across", "Right edges", "Top edges", "Middles down", "Bottom edges"], 0)
                    .choice("To", &["Each other", "The page"], usize::from(self.held().len() < 2));
                self.show(d, window, cx);
            }
            Cmd::Paste => self.paste(window, cx),
            Cmd::Cut => if self.copy_held(cx) { self.delete_held(cx); },
            Cmd::Spelling => {
                let page = self.tab().map_or(0, |t| t.page());
                self.spell_from(page, cx);
            }
            _ => return false,
        }
        true
    }

    fn line_up(&mut self, how: usize, page_too: bool, cx: &mut Context<Self>) {
        let Some((page, held)) = self.held_boxes() else { return };
        let Some(s) = self.tab().and_then(|t| t.layout.sizes().get(page).copied()) else { return };
        let all = if page_too { [0.0, 0.0, s.w as f64, s.h as f64] } else { union(held.iter().map(|h| h.1)).unwrap_or_default() };
        let to = held.into_iter().map(|(p, r)| {
            let (w, h) = (r[2] - r[0], r[3] - r[1]);
            let (mut x, mut y) = (r[0], r[1]);
            match how {
                0 => x = all[0],
                1 => x = (all[0] + all[2] - w) / 2.0,
                2 => x = all[2] - w,
                3 => y = all[1],
                4 => y = (all[1] + all[3] - h) / 2.0,
                _ => y = all[3] - h,
            }
            (p, [x, y, x + w, y + h])
        }).filter(|(p, r)| self.tab().and_then(|t| p.rect(t.content.parts.get(&page)?)).is_some_and(|o| (o[0] - r[0]).hypot(o[1] - r[1]) > 0.01)).collect::<Vec<_>>();
        if !to.is_empty() {
            self.place(page, to, true, cx);
        }
    }

    /// Split the paragraph held at the line under the pointer's last click, or join it to the one
    /// above.
    fn regroup(&mut self, join: bool, cx: &mut Context<Self>) {
        let Some((page, part)) = self.held_text() else { return self.say("Choose a paragraph first", false, cx) };
        let at = self.last_click;
        let m = match &part.target {
            _ if join => {
                let r = part.rect;
                Manual::Join(if let TextTarget::Block(l) = &part.target { [l[0][0], l[0][1]] } else { [r[0], r[1]] })
            }
            TextTarget::Block(l) => {
                let Some(l) = l.iter().skip(1).find(|l| at[1] < l[3]).or(l.last()).filter(|_| l.len() > 1) else { return };
                Manual::Split([l[0], l[1]])
            }
            TextTarget::Run(_) => return self.say("This is one line already", false, cx),
        };
        let Some(t) = self.tab_mut() else { return };
        t.content.manual.entry(page).or_default().push(m);
        let had = t.content.parts.remove(&page).map_or(0, |p| p.text.len());
        t.content.joining = join.then_some((page, had));
        t.content.again = Some((page, vec![(Part::Text(0), part.rect)]));
        t.content.held = None;
        cx.notify();
    }

    fn ask_look(&mut self, look: Option<Look>, window: &mut Window, cx: &mut Context<Self>) {
        // Typing goes on after: what is typed so far is kept first.
        let was = look.is_some();
        let k = look.unwrap_or(Look { family: self.settings.font.clone(), size: self.settings.size, bold: false, italic: false, color: [0.0; 3], align: Set::Left, leading: 1.2 });
        let mut common: Vec<String> = ["Helvetica", "Times", "Courier"].map(String::from).into();
        let here: HashSet<String> = cx.text_system().all_font_names().into_iter().collect();
        common.extend(["Arial", "Times New Roman", "Courier New", "Calibri", "Cambria", "Georgia", "Verdana", "Trebuchet MS"].into_iter().filter(|f| here.contains(*f)).map(String::from));
        let at = common.iter().position(|f| *f == k.family).unwrap_or(common.len());
        common.push("Another".into());
        let names = common.clone();
        let old = k.clone();
        let d = Dialog::new("Text", &["Apply", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let family = if v[0].pick() + 1 == names.len() { v[1].text().trim().to_string() } else { names[v[0].pick()].clone() };
            if family.is_empty() {
                return Said::Wrong("Type the font's name.".into());
            }
            let number = |i: usize| v[i].text().trim().replace(',', ".").parse::<f64>().ok();
            let (Some(size), Some(lines), Some(room)) = (number(2).filter(|s| (1.0..=1000.0).contains(s)), number(3).filter(|s| (0.5..=5.0).contains(s)), number(4).filter(|s| (-10.0..=50.0).contains(s))) else {
                return Said::Wrong("The size is from 1 to 1000, the line spacing from 0.5 to 5 and the letter spacing from -10 to 50.".into());
            };
            if !was {
                (m.settings.font, m.settings.size) = (family, size);
                m.settings.save();
                return Said::Close;
            }
            m.restyle(Restyle {
                family: (family != old.family).then_some(family), size: ((size - old.size).abs() > 0.05).then_some(size),
                leading: ((lines - old.leading).abs() > 0.01).then_some(lines), spacing: (room != 0.0).then_some(room), ..Default::default()
            }, cx);
            Said::Close
        }, cx)
        .choice("Font", &common, at)
        .text("Another font's name", if at + 1 == common.len() { &k.family } else { "" }, cx)
        .text("Size", &format!("{:.1}", k.size).replace(".0", ""), cx)
        .text("Line spacing", &format!("{:.2}", k.leading), cx)
        .text("Letter spacing, in points", "0", cx)
        .note(if was { "This changes the whole paragraph." } else { "For text you add from now on." });
        self.show(d, window, cx);
    }

    fn add_picture_file(&mut self, f: std::path::PathBuf, cx: &mut Context<Self>) {
        match std::fs::read(&f) {
            Ok(b) => self.add_picture(f.file_name().unwrap_or_default().to_string_lossy().into_owned(), b, cx),
            Err(e) => self.say(format!("The picture couldn't be read: {e}"), true, cx),
        }
    }
    /// A picture in the middle of the page being read, at its own size or half the page's.
    pub fn add_picture(&mut self, name: String, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let [w, h] = match natural_size(&name, &bytes) {
            Ok(s) => s,
            Err(e) => return self.say(format!("The picture can't be used: {}", e.message), true, cx),
        };
        let Some(t) = self.tab() else { return };
        let page = t.page();
        let s = t.layout.sizes()[page];
        let (pw, ph) = (s.w as f64, s.h as f64);
        let k = (pw * 0.5 / w).min(ph * 0.5 / h).min(1.0);
        let (w, h) = (w * k, h * k);
        let r = [(pw - w) / 2.0, (ph - h) / 2.0, (pw + w) / 2.0, (ph + h) / 2.0];
        self.tool = Tool::Edit;
        self.change_parts(page, vec![(Part::Image(0), r)], move |s| s.add_image(page, r, ImageData { name, bytes: Arc::new(bytes) }), cx);
    }

    /// Copy the words held. False when there are none.
    pub fn copy_held(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((page, held)) = self.held_boxes() else { return false };
        let Some(parts) = self.tab().and_then(|t| t.content.parts.get(&page).cloned()) else { return false };
        let words: Vec<String> = held.iter().filter_map(|h| if let Part::Text(i) = h.0 { Some(parts.text[i].text.replace('\u{AD}', "")) } else { None }).collect();
        if !words.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(words.join("\n")));
            self.say("Copied", false, cx);
            return true;
        }
        if let [(Part::Image(i), _)] = held[..] {
            let (post, Some(t)) = (self.post.clone(), self.tab()) else { return false };
            t.handle.send(move |s| if let Ok((bytes, ext)) = crate::app::guarded(|| s.image_file(page, i)) {
                let kind = match ext { "png" => ImageFormat::Png, "jpg" => ImageFormat::Jpeg, _ => return };
                let _ = post.try_send(Box::new(move |m, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(kind, bytes)));
                    m.say("Copied", false, cx);
                }));
            });
            return true;
        }
        false
    }
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let picture = item.entries().iter().find_map(|e| if let ClipboardEntry::Image(i) = e { Some(i.clone()) } else { None });
        if let Some(i) = picture {
            let name = match i.format() { ImageFormat::Jpeg => "pasted.jpg", _ => "pasted.png" };
            return self.add_picture(name.into(), i.bytes().to_vec(), cx);
        }
        if let Some(words) = item.text().filter(|t| !t.trim().is_empty()) {
            let Some(t) = self.tab() else { return };
            let page = t.page();
            let s = t.layout.sizes()[page];
            // Below what is held, or near the top of what is seen.
            let at = self.held_boxes().and_then(|(_, h)| union(h.iter().map(|b| b.1))).map_or([72.0f64.min(s.w as f64 * 0.1), s.h as f64 * 0.3], |r| [r[0], r[3] + 8.0]);
            self.tool = Tool::Edit;
            self.start_text(page, PagePoint::new(at[0] as f32, at[1] as f32), &words, window, cx);
        }
    }

    pub fn crop_held(&mut self, page: usize, r: Box4, cx: &mut Context<Self>) {
        self.tool = Tool::Edit;
        if let Some((on, held)) = self.held_boxes()
            && let [(Part::Image(i), _)] = held[..]
            && on == page
        {
            self.change_parts(page, vec![(Part::Image(i), r)], move |s| s.reshape_image(page, i, Some(r)), cx);
        }
    }

    // ---- Links ----

    /// Ask where a link goes: a new one over `rect`, or the one at `index`.
    pub fn ask_link(&mut self, new: Option<(usize, Box4)>, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tab() else { return };
        let count = t.layout.pages();
        let page = new.map(|n| n.0).or_else(|| t.content.held.as_ref().map(|h| h.0)).unwrap_or(0);
        let old = index.and_then(|i| t.content.parts.get(&page)?.links.get(i).cloned());
        let (to_page, uri) = (old.as_ref().and_then(|o| o.page), old.as_ref().and_then(|o| o.uri.clone()).unwrap_or_default());
        let d = Dialog::new(if index.is_some() { "Change link" } else { "New link" }, &["OK", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let target = if v[0].pick() == 0 {
                let u = v[1].text().trim();
                if u.is_empty() {
                    return Said::Wrong("Type the address.".into());
                }
                // As people type them: an address without its beginning.
                LinkTarget::Uri(if u.contains("://") || u.starts_with("mailto:") { u.to_string() } else if u.contains('@') && !u.contains('/') { format!("mailto:{u}") } else { format!("https://{u}") })
            } else {
                match v[2].text().trim().parse::<usize>() {
                    Ok(n) if (1..=count).contains(&n) => LinkTarget::GoTo { page: n - 1, fit: DestFit::Fit },
                    _ => return Said::Wrong(format!("The page is a number from 1 to {count}.")),
                }
            };
            let hold = new.map(|n| (Part::Link(0), n.1)).or_else(|| m.held_boxes()?.1.first().copied());
            m.change_parts(page, hold.into_iter().collect(), move |s| {
                let spec = match index {
                    Some(i) => LinkSpec { target, ..s.link_spec(page, i)? },
                    None => LinkSpec::new(new.map_or([0.0; 4], |n| n.1), target),
                };
                s.set_link(page, index, spec)
            }, cx);
            Said::Close
        }, cx)
        .choice("Goes to", &["A web page or email", "A page of this document"], usize::from(to_page.is_some()))
        .text("Address", &uri, cx)
        .text("Page", &to_page.map_or(String::new(), |p| p.to_string()), cx);
        self.show(d, window, cx);
    }

    // ---- Spelling ----

    /// Look for the next misspelled word from `page` on, a page at a time.
    fn spell_from(&mut self, page: usize, cx: &mut Context<Self>) {
        let post = self.post.clone();
        let Some(t) = self.tab() else { return };
        if page >= t.layout.pages() {
            self.spell_known.clear();
            return self.say("No more spelling mistakes were found", false, cx);
        }
        let (id, manual, known) = (t.id, t.content.manual.get(&page).cloned().unwrap_or_default(), self.spell_known.clone());
        t.handle.send(move |s| {
            let parts = crate::app::guarded(|| s.parts(page, &manual)).unwrap_or_default();
            crate::spell::aside(move || {
                let ready = crate::spell::ready();
                let found = parts.text.into_iter().filter(|t| ready && t.fixed.is_none()).find_map(|t| crate::spell::first(&t.text, &known).map(|m| (t, m)));
                let _ = post.try_send(Box::new(move |m, w, cx| {
                    if !ready { return m.say("This computer has no spelling checker Documents can use", true, cx) }
                    if m.tab().is_some_and(|t| t.id == id) && m.dialog.is_none() { m.spell_page(page, found, w, cx) }
                }));
            });
        });
    }
    fn spell_page(&mut self, page: usize, found: Option<(TextPart, crate::spell::Miss)>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((t, miss)) = found {
            let word = t.text[miss.range.clone()].to_string();
            let around = {
                let from = t.text[..miss.range.start].char_indices().rev().nth(30).map_or(0, |c| c.0);
                let to = t.text[miss.range.end..].char_indices().nth(30).map_or(t.text.len(), |c| miss.range.end + c.0);
                format!("…{}…", t.text[from..to].replace('\n', " "))
            };
            self.reveal(page, t.rect, cx);
            let (best, w) = (miss.guesses.first().cloned().unwrap_or_else(|| word.clone()), word.clone());
            let mut d = Dialog::new("Spelling", &["Change", "Skip", "Stop"], move |m, b, v, _, cx| {
                match b {
                    0 => {
                        let to = v[2].text().to_string();
                        let words = format!("{}{to}{}", &t.text[..miss.range.start], &t.text[miss.range.end..]);
                        let part = t.clone();
                        // Asked for again if it's left wrong.
                        if to == w { m.spell_known.insert(w.clone()); } else { m.change_told(page, vec![], move |s| s.set_words(page, &part, &words), cx) }
                        m.spell_from(page, cx);
                    }
                    1 => {
                        m.spell_known.insert(w.clone());
                        m.spell_from(page, cx);
                    }
                    _ => m.spell_known.clear(),
                }
                Said::Close
            }, cx).fact("Not known", word).note(around).text("Change to", &best, cx);
            if miss.guesses.len() > 1 {
                d = d.note(format!("Others: {}", miss.guesses[1..].iter().take(5).cloned().collect::<Vec<_>>().join(", ")));
            }
            return self.show(d, window, cx);
        }
        self.spell_from(page + 1, cx);
    }

    // ---- Replacing ----

    /// Replace the match shown, or every one.
    pub fn replace_hits(&mut self, all: bool, cx: &mut Context<Self>) {
        use documents_core::export::replace::{MOST, Match};
        let with = self.replace_field.read(cx).text().to_string();
        let post = self.post.clone();
        let Some(t) = self.tab().filter(|t| t.busy.is_none() && !t.find.running) else { return };
        let one = |page: usize, h: &crate::find::Hit| Match { page, start: h.range.start, end: h.range.end, rects: h.rects.iter().map(|r| [r.x0, r.y0, r.x1, r.y1].map(f64::from)).collect() };
        let hits: Vec<Match> = if all {
            t.find.hits.iter().flat_map(|(p, h)| h.iter().map(|h| one(*p, h))).take(MOST).collect()
        } else {
            t.find.now.and_then(|(p, i)| Some(one(p, t.find.hits.get(&p)?.get(i)?))).into_iter().collect()
        };
        if hits.is_empty() {
            return;
        }
        let more = all && t.find.count > hits.len();
        let mut pages: Vec<usize> = hits.iter().map(|h| h.page).collect();
        pages.dedup();
        self.edit(Changed::Pages(pages), move |s| {
            let (n, why) = s.replace(&hits, &with)?;
            let _ = post.try_send(Box::new(move |m, _, cx| {
                let mut said = format!("Replaced {n}");
                if let Some(first) = why.first() {
                    said += &format!(". {} couldn't be: {first}", why.len());
                }
                if more {
                    said += ". There are more: replace again for the rest";
                }
                m.say(said, n == 0, cx);
            }));
            Ok(())
        }, cx);
    }
}

/// The parts chosen are all of one kind that `f` accepts.
pub fn only(held: &[Part], f: impl Fn(&Part) -> bool) -> bool {
    !held.is_empty() && held.iter().all(f) && held.iter().all(|h| h.kind() == held[0].kind())
}

pub fn words_field(cx: &mut Context<Main>) -> Entity<Field> {
    cx.new(|cx| Field::new(cx, "Type here").multi())
}
