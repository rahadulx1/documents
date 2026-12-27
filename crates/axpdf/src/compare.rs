//! Two documents compared: the differences listed at the side, coloured on both, and the older
//! one shown beside the newer.

use crate::access::{Control as _, List};
use crate::app::Main;
use crate::commands::{Cmd, Panel, Run};
use crate::dialog::{Dialog, Said};
use crate::theme::Colors;
use axpdf_document::convert::{self, Compared, Difference, Kind, Subject};
use axpdf_document::core::{Error, ErrorKind};
use gpui::{prelude::*, *};
use std::sync::Arc;

/// What was found, between the tabs `old` and `new`.
pub struct Diff {
    pub old: u64,
    pub new: u64,
    found: Arc<Compared>,
    at: Option<usize>,
}

/// A comparison waiting for a file to open.
pub struct Waiting {
    file: u64,
    with: u64,
    looks: bool,
    older: bool,
}

const GONE: u32 = 0xD93A3A;
const ADDED: u32 = 0x2E9E4F;
const OTHER: u32 = 0xE08A00;

fn color(k: Kind) -> u32 {
    match k { Kind::Insert => ADDED, Kind::Delete => GONE, _ => OTHER }
}

fn told(d: &Difference) -> (&'static str, String) {
    let kind = match d.kind { Kind::Insert => "Added", Kind::Delete => "Removed", Kind::Change => "Changed", Kind::Move => "Moved" };
    let what = match (d.on, d.old.trim(), d.new.trim()) {
        (Subject::Graphic, ..) => "Something drawn looks different".into(),
        (Subject::Page, "", "") => "The page".into(),
        (_, "", n) => n.to_string(),
        (_, o, "") => o.to_string(),
        (_, o, n) if o == n => n.to_string(),
        (_, o, n) => format!("{o} → {n}"),
    };
    (kind, what.split_whitespace().collect::<Vec<_>>().join(" "))
}

impl Main {
    /// Whether the document shown is one of the two compared.
    pub fn comparing(&self) -> Option<&Diff> {
        let id = self.tab()?.id;
        self.diff.as_ref().filter(|d| d.old == id || d.new == id)
    }

    pub fn compare_command(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match c {
            Cmd::Compare => self.ask_compare(window, cx),
            Cmd::NextDifference | Cmd::PreviousDifference => {
                let Some(d) = self.comparing() else { return true };
                let n = d.found.list.len();
                if n > 0 {
                    let to = match d.at { Some(i) if c == Cmd::NextDifference => (i + 1) % n, Some(i) => (i + n - 1) % n, None => 0 };
                    self.show_difference(to, window, cx);
                }
            }
            Cmd::SaveDifferences => {
                let Some(found) = self.comparing().map(|d| d.found.clone()) else { return true };
                self.ask_where("Differences.txt".into(), window, cx, move |m, to, _, cx| {
                    let mut out = String::from("Page\tKind\tWhat\r\n");
                    for d in &found.list {
                        let (kind, what) = told(d);
                        out += &format!("{}\t{kind}\t{what}\r\n", d.page() + 1);
                    }
                    match axpdf_document::ops::pdf::durable::write(&to, out.as_bytes()) {
                        Ok(()) => m.say(format!("Saved a list of {} differences", found.list.len()), false, cx),
                        Err(e) => m.say(format!("The list wasn't saved: {e}"), true, cx),
                    }
                });
            }
            Cmd::EndCompare => {
                self.diff = None;
                self.split = None;
                if self.panel == Panel::Differences { self.panel = Panel::Pages }
            }
            _ => return false,
        }
        true
    }

