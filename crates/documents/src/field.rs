//! A text field: one line, or several with wrapping. Typing arrives through the platform's
//! input method, so accents and other scripts work. The editing follows GPUI's own input
//! example (Apache-2.0).

use crate::commands::key;
use crate::theme::colors;
use gpui::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

actions!(
    field,
    [Backspace, Delete, DeleteWord, Left, Right, Up, Down, WordLeft, WordRight, SelectLeft, SelectRight, SelectUp, SelectDown, SelectWordLeft, SelectWordRight, SelectAll, Home, End, SelectHome, SelectEnd, Paste, Cut, Copy, Enter, NewLine, Undo, Redo]
);

pub fn bind(cx: &mut App) {
    let k = "Field";
    let mac = cfg!(target_os = "macos");
    cx.bind_keys([
        key("backspace", Backspace, k, cx),
        key("shift-backspace", Backspace, k, cx),
        key("delete", Delete, k, cx),
        key(if mac { "alt-backspace" } else { "ctrl-backspace" }, DeleteWord, k, cx),
        key("left", Left, k, cx),
        key("right", Right, k, cx),
        key("up", Up, k, cx),
        key("down", Down, k, cx),
        key(if mac { "alt-left" } else { "ctrl-left" }, WordLeft, k, cx),
        key(if mac { "alt-right" } else { "ctrl-right" }, WordRight, k, cx),
        key("shift-left", SelectLeft, k, cx),
        key("shift-right", SelectRight, k, cx),
        key("shift-up", SelectUp, k, cx),
        key("shift-down", SelectDown, k, cx),
        key(if mac { "alt-shift-left" } else { "ctrl-shift-left" }, SelectWordLeft, k, cx),
        key(if mac { "alt-shift-right" } else { "ctrl-shift-right" }, SelectWordRight, k, cx),
        key("home", Home, k, cx),
        key("end", End, k, cx),
        key("shift-home", SelectHome, k, cx),
        key("shift-end", SelectEnd, k, cx),
        key("secondary-a", SelectAll, k, cx),
        key("secondary-v", Paste, k, cx),
        key("secondary-x", Cut, k, cx),
        key("secondary-c", Copy, k, cx),
        key("secondary-z", Undo, k, cx),
        key("secondary-shift-z", Redo, k, cx),
        key("secondary-y", Redo, k, cx),
        key("enter", Enter, k, cx),
        key("shift-enter", NewLine, k, cx),
    ]);
    if mac {
        cx.bind_keys([key("cmd-left", Home, k, cx), key("cmd-right", End, k, cx), key("cmd-shift-left", SelectHome, k, cx), key("cmd-shift-right", SelectEnd, k, cx)]);
    }
}

pub enum Event {
    Changed,
    /// Enter in a one-line field.
    Submit { back: bool },
}

pub struct Field {
    pub focus: FocusHandle,
    text: String,
    hint: SharedString,
    /// What a screen reader calls it.
    name: SharedString,
    sel: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    lines: Vec<(usize, WrappedLine)>,
    bounds: Option<Bounds<Pixels>>,
    dragging: bool,
    multi: bool,
    secret: bool,
    past: Vec<(String, Range<usize>)>,
    future: Vec<(String, Range<usize>)>,
    /// Text size and colour when they aren't the window's (typing on a page).
    pub size: Option<Pixels>,
    pub color: Option<Hsla>,
}

impl EventEmitter<Event> for Field {}

const DOT: &str = "•";

impl Field {
    pub fn new(cx: &mut Context<Self>, hint: impl Into<SharedString>) -> Self {
        let hint = hint.into();
        Self { focus: cx.focus_handle().tab_stop(true), text: String::new(), name: hint.clone(), hint, sel: 0..0, reversed: false, marked: None, lines: vec![], bounds: None, dragging: false, multi: false, secret: false, past: vec![], future: vec![], size: None, color: None }
    }
    pub fn named(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }
    pub fn multi(mut self) -> Self {
        self.multi = true;
        self
    }
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn selected(&self) -> &str {
        &self.text[self.sel.clone()]
    }
    /// Replace everything, with the new text selected.
    pub fn set(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.sel = 0..self.text.len();
        self.reversed = false;
        self.marked = None;
        self.past.clear();
        self.future.clear();
        cx.notify();
    }
    /// Put the caret after the last letter.
    pub fn to_end(&mut self) {
        self.sel = self.text.len()..self.text.len();
    }

