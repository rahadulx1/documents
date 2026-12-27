//! The page view: drawing pages and what lies over them, and the pointer.

use crate::access::Control as _;
use crate::app::{Main, State};
use crate::commands::{Cmd, Run, Tool};
use crate::layout::{Fit, GAP};
use crate::theme::{Colors, icon};
use documents_core::core::{Granularity, LinkTarget, Point as PagePoint, Rect, Selection};
use gpui::{prelude::*, *};

/// What the pointer is doing while its button is down.
pub enum Drag {
    Text,
    Pan { from: Point<Pixels>, x: f64, y: f64 },
    /// Dragging the scroll bar: how far down its handle it was taken.
    Bar { grip: f64 },
    /// Drawing with a tool, or moving a picked comment (see `tools.rs`).
    Tool,
    /// Moving or resizing parts of the page (see `edit.rs`).
    Part,
    Erase,
}

pub const BAR: f64 = 14.0;

pub fn rgb3(c: [f64; 3]) -> Hsla {
    Rgba { r: c[0] as f32, g: c[1] as f32, b: c[2] as f32, a: 1.0 }.into()
}

impl Main {
    /// Where a window position is on the pages: the page, and points from its top-left.
    pub fn page_point(&self, at: Point<Pixels>) -> Option<(usize, PagePoint)> {
        let t = self.tab()?;
        let v = self.view_size();
        let (x, y) = (f32::from(at.x - self.view.left()) as f64 + t.x, f32::from(at.y - self.view.top()) as f64 + t.y);
        let row = t.layout.row_at(y, t.zoom);
        let mut best: Option<(f64, usize, PagePoint)> = None;
        for p in t.layout.pages_of(row) {
            let r = t.layout.place(p, t.zoom, t.wide(v.0));
            let off = (r.x - x).max(x - r.x - r.w).max(0.0);
            if best.is_none_or(|(o, ..)| off < o) {
                let q = t.layout.off(p, [(x - r.x) / t.zoom, (y - r.y) / t.zoom]);
                best = Some((off, p, PagePoint::new(q[0] as f32, q[1] as f32)));
            }
        }
        best.map(|(_, p, q)| (p, q))
    }
    fn on_page(&self, page: usize, p: PagePoint) -> bool {
        self.tab().and_then(|t| t.layout.sizes().get(page)).is_some_and(|s| p.x >= 0.0 && p.y >= 0.0 && p.x <= s.w && p.y <= s.h)
    }
    pub fn link_at(&self, page: usize, p: PagePoint) -> Option<LinkTarget> {
        let f = self.tab()?.facts.get(&page)?;
        f.links.iter().rev().find(|l| p.x >= l.rect[0] && p.x <= l.rect[2] && p.y >= l.rect[1] && p.y <= l.rect[3]).map(|l| l.target.clone())
    }

    /// Show the pages turned by a quarter more. The document stays as it is.
    pub fn turn_view(&mut self, by: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_typing(window, cx);
        self.keep_filling(window, cx);
        let Some(t) = self.tab_mut() else { return };
        t.turn((t.layout.turn() + by) % 4);
        let turned = t.layout.turn() != 0;
        if turned && !self.reads_turned() { self.tool = Tool::Select }
        self.draft = None;
        self.card = None;
        self.say(if turned { "Only the view is turned. The document stays as it is." } else { "The view is straight" }, false, cx);
    }
    /// Whether what is being done works on pages shown turned.
    fn reads_turned(&self) -> bool {
        self.typing.is_none() && self.filling.is_none() && matches!(self.tool, Tool::Select | Tool::Hand | Tool::Highlight | Tool::Underline | Tool::Strike | Tool::Squiggly | Tool::Note | Tool::Eraser)
    }
    /// Writing and drawing on a page is done with it the right way up.
    fn upright(&mut self, cx: &mut Context<Self>) {
        if self.reads_turned() || self.tab().is_none_or(|t| t.layout.turn() == 0) {
            return;
        }
        let field = self.filling.as_ref().map(|f| f.field.widgets[f.widget].rect).zip(self.tab().map(|t| t.page()));
        let v = self.view_size();
        if let Some(t) = self.tab_mut() {
            t.turn(0);
            t.settle(v);
        }
        if let Some((r, page)) = field { self.reveal(page, r, cx) }
        self.say("The view is straight again, to work on the page", false, cx);
    }

