//! Long work on a thread of its own, with how far it is and a way to stop it in the status bar.
//! The document's own thread stays free, so reading goes on meanwhile.

use crate::access::Control as _;
use crate::app::{Main, guarded};
use crate::theme::Colors;
use axpdf_document::core::{CancelToken, Result as Done};
use gpui::{prelude::*, *};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Task {
    /// The document it works for. Closing that stops it.
    tab: Option<u64>,
    /// Whether that document mustn't change meanwhile: what comes out goes back into its pages.
    holds: bool,
    doing: &'static str,
    far: Arc<Far>,
    pub cancel: CancelToken,
}

#[cfg(test)]
impl Task {
    /// Work without a document, only there to be looked at (see `pictures.rs`).
    pub fn pictured(&self) -> bool {
        self.tab.is_none() && self.far.1.load(Ordering::Relaxed) == 1000
    }
}

/// How far the work is: done, of how much (0: not known).
#[derive(Default)]
pub struct Far(AtomicUsize, AtomicUsize);

impl Far {
    pub fn at(&self, done: usize) {
        self.0.store(done, Ordering::Relaxed);
    }
    pub fn of(&self, done: usize, total: usize) {
        self.1.store(total, Ordering::Relaxed);
        self.at(done);
    }
}

impl Main {
    /// Run `f` on a thread, then `then` with what came of it. One at a time. `tab`: the document
    /// it's for, and whether that must stay as it is until the end.
    pub fn start<T: Send + 'static>(
        &mut self,
        doing: &'static str,
        tab: Option<(u64, bool)>,
        total: usize,
        f: impl FnOnce(&CancelToken, &Far) -> Done<T> + Send + 'static,
        then: impl FnOnce(&mut Main, Done<T>, &mut Window, &mut Context<Main>) + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.task_runs(cx) {
            return;
        }
        let (far, cancel, post) = (Arc::new(Far(AtomicUsize::new(0), AtomicUsize::new(total))), CancelToken::new(), self.post.clone());
        self.task = Some(Task { tab: tab.map(|t| t.0), holds: tab.is_some_and(|t| t.1), doing, far: far.clone(), cancel: cancel.clone() });
        let run = move || {
            let r = guarded(|| f(&cancel, &far));
            let _ = post.try_send(Box::new(move |m, w, cx| {
                m.task = None;
                then(m, r, w, cx);
                cx.notify();
            }));
        };
        // Drawings nested deep need more than a thread's usual stack.
        if let Err(e) = std::thread::Builder::new().name("task".into()).stack_size(16 << 20).spawn(run) {
            self.task = None;
            return self.say(format!("That couldn't be started: {e}"), true, cx);
        }
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            let on = this.update(cx, |m, cx| {
                cx.notify();
                m.task.is_some()
            });
            if !on.unwrap_or(false) {
                break;
            }
        })
        .detach();
        cx.notify();
    }

    /// Whether something runs already; says so.
    pub fn task_runs(&mut self, cx: &mut Context<Self>) -> bool {
        let on = self.task.is_some();
        if on {
            self.say("Something is still running. Wait for it, or cancel it at the bottom of the window.", true, cx);
        }
        on
    }
    /// Whether document `id` must stay as it is for now; says so.
    pub fn held_by_task(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let on = self.task.as_ref().is_some_and(|t| t.holds && t.tab == Some(id));
        if on {
            self.say("This document can be changed again when the work on it is done, or cancelled at the bottom of the window.", true, cx);
        }
        on
    }
    pub fn stop_task_of(&mut self, id: u64) {
        if let Some(t) = self.task.as_ref().filter(|t| t.tab == Some(id)) {
            t.cancel.cancel();
        }
    }

    pub fn task_view(&self, c: Colors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.task.as_ref()?;
        let (done, total) = (t.far.0.load(Ordering::Relaxed), t.far.1.load(Ordering::Relaxed));
        let stopping = t.cancel.is_cancelled();
        let words = if stopping { "Stopping…".to_string() } else if total > 0 { format!("{}: {done} of {total}", t.doing) } else if done > 0 { format!("{}: {done}", t.doing) } else { format!("{}…", t.doing) };
        Some(
            div().id("task").role(Role::ProgressIndicator).aria_label(words.clone()).flex().items_center().gap_2().px_2().child(words)
                .when(total > 0, |d| d.child(div().w(px(120.)).h(px(5.)).rounded_full().bg(c.press).child(div().h_full().rounded_full().bg(c.brand).w(relative((done as f32 / total as f32).min(1.0))))))
                .when(!stopping, |d| d.child(div().id("task-cancel").button(SharedString::from(format!("Cancel {}", t.doing.to_lowercase())), c).px_2().rounded_sm().border_1().border_color(c.line).cursor_pointer().hover(|s| s.bg(c.hover)).child("Cancel")
                    .on_click(cx.listener(|m, _, _, cx| { if let Some(t) = &m.task { t.cancel.cancel() } cx.notify() }))))
                .into_any_element(),
        )
    }
}

/// Do `work` off the window's thread. Every short piece of background work goes through here.
pub fn aside<T: Send + 'static>(on: &gpui::BackgroundExecutor, work: impl Future<Output = T> + Send + 'static) -> gpui::Task<T> {
    #[cfg(test)]
    let work = {
        // A test's window has one thread for all: what is done here isn't held against it.
        let mut work = Box::pin(work);
        std::future::poll_fn(move |cx| {
            let t = std::time::Instant::now();
            let r = work.as_mut().poll(cx);
            ASIDE.set(ASIDE.get() + t.elapsed());
            r
        })
    };
    on.spawn(work)
}

#[cfg(test)]
thread_local!(pub static ASIDE: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) });
