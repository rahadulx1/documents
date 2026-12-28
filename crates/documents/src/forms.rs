//! Forms in the window: filling fields in on the page, making and changing them, their data.

use crate::app::Main;
use crate::commands::{Cmd, Tool};
use crate::dialog::{Dialog, Said, Value as Answer};
use crate::edit::Part;
use crate::field::{Event, Field};
use crate::theme::{Colors, icon};
use documents_core::content::FieldPart;
use documents_core::core::{Error, ErrorKind, Point as PagePoint};
use documents_core::forms::{choices, free_name, text_of};
use documents_core::ops::edit::Op;
use documents_core::ops::edit::form_author::{FieldKindSpec, FieldPatch, FieldSpec, LookPatch, RadioOption, TabOrder, WidgetLook};
use documents_core::ops::edit::forms::{FormField, Kind, Value, tab_order};
use documents_core::{Changed, Session};
use gpui::{prelude::*, *};
use std::sync::Arc;

/// The kinds of field that can be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewField {
    Text,
    Check,
    Radio,
    Combo,
    List,
    Signature,
}

/// What a tab knows of its document's form.
#[derive(Default)]
pub struct Form {
    pub fields: Option<Arc<Vec<FormField>>>,
    /// The revision they were asked for.
    asked: Option<u64>,
    /// The box the keyboard is at: a field's place in the list and one of its boxes.
    pub at: Option<(usize, usize)>,
}

/// A field being filled in on the page.
pub struct Filling {
    pub field: FormField,
    pub widget: usize,
    /// Where words are typed; none for a list that only offers its own.
    typed: Option<Entity<Field>>,
    was: String,
    picked: Vec<String>,
    /// The choice the arrow keys are at.
    on: usize,
    focus: FocusHandle,
    _sub: Option<Subscription>,
}

fn fillable(f: &FormField, w: usize) -> bool {
    f.accepts_input(&f.widgets[w])
}
fn empty(f: &FormField) -> bool {
    matches!(&f.value, Value::On(None)) || text_of(&f.value).is_empty()
}
/// The size its text is set in, as its box allows when the field leaves that open.
fn size_of(f: &FormField, h: f64) -> f64 {
    let said = f.default_appearance.as_deref().and_then(|a| {
        let w: Vec<&str> = a.split_whitespace().collect();
        w.iter().position(|t| *t == "Tf").and_then(|i| w.get(i.checked_sub(1)?)?.parse::<f64>().ok())
    });
    said.filter(|s| *s > 0.5).unwrap_or(if matches!(f.kind, Kind::Text { multiline: true, .. }) { 12.0 } else { (h * 0.7).clamp(4.0, 12.0) })
}

impl Main {
    /// Read the form once pages with fields are on screen or one is to be drawn, and again after each change.
    pub fn read_form(&mut self, pages: std::ops::Range<usize>) {
        let (post, wanted) = (self.post.clone(), matches!(self.tool, Tool::Form | Tool::NewField(_)));
        let Some(t) = self.tab_mut().filter(|t| t.busy.is_none()) else { return };
        let Some(revision) = t.snap.as_ref().map(|s| s.revision) else { return };
        if t.form.asked == Some(revision) || !(wanted || pages.into_iter().any(|p| t.facts.get(&p).is_some_and(|f| f.fields))) {
            return;
        }
        t.form.asked = Some(revision);
        let id = t.id;
        t.handle.send(move |s| {
            let got = crate::app::guarded(|| s.fields()).unwrap_or_default();
            let _ = post.try_send(Box::new(move |m, _, cx| {
                if let Some(t) = m.by_id(id).filter(|t| t.form.asked == Some(revision)) {
                    let same = t.form.fields.as_ref().is_some_and(|f| f.len() == got.len());
                    t.form.at = t.form.at.filter(|_| same);
                    t.form.fields = Some(Arc::new(got));
                    cx.notify();
                }
            }));
        });
    }

    fn fields(&self) -> Option<Arc<Vec<FormField>>> {
        self.tab()?.form.fields.clone()
    }
    /// The field box under a point.
    pub fn field_at(&self, page: usize, p: PagePoint) -> Option<(usize, usize)> {
        let (x, y) = (p.x as f64, p.y as f64);
        let all = self.fields()?;
        let hit = |w: &documents_core::ops::edit::forms::Widget| w.page == Some(page) && w.is_visible() && x >= w.rect[0] && x <= w.rect[2] && y >= w.rect[1] && y <= w.rect[3];
        all.iter().enumerate().rev().find_map(|(i, f)| f.widgets.iter().rposition(hit).map(|w| (i, w)))
    }