    fn caret(&self) -> usize {
        if self.reversed { self.sel.start } else { self.sel.end }
    }
    fn go(&mut self, to: usize, extend: bool, cx: &mut Context<Self>) {
        if extend {
            let anchor = if self.reversed { self.sel.end } else { self.sel.start };
            self.reversed = to < anchor;
            self.sel = anchor.min(to)..anchor.max(to);
        } else {
            self.sel = to..to;
            self.reversed = false;
        }
        cx.notify();
    }
    fn before(&self, at: usize) -> usize {
        self.text[..at].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }
    /// How far back Backspace deletes: in the scripts of South Asia one sign, not all of a joined
    /// letter, as everywhere else on both systems.
    fn rubbed(&self, at: usize) -> usize {
        match self.text[..at].chars().next_back() {
            Some(c) if ('\u{0900}'..'\u{0E00}').contains(&c) => at - c.len_utf8(),
            _ => self.before(at),
        }
    }
    fn after(&self, at: usize) -> usize {
        self.text[at..].graphemes(true).next().map_or(self.text.len(), |g| at + g.len())
    }
    fn word_before(&self, at: usize) -> usize {
        self.text[..at].unicode_word_indices().next_back().map_or(0, |(i, _)| i)
    }
    fn word_after(&self, at: usize) -> usize {
        self.text[at..].unicode_word_indices().map(|(i, w)| at + i + w.len()).next().unwrap_or(self.text.len())
    }
    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |i| i + 1)
    }
    fn line_end(&self, at: usize) -> usize {
        self.text[at..].find('\n').map_or(self.text.len(), |i| at + i)
    }

    /// Offsets in what is drawn: a password shows one dot for each character.
    fn shown_at(&self, at: usize) -> usize {
        if self.secret { self.text[..at].chars().count() * DOT.len() } else { at }
    }
    fn from_shown(&self, at: usize) -> usize {
        if self.secret { self.text.char_indices().nth(at / DOT.len()).map_or(self.text.len(), |(i, _)| i) } else { at }
    }

    fn insert(&mut self, range: Range<usize>, new: &str, cx: &mut Context<Self>) {
        let new = if self.multi { new.replace("\r\n", "\n") } else { new.replace(['\n', '\r'], " ") };
        // A run of typed letters is one step back.
        let typing = new.chars().count() == 1 && range.is_empty() && self.past.last().is_some_and(|p| self.text.len() > p.0.len()) && !new.contains(char::is_whitespace);
        if !typing {
            self.past.push((self.text.clone(), self.sel.clone()));
        }
        self.future.clear();
        self.text.replace_range(range.clone(), &new);
        self.sel = range.start + new.len()..range.start + new.len();
        self.reversed = false;
        self.marked = None;
        cx.emit(Event::Changed);
        cx.notify();
    }
    fn delete_to(&mut self, to: usize, cx: &mut Context<Self>) {
        let r = if self.sel.is_empty() { self.sel.start.min(to)..self.sel.start.max(to) } else { self.sel.clone() };
        if !r.is_empty() {
            self.insert(r, "", cx);
        }
    }
    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        let (from, to) = if back { (&mut self.past, &mut self.future) } else { (&mut self.future, &mut self.past) };
        if let Some((text, sel)) = from.pop() {
            to.push((std::mem::replace(&mut self.text, text), std::mem::replace(&mut self.sel, sel)));
            self.reversed = false;
            cx.emit(Event::Changed);
            cx.notify();
        }
    }

    fn line_height(window: &Window) -> Pixels {
        window.line_height()
    }
    /// The point of an offset, from the field's top-left.
    fn point_of(&self, at: usize, lh: Pixels) -> Option<Point<Pixels>> {
        let at = self.shown_at(at);
        let mut y = px(0.);
        for (start, line) in &self.lines {
            if at <= start + line.len() {
                let p = line.position_for_index(at - start, lh)?;
                return Some(point(p.x, y + p.y));
            }
            y += line.size(lh).height;
        }
        None
    }
    fn index_at(&self, p: Point<Pixels>, lh: Pixels) -> usize {
        let Some(b) = self.bounds else { return 0 };
        let mut p = p - b.origin;
        if p.y < px(0.) && self.multi {
            return 0;
        }
        let last = self.lines.len().saturating_sub(1);
        for (i, (start, line)) in self.lines.iter().enumerate() {
            let h = line.size(lh).height;
            if p.y < h || i == last {
                p.y = p.y.max(px(0.)).min(h - px(1.));
                let (Ok(at) | Err(at)) = line.closest_index_for_position(p, lh);
                return self.from_shown((start + at).min(self.shown_at(self.text.len())));
            }
            p.y -= h;
        }
        self.text.len()
    }
    fn vertical(&mut self, down: bool, extend: bool, window: &Window, cx: &mut Context<Self>) {
        let lh = Self::line_height(window);
        let Some((p, b)) = self.point_of(self.caret(), lh).zip(self.bounds) else { return };
        let y = p.y + if down { lh * 1.5 } else { lh * -0.5 };
        let end: Pixels = self.lines.iter().map(|(_, l)| l.size(lh).height).sum();
        let to = if y < px(0.) { 0 } else if y > end { self.text.len() } else { self.index_at(b.origin + point(p.x, y), lh) };
        self.go(to, extend, cx);
    }

    fn utf8(&self, at: usize) -> usize {
        let mut n = 0;
        for (i, ch) in self.text.char_indices() {
            if n >= at {
                return i;
            }
            n += ch.len_utf16();
        }
        self.text.len()
    }
    fn utf16(&self, at: usize) -> usize {
        self.text[..at].encode_utf16().count()
    }
    fn range8(&self, r: &Range<usize>) -> Range<usize> {
        self.utf8(r.start)..self.utf8(r.end)
    }
    fn range16(&self, r: &Range<usize>) -> Range<usize> {
        self.utf16(r.start)..self.utf16(r.end)
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(&mut self, r: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let r = self.range8(&r);
        actual.replace(self.range16(&r));
        Some(self.text[r].to_string())
    }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range16(&self.sel), reversed: self.reversed })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        self.sel = self.range8(&r);
        self.reversed = false;
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range16(r))
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }
    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| self.range8(&r)).or(self.marked.clone()).unwrap_or(self.sel.clone());
        self.insert(r, new, cx);
    }
    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, sel: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| self.range8(&r)).or(self.marked.clone()).unwrap_or(self.sel.clone());
        self.text.replace_range(r.clone(), new);
        self.marked = (!new.is_empty()).then(|| r.start..r.start + new.len());
        let base = self.utf16(r.start);
        let end = r.start + new.len();
        self.sel = sel.map_or(end..end, |s| {
            let s = self.range8(&(base + s.start..base + s.end));
            s.start.min(end)..s.end.min(end)
        });
        cx.emit(Event::Changed);
        cx.notify();
    }
    fn bounds_for_range(&mut self, r: Range<usize>, b: Bounds<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let lh = Self::line_height(window);
        let p = self.point_of(self.utf8(r.start), lh)?;
        Some(Bounds::new(b.origin + p, size(px(1.), lh)))
    }
    fn character_index_for_point(&mut self, p: Point<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let at = self.index_at(p, Self::line_height(window));
        Some(self.utf16(at))
    }
}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lh = Self::line_height(window);
        let this = cx.entity();
        // Its lines and the caret's place, for a screen reader to follow the typing.
        let words = (window.is_a11y_active() && !self.secret).then(|| (self.text.clone(), if self.reversed { (self.sel.end, self.sel.start) } else { (self.sel.start, self.sel.end) }));
        div()
            .id(("field", cx.entity_id()))
            .role(if self.secret { Role::PasswordInput } else if self.multi { Role::MultilineTextInput } else { Role::TextInput })
            .aria_label(self.name.clone())
            .a11y_synthetic_children(move |b| if let Some((text, sel)) = words { spoken(b, &text, sel) })
            .key_context("Field")
            .track_focus(&self.focus)
            .w_full()
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(|f, _: &Backspace, _, cx| { let to = f.rubbed(f.caret()); f.delete_to(to, cx) }))
            .on_action(cx.listener(|f, _: &Delete, _, cx| { let to = f.after(f.caret()); f.delete_to(to, cx) }))
            .on_action(cx.listener(|f, _: &DeleteWord, _, cx| { let to = f.word_before(f.caret()); f.delete_to(to, cx) }))
            .on_action(cx.listener(|f, _: &Left, _, cx| { let to = if f.sel.is_empty() { f.before(f.caret()) } else { f.sel.start }; f.go(to, false, cx) }))
            .on_action(cx.listener(|f, _: &Right, _, cx| { let to = if f.sel.is_empty() { f.after(f.caret()) } else { f.sel.end }; f.go(to, false, cx) }))
            .on_action(cx.listener(|f, _: &Up, w, cx| f.vertical(false, false, w, cx)))
            .on_action(cx.listener(|f, _: &Down, w, cx| f.vertical(true, false, w, cx)))
            .on_action(cx.listener(|f, _: &SelectUp, w, cx| f.vertical(false, true, w, cx)))
            .on_action(cx.listener(|f, _: &SelectDown, w, cx| f.vertical(true, true, w, cx)))
            .on_action(cx.listener(|f, _: &WordLeft, _, cx| { let to = f.word_before(f.caret()); f.go(to, false, cx) }))
            .on_action(cx.listener(|f, _: &WordRight, _, cx| { let to = f.word_after(f.caret()); f.go(to, false, cx) }))
            .on_action(cx.listener(|f, _: &SelectLeft, _, cx| { let to = f.before(f.caret()); f.go(to, true, cx) }))
            .on_action(cx.listener(|f, _: &SelectRight, _, cx| { let to = f.after(f.caret()); f.go(to, true, cx) }))
            .on_action(cx.listener(|f, _: &SelectWordLeft, _, cx| { let to = f.word_before(f.caret()); f.go(to, true, cx) }))
            .on_action(cx.listener(|f, _: &SelectWordRight, _, cx| { let to = f.word_after(f.caret()); f.go(to, true, cx) }))
            .on_action(cx.listener(|f, _: &SelectAll, _, cx| { f.sel = 0..f.text.len(); f.reversed = false; cx.notify() }))
            .on_action(cx.listener(|f, _: &Home, _, cx| { let to = f.line_start(f.caret()); f.go(to, false, cx) }))
            .on_action(cx.listener(|f, _: &End, _, cx| { let to = f.line_end(f.caret()); f.go(to, false, cx) }))
            .on_action(cx.listener(|f, _: &SelectHome, _, cx| { let to = f.line_start(f.caret()); f.go(to, true, cx) }))
            .on_action(cx.listener(|f, _: &SelectEnd, _, cx| { let to = f.line_end(f.caret()); f.go(to, true, cx) }))
            .on_action(cx.listener(|f, _: &Undo, _, cx| f.step(true, cx)))
            .on_action(cx.listener(|f, _: &Redo, _, cx| f.step(false, cx)))
            .on_action(cx.listener(|f, _: &Enter, _, cx| if f.multi { let s = f.sel.clone(); f.insert(s, "\n", cx) } else { cx.emit(Event::Submit { back: false }) }))
            .on_action(cx.listener(|f, _: &NewLine, _, cx| if f.multi { let s = f.sel.clone(); f.insert(s, "\n", cx) } else { cx.emit(Event::Submit { back: true }) }))
            .on_action(cx.listener(|f, _: &Paste, _, cx| if let Some(t) = cx.read_from_clipboard().and_then(|i| i.text()) { let s = f.sel.clone(); f.insert(s, &t, cx) }))
            .on_action(cx.listener(|f, _: &Copy, _, cx| if !f.sel.is_empty() && !f.secret { cx.write_to_clipboard(ClipboardItem::new_string(f.selected().into())) }))
            .on_action(cx.listener(|f, _: &Cut, _, cx| if !f.sel.is_empty() && !f.secret { cx.write_to_clipboard(ClipboardItem::new_string(f.selected().into())); let s = f.sel.clone(); f.insert(s, "", cx) }))
            .on_mouse_down(MouseButton::Left, cx.listener(|f, e: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                w.focus(&f.focus, cx);
                let at = f.index_at(e.position, Self::line_height(w));
                match e.click_count {
                    2 => { let (a, b) = (f.word_before(f.after(at)), f.word_after(at)); f.sel = a.min(b)..b; cx.notify() }
                    3.. => { f.sel = f.line_start(at)..f.line_end(at); cx.notify() }
                    _ => { f.dragging = true; f.go(at, e.modifiers.shift, cx) }
                }
            }))
            .on_mouse_move(cx.listener(|f, e: &MouseMoveEvent, w, cx| if f.dragging && e.dragging() { let at = f.index_at(e.position, Self::line_height(w)); f.go(at, true, cx) }))
            .on_mouse_up(MouseButton::Left, cx.listener(|f, _, _, _| f.dragging = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|f, _, _, _| f.dragging = false))
            .child(FieldText { field: this, min_h: lh })
    }
}

