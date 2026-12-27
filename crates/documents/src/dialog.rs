//! One dialog for every question: a title, rows, and what to do with the answers.

use crate::access::Control as _;
use crate::app::Main;
use crate::field::{Event, Field};
use crate::theme::{Colors, icon};
use gpui::{prelude::*, *};

pub enum Row {
    Text(SharedString, Entity<Field>),
    Check(SharedString, bool),
    Choice(SharedString, Vec<SharedString>, usize),
    Note(SharedString),
    /// A fact: its name and its value.
    Fact(SharedString, SharedString),
}

pub enum Said {
    Close,
    /// Stay open and show why.
    Wrong(String),
}

type Act = Box<dyn Fn(&mut Main, usize, Vec<Value>, &mut Window, &mut Context<Main>) -> Said>;

/// An answer taken out of its row.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Check(bool),
    Choice(usize),
    None,
}

impl Value {
    pub fn text(&self) -> &str {
        if let Value::Text(t) = self { t } else { "" }
    }
    pub fn yes(&self) -> bool {
        *self == Value::Check(true)
    }
    pub fn pick(&self) -> usize {
        if let Value::Choice(n) = self { *n } else { 0 }
    }
}

pub struct Dialog {
    title: SharedString,
    pub rows: Vec<Row>,
    /// The first is the main one, run by Enter.
    buttons: Vec<SharedString>,
    act: Act,
    pub wrong: Option<String>,
    pub focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Dialog {
    #[cfg(test)]
    pub fn title(&self) -> &SharedString {
        &self.title
    }
    /// `act` gets the button pressed. Cancel (and Escape) only close.
    pub fn new(title: impl Into<SharedString>, buttons: &[&'static str], act: impl Fn(&mut Main, usize, Vec<Value>, &mut Window, &mut Context<Main>) -> Said + 'static, cx: &mut Context<Main>) -> Dialog {
        Dialog { title: title.into(), rows: vec![], buttons: buttons.iter().map(|b| (*b).into()).collect(), act: Box::new(act), wrong: None, focus: cx.focus_handle(), _subs: vec![] }
    }
    pub fn note(mut self, t: impl Into<SharedString>) -> Self {
        self.rows.push(Row::Note(t.into()));
        self
    }
    pub fn fact(mut self, k: impl Into<SharedString>, v: impl Into<SharedString>) -> Self {
        self.rows.push(Row::Fact(k.into(), v.into()));
        self
    }
    pub fn check(mut self, t: impl Into<SharedString>, on: bool) -> Self {
        self.rows.push(Row::Check(t.into(), on));
        self
    }
    pub fn choice(mut self, t: impl Into<SharedString>, of: &[impl Clone + Into<SharedString>], at: usize) -> Self {
        self.rows.push(Row::Choice(t.into(), of.iter().map(|o| o.clone().into()).collect(), at));
        self
    }
    pub fn text(self, label: impl Into<SharedString>, value: &str, cx: &mut Context<Main>) -> Self {
        self.field(label, value, |f| f, cx)
    }
    /// Several lines.
    pub fn lines(self, label: impl Into<SharedString>, value: &str, cx: &mut Context<Main>) -> Self {
        self.field(label, value, Field::multi, cx)
    }
    pub fn secret(self, label: impl Into<SharedString>, cx: &mut Context<Main>) -> Self {
        self.field(label, "", Field::secret, cx)
    }
    /// Its notes, read out with its title.
    fn about(&self) -> String {
        self.rows.iter().filter_map(|r| if let Row::Note(t) = r { Some(t.as_ref()) } else { None }).chain(self.wrong.as_deref()).collect::<Vec<_>>().join(" ")
    }
    fn field(mut self, label: impl Into<SharedString>, value: &str, how: impl FnOnce(Field) -> Field, cx: &mut Context<Main>) -> Self {
        let label = label.into();
        let f = cx.new(|cx| {
            let mut f = how(Field::new(cx, "").named(label.clone()));
            f.set(value, cx);
            f
        });
        self._subs.push(cx.subscribe(&f, |_, _, e: &Event, cx| {
            if matches!(e, Event::Submit { .. }) {
                cx.defer(|cx| cx.dispatch_action(&Press(0)));
            }
        }));
        self.rows.push(Row::Text(label, f));
        self
    }
}

/// Press a dialog's button.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = documents, no_json)]
pub struct Press(pub usize);

impl Main {
    pub fn show(&mut self, d: Dialog, window: &mut Window, cx: &mut Context<Self>) {
        let focus = d.rows.iter().find_map(|r| if let Row::Text(_, f) = r { Some(f.read(cx).focus.clone()) } else { None }).unwrap_or_else(|| d.focus.clone());
        self.dialog = Some(d);
        window.focus(&focus, cx);
        cx.notify();
    }
    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }
    pub fn press(&mut self, button: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.dialog.take() else { return };
        let values = d.rows.iter().map(|r| match r {
            Row::Text(_, f) => Value::Text(f.read(cx).text().to_string()),
            Row::Check(_, on) => Value::Check(*on),
            Row::Choice(_, _, n) => Value::Choice(*n),
            _ => Value::None,
        }).collect();
        window.focus(&self.focus, cx);
        match (d.act)(self, button, values, window, cx) {
            // The action may have opened a dialog of its own.
            Said::Close => {}
            Said::Wrong(why) => {
                let mut d = d;
                d.wrong = Some(why);
                self.show(d, window, cx);
            }
        }
        cx.notify();
    }

    pub fn dialog_view(&self, c: Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.dialog.as_ref()?;
        let rows = d.rows.iter().enumerate().map(|(i, r)| match r {
            Row::Note(t) => div().id(("note", i)).role(Role::Label).aria_value(t.clone()).text_color(c.muted).child(t.clone()).into_any_element(),
            Row::Fact(k, v) => div().id(("fact", i)).role(Role::Label).aria_value(format!("{k}: {v}")).flex().gap_3().child(div().w(px(120.)).flex_none().text_color(c.muted).child(k.clone())).child(div().flex_1().min_w_0().child(v.clone())).into_any_element(),
            Row::Text(l, f) => div().flex().flex_col().gap_1().child(div().text_color(c.muted).child(l.clone()))
                .child(div().px_2().py_1().rounded_md().border_1().border_color(c.line).bg(c.field).child(f.clone())).into_any_element(),
            Row::Check(l, on) => div().id(("check", i)).tick(l.clone(), *on, c).flex().items_center().gap_2().cursor_pointer()
                .child(div().size(px(16.)).flex_none().rounded_sm().border_1().border_color(if *on { c.brand } else { c.muted }).bg(if *on { c.brand } else { c.field })
                    .flex().items_center().justify_center().when(*on, |d| d.child(icon("checkmark_16", 12., c.on_brand))))
                .child(l.clone())
                .on_click(cx.listener(move |m, _, _, cx| if let Some(Row::Check(_, on)) = m.dialog.as_mut().map(|d| &mut d.rows[i]) { *on = !*on; cx.notify() }))
                .into_any_element(),
            Row::Choice(l, of, at) => div().flex().flex_col().gap_1().child(div().text_color(c.muted).child(l.clone()))
                .child(div().flex().flex_wrap().gap_1().children(of.iter().enumerate().map(|(n, o)| {
                    let on = n == *at;
                    div().id(("choice", i * 100 + n)).one_of(SharedString::from(format!("{l}: {o}")), on, c).px_2().py_1().rounded_md().border_1().cursor_pointer()
                        .border_color(if on { c.brand } else { c.line }).bg(if on { c.brand_soft } else { c.field }).child(o.clone())
                        .on_click(cx.listener(move |m, _, _, cx| if let Some(Row::Choice(_, _, at)) = m.dialog.as_mut().map(|d| &mut d.rows[i]) { *at = n; cx.notify() }))
                }))).into_any_element(),
        }).collect::<Vec<_>>();
        let buttons = d.buttons.iter().enumerate().map(|(i, b)| {
            div().id(("button", i)).button(b.clone(), c).px_4().py_1().rounded_md().cursor_pointer().border_1()
                .map(|d| if i == 0 { d.bg(c.brand).border_color(c.brand).text_color(c.on_brand) } else { d.bg(c.field).border_color(c.line).hover(|s| s.bg(c.hover)) })
                .child(b.clone())
                .on_click(cx.listener(move |m, _, w, cx| m.press(i, w, cx)))
        }).collect::<Vec<_>>();
        Some(
            div().id("dialog-back").occlude().absolute().inset_0().bg(c.shade).flex().items_center().justify_center()
                .child(div().id("dialog").role(Role::Dialog).aria_label(d.title.clone()).aria_description(d.about()).track_focus(&d.focus).key_context("Dialog").w(px(440.)).max_h_full().p_5().rounded_lg().bg(c.surface).border_1().border_color(c.line).shadow_lg()
                    .flex().flex_col().gap_3()
                    .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(d.title.clone()))
                    .child(div().id("dialog-rows").flex().flex_col().gap_3().overflow_y_scroll().max_h(px(460.)).children(rows))
                    .children(d.wrong.clone().map(|w| div().id("wrong").role(Role::Alert).aria_label(w.clone()).text_color(c.danger).child(w)))
                    .child(div().flex().flex_row_reverse().gap_2().pt_1().children(buttons)))
                .into_any_element(),
        )
    }
}
