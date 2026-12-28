//! Searching the document: results arrive page by page while the search runs.

use crate::access::Control as _;
use crate::app::Main;
use crate::field::Event;
use crate::theme::{Colors, icon};
use documents_core::core::{CancelToken, FindEvent, FindRequest, Query, Rect, SearchOptions};
use gpui::{prelude::*, *};
use std::collections::BTreeMap;

pub struct Hit {
    pub rects: Vec<Rect>,
    /// Its letters among the page's.
    pub range: std::ops::Range<usize>,
    pub before: String,
    pub word: String,
    pub after: String,
}

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub case: bool,
    pub whole: bool,
    pub hits: BTreeMap<usize, Vec<Hit>>,
    pub count: usize,
    /// The hit shown: its page, and which on it.
    pub now: Option<(usize, usize)>,
    pub running: bool,
    pub wrong: Option<String>,
    run: u64,
    cancel: Option<CancelToken>,
}

/// Hits kept with their words and places; more are only counted.
const KEEP: usize = 20_000;

impl Find {
    pub fn on_page(&self, page: usize) -> impl Iterator<Item = (&[Rect], bool)> {
        let hits = if self.open { self.hits.get(&page) } else { None };
        hits.into_iter().flatten().enumerate().map(move |(i, h)| (h.rects.as_slice(), self.now == Some((page, i))))
    }
    /// The hit at place `n` of the whole list.
    pub fn nth(&self, mut n: usize) -> Option<(usize, usize, &Hit)> {
        for (p, h) in &self.hits {
            if n < h.len() {
                return Some((*p, n, &h[n]));
            }
            n -= h.len();
        }
        None
    }
    pub fn kept(&self) -> usize {
        self.hits.values().map(Vec::len).sum()
    }
    /// Pages changed: what was found on them may be elsewhere now, or gone.
    pub fn forget(&mut self, changed: &documents_core::Changed) {
        let gone = |p: usize| match changed {
            documents_core::Changed::Pages(c) => c.contains(&p),
            c => *c == documents_core::Changed::All,
        };
        let before = self.kept();
        self.hits.retain(|p, _| !gone(*p));
        self.count = self.count.saturating_sub(before - self.kept());
        self.now = self.now.filter(|n| !gone(n.0));
    }
    fn place(&self) -> Option<usize> {
        let (p, i) = self.now?;
        Some(self.hits.range(..p).map(|(_, h)| h.len()).sum::<usize>() + i + 1)
    }
}