/// `text` as lines under a field's node, with what is selected from `sel.0` to `sel.1`.
fn spoken(b: &mut A11ySubtreeBuilder, text: &str, sel: (usize, usize)) {
    let (mut at, mut place) = (0, [None; 2]);
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    if lines.last().is_none_or(|l| l.ends_with('\n')) {
        lines.push("");
    }
    for (i, line) in lines.iter().enumerate() {
        let id = b.synthetic_node_id(i);
        let mut run = accesskit::Node::new(Role::TextRun);
        run.set_value(*line);
        run.set_character_lengths(line.chars().map(|c| c.len_utf8() as u8).collect::<Vec<_>>());
        b.push_child(id, run);
        for (p, s) in place.iter_mut().zip([sel.0, sel.1]) {
            // A place at a line's end belongs to the next line, except at the very end.
            if s >= at && (s < at + line.len() || i + 1 == lines.len()) && p.is_none() {
                *p = Some(accesskit::TextPosition { node: id, character_index: line[..s - at].chars().count() });
            }
        }
        at += line.len();
    }
    if let [Some(anchor), Some(focus)] = place {
        b.parent_node().set_text_selection(accesskit::TextSelection { anchor, focus });
    }
    b.parent_node().set_value(text);
}

/// Lays the text out at the width it's given and grows as tall as it needs.
struct FieldText {
    field: Entity<Field>,
    min_h: Pixels,
}