    fn bar(&self) -> Option<(f64, f64)> {
        let t = self.tab()?;
        let (v, all) = (self.view_size().1, t.layout.height(t.zoom));
        (all > v).then(|| {
            let h = (v * v / all).max(36.0);
            (t.y / (all - v) * (v - h), h)
        })
    }

    pub fn page_view(&mut self, c: Colors, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.upright(cx);
        let Some(t) = self.tab() else { return self.welcome(c, cx) };
        match &t.state {
            State::Failed(why) => {
                return div().flex_1().flex().flex_col().items_center().justify_center().gap_2().bg(c.canvas).child(icon("error_circle_24", 40., c.muted))
                    .child(div().text_size(px(16.)).child("This document can't be opened")).child(div().max_w(px(480.)).text_color(c.muted).child(why.clone())).into_any_element();
            }
            State::Opening => return div().flex_1().flex().items_center().justify_center().bg(c.canvas).text_color(c.muted).child("Opening…").into_any_element(),
            State::Ready => {}
        }
        let this = cx.entity();
        let words = self.page_words(window);
        let name = format!("{}, page {} of {}", t.name, t.page() + 1, t.layout.pages());
        let at = self.page_point(window.mouse_position()).filter(|(p, q)| self.on_page(*p, *q));
        let cursor = match (self.tool, &self.drag) {
            (_, Some(Drag::Pan { .. })) => CursorStyle::ClosedHand,
            (Tool::Hand, _) => CursorStyle::OpenHand,
            (Tool::Edit | Tool::Form, _) => CursorStyle::Arrow,
            (Tool::AddText, _) => CursorStyle::IBeam,
            (Tool::Select, _) => match at {
                Some((p, q)) if self.field_at(p, q).is_some() => CursorStyle::PointingHand,
                Some((p, q)) if self.link_at(p, q).is_some() => CursorStyle::PointingHand,
                Some((p, q)) if self.comment_at(p, q).is_some() => CursorStyle::Arrow,
                Some((p, q)) if self.tab().and_then(|t| t.facts.get(&p)).is_some_and(|f| f.text.char_at(q).is_some()) => CursorStyle::IBeam,
                _ => CursorStyle::Arrow,
            },
            (Tool::Highlight | Tool::Underline | Tool::Strike | Tool::Squiggly | Tool::TextBox, _) => CursorStyle::IBeam,
            _ => CursorStyle::Crosshair,
        };
        div()
            .id("pages").role(Role::Document).aria_active_descendant().aria_label(name).a11y_synthetic_children(move |b| for (k, n) in words {
                let id = b.synthetic_node_id(k);
                b.push_child(id, n);
            })
            .flex_1().min_w_0().h_full().relative().overflow_hidden().bg(c.canvas).cursor(cursor)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_down(MouseButton::Middle, cx.listener(|m, e: &MouseDownEvent, _, cx| { m.start_pan(e.position); cx.notify() }))
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(|m, _: &MouseUpEvent, w, cx| m.up(w, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|m, _: &MouseUpEvent, w, cx| m.up(w, cx)))
            .on_mouse_up(MouseButton::Middle, cx.listener(|m, _: &MouseUpEvent, w, cx| m.up(w, cx)))
            .on_scroll(cx.listener(Self::wheel))
            .on_pinch(cx.listener(|m, e: &PinchEvent, _, cx| {
                let (z, o) = (m.tab().map_or(1.0, |t| t.zoom), m.view.origin);
                m.zoom_to(z * (1.0 + e.delta as f64), Some((f32::from(e.position.x - o.x) as f64, f32::from(e.position.y - o.y) as f64)), cx);
            }))
            .child(canvas(|_, _, _| (), move |b, _, window, cx| this.update(cx, |m, cx| m.paint(b, c, window, cx))).size_full())
            .children(self.find_bar(c, cx))
            .children(self.tool_overlay(c, cx))
            .children(self.typing_view(c, cx))
            .children(self.filling_view(c, cx))
            .into_any_element()
    }