    /// A click on a field. False when there is none there.
    pub fn field_down(&mut self, page: usize, p: PagePoint, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((i, w)) = self.field_at(page, p) else {
            if let Some(t) = self.tab_mut() { t.form.at = None }
            return false;
        };
        let Some(all) = self.fields() else { return false };
        // Words on a page under a locked field can still be selected.
        if !fillable(&all[i], w) && !matches!(all[i].kind, Kind::PushButton | Kind::Signature) {
            return false;
        }
        if let Some(t) = self.tab_mut() { t.form.at = Some((i, w)) }
        self.use_field(window, cx);
        true
    }

    /// Fill in the field the keyboard is at: type in it, tick it, or show its choices.
    pub fn use_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((all, (i, w))) = self.fields().zip(self.tab().and_then(|t| t.form.at)) else { return false };
        let Some(f) = all.get(i).cloned().filter(|f| w < f.widgets.len()) else { return false };
        cx.notify();
        match &f.kind {
            Kind::Signature if f.widgets[w].signed => {
                self.run(Cmd::CheckSignatures, window, cx);
                return true;
            }
            Kind::Signature if f.widgets[w].signable => {
                self.sign_field(f.name.clone(), window, cx);
                return true;
            }
            Kind::PushButton => {
                self.say("Documents doesn't run what a form's buttons do.", false, cx);
                return true;
            }
            _ => {}
        }
        if !fillable(&f, w) || !self.may(Cmd::UseField, window, cx) {
            return true;
        }
        match &f.kind {
            Kind::Check | Kind::Radio => {
                let on = f.widgets[w].on.clone();
                let now = f.kind == Kind::Check && f.value == Value::On(on.clone());
                self.fill_in(&f, Value::On(if now { None } else { on }), cx);
            }
            Kind::Text { multiline, password, .. } => {
                let (multi, secret) = (*multiline, *password);
                self.type_in_field(f, w, multi, secret, window, cx);
            }
            Kind::Combo { editable } => {
                let picked = match &f.value { Value::Choice(v) => v.clone(), v => vec![text_of(v)] };
                if *editable {
                    self.type_in_field(f, w, false, false, window, cx);
                } else {
                    self.choose_in_field(f, w, picked, window, cx);
                }
            }
            Kind::List { .. } => {
                let picked = match &f.value { Value::Choice(v) => v.clone(), v => vec![text_of(v)] };
                self.choose_in_field(f, w, picked, window, cx);
            }
            _ => return false,
        }
        true
    }

    fn type_in_field(&mut self, f: FormField, widget: usize, multi: bool, secret: bool, window: &mut Window, cx: &mut Context<Self>) {
        let was = text_of(&f.value);
        // A choice is stored by its value but read by its words.
        let was = f.options.iter().find(|o| o.0 == was).map_or(was, |o| o.1.clone());
        let e = cx.new(|cx| {
            let mut e = Field::new(cx, "").named(f.label.clone().unwrap_or_else(|| f.name.clone()));
            if multi { e = e.multi() }
            if secret { e = e.secret() }
            e.set(was.clone(), cx);
            e
        });
        let sub = cx.subscribe_in(&e, window, |m, _, e: &Event, w, cx| if matches!(e, Event::Submit { .. }) { m.keep_filling(w, cx) });
        let focus = e.read(cx).focus.clone();
        window.focus(&focus, cx);
        self.filling = Some(Filling { field: f, widget, typed: Some(e), was, picked: vec![], on: usize::MAX, focus, _sub: Some(sub) });
    }
    fn choose_in_field(&mut self, f: FormField, widget: usize, picked: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let on = f.options.iter().position(|o| picked.contains(&o.0)).unwrap_or(0);
        self.filling = Some(Filling { field: f, widget, typed: None, was: String::new(), picked, on, focus, _sub: None });
    }

    /// Put what was typed in the field.
    pub fn keep_filling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(k) = self.filling.take() else { return };
        window.focus(&self.focus, cx);
        cx.notify();
        let Some(typed) = &k.typed else {
            let was = match &k.field.value { Value::Choice(v) => v.clone(), v => vec![text_of(v)] };
            if matches!(k.field.kind, Kind::List { multi: true }) && was != k.picked {
                self.fill_in(&k.field, Value::Choice(k.picked), cx);
            }
            return;
        };
        let mut text = typed.read(cx).text().to_string();
        if text == k.was {
            return;
        }
        if let Some(n) = k.field.max_len.filter(|n| *n > 0 && text.chars().count() > *n) {
            text = text.chars().take(n).collect();
            self.say(format!("This field holds {n} characters: the rest was left out."), true, cx);
        }
        let v = match k.field.options.iter().find(|o| o.1 == text) {
            Some(o) => Value::Choice(vec![o.0.clone()]),
            None => Value::Text(text),
        };
        self.fill_in(&k.field, v, cx);
    }

    fn fill_in(&mut self, f: &FormField, v: Value, cx: &mut Context<Self>) {
        let Some(all) = self.fields() else { return };
        // A calculation may change fields on other pages.
        let sums = all.iter().any(|f| f.actions.iter().any(|a| a.0 == "C" || a.0 == "calculate"));
        let mut pages: Vec<usize> = if sums { all.iter().flat_map(|f| &f.widgets).filter_map(|w| w.page).collect() } else { f.widgets.iter().filter_map(|w| w.page).collect() };
        pages.sort_unstable();
        pages.dedup();
        if let Some(s) = self.tab_mut().and_then(|t| t.snap.as_mut()) {
            // So that Save and Close, sent right after, know there is something to keep.
            s.modified = true;
        }
        let (name, post) = (f.name.clone(), self.post.clone());
        self.edit(Changed::Pages(pages), move |s| {
            if let Some(note) = s.fill(&[(name, v)])?.note {
                let _ = post.try_send(Box::new(move |m, _, cx| m.say(note, true, cx)));
            }
            Ok(())
        }, cx);
    }

    /// Go to the next field, or the one before, starting to type if it takes words.
    pub fn next_field(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_filling(window, cx);
        let all = self.fields().unwrap_or_default();
        let order = tab_order(&all);
        if order.is_empty() {
            return if back { window.focus_prev(cx) } else { window.focus_next(cx) };
        }
        let here = self.tab().map_or(0, |t| t.page());
        let now = self.tab().and_then(|t| t.form.at).and_then(|(i, _)| order.iter().position(|o| o.0 == i));
        let to = match now {
            Some(n) if back => (n + order.len() - 1) % order.len(),
            Some(n) => (n + 1) % order.len(),
            None => order.iter().position(|(i, w)| all[*i].widgets[*w].page >= Some(here)).unwrap_or(0),
        };
        let (i, w) = order[to];
        let b = &all[i].widgets[w];
        if let Some(t) = self.tab_mut() { t.form.at = Some((i, w)) }
        if let Some(p) = b.page { self.reveal(p, b.rect, cx) }
        if matches!(all[i].kind, Kind::Text { .. }) { self.use_field(window, cx); }
        cx.notify();
    }

    /// Space on the field the keyboard is at. False when it is at none.
    pub fn press_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((all, (i, w))) = self.fields().zip(self.tab().and_then(|t| t.form.at)) else { return false };
        // Each press goes on to the group's next button: Tab stops at the group only once.
        if let Some(f) = all.get(i).filter(|f| f.kind == Kind::Radio && f.widgets.len() > 1) {
            let on = f.widgets.iter().position(|b| b.on.is_some() && f.value == Value::On(b.on.clone()));
            let next = on.map_or(w, |n| (n + 1) % f.widgets.len());
            if let Some(t) = self.tab_mut() { t.form.at = Some((i, next)) }
        }
        self.use_field(window, cx)
    }

    /// The tint over fields, and the ring around the one the keyboard is at.
    pub fn paint_fields(&self, page: usize, place: &dyn Fn([f64; 4]) -> Bounds<Pixels>, c: Colors, window: &mut Window) {
        let Some(t) = self.tab() else { return };
        let Some(all) = &t.form.fields else { return };
        for (i, f) in all.iter().enumerate() {
            for (n, w) in f.widgets.iter().enumerate().filter(|(_, w)| w.page == Some(page) && w.is_visible()) {
                if self.settings.highlight_fields && fillable(f, n) && !w.signed {
                    window.paint_quad(fill(place(w.rect), c.brand.opacity(0.13)));
                    if f.required && empty(f) {
                        window.paint_quad(outline(place(w.rect), c.danger, BorderStyle::Solid));
                    }
                }
                if t.form.at == Some((i, n)) {
                    window.paint_quad(outline(place(w.rect).dilate(px(2.)), c.brand, BorderStyle::Solid).border_widths(px(2.)));
                }
            }
        }
    }

    pub fn filling_view(&self, c: Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (k, t) = (self.filling.as_ref()?, self.tab()?);
        let v = self.view_size();
        let b = &k.field.widgets[k.widget];
        let page = t.layout.place(b.page?, t.zoom, t.wide(v.0));
        let z = t.zoom;
        let (x, y, w, h) = (page.x + b.rect[0] * z - t.x, page.y + b.rect[1] * z - t.y, (b.rect[2] - b.rect[0]) * z, (b.rect[3] - b.rect[1]) * z);
        let offers = !k.field.options.is_empty();
        let several = matches!(k.field.kind, Kind::List { multi: true });
        let typed = k.typed.as_ref().map(|e| {
            let size = size_of(&k.field, b.rect[3] - b.rect[1]) * z;
            let paper = if self.settings.dark_pages { rgb(0x1E1E1E).into() } else { Hsla::white() };
            let ink = if self.settings.dark_pages { c.text } else { Hsla::black() };
            e.update(cx, |f, _| {
                f.size = Some(px(size as f32));
                f.color = Some(ink);
            });
            let multi = matches!(k.field.kind, Kind::Text { multiline: true, .. });
            div().id("filling").occlude().absolute().left(px(x as f32)).top(px(y as f32)).w(px(w.max(30.0) as f32)).min_h(px(h as f32)).px(px(2.)).overflow_hidden()
                .flex().when(!multi, |d| d.items_center()).bg(paper).border_1().border_color(c.brand).cursor(CursorStyle::IBeam)
                .line_height(px((size * 1.2) as f32)).text_size(px(size as f32)).text_color(ink).child(div().w_full().child(e.clone()))
        });
        let list = offers.then(|| {
            // Above the field when there's no room below it.
            let tall = (k.field.options.len() as f64 * 26.0 + if several { 44.0 } else { 10.0 }).min(260.0);
            let top = if y + h + tall > v.1 && y > tall { y - tall - 2.0 } else { y + h + 2.0 };
            let rows = k.field.options.iter().enumerate().map(|(i, (value, shown))| {
                let on = k.picked.contains(value);
                let value = value.clone();
                div().id(("option", i)).role(Role::ListBoxOption).aria_label(shown.clone()).aria_selected(on).aria_position_in_set(i + 1).when(i == k.on, |d| d.aria_active_descendant()).flex().items_center().gap_2().h(px(26.)).flex_none().px_2().rounded_sm().cursor_pointer()
                    .bg(if i == k.on { c.brand_soft } else { c.surface }).hover(|s| s.bg(c.hover))
                    .child(div().w(px(14.)).when(on, |d| d.child(icon("checkmark_16", 14., c.brand)))).child(shown.clone())
                    .on_click(cx.listener(move |m, _, w, cx| m.pick_option(value.clone(), w, cx)))
            }).collect::<Vec<_>>();
            div().id("options").role(Role::ListBox).aria_label(k.field.label.clone().unwrap_or_else(|| k.field.name.clone())).occlude().absolute().left(px(x as f32)).top(px(top as f32)).min_w(px(w.max(140.0) as f32)).max_h(px(260.)).p_1().rounded_md().bg(c.surface).border_1().border_color(c.line).shadow_lg()
                .track_focus(&k.focus).key_context("Options").flex().flex_col()
                .on_key_down(cx.listener(|m, e: &KeyDownEvent, w, cx| m.option_key(&e.keystroke.key, w, cx)))
                .child(div().id("option-rows").flex_1().min_h_0().overflow_y_scroll().children(rows))
                .when(several, |d| d.child(div().id("options-done").role(Role::Button).aria_label("Done").mt_1().py_1().text_center().rounded_md().bg(c.brand).text_color(c.on_brand).cursor_pointer().child("Done").on_click(cx.listener(|m, _, w, cx| m.keep_filling(w, cx)))))
        });
        Some(div().absolute().inset_0().children(typed).children(list).into_any_element())
    }

    fn pick_option(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(k) = self.filling.as_mut() else { return };
        if matches!(k.field.kind, Kind::List { multi: true }) {
            if k.picked.contains(&value) { k.picked.retain(|p| *p != value) } else { k.picked.push(value) }
            // In the list's own order, whichever was clicked first.
            let order: Vec<&String> = k.field.options.iter().map(|o| &o.0).collect();
            k.picked.sort_by_key(|p| order.iter().position(|o| *o == p));
            return cx.notify();
        }
        let k = self.filling.take().expect("just seen");
        window.focus(&self.focus, cx);
        if !k.picked.contains(&value) {
            self.fill_in(&k.field, Value::Choice(vec![value]), cx);
        }
        cx.notify();
    }
    fn option_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(k) = self.filling.as_mut().filter(|k| k.typed.is_none()) else { return };
        let last = k.field.options.len().saturating_sub(1);
        match key {
            "down" => k.on = (k.on + 1).min(last),
            "up" => k.on = k.on.min(last).saturating_sub(1),
            "home" => k.on = 0,
            "end" => k.on = last,
            "enter" | "space" => {
                let (several, value) = (matches!(k.field.kind, Kind::List { multi: true }), k.field.options.get(k.on).map(|o| o.0.clone()));
                if several && key == "enter" { return self.keep_filling(window, cx) }
                if let Some(v) = value { return self.pick_option(v, window, cx) }
            }
            _ => return,
        }
        cx.notify();
    }

    // ---- Making and changing fields ----

    fn held_fields(&self) -> Vec<FieldPart> {
        let Some(c) = self.tab().map(|t| &t.content) else { return vec![] };
        let Some((page, held)) = &c.held else { return vec![] };
        let Some(parts) = c.parts.get(page) else { return vec![] };
        held.iter().filter_map(|h| if let Part::Field(i) = h { parts.fields.get(*i).cloned() } else { None }).collect()
    }

    /// Ask about a field: a new one in the box drawn, or the one held.
    pub fn ask_field(&mut self, new: Option<(NewField, usize, [f64; 4])>, window: &mut Window, cx: &mut Context<Self>) {
        let old = if new.is_none() { self.held_fields().into_iter().next() } else { None };
        if new.is_none() && old.is_none() {
            return self.say("Choose a field first: click it with Edit fields", false, cx);
        }
        let names: Vec<String> = self.fields().map_or(vec![], |f| f.iter().map(|f| f.name.clone()).collect());
        let f = old.as_ref().map(|o| &o.field);
        let kind = new.map(|n| n.0).or_else(|| Some(match f?.kind {
            Kind::Text { .. } => NewField::Text,
            Kind::Check => NewField::Check,
            Kind::Radio => NewField::Radio,
            Kind::Combo { .. } => NewField::Combo,
            Kind::List { .. } => NewField::List,
            _ => NewField::Signature,
        })).expect("one of them");
        let base = match kind { NewField::Text => "Text", NewField::Check => "Check box", NewField::Radio => "Choice", NewField::Combo => "Drop-down", NewField::List => "List", NewField::Signature => "Signature" };
        let name = f.map_or_else(|| free_name(base, &names), |f| f.name.clone());
        // Only the last part of a name can be changed: the rest is the group it is in.
        let (group, own) = name.rsplit_once('.').map_or((String::new(), name.clone()), |(g, o)| (format!("{g}."), o.to_string()));
        let listed = matches!(kind, NewField::Combo | NewField::List) || kind == NewField::Radio && new.is_some();
        let options = f.map_or("First\nSecond\nThird".to_string(), |f| f.options.iter().map(|(v, s)| if v == s { s.clone() } else { format!("{s} = {v}") }).collect::<Vec<_>>().join("\n"));
        let size = f.map_or(if matches!(kind, NewField::Check | NewField::Radio) { 0.0 } else { 11.0 }, |f| size_of(f, 1000.0));
        let (was_name, was_label, was_options, was_size) = (name.clone(), f.and_then(|f| f.label.clone()).unwrap_or_default(), options.clone(), size);
        let old_name = f.map(|f| f.name.clone());
        let mut d = Dialog::new(if new.is_some() { "New field" } else { "Field" }, &["OK", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let own = v[0].text().trim();
            if own.is_empty() || own.contains('.') {
                return Said::Wrong("A field needs a name, without a full stop in it.".into());
            }
            let name = format!("{group}{own}");
            // As they are now: the form may have been read since this was asked.
            let Some(fields) = m.fields() else {
                return Said::Wrong("The document's other fields are still being read. Try again in a moment.".into());
            };
            if (new.is_some() || name != was_name) && fields.iter().any(|f| f.name == name) {
                return Said::Wrong(format!("There is already a field called {name}."));
            }
            let label = v[1].text().trim().to_string();
            let (required, read_only) = (v[2].yes(), v[3].yes());
            let mut rest = v[4..].iter();
            let list = if listed { choices(rest.next().map_or("", Answer::text)) } else { vec![] };
            if listed && list.is_empty() {
                return Said::Wrong("Type at least one choice.".into());
            }
            let text = matches!(kind, NewField::Text | NewField::Combo | NewField::List);
            let size = if text { match rest.next().map_or("", Answer::text).trim().replace(',', ".").parse::<f64>() {
                Ok(s) if s == 0.0 || (2.0..=200.0).contains(&s) => s,
                _ => return Said::Wrong("The text size is from 2 to 200, or 0 to fit the box.".into()),
            } } else { was_size };
            let most = if kind == NewField::Text {
                let t = rest.next().map_or("", Answer::text).trim().to_string();
                match t.parse::<usize>() {
                    Ok(n) if n > 0 => Some(n),
                    _ if t.is_empty() => None,
                    _ => return Said::Wrong("The most characters is a whole number, or nothing for no limit.".into()),
                }
            } else { None };
            let Some((_, page, rect)) = new else {
                let patch = FieldPatch {
                    rename: (name != was_name).then(|| name.rsplit('.').next().unwrap_or(&name).to_string()), label: (label != was_label).then_some(label), rect: None,
                    read_only: Some(read_only), required: Some(required), no_export: None, hidden: None,
                    options: (listed && rest_changed(&list, &was_options)).then_some(list), max_len: most,
                    look: (text && (size - was_size).abs() > 0.01).then(|| LookPatch { border_color: None, background: None, border_width: None, text_color: None, font_size: Some(size), align: None, rotate: None, font: None }), image: None,
                };
                let old = old_name.clone().unwrap_or_default();
                m.on_fields(move |s| s.apply(Op::EditField { name: old, patch }).map(drop), cx);
                return Said::Close;
            };
            let style = v.last().is_some_and(|l| kind != NewField::Text && matches!(l, Answer::Choice(1)));
            let several = v.last().is_some_and(|l| kind == NewField::Text && matches!(l, Answer::Choice(1)));
            let kind = match kind {
                NewField::Text => FieldKindSpec::Text { multiline: several, password: false, comb: false, max_len: most, default: None },
                NewField::Check => FieldKindSpec::Check { on_state: "Yes".into(), checked: false, style: Default::default() },
                NewField::Radio => FieldKindSpec::Radio { options: stacked(page, rect, &list), selected: None },
                NewField::Combo => FieldKindSpec::Combo { options: list, editable: style, selected: None },
                NewField::List => FieldKindSpec::List { options: list, multi: style, selected: vec![], top_index: 0 },
                NewField::Signature => FieldKindSpec::Signature,
            };
            let look = WidgetLook { font_size: size, ..Default::default() };
            let spec = FieldSpec { name, label: (!label.is_empty()).then_some(label), page, rect, kind, read_only, required, hidden: false, no_export: false, look };
            m.tool = Tool::Form;
            m.change_parts(page, vec![(Part::Field(0), rect)], move |s| s.apply(Op::AddFields { specs: vec![spec] }).map(drop), cx);
            Said::Close
        }, cx)
        .text("Name", &own, cx).text("Label, read out to people who can't see the page", &f.and_then(|f| f.label.clone()).unwrap_or_default(), cx)
        .check("Must be filled in", f.is_some_and(|f| f.required)).check("Can't be changed", f.is_some_and(|f| f.read_only));
        if listed {
            d = d.lines("Choices, one on each line (shown = value sets them apart)", &options, cx);
        }
        if matches!(kind, NewField::Text | NewField::Combo | NewField::List) {
            d = d.text("Text size (0 fits the box)", &format!("{size}"), cx);
        }
        if kind == NewField::Text {
            d = d.text("Most characters (nothing for no limit)", &f.and_then(|f| f.max_len).map_or(String::new(), |n| n.to_string()), cx);
        }
        if new.is_some() {
            d = match kind {
                NewField::Text => d.choice("Holds", &["One line", "Several lines"], usize::from(new.is_some_and(|n| n.2[3] - n.2[1] > 36.0))),
                NewField::Combo => d.choice("People can", &["Only choose", "Also type their own"], 0),
                NewField::List => d.choice("People can choose", &["One", "Several"], 0),
                _ => d,
            };
        }
        self.show(d, window, cx);
    }

    /// Change the fields held, holding them again after.
    fn on_fields(&mut self, f: impl FnOnce(&mut Session) -> documents_core::core::Result<()> + Send + 'static, cx: &mut Context<Self>) {
        let Some(page) = self.tab().and_then(|t| t.content.held.as_ref()).map(|h| h.0) else { return };
        let hold = self.held_fields().iter().map(|p| (Part::Field(0), p.rect)).collect();
        self.change_parts(page, hold, f, cx);
    }

    /// Commands about forms. False when `c` isn't one.
    pub fn form_command(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(t) = self.tab() else { return false };
        let (page, count) = (t.page(), t.layout.pages());
        let base = t.name.trim_end_matches(".pdf").to_string();
        match c {
            Cmd::HighlightFields => {
                self.settings.highlight_fields = !self.settings.highlight_fields;
                self.settings.save();
            }
            Cmd::ClearForm => self.edit(Changed::All, |s| s.reset_form(), cx),
            Cmd::FlattenForm => {
                let post = self.post.clone();
                self.edit(Changed::All, move |s| {
                    if s.fields()?.is_empty() {
                        return Err(Error::new(ErrorKind::Unsupported, "this document has no form fields"));
                    }
                    s.apply(Op::FlattenForm { pages: None })?;
                    let _ = post.try_send(Box::new(|m, _, cx| m.say("The fields are now part of the pages and can't be filled in. Undo brings them back.", false, cx)));
                    Ok(())
                }, cx);
            }
            Cmd::ExportForm => {
                let d = Dialog::new("Export form data", &["Export", "Cancel"], move |m, b, v, w, cx| {
                    if b == 0 {
                        let table = v[0].pick() == 1;
                        m.ask_where(format!("{base}.{}", if table { "csv" } else { "xfdf" }), w, cx, move |m, to, _, cx| m.work("Exporting", move |s| {
                            let data = if table { s.form_csv()? } else { s.form_xfdf()? };
                            documents_core::ops::pdf::durable::write(&to, data.as_bytes()).map_err(|e| Error::new(ErrorKind::Io, e.to_string()))?;
                            Ok("Form data saved. Passwords in the form are left out.".into())
                        }, cx));
                    }
                    Said::Close
                }, cx).choice("As", &["XFDF, for PDF programs", "CSV, for a spreadsheet"], 0);
                self.show(d, window, cx);
            }
            Cmd::ImportForm => self.ask_files("Import", false, window, cx, |m, mut f, _, cx| {
                let (Some(f), post) = (f.pop(), m.post.clone()) else { return };
                m.edit(Changed::All, move |s| {
                    let data = std::fs::read_to_string(&f).map_err(|e| Error::new(ErrorKind::Io, e.to_string()))?;
                    let (n, missed) = s.read_form_data(&data)?;
                    let some = missed.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
                    let _ = post.try_send(Box::new(move |m, _, cx| m.say(if missed.is_empty() { format!("Filled in {n} fields") } else { format!("Filled in {n} fields. {} couldn't be: {some}", missed.len()) }, !missed.is_empty(), cx)));
                    Ok(())
                }, cx);
            }),
            Cmd::FieldSetup => self.ask_field(None, window, cx),
            Cmd::DuplicateField => {
                let held = self.held_fields();
                if held.is_empty() {
                    self.say("Choose a field first: click it with Edit fields", false, cx);
                    return true;
                }
                let Some((page, size)) = self.tab().and_then(|t| { let p = t.content.held.as_ref()?.0; Some((p, *t.layout.sizes().get(p)?)) }) else { return true };
                let drop = held.iter().map(|h| h.rect[3]).fold(0.0, f64::max) - held.iter().map(|h| h.rect[1]).fold(f64::MAX, f64::min) + 6.0;
                let mut names: Vec<String> = self.fields().map_or(vec![], |f| f.iter().map(|f| f.name.clone()).collect());
                let mut specs = vec![];
                for h in held.iter().filter(|h| h.field.kind != Kind::Radio) {
                    let r = h.rect;
                    let down = if r[3] + drop <= size.h as f64 { drop } else { -drop };
                    let Some(s) = copy_of(h, page, [r[0], r[1] + down, r[2], r[3] + down], &names) else { continue };
                    names.push(s.name.clone());
                    specs.push(s);
                }
                if specs.is_empty() {
                    self.say("That kind of field can't be duplicated", false, cx);
                    return true;
                }
                let hold = specs.iter().map(|s| (Part::Field(0), s.rect)).collect();
                self.change_parts(page, hold, move |s| s.apply(Op::AddFields { specs }).map(std::mem::drop), cx);
            }
            Cmd::TabOrder => {
                let d = Dialog::new("Order of fields", &["Set", "Cancel"], move |m, b, v, _, cx| {
                    if b == 0 {
                        let order = if v[0].pick() == 0 { TabOrder::Row } else { TabOrder::Column };
                        m.edit(Changed::Nothing, move |s| s.apply(Op::SetTabOrder { pages: (0..count).collect(), order }).map(drop), cx);
                    }
                    Said::Close
                }, cx).choice("The Tab key goes", &["Along the rows", "Down the columns"], 0);
                self.show(d, window, cx);
            }
            Cmd::FindFields => {
                let d = Dialog::new("Find fields", &["Find", "Cancel"], move |m, b, v, _, cx| {
                    if b == 0 {
                        let (pages, post) = (if v[0].pick() == 0 { page..page + 1 } else { 0..count }, m.post.clone());
                        m.tool = Tool::Form;
                        m.edit(Changed::Pages(pages.clone().collect()), move |s| {
                            let mut n = 0;
                            for p in pages {
                                let specs = s.find_fields(p)?;
                                n += specs.len();
                                if !specs.is_empty() { s.apply(Op::AddFields { specs })?; }
                            }
                            let _ = post.try_send(Box::new(move |m, _, cx| m.say(match n { 0 => "No places to write were found".to_string(), 1 => "Added 1 field. Check its name and place.".into(), n => format!("Added {n} fields. Check their names and places.") }, false, cx)));
                            Ok(())
                        }, cx);
                    }
                    Said::Close
                }, cx).choice("On", &["This page", "All pages"], 0).note("Looks for boxes, lines and small squares to write in, and adds a field to each, named by the words beside it.");
                self.show(d, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
impl Main {
    pub fn typed_field(&self) -> Option<Entity<Field>> {
        self.filling.as_ref()?.typed.clone()
    }
}

fn rest_changed(list: &[documents_core::ops::edit::form_author::ChoiceOption], was: &str) -> bool {
    choices(was) != list
}

/// A radio button for each choice, one under the other in the box drawn.
fn stacked(page: usize, r: [f64; 4], list: &[documents_core::ops::edit::form_author::ChoiceOption]) -> Vec<RadioOption> {
    let step = ((r[3] - r[1]) / list.len() as f64).max(10.0);
    let side = (step * 0.8).min(16.0).min((r[2] - r[0]).max(8.0));
    list.iter().enumerate().map(|(i, o)| {
        let y = r[1] + step * i as f64;
        RadioOption { page, rect: [r[0], y, r[0] + side, y + side], value: o.export.clone() }
    }).collect()
}

/// A field like this one, under a name of its own.
fn copy_of(p: &FieldPart, page: usize, rect: [f64; 4], names: &[String]) -> Option<FieldSpec> {
    let (f, w) = (&p.field, &p.field.widgets[p.widget]);
    let list = || f.options.iter().map(|(v, s)| documents_core::ops::edit::form_author::ChoiceOption { export: v.clone(), display: (v != s).then(|| s.clone()) }).collect();
    let kind = match &f.kind {
        Kind::Text { multiline, password, comb } => FieldKindSpec::Text { multiline: *multiline, password: *password, comb: *comb, max_len: f.max_len, default: None },
        Kind::Check => FieldKindSpec::Check { on_state: w.on.clone().unwrap_or_else(|| "Yes".into()), checked: false, style: Default::default() },
        Kind::Combo { editable } => FieldKindSpec::Combo { options: list(), editable: *editable, selected: None },
        Kind::List { multi } => FieldKindSpec::List { options: list(), multi: *multi, selected: vec![], top_index: 0 },
        Kind::Signature => FieldKindSpec::Signature,
        _ => return None,
    };
    // "Name 2" goes on to "Name 3", not "Name 2 2".
    let base = f.name.rsplit_once(' ').filter(|(_, n)| n.parse::<u32>().is_ok()).map_or(f.name.as_str(), |b| b.0);
    let look = WidgetLook { border_color: w.border, background: w.background, border_width: w.border_width, font_size: if f.kind == Kind::Check { 0.0 } else { size_of(f, rect[3] - rect[1]) }, align: f.align.clamp(0, 2) as u8, ..Default::default() };
    Some(FieldSpec { name: free_name(base, names), label: f.label.clone(), page, rect, kind, read_only: f.read_only, required: f.required, hidden: false, no_export: f.no_export, look })
}