    fn ask_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(here) = self.tab().map(|t| t.id) else { return };
        let others: Vec<(u64, SharedString)> = self.tabs.iter().filter(|t| t.id != here && t.snap.is_some()).map(|t| (t.id, t.name.clone())).collect();
        let mut list: Vec<SharedString> = others.iter().map(|o| o.1.clone()).collect();
        list.push("Choose a file…".into());
        let d = Dialog::new("Compare documents", &["Compare", "Cancel"], move |m, b, v, w, cx| {
            if b != 0 { return Said::Close }
            let (older, looks) = (v[1].pick() == 0, v[2].pick() == 1);
            match others.get(v[0].pick()) {
                Some((id, _)) => m.compare(*id, here, older, looks, cx),
                None => m.ask_files("Compare", false, w, cx, move |m, mut f, w, cx| {
                    let Some(f) = f.pop() else { return };
                    let had: Vec<u64> = m.tabs.iter().map(|t| t.id).collect();
                    m.open_files(vec![f], w, cx);
                    let Some(file) = m.tab().map(|t| t.id).filter(|id| *id != here) else { return m.say("A document can't be compared with itself", true, cx) };
                    if had.contains(&file) { return m.compare(file, here, older, looks, cx) }
                    m.waiting = Some(Waiting { file, with: here, looks, older });
                }),
            }
            Said::Close
        }, cx).choice("This document with", &list, 0).choice("The other one is", &["Older", "Newer"], 0).choice("Look at", &["Words and comments", "How the pages look"], 0);
        self.show(d, window, cx);
    }

    /// Tab `id` has opened: compare it, if that is what it was opened for.
    pub fn opened_to_compare(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(w) = self.waiting.take_if(|w| w.file == id) {
            self.compare(w.file, w.with, w.older, w.looks, cx);
        }
    }

    pub fn compare(&mut self, other: u64, this: u64, older: bool, looks: bool, cx: &mut Context<Self>) {
        let (old, new) = if older { (other, this) } else { (this, other) };
        let mut doc = |id| self.by_id(id).and_then(|t| Some(t.snap.as_ref()?.doc.clone()));
        let (Some(a), Some(b)) = (doc(old), doc(new)) else { return self.say("Both documents have to be open", true, cx) };
        let was = (a.id(), b.id());
        self.start("Comparing", None, 0, move |cancel, far| convert::compare_documents(&a, &b, looks, cancel, &|n, of| far.of(n, of)), move |m, r, w, cx| {
            let found = match r { Ok(f) => f, Err(e) => return m.failed("The documents couldn't be compared", e, cx) };
            let mut same = |id, was| m.by_id(id).is_some_and(|t| t.snap.as_ref().is_some_and(|s| s.doc.id() == was));
            if !same(old, was.0) || !same(new, was.1) {
                return m.failed("The comparison is of no use", Error::new(ErrorKind::InvalidArgument, "one of the documents was changed or closed meanwhile"), cx);
            }
            if found.list.is_empty() {
                return m.say(if looks { "The pages look the same" } else { "The words and comments are the same" }, false, cx);
            }
            m.diff = Some(Diff { old, new, found: Arc::new(found), at: None });
            (m.panel, m.settings.sidebar, m.grid) = (Panel::Differences, true, false);
            m.show_difference(0, w, cx);
        }, cx);
    }

    pub fn show_difference(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.diff else { return };
        let Some(x) = d.found.list.get(i) else { return };
        d.at = Some(i);
        let (old, new, pairs) = (d.old, d.new, &d.found.pairs);
        // Where one side has nothing, its page that goes with the other's.
        let other = |p: usize, a: bool| pairs.iter().find_map(|(x, y)| if a { (*x == Some(p)).then_some(*y)? } else { (*y == Some(p)).then_some(*x)? });
        let place = |s: &[(usize, Vec<[f64; 4]>)]| s.first().map(|(p, r)| (*p, r.first().copied().unwrap_or([0.0; 4])));
        let (a, b) = (place(&x.a), place(&x.b));
        let left = a.or_else(|| Some((other(b?.0, false)?, b?.1)));
        let right = b.or_else(|| Some((other(a?.0, true)?, a?.1)));
        if let Some(n) = self.tabs.iter().position(|t| t.id == new).filter(|n| *n != self.at) {
            self.select_tab(n, window, cx);
        }
        self.split_to(old, left);
        if let Some((p, r)) = right { self.reveal(p, r, cx) }
        cx.notify();
    }

    pub fn paint_diff(&self, tab: u64, page: usize, place: &dyn Fn([f64; 4]) -> Bounds<Pixels>, window: &mut Window) {
        let Some(d) = self.diff.as_ref().filter(|d| d.old == tab || d.new == tab) else { return };
        for (i, x) in d.found.list.iter().enumerate() {
            let k = color(x.kind);
            for (_, rects) in if tab == d.new { &x.b } else { &x.a }.iter().filter(|s| s.0 == page) {
                for r in rects {
                    let r = place(*r);
                    window.paint_quad(fill(r, rgba(k << 8 | 0x48)));
                    if d.at == Some(i) { window.paint_quad(outline(r.dilate(px(2.)), rgb(k), BorderStyle::Solid).border_widths(px(2.))) }
                }
            }
        }
    }

    pub fn differences(&mut self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(d) = self.comparing() else { return div().px_3().py_2().text_color(c.muted).child("Nothing is being compared.").into_any_element() };
        let (n, at) = (d.found.list.len(), d.at);
        let button = |id: &'static str, cmd| div().id(id).button(id, c).px_2().rounded_md().border_1().border_color(c.line).cursor_pointer().hover(|s| s.bg(c.hover)).child(id).on_click(move |_, w: &mut Window, cx: &mut App| w.dispatch_action(Box::new(Run(cmd)), cx));
        let head = div().px_3().pb_2().flex().flex_col().gap_2()
            .child(div().text_color(c.muted).child(match at { Some(i) => format!("{} of {n}", i + 1), None => format!("{n} found") }))
            .child(div().flex().flex_wrap().gap_1().child(button("Previous", Cmd::PreviousDifference)).child(button("Next", Cmd::NextDifference)).child(button("Save list", Cmd::SaveDifferences)).child(button("Done", Cmd::EndCompare)));
        let list = uniform_list("differences", n, cx.processor(move |m, range: std::ops::Range<usize>, w, cx| {
            let Some(d) = m.comparing() else { return vec![] };
            range.filter_map(|i| {
                let x = d.found.list.get(i)?;
                let (kind, what) = told(x);
                let name = format!("{what}, {kind}, page {}", x.page() + 1);
                let d = div().id(("difference", i)).w_full().h(px(48.)).px_3().py_1().flex().gap_2().cursor_pointer().bg(if d.at == Some(i) { c.brand_soft } else { c.surface }).hover(|s| s.bg(c.hover))
                    .child(div().w(px(4.)).h_full().flex_none().rounded_full().bg(rgb(color(x.kind))))
                    .child(div().flex_1().min_w_0().child(div().truncate().child(what)).child(div().text_color(c.muted).text_size(px(11.)).child(format!("{kind}, page {}", x.page() + 1))));
                Some(m.row(List::Differences, i, n, name, d, c, w, cx))
            }).collect()
        })).size_full();
        let list = self.rows(List::Differences, "Differences", n, list, cx);
        div().size_full().flex().flex_col().child(head).child(div().flex_1().min_h_0().child(list)).into_any_element()
    }
}