    fn paint(&mut self, b: Bounds<Pixels>, c: Colors, window: &mut Window, cx: &mut Context<Self>) {
        self.view = b;
        let v = self.view_size();
        let theme = self.page_theme();
        let editing = self.editing();
        let over = if editing { self.page_point(window.mouse_position()) } else { None };
        self.tiles.begin(window);
        let Some(t) = self.tabs.get_mut(self.at) else { return };
        t.settle(v);
        let Some(doc) = t.snap.as_ref().map(|s| s.doc.clone()) else { return };
        let (first, last) = (t.layout.row_at(t.y, t.zoom), t.layout.row_at(t.y + v.1, t.zoom));
        let pages = t.layout.first_of(first)..t.layout.pages_of(last).end;
        let wide = t.wide(v.0);
        let origin = b.origin - point(px(t.x as f32), px(0.));
        let mut jobs = std::mem::take(&mut self.thumbs);
        window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
            for p in pages.clone() {
                let mut r = t.layout.place(p, t.zoom, wide);
                // Taken from the top before it reaches 32-bit numbers: far down a long document
                // they are too coarse for a pixel.
                r.y -= t.y;
                self.tiles.page(&doc, p, r, t.layout.turn(), origin, b, t.zoom, theme, window, &mut jobs);
                let layout = &t.layout;
                let zoom = t.zoom;
                let place = |q: Rect| { let q = layout.on(p, [q.x0 as f64, q.y0 as f64, q.x1 as f64, q.y1 as f64]); Bounds::from_corners(origin + point(px((r.x + q[0] * zoom) as f32), px((r.y + q[1] * zoom) as f32)), origin + point(px((r.x + q[2] * zoom) as f32), px((r.y + q[3] * zoom) as f32))) };
                for (rects, now) in t.find.on_page(p) {
                    for q in rects {
                        window.paint_quad(fill(place(*q), if now { rgba(0xFF8A0073) } else { rgba(0xFFD40073) }));
                    }
                }
                if let (Some(sel), Some(f)) = (&t.sel, t.facts.get(&p))
                    && let Some(range) = sel.page_range(p, f.text.chars.len())
                {
                    for q in f.text.range_rects(range) {
                        window.paint_quad(fill(place(q), rgba(0x3B82F652)));
                    }
                }
                // The engine leaves a note's icon to the program showing it.
                for a in t.facts.get(&p).into_iter().flat_map(|f| f.annots.iter()).filter(|a| a.note() && a.reply_to.is_none()) {
                    let mut q = place(Rect::new(a.rect[0], a.rect[1], a.rect[2], a.rect[3]));
                    if let Some(k) = t.picked.as_ref().filter(|k| k.page == p && k.index == a.index) {
                        q = place(k.rect_now());
                    }
                    let u = q.size.width.min(q.size.height);
                    let color = a.color.map_or(rgb3([1.0, 0.8, 0.2]), |k| rgb3(k.map(f64::from)));
                    let ink: Hsla = rgba(0x000000B0).into();
                    window.paint_quad(quad(Bounds::new(q.origin, size(u, u)), u * 0.15, color, px(1.), ink, BorderStyle::Solid));
                    for (i, w) in [0.6, 0.6, 0.35].into_iter().enumerate() {
                        window.paint_quad(fill(Bounds::new(q.origin + point(u * 0.2, u * (0.27 + 0.2 * i as f32)), size(u * w, u * 0.07)), ink));
                    }
                }
                if let Some(k) = t.picked.as_ref().filter(|k| k.page == p) {
                    let q = place(k.rect_now());
                    window.paint_quad(outline(q.dilate(px(2.)), c.brand, BorderStyle::Dashed));
                }
                if let Some(d) = self.draft.as_ref().filter(|d| d.page == p) {
                    d.paint(origin + point(px(r.x as f32), px(r.y as f32)), t.zoom as f32, window);
                }
            }
            // Pages a scroll will reach next.
            for p in pages.end..(pages.end + 5).min(t.layout.pages()) {
                let s = t.layout.sizes()[p];
                self.tiles.ahead(&doc, p, (s.w, s.h), theme, &mut jobs);
            }
        });
        self.tiles.end(jobs);
        if editing && let Some(t) = self.tab() {
            let (zoom, y) = (t.zoom, t.y);
            window.with_content_mask(Some(ContentMask { bounds: b }), |window| for p in pages.clone() {
                let r = t.layout.place(p, zoom, wide);
                let place = |q: [f64; 4]| { let q = t.layout.on(p, q); Bounds::from_corners(origin + point(px((r.x + q[0] * zoom) as f32), px((r.y - y + q[1] * zoom) as f32)), origin + point(px((r.x + q[2] * zoom) as f32), px((r.y - y + q[3] * zoom) as f32))) };
                self.paint_parts(p, &place, c, over, window);
            });
            self.read_parts(pages.clone(), cx);
        }
        if let Some(t) = self.tab() {
            let (zoom, y) = (t.zoom, t.y);
            window.with_content_mask(Some(ContentMask { bounds: b }), |window| for p in pages.clone() {
                let r = t.layout.place(p, zoom, wide);
                let place = |q: [f64; 4]| { let q = t.layout.on(p, q); Bounds::from_corners(origin + point(px((r.x + q[0] * zoom) as f32), px((r.y - y + q[1] * zoom) as f32)), origin + point(px((r.x + q[2] * zoom) as f32), px((r.y - y + q[3] * zoom) as f32))) };
                self.paint_marks(p, &place, c, window);
                self.paint_diff(t.id, p, &place, window);
                if self.tool != Tool::Form { self.paint_fields(p, &place, c, window) }
            });
        }
        self.read_form(pages.clone());
        if let Some((y, h)) = self.bar() {
            let at = Bounds::new(point(b.right() - px(10.), b.top() + px(y as f32 + 2.)), size(px(7.), px(h as f32 - 4.)));
            window.paint_quad(fill(at, c.muted.opacity(if matches!(self.drag, Some(Drag::Bar { .. })) { 0.9 } else { 0.5 })).corner_radii(px(4.)));
        }
        self.read_facts(pages, cx);
    }

    fn wheel(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (dx, dy) = match e.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x) as f64, f32::from(p.y) as f64),
            ScrollDelta::Lines(p) => (p.x as f64 * 48.0, p.y as f64 * 48.0),
        };
        let v = self.view_size();
        if e.modifiers.secondary(cx) {
            let o = self.view.origin;
            let z = self.tab().map_or(1.0, |t| t.zoom);
            return self.zoom_to(z * (dy * 0.004).clamp(-0.5, 0.5).exp(), Some((f32::from(e.position.x - o.x) as f64, f32::from(e.position.y - o.y) as f64)), cx);
        }
        if let Some(t) = self.tab_mut() {
            let (dx, dy) = if e.modifiers.shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
            t.x -= dx;
            t.y -= dy;
            t.clamp(v);
            cx.notify();
        }
    }

    fn start_pan(&mut self, from: Point<Pixels>) {
        if let Some(t) = self.tab() {
            self.drag = Some(Drag::Pan { from, x: t.x, y: t.y });
        }
    }

    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // What was being typed on the page is kept by a click elsewhere.
        let typed = self.typing.is_some();
        self.keep_typing(window, cx);
        self.keep_filling(window, cx);
        window.focus(&self.focus, cx);
        // Or the window would take the keyboard back from the card a click opens.
        window.prevent_default();
        let v = self.view_size();
        let (vx, vy) = (f32::from(e.position.x - self.view.left()) as f64, f32::from(e.position.y - self.view.top()) as f64);
        if let Some((y, h)) = self.bar().filter(|_| vx > v.0 - BAR) {
            let grip = if (y..y + h).contains(&vy) { vy - y } else { h / 2.0 };
            self.drag = Some(Drag::Bar { grip });
            return self.moved_bar(vy, grip, cx);
        }
        let Some((page, p)) = self.page_point(e.position) else { return };
        self.last_click = [p.x as f64, p.y as f64];
        let tool = self.tool;
        match tool {
            Tool::Edit | Tool::Link | Tool::Form => self.edit_down(page, p, e, window, cx),
            Tool::AddText if typed => {}
            Tool::AddText => if self.on_page(page, p) { self.start_text(page, p, "", window, cx) },
            Tool::Select | Tool::Hand if self.field_down(page, p, window, cx) => {}
            Tool::Hand => self.start_pan(e.position),
            Tool::Path | Tool::Area => if self.on_page(page, p) || self.draft.is_some() {
                self.add_point(page, [p.x as f64, p.y as f64], e.click_count > 1, window, cx);
            },
            Tool::Stamp => self.place_stamp(page, [p.x as f64, p.y as f64], cx),
            Tool::Sign => self.place_signature(page, [p.x as f64, p.y as f64], cx),
            Tool::Redact if self.unmark(page, [p.x as f64, p.y as f64]) => {}
            // From a letter it follows the text; from anywhere else it draws a box.
            Tool::Redact if self.tab().and_then(|t| t.facts.get(&page)).is_none_or(|f| f.text.char_at(p).is_none()) => if self.on_page(page, p) {
                self.start_draft(page, p, window, cx);
                self.drag = Some(Drag::Tool);
            },
            Tool::Eraser => {
                self.erase_at(page, p, cx);
                self.drag = Some(Drag::Erase);
            }
            Tool::Select | Tool::Highlight | Tool::Underline | Tool::Strike | Tool::Squiggly | Tool::Redact => {
                if self.tool == Tool::Select {
                    if self.pick(page, p, cx) {
                        self.drag = Some(Drag::Tool);
                        return cx.notify();
                    }
                    if let Some(l) = self.link_at(page, p) {
                        return self.follow(&l, window, cx);
                    }
                }
                let Some(t) = self.tab_mut() else { return };
                t.picked = None;
                let Some(f) = t.facts.get(&page).cloned() else { return };
                let g = match e.click_count {
                    2 => Granularity::Word,
                    3.. => Granularity::Line,
                    _ => Granularity::Char,
                };
                match (&mut t.sel, e.modifiers.shift) {
                    (Some(s), true) => s.extend(&f.text, f.text.caret_at(p)),
                    (sel, _) => *sel = (!f.text.chars.is_empty()).then(|| {
                        let at = if g == Granularity::Char { f.text.caret_at(p) } else { f.text.char_near(p).unwrap_or(0) };
                        Selection::start(&f.text, at, g)
                    }),
                }
                self.drag = Some(Drag::Text);
            }
            _ if self.on_page(page, p) => {
                self.start_draft(page, p, window, cx);
                self.drag = Some(Drag::Tool);
            }
            _ => {}
        }
        cx.notify();
    }

    fn moved_bar(&mut self, vy: f64, grip: f64, cx: &mut Context<Self>) {
        let v = self.view_size();
        let Some((_, h)) = self.bar() else { return };
        if let Some(t) = self.tab_mut() {
            t.y = (vy - grip) / (v.1 - h).max(1.0) * (t.layout.height(t.zoom) - v.1);
            t.clamp(v);
            cx.notify();
        }
    }

    fn moved(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.pressed_button.is_none() {
            // Released outside the window.
            if self.drag.is_some() {
                self.up(window, cx);
            }
            if self.tool.by_points() && self.draft.is_some() {
                self.move_draft(e.position, e.modifiers.shift);
            }
            return cx.notify();
        }
        let v = self.view_size();
        match self.drag {
            Some(Drag::Pan { from, x, y }) => {
                if let Some(t) = self.tab_mut() {
                    t.x = x - f32::from(e.position.x - from.x) as f64;
                    t.y = y - f32::from(e.position.y - from.y) as f64;
                    t.clamp(v);
                }
            }
            Some(Drag::Bar { grip }) => return self.moved_bar(f32::from(e.position.y - self.view.top()) as f64, grip, cx),
            Some(Drag::Text) => {
                let edge = f32::from(e.position.y - self.view.top()) as f64;
                if let Some(t) = self.tab_mut() {
                    t.y += if edge < 0.0 { edge } else { (edge - v.1).max(0.0) };
                    t.clamp(v);
                }
                if let Some((page, p)) = self.page_point(e.position)
                    && let Some(t) = self.tab_mut()
                    && let (Some(s), Some(f)) = (&mut t.sel, t.facts.get(&page))
                {
                    s.extend(&f.text, f.text.caret_at(p));
                }
            }
            Some(Drag::Tool) => self.move_draft(e.position, e.modifiers.shift),
            Some(Drag::Part) => self.edit_moved(e.position, e.modifiers.shift),
            Some(Drag::Erase) => if let Some((page, p)) = self.page_point(e.position) {
                self.erase_at(page, p, cx);
            },
            None => return,
        }
        cx.notify();
    }

    fn up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Text) => {
                if let Some(t) = self.tab_mut()
                    && t.sel.as_ref().is_some_and(|s| s.is_empty())
                {
                    t.sel = None;
                }
                self.use_on_selection(cx);
            }
            Some(Drag::Tool) => self.finish_draft(window, cx),
            Some(Drag::Part) => self.edit_up(window, cx),
            _ => {}
        }
        cx.notify();
    }

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some((sel, doc)) = self.tab().and_then(|t| t.sel).zip(self.doc().cloned()) else { return };
        if sel.is_empty() {
            return;
        }
        let read = crate::task::aside(cx.background_executor(), async move { doc.selection_text(&sel) });
        cx.spawn(async move |this, cx| {
            let text = read.await;
            let _ = this.update(cx, |m, cx| match text {
                Ok(t) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                    m.say("Copied", false, cx);
                }
                Err(e) => m.say(format!("The text couldn't be copied: {}", e.message), true, cx),
            });
        })
        .detach();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let Some((n, doc)) = self.tab().map(|t| t.layout.pages()).zip(self.doc().cloned()) else { return };
        let id = self.tab().map_or(0, |t| t.id);
        let read = crate::task::aside(cx.background_executor(), async move { Some((doc.text_page(0).ok()?, doc.text_page(n.checked_sub(1)?).ok()?)) });
        cx.spawn(async move |this, cx| {
            let Some((a, b)) = read.await else { return };
            let _ = this.update(cx, |m, cx| {
                if let Some(t) = m.by_id(id) {
                    let mut s = Selection::start(&a, 0, Granularity::Char);
                    s.extend(&b, b.chars.len());
                    t.sel = Some(s);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn welcome(&self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        let recent = self.settings.recent.iter().take(10).enumerate().map(|(i, r)| {
            let path = r.path.clone();
            let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let dir = path.parent().map_or(String::new(), |d| d.display().to_string());
            div().id(("recent", i)).button(SharedString::from(format!("{name}, in {dir}")), c).flex().items_center().gap_3().px_3().py_2().rounded_md().cursor_pointer().hover(|s| s.bg(c.hover))
                .child(icon("document_text_32", 24., c.brand))
                .child(div().flex_1().min_w_0().child(div().truncate().child(name)).child(div().truncate().text_color(c.muted).text_size(px(11.)).child(dir)))
                .on_click(cx.listener(move |m, _, w, cx| m.open_files(vec![path.clone()], w, cx)))
        });
        div().flex_1().flex().flex_col().items_center().pt(px(72.)).gap_4().bg(c.surface)
            .child(div().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).child("Documents"))
            .child(div().id("open").button("Open a PDF", c).px_5().py_2().rounded_md().bg(c.brand).text_color(c.on_brand).cursor_pointer().child("Open a PDF")
                .on_click(cx.listener(|m, _, w, cx| m.run(Cmd::Open, w, cx))))
            .child(div().text_color(c.muted).child("or drop files here"))
            .when(!self.settings.recent.is_empty(), |d| d.child(div().w(px(520.)).pt_4().child(div().px_3().pb_1().text_color(c.muted).child("Recent")).children(recent)))
            .into_any_element()
    }

    pub fn status_bar(&self, c: Colors, cx: &mut Context<Self>) -> Stateful<Div> {
        let b = |id: &'static str, i: &'static str, cmd: Cmd| div().id(id).button(crate::commands::name_of(cmd), c).p_1().rounded_sm().cursor_pointer().hover(|s| s.bg(c.hover)).child(icon(i, 14., c.text))
            .on_click(move |_, w, cx| w.dispatch_action(Box::new(Run(cmd)), cx));
        let bar = div().id("status").role(Role::Group).aria_label("Status bar").track_focus(&self.areas.status).h(px(28.)).flex_none().flex().items_center().gap_2().px_2().border_t_1().border_color(c.line).bg(c.surface);
        let task = self.task_view(c, cx);
        let Some(t) = self.tab().filter(|t| t.snap.is_some()) else { return bar.children(task) };
        let typing = self.page_field.read(cx).focus.clone();
        let page = (t.page() + 1).to_string();
        let field = self.page_field.clone();
        bar.child(b("prev", "chevron_left_12", Cmd::Previous))
            .child(canvas(move |_, w, cx| if !typing.is_focused(w) && field.read(cx).text() != page { field.update(cx, |f, cx| f.set(page.clone(), cx)) }, |_, _, _, _| ()).size_0())
            .child(div().w(px(52.)).px_1().rounded_sm().border_1().border_color(c.line).bg(c.field).child(self.page_field.clone()))
            .child(format!("of {}", t.layout.pages()))
            .child(b("next", "chevron_right_12", Cmd::Next))
            .child(div().flex_1().text_color(c.muted).px_3().truncate().children(self.measuring().or(t.busy.map(|b| format!("{b}…")))))
            .children(task)
            .children(self.signed_chip(c, cx))
            .child(b("out", "subtract_12", Cmd::ZoomOut))
            .child(div().id("percent").button(SharedString::from(format!("Zoom {:.0}%, to actual size", t.zoom * 75.0)), c).w(px(46.)).text_center().cursor_pointer().child(format!("{:.0}%", t.zoom * 75.0)).on_click(move |_, w, cx| w.dispatch_action(Box::new(Run(Cmd::ActualSize)), cx)))
            .child(b("in", "add_16", Cmd::ZoomIn))
            .child(div().id("fit").button(if t.fit == Fit::Width { "Fit page" } else { "Fit width" }, c).px_2().rounded_sm().cursor_pointer().hover(|s| s.bg(c.hover)).child(if t.fit == Fit::Width { "Fit page" } else { "Fit width" })
                .on_click({ let w_ = t.fit == Fit::Width; move |_, w, cx| w.dispatch_action(Box::new(Run(if w_ { Cmd::FitPage } else { Cmd::FitWidth })), cx) }))
    }
}

const _: f64 = GAP;
