//! A second view beside the page being read, of the same document or another open one; and moving
//! pages from one open document to another.

use crate::access::Control as _;
use crate::app::Main;
use crate::layout::{Fit, Layout, Spread};
use crate::theme::{Colors, icon};
use documents_core::Changed;
use documents_core::core::{Error, ErrorKind};
use gpui::{prelude::*, *};

/// The second view: which tab's document, and how far down it is, in points.
pub struct Split {
    tab: u64,
    y: f64,
    bounds: Bounds<Pixels>,
}

impl Main {
    pub fn toggle_split(&mut self) {
        self.split = match (self.split.take(), self.tab()) {
            (None, Some(t)) => Some(Split { tab: t.id, y: (t.y / t.zoom).max(0.0), bounds: Bounds::default() }),
            _ => None,
        };
    }

    /// Show tab `id` there, at a place on a page of it.
    pub fn split_to(&mut self, id: u64, at: Option<(usize, [f64; 4])>) {
        let had = self.split.take();
        let same = had.as_ref().is_some_and(|s| s.tab == id);
        let mut s = Split { tab: id, y: had.as_ref().filter(|_| same).map_or(0.0, |s| s.y), bounds: had.map_or(Bounds { origin: Point::default(), size: size(px(500.), px(600.)) }, |s| s.bounds) };
        if let (Some((page, r)), Some((l, z))) = (at, self.split_layout(&s)) {
            let p = l.place(page, z, f32::from(s.bounds.size.width) as f64);
            let r = l.on(page, r);
            s.y = ((p.y + r[1] * z - f32::from(s.bounds.size.height) as f64 / 3.0) / z).max(0.0);
        }
        self.split = Some(s);
    }

    /// A page fills the width there, one after another.
    fn split_layout(&self, s: &Split) -> Option<(Layout, f64)> {
        let t = self.tabs.iter().find(|t| t.id == s.tab)?;
        let v = (f32::from(s.bounds.size.width) as f64, f32::from(s.bounds.size.height) as f64);
        let l = Layout::new(t.layout.sizes().to_vec(), Spread::One, t.layout.turn());
        let z = l.fit(Fit::Width, l.first_of(l.row_at(s.y * t.zoom, t.zoom)), v).unwrap_or(1.0).max(0.05);
        Some((l, z))
    }

    pub fn split_view(&mut self, c: Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.split.as_ref()?.tab;
        let Some(t) = self.tabs.iter().find(|t| t.id == id && t.snap.is_some()) else {
            self.split = None;
            return None;
        };
        let name = t.name.clone();
        let this = cx.entity();
        Some(
            div().flex_1().min_w_0().h_full().flex().flex_col().border_r_1().border_color(c.line)
                .child(div().h(px(28.)).flex_none().flex().items_center().gap_2().px_3().bg(c.surface).border_b_1().border_color(c.line)
                    .child(div().flex_1().truncate().child(name))
                    .child(div().id("split-here").button("Show current document", c).px_2().rounded_md().cursor_pointer().hover(|s| s.bg(c.hover)).text_color(c.muted).child("Show current document")
                        .on_click(cx.listener(|m, _, _, cx| { m.split = None; m.toggle_split(); cx.notify() })))
                    .child(div().id("split-close").button("Close the second view", c).p_1().rounded_sm().cursor_pointer().hover(|s| s.bg(c.hover)).child(icon("dismiss_16", 12., c.muted))
                        .on_click(cx.listener(|m, _, _, cx| { m.split = None; cx.notify() }))))
                .child(div().id("split").flex_1().min_h_0().relative().overflow_hidden().bg(c.canvas)
                    .on_scroll(cx.listener(|m, e: &ScrollEvent, _, cx| {
                        let dy = match e.delta { ScrollDelta::Pixels(p) => f32::from(p.y) as f64, ScrollDelta::Lines(p) => p.y as f64 * 48.0 };
                        let Some(z) = m.split.as_ref().and_then(|s| m.split_layout(s)).map(|l| l.1) else { return };
                        if let Some(s) = &mut m.split { s.y -= dy / z }
                        cx.notify();
                    }))
                    .child(canvas(|_, _, _| (), move |b, _, window, cx| this.update(cx, |m, _| m.paint_split(b, window))).size_full()))
                .into_any_element(),
        )
    }

    /// Drawn before the main view, which then asks for the tiles of both.
    fn paint_split(&mut self, b: Bounds<Pixels>, window: &mut Window) {
        if let Some(s) = &mut self.split {
            s.bounds = b;
        }
        let Some((l, z)) = self.split.as_ref().and_then(|s| self.split_layout(s)) else { return };
        let Some(s) = &mut self.split else { return };
        let Some(doc) = self.tabs.iter().find(|t| t.id == s.tab).and_then(|t| Some(t.snap.as_ref()?.doc.clone())) else { return };
        let (w, h) = (f32::from(b.size.width) as f64, f32::from(b.size.height) as f64);
        s.y = s.y.clamp(0.0, ((l.height(z) - h) / z).max(0.0));
        let (y, tab) = (s.y * z, s.tab);
        let theme = self.page_theme();
        let mut jobs = std::mem::take(&mut self.thumbs);
        window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
            for p in l.first_of(l.row_at(y, z))..l.pages_of(l.row_at(y + h, z)).end {
                let mut r = l.place(p, z, w.max(l.width(z)));
                r.y -= y;
                self.tiles.page(&doc, p, r, l.turn(), b.origin, b, z, theme, window, &mut jobs);
                self.paint_diff(tab, p, &|q| { let q = l.on(p, q); Bounds::from_corners(b.origin + point(px((r.x + q[0] * z) as f32), px((r.y + q[1] * z) as f32)), b.origin + point(px((r.x + q[2] * z) as f32), px((r.y + q[3] * z) as f32))) }, window);
            }
        });
        self.thumbs = jobs;
    }

    /// Pages dropped on another document's tab are copied to its end.
    pub fn pages_to_tab(&mut self, from: u64, pages: Vec<usize>, to: u64, window: &mut Window, cx: &mut Context<Self>) {
        if from == to {
            return;
        }
        let post = self.post.clone();
        let Some(source) = self.by_id(from) else { return };
        source.busy = Some("Copying pages");
        source.handle.send(move |s| {
            // Through a file of its own, gone again once they're in.
            let r = crate::app::guarded(|| {
                let f = tempfile::Builder::new().prefix("documents-").suffix(".pdf").tempfile().map_err(|e| Error::new(ErrorKind::Io, e.to_string()))?.into_temp_path();
                s.extract(&pages, &f)?;
                Ok(f)
            });
            let n = pages.len();
            let _ = post.try_send(Box::new(move |m, w, cx| {
                if let Some(t) = m.by_id(from) {
                    t.busy = None;
                }
                let f = match r {
                    Ok(f) => f,
                    Err(e) => return m.say(format!("The pages couldn't be copied: {}", e.message), true, cx),
                };
                let Some(i) = m.tabs.iter().position(|t| t.id == to) else { return };
                m.select_tab(i, w, cx);
                let end = m.tabs[i].layout.pages();
                m.edit(Changed::All, move |s| s.insert_file(&f, None, end).map(drop), cx);
                m.say(if n == 1 { "Copied 1 page to the end".to_string() } else { format!("Copied {n} pages to the end") }, false, cx);
            }));
        });
        let _ = window;
        cx.notify();
    }
}
