//! What the keyboard and a screen reader (VoiceOver, Narrator) need: a name and a kind for every
//! control, a way to each with Tab and F6, lists the arrow keys move through, and the words on
//! the pages shown.

use crate::app::Main;
use crate::theme::Colors;
use accesskit::{Live, Node, Rect as NodeRect};
use documents_core::ops::edit::forms::{Kind, Value};
use gpui::{prelude::*, *};
use std::collections::HashMap;

/// The line around what the keyboard is at.
fn ring(c: Colors) -> Vec<BoxShadow> {
    vec![BoxShadow { color: c.brand, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(2.), inset: true }]
}

/// Something to press, called `name`. The mouse leaves the keyboard's place where it was: on the
/// page, or in the dialog.
pub trait Control: StatefulInteractiveElement + Styled {
    fn control(self, role: Role, name: impl Into<SharedString>, c: Colors) -> Self {
        self.role(role).aria_label(name).key_context("Control").tab_index(0).focus_visible(move |s| s.shadow(ring(c))).on_mouse_down(MouseButton::Left, |_, window, cx| {
            if let Some(Some(m)) = window.root::<Main>() {
                let home = m.read(cx).home();
                window.focus(&home, cx);
                window.prevent_default();
            }
        })
    }
    fn button(self, name: impl Into<SharedString>, c: Colors) -> Self {
        self.control(Role::Button, name, c)
    }
    /// One that is on or off.
    fn switch(self, name: impl Into<SharedString>, on: bool, c: Colors) -> Self {
        self.control(Role::Button, name, c).aria_toggled(on.into())
    }
    fn tick(self, name: impl Into<SharedString>, on: bool, c: Colors) -> Self {
        self.control(Role::CheckBox, name, c).aria_toggled(on.into())
    }
    /// One of several, of which one is chosen.
    fn one_of(self, name: impl Into<SharedString>, on: bool, c: Colors) -> Self {
        self.control(Role::RadioButton, name, c).aria_toggled(on.into())
    }
}
impl<T: StatefulInteractiveElement + Styled> Control for T {}

/// The lists that can be long: one stop for Tab, the arrow keys going through the rows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum List {
    Outline,
    Hits,
    Comments,
    Differences,
    Layers,
    Files,
}

pub struct Rows {
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    at: usize,
}

/// The parts of the window F6 goes through.
#[derive(Clone)]
pub struct Areas {
    pub ribbon: FocusHandle,
    pub side: FocusHandle,
    pub status: FocusHandle,
    rows: HashMap<List, std::rc::Rc<std::cell::RefCell<Rows>>>,
}

impl Areas {
    pub fn new(cx: &mut Context<Main>) -> Self {
        let rows = [List::Outline, List::Hits, List::Comments, List::Differences, List::Layers, List::Files].map(|l| (l, std::rc::Rc::new(std::cell::RefCell::new(Rows { focus: cx.focus_handle().tab_stop(true), scroll: UniformListScrollHandle::new(), at: 0 }))));
        Self { ribbon: cx.focus_handle(), side: cx.focus_handle(), status: cx.focus_handle(), rows: rows.into() }
    }
    #[cfg(test)]
    pub fn list(&self, l: List) -> FocusHandle {
        self.rows[&l].borrow().focus.clone()
    }
}

impl Main {
    /// Where the keyboard is when it is at no control.
    pub fn home(&self) -> FocusHandle {
        match (&self.dialog, &self.pad) {
            (_, Some(p)) => p.focus.clone(),
            (Some(d), _) => d.focus.clone(),
            _ => self.focus.clone(),
        }
    }

    /// Tab to the next control inside `within`, going round.
    pub fn tab_within(&self, within: &FocusHandle, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let was = window.focused(cx);
        for _ in 0..2000 {
            if back { window.focus_prev(cx) } else { window.focus_next(cx) }
            let Some(now) = window.focused(cx) else { return };
            if now != *within && within.contains(&now, window) {
                return cx.notify();
            }
            if Some(&now) == was.as_ref() {
                break;
            }
        }
        window.focus(&was.unwrap_or_else(|| within.clone()), cx);
    }