impl FieldText {
    fn shape(f: &Field, width: Option<Pixels>, window: &mut Window, cx: &App) -> Vec<(usize, WrappedLine)> {
        let c = colors(cx);
        let style = window.text_style();
        let empty = f.text.is_empty();
        let shown: SharedString = if empty { f.hint.clone() } else if f.secret { DOT.repeat(f.text.chars().count()).into() } else { f.text.clone().into() };
        let color = if empty { c.faint } else { f.color.unwrap_or(style.color) };
        let run = |len, underline| TextRun { len, font: style.font(), color, background_color: None, underline, strikethrough: None };
        let runs = match f.marked.as_ref().filter(|_| !empty && !f.secret) {
            Some(m) => {
                let line = UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false };
                [run(m.start, None), run(m.len(), Some(line)), run(shown.len() - m.end, None)].into_iter().filter(|r| r.len > 0).collect()
            }
            None => vec![run(shown.len(), None)],
        };
        let fs = f.size.unwrap_or_else(|| style.font_size.to_pixels(window.rem_size()));
        let wrap = if f.multi { width } else { None };
        let lines = window.text_system().shape_text(shown, fs, &runs, wrap, None).unwrap_or_default();
        let mut at = 0;
        lines
            .into_iter()
            .map(|l| {
                let start = at;
                at += l.len() + 1;
                (start, l)
            })
            .collect()
    }
}