impl Main {
    pub fn open_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replacing = true;
        self.open_find(window, cx);
    }
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.tab().and_then(|t| {
            let f = t.facts.get(&t.sel?.range().0.page)?;
            let r = t.sel?.page_range(f.text.page, f.text.chars.len())?;
            Some(f.text.text_range(r)).filter(|s| !s.trim().is_empty() && s.len() < 80 && !s.contains('\n'))
        });
        let Some(t) = self.tab_mut() else { return };
        t.find.open = true;
        self.find_field.update(cx, |f, cx| {
            let text = picked.clone().unwrap_or_else(|| f.text().to_string());
            f.set(text, cx);
        });
        window.focus(&self.find_field.read(cx).focus.clone(), cx);
        self.search(cx);
    }
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replacing = false;
        for t in self.tabs.iter_mut() {
            if let Some(c) = t.find.cancel.take() {
                c.cancel();
            }
            t.find = Find { case: t.find.case, whole: t.find.whole, run: t.find.run + 1, ..Default::default() };
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }
    pub fn find_event(&mut self, e: &Event, _: &mut Window, cx: &mut Context<Self>) {
        match e {
            Event::Changed => self.search(cx),
            Event::Submit { back } => self.find_step(*back, cx),
        }
    }

    pub fn search(&mut self, cx: &mut Context<Self>) {
        let now = self.at;
        for i in 0..self.tabs.len() {
            if i == now || self.settings.find_all {
                self.search_tab(i, cx);
            } else if let Some(c) = self.tabs[i].find.cancel.take() {
                c.cancel();
            }
        }
    }

    fn search_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        let text = self.find_field.read(cx).text().to_string();
        let post = self.post.clone();
        let (case, whole) = self.tab().map_or((false, false), |t| (t.find.case, t.find.whole));
        let Some(t) = self.tabs.get_mut(i) else { return };
        let Some(doc) = t.snap.as_ref().map(|s| s.doc.clone()) else { return };
        if let Some(c) = t.find.cancel.take() {
            c.cancel();
        }
        let (id, start) = (t.id, t.page());
        let f = &mut t.find;
        *f = Find { open: true, case, whole, run: f.run + 1, ..Default::default() };
        cx.notify();
        if text.is_empty() {
            return;
        }
        let query = match Query::new(&text, SearchOptions { case_sensitive: f.case, whole_word: f.whole, ignore_diacritics: !f.case, regex: false }) {
            Ok(q) => q,
            Err(e) => return f.wrong = Some(e.message),
        };
        let cancel = CancelToken::new();
        f.cancel = Some(cancel.clone());
        f.running = true;
        let run = f.run;
        std::thread::spawn(move || {
            let mut kept = 0;
            // Sent in handfuls: a common word would otherwise wake the window thousands of times.
            let (mut batch, mut sent, mut count) = (vec![], std::time::Instant::now(), 0);
            let send = |batch: Vec<(usize, Vec<Hit>)>, count: usize, done: bool| {
                let _ = post.try_send(Box::new(move |m, _, cx| {
                    let Some(f) = m.by_id(id).map(|t| &mut t.find).filter(|f| f.run == run) else { return };
                    f.count = count;
                    f.running = !done;
                    f.hits.extend(batch);
                    if f.now.is_none() && !f.hits.is_empty() {
                        // The first at or after the page being read, once that much is searched.
                        let first = f.hits.range(start..).next().or_else(|| if done { f.hits.iter().next() } else { None }).map(|(p, _)| *p);
                        if let Some(p) = first {
                            f.now = Some((p, 0));
                            if m.tab().is_some_and(|t| t.id == id) {
                                m.show_hit(cx);
                            }
                        }
                    }
                    cx.notify();
                }));
            };
            let req = FindRequest { start, max_matches: KEEP, ..FindRequest::new(query) };
            let _ = doc.find(&req, &cancel, |e| {
                if let FindEvent::Page(p) = e {
                    count += p.count;
                    if kept < KEEP && !p.matches.is_empty()
                        && let (Ok(hits), Ok(tp)) = (doc.resolve_matches(p.page, &p.matches), doc.text_page(p.page))
                    {
                        kept += hits.len();
                        let n = tp.chars.len();
                        let words = |r: std::ops::Range<usize>| tp.text_range(r).replace('\n', " ");
                        batch.push((p.page, hits.into_iter().map(|h| Hit {
                            range: h.start..h.end,
                            // With the space a line's end stands for.
                            before: {
                                let (all, word) = (words(h.start.saturating_sub(24)..h.end), words(h.start..h.end));
                                all.strip_suffix(word.as_str()).map_or_else(|| words(h.start.saturating_sub(24)..h.start), str::to_owned)
                            },
                            word: words(h.start..h.end),
                            after: words(h.end..(h.end + 40).min(n)),
                            rects: h.rects,
                        }).collect()));
                    }
                }
                if sent.elapsed().as_millis() > 60 {
                    send(std::mem::take(&mut batch), count, false);
                    sent = std::time::Instant::now();
                }
                !cancel.is_cancelled()
            });
            if !cancel.is_cancelled() {
                send(batch, count, true);
            }
        });
    }

    pub fn show_hit(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.tab() else { return };
        if let Some((p, i)) = t.find.now
            && let Some(r) = t.find.hits.get(&p).and_then(|h| h.get(i)?.rects.first())
        {
            let r = [r.x0 as f64, r.y0 as f64, r.x1 as f64, r.y1 as f64];
            self.reveal(p, r, cx);
        }
    }
    pub fn find_step(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(f) = self.tab_mut().map(|t| &mut t.find) else { return };
        let Some((p, i)) = f.now else { return };
        let here = f.hits.get(&p).map_or(0, Vec::len);
        f.now = if back {
            if i > 0 { Some((p, i - 1)) } else { f.hits.range(..p).next_back().or_else(|| f.hits.iter().next_back()).map(|(p, h)| (*p, h.len() - 1)) }
        } else if i + 1 < here {
            Some((p, i + 1))
        } else {
            f.hits.range(p + 1..).next().or_else(|| f.hits.iter().next()).map(|(p, _)| (*p, 0))
        };
        self.show_hit(cx);
    }

    pub fn find_bar(&self, c: Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = &self.tab()?.find;
        if !f.open {
            return None;
        }
        let state = match (&f.wrong, f.place(), f.running, self.find_field.read(cx).text().is_empty()) {
            (Some(w), ..) => w.clone(),
            (_, _, _, true) => String::new(),
            (_, Some(n), run, _) => format!("{n} of {}{}", f.count, if run { "…" } else { "" }),
            (_, None, true, _) => "Searching…".into(),
            _ => "Not found".into(),
        };
        let toggle = |id: &'static str, name: &'static str, on: bool| div().id(id).switch(name, on, c).px_2().py(px(2.)).rounded_sm().border_1().cursor_pointer().border_color(if on { c.brand } else { c.line }).bg(if on { c.brand_soft } else { c.surface }).child(name);
        let step = |id: &'static str, i: &'static str, name: &'static str| div().id(id).button(name, c).p_1().rounded_sm().cursor_pointer().hover(|s| s.bg(c.hover)).child(icon(i, 14., c.text));
        Some(
            div().id("find").track_focus(&self.find_bar).occlude().absolute().top_2().right(px(24.)).max_w(self.view.size.width - px(48.)).flex().flex_wrap().items_center().gap_2().p_2().rounded_lg().bg(c.surface).border_1().border_color(c.line).shadow_md()
                .child(div().w(px(220.)).px_2().py_1().rounded_md().border_1().border_color(c.line).bg(c.field).child(self.find_field.clone()))
                .child(div().id("find-state").role(Role::Status).aria_label(state.clone()).min_w(px(70.)).text_color(c.muted).child(state))
                .child(step("find-up", "chevron_up_16", "Previous match").on_click(cx.listener(|m, _, _, cx| m.find_step(true, cx))))
                .child(step("find-down", "chevron_down_16", "Next match").on_click(cx.listener(|m, _, _, cx| m.find_step(false, cx))))
                .child(toggle("case", "Match case", f.case).on_click(cx.listener(|m, _, _, cx| { if let Some(t) = m.tab_mut() { t.find.case = !t.find.case } m.search(cx) })))
                .child(toggle("whole", "Whole words", f.whole).on_click(cx.listener(|m, _, _, cx| { if let Some(t) = m.tab_mut() { t.find.whole = !t.find.whole } m.search(cx) })))
                .when(self.tabs.len() > 1, |d| d.child(toggle("all", "All open files", self.settings.find_all).on_click(cx.listener(|m, _, _, cx| { m.settings.find_all = !m.settings.find_all; m.settings.save(); m.search(cx) }))))
                .child(step("find-close", "dismiss_16", "Close search").on_click(cx.listener(|m, _, w, cx| m.close_find(w, cx))))
                .when(self.replacing, |d| d.child(div().w_full().flex().flex_wrap().items_center().gap_2()
                    .child(div().w(px(220.)).px_2().py_1().rounded_md().border_1().border_color(c.line).bg(c.field).child(self.replace_field.clone()))
                    .child(toggle("replace-one", "Replace", false).on_click(cx.listener(|m, _, _, cx| m.replace_hits(false, cx))))
                    .child(toggle("replace-all", "Replace all", false).on_click(cx.listener(|m, _, _, cx| m.replace_hits(true, cx))))))
                .into_any_element(),
        )
    }
}