    /// Tab where no form field takes it: on to the next control. False at the page itself.
    pub fn next_control(&self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.focus.is_focused(window) || self.filling.is_some() || window.focused(cx).is_none() {
            return false;
        }
        if back { window.focus_prev(cx) } else { window.focus_next(cx) }
        cx.notify();
        true
    }

    /// F6: from the page to the ribbon, the side panel, the status bar, and back to the page.
    pub fn next_area(&self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let all = [&self.focus, &self.areas.ribbon, &self.areas.side, &self.areas.status];
        let now = all.iter().skip(1).position(|a| a.contains_focused(window, cx)).map_or(0, |n| n + 1);
        for step in 1..=all.len() {
            let to = (now + if back { all.len() - step } else { step }) % all.len();
            window.focus(&self.focus, cx);
            if to == 0 {
                break;
            }
            self.tab_within(all[to], false, window, cx);
            if all[to].contains_focused(window, cx) {
                break;
            }
        }
        cx.notify();
    }

    /// `list`, its rows made with `row`, as one stop for the keyboard.
    pub fn rows(&self, which: List, name: &'static str, n: usize, list: UniformList, cx: &mut Context<Self>) -> AnyElement {
        let mut r = self.areas.rows[&which].borrow_mut();
        r.at = r.at.min(n.saturating_sub(1));
        let (focus, scroll) = (r.focus.clone(), r.scroll.clone());
        drop(r);
        div().id(("rows", which as usize)).size_full().role(Role::ListBox).aria_label(name).aria_size_of_set(n).key_context("Rows").track_focus(&focus)
            .on_key_down(cx.listener(move |m, e: &KeyDownEvent, w, cx| m.row_key(which, n, &e.keystroke.key, w, cx)))
            .child(list.track_scroll(&scroll)).into_any_element()
    }
    pub fn row(&self, which: List, i: usize, n: usize, name: impl Into<SharedString>, d: Stateful<Div>, c: Colors, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let r = self.areas.rows[&which].borrow();
        let here = r.at == i && r.focus.is_focused(window);
        d.role(Role::ListBoxOption).aria_label(name).aria_position_in_set(i + 1).aria_size_of_set(n).aria_selected(here)
            .when(here, |d| d.aria_active_descendant().when(window.last_input_was_keyboard(), |d| d.border_1().border_color(c.brand)))
            .on_click(cx.listener(move |m, _, w, cx| m.open_row(which, i, w, cx)))
    }
    fn row_key(&mut self, which: List, n: usize, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.areas.rows[&which].borrow().at;
        let to = match key {
            "down" => at + 1,
            "up" => at.saturating_sub(1),
            "pagedown" => at + 10,
            "pageup" => at.saturating_sub(10),
            "home" => 0,
            "end" => n,
            "enter" | "space" => return self.open_row(which, at, window, cx),
            "left" | "right" if which == List::Outline => return self.fold(at, key == "left", cx),
            _ => return,
        };
        {
            let mut r = self.areas.rows[&which].borrow_mut();
            r.at = to.min(n.saturating_sub(1));
            r.scroll.scroll_to_item(r.at, ScrollStrategy::Nearest);
        }
        cx.stop_propagation();
        cx.notify();
    }
    fn open_row(&mut self, which: List, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.areas.rows[&which].borrow_mut().at = i;
        match which {
            List::Outline => self.open_bookmark(i, window, cx),
            List::Hits => {
                if let Some(t) = self.tab_mut() && let Some((page, at, _)) = t.find.nth(i) { t.find.now = Some((page, at)) }
                self.show_hit(cx);
            }
            List::Comments => self.open_comment(i, cx),
            List::Differences => self.show_difference(i, window, cx),
            List::Layers => self.turn_layer(i, cx),
            List::Files => self.save_attachment(i, window, cx),
        }
        cx.notify();
    }