impl Element for FieldText {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.min_size.height = self.min_h.into();
        let (field, lh) = (self.field.clone(), self.min_h);
        let id = window.request_measured_layout(style, move |known, space, window, cx| {
            let w = known.width.or(match space.width {
                AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let lines = Self::shape(field.read(cx), w, window, cx);
            size(w.unwrap_or_default(), lines.iter().map(|(_, l)| l.size(lh).height).sum::<Pixels>().max(lh))
        });
        (id, ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let lines = Self::shape(self.field.read(cx), Some(b.size.width), window, cx);
        self.field.update(cx, |f, _| {
            f.lines = lines;
            f.bounds = Some(b);
        });
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let c = colors(cx);
        let lh = self.min_h;
        let focus = self.field.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(b, self.field.clone()), cx);
        let f = self.field.read(cx);
        let focused = focus.is_focused(window);
        let empty = f.text.is_empty();
        let caret = f.point_of(f.caret(), lh);
        // A line longer than the field slides so that its caret shows.
        let slide = if f.multi { px(0.) } else { caret.map_or(px(0.), |p| (p.x - b.size.width + px(2.)).max(px(0.))) };
        let at = b.origin - point(slide, px(0.));
        let mut quads = vec![];
        if focused && !empty && !f.sel.is_empty()
            && let (Some(s), Some(e)) = (f.point_of(f.sel.start, lh), f.point_of(f.sel.end, lh))
        {
            let right = b.size.width + slide;
            let mut y = s.y;
            while y <= e.y {
                let (x0, x1) = (if y == s.y { s.x } else { px(0.) }, if y == e.y { e.x } else { right });
                quads.push(fill(Bounds::from_corners(at + point(x0, y), at + point(x1, y + lh)), c.brand.opacity(0.3)));
                y += lh;
            }
        }
        let sel_empty = f.sel.is_empty();
        // Taken for painting and put back below: a shaped line can't be copied.
        let lines = self.field.update(cx, |f, _| std::mem::take(&mut f.lines));
        window.with_content_mask(Some(ContentMask { bounds: b.extend(Edges { right: px(2.), ..Default::default() }) }), |window| {
            quads.into_iter().for_each(|q| window.paint_quad(q));
            let mut y = px(0.);
            for (_, l) in &lines {
                let _ = l.paint(at + point(px(0.), y), lh, TextAlign::Left, None, window, cx);
                y += l.size(lh).height;
            }
            if focused && sel_empty {
                let p = if empty { point(px(0.), px(0.)) } else { caret.unwrap_or_default() };
                window.paint_quad(fill(Bounds::new(at + p, size(px(1.5), lh)), c.brand));
            }
        });
        self.field.update(cx, |f, _| f.lines = lines);
    }
}