    /// The form field the keyboard is at, in words.
    fn field_words(&self) -> Option<String> {
        let form = &self.tab()?.form;
        let (i, w) = form.at?;
        let f = form.fields.as_ref()?.get(i)?;
        let on = |v: &Value| matches!(v, Value::On(Some(s)) if f.widgets.get(w).and_then(|w| w.on.as_ref()) == Some(s));
        let name = f.label.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| f.name.clone());
        let what = match &f.kind {
            Kind::Check => if on(&f.value) { "tick box, ticked".into() } else { "tick box, not ticked".into() },
            Kind::Radio => format!("choice {} of {}, {}", w + 1, f.widgets.len(), if on(&f.value) { "chosen" } else { "not chosen" }),
            Kind::Text { password: true, .. } => "password".into(),
            Kind::Signature => "signature field".into(),
            Kind::PushButton => "button".into(),
            _ => match documents_core::forms::text_of(&f.value) { v if v.is_empty() => "empty".into(), v => v },
        };
        Some(format!("{name}, {what}{}{}", if f.required { ", must be filled in" } else { "" }, if f.read_only { ", can't be changed" } else { "" }))
    }

    /// Unseen, and read out when it changes: what the window tells, and the form field reached.
    pub fn spoken(&self) -> impl IntoElement + use<> {
        let words = self.toast.as_ref().map(|t| t.0.to_string()).or_else(|| self.field_words()).unwrap_or_default();
        div().id("spoken").absolute().size(px(1.)).role(Role::Status).aria_label(words.clone()).a11y_synthetic_children(move |b| {
            b.parent_node().set_live(Live::Polite);
            b.parent_node().set_value(words);
        })
    }

    /// The words of the pages shown, a line at a time, for the page view's node.
    pub fn page_words(&self, window: &Window) -> Vec<(u64, Node)> {
        let Some(t) = self.tab().filter(|_| window.is_a11y_active()) else { return vec![] };
        let (v, scale) = (self.view_size(), window.scale_factor() as f64);
        let (first, last) = (t.layout.row_at(t.y, t.zoom), t.layout.row_at(t.y + v.1, t.zoom));
        let o = (f32::from(self.view.origin.x) as f64, f32::from(self.view.origin.y) as f64);
        let mut out = vec![];
        for p in t.layout.first_of(first)..t.layout.pages_of(last).end {
            let r = t.layout.place(p, t.zoom, t.wide(v.0));
            let mut say = |k: u64, words: String, q: [f64; 4]| {
                let q = t.layout.on(p, q);
                let (x, y) = (o.0 + r.x - t.x, o.1 + r.y - t.y);
                let mut n = Node::new(Role::Label);
                n.set_value(words);
                n.set_bounds(NodeRect { x0: (x + q[0] * t.zoom) * scale, y0: (y + q[1] * t.zoom) * scale, x1: (x + q[2] * t.zoom) * scale, y1: (y + q[3] * t.zoom) * scale });
                out.push(((p as u64) << 24 | k, n));
            };
            let size = t.layout.sizes()[p];
            say(0, format!("Page {} of {}", p + 1, t.layout.pages()), [0.0, 0.0, size.w as f64, 12.0]);
            let Some(f) = t.facts.get(&p) else { continue };
            for (i, l) in f.text.lines.iter().enumerate() {
                let words: String = f.text.chars[l.chars.clone()].iter().map(|c| c.c).collect();
                if !words.trim().is_empty() {
                    say(i as u64 + 1, words, [l.bbox.x0 as f64, l.bbox.y0 as f64, l.bbox.x1 as f64, l.bbox.y1 as f64]);
                }
            }
            if f.text.lines.is_empty() {
                say(1, "No words on this page. If it is a scan, Recognise text on the Convert tab reads it.".into(), [0.0, 12.0, size.w as f64, 24.0]);
            }
        }
        out
    }
}
