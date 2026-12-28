//! The window: its open documents, and work passing between it and their threads.

use crate::commands::{Cmd, Panel, Run, Tool};
use crate::dialog::{Dialog, Press, Said};
use crate::field::Field;
use crate::find::Find;
use crate::layout::{Fit, GAP, Layout, MAX_ZOOM, MIN_ZOOM, Spread, step_zoom};
use crate::settings::{Recent, Settings};
use crate::theme::{Colors, Current};
use crate::tiles::Tiles;
use crate::tools::{Card, Draft, Picked};
use documents_core::core::{Document, LinkTarget, NamedAction, OutlineItem, PageLink, PageTheme, Result as Done, Selection, Size, TextPage};
use documents_core::core::outline::PageAnnot;
use documents_core::{Changed, Handle, OpenError, SaveKind, Session, Snapshot};
use documents_core::ops::inspect::{Attachment, Inspector};
use gpui::{prelude::*, *};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Work for the window, sent from any thread.
pub type UiJob = Box<dyn FnOnce(&mut Main, &mut Window, &mut Context<Main>) + Send>;

/// What a page holds that the pointer can meet, read off the window's thread.
pub struct Facts {
    pub text: Arc<TextPage>,
    pub links: Vec<PageLink>,
    pub annots: Arc<[PageAnnot]>,
    /// Whether it has form fields.
    pub fields: bool,
}

pub enum State {
    Opening,
    Ready,
    Failed(String),
}

pub struct Tab {
    pub id: u64,
    pub name: SharedString,
    pub path: Option<PathBuf>,
    pub state: State,
    pub handle: Handle,
    pub snap: Option<Snapshot>,
    pub layout: Layout,
    pub zoom: f64,
    pub fit: Fit,
    pub x: f64,
    pub y: f64,
    /// Where to go once the page sizes and the window's are known.
    pub start: Option<(usize, f64)>,
    pub facts: HashMap<usize, Arc<Facts>>,
    pub reading: HashSet<usize>,
    pub sel: Option<Selection>,
    pub back: Vec<(usize, f64)>,
    pub ahead: Vec<(usize, f64)>,
    pub outline: Option<Arc<Vec<OutlineItem>>>,
    pub closed: HashSet<usize>,
    pub files: Option<Arc<Vec<Attachment>>>,
    pub find: Find,
    pub content: crate::edit::Content,
    pub form: crate::forms::Form,
    /// Places marked to be taken out, not yet applied.
    pub marks: Vec<(usize, [f64; 4])>,
    /// What its signatures said when last checked.
    pub signed: Option<Vec<documents_core::protect::Told>>,
    pub picked: Option<Picked>,
    /// Every comment, for the panel; read again after each change.
    pub comments: Option<Arc<Vec<crate::tools::Line>>>,
    pub gathering: bool,
    pub busy: Option<&'static str>,
    /// The scale of drawings on pages, for those asked about.
    pub scales: HashMap<usize, documents_core::core::measure::Scale>,
    /// Pages chosen in the page list, and where a Shift-click counts from.
    pub chosen: std::collections::BTreeSet<usize>,
    pub chosen_from: Option<usize>,
    /// The bookmark last clicked, by its place in the whole tree.
    pub mark: Option<usize>,
    /// How much wider the document was than the view when last drawn: `x` is half of it when the
    /// middle of the pages is in the middle of the view.
    over: f64,
    /// How tall the view was when last drawn.
    pub tall: f64,
}

pub struct Main {
    pub focus: FocusHandle,
    pub tabs: Vec<Tab>,
    pub at: usize,
    pub ids: u64,
    pub settings: Settings,
    pub colors: Colors,
    pub ribbon: usize,
    pub panel: Panel,
    pub tool: Tool,
    pub draft: Option<Draft>,
    pub card: Option<Card>,
    pub drag: Option<crate::view::Drag>,
    pub dialog: Option<Dialog>,
    pub toast: Option<(SharedString, bool, usize)>,
    toasts: usize,
    pub tiles: Tiles,
    pub thumbs: Vec<documents_core::core::TileJob>,
    pub post: async_channel::Sender<UiJob>,
    pub view: Bounds<Pixels>,
    pub find_field: Entity<Field>,
    /// The search panel, with all its controls.
    pub find_bar: FocusHandle,
    pub page_field: Entity<Field>,
    pub note_field: Entity<Field>,
    pub words_field: Entity<Field>,
    pub replace_field: Entity<Field>,
    pub replacing: bool,
    pub typing: Option<crate::edit::Typing>,
    pub grab: Option<crate::edit::Grab>,
    pub filling: Option<crate::forms::Filling>,
    pub pad: Option<crate::protect::Pad>,
    pub signature: Option<documents_core::ops::edit::sign::Signature>,
    pub plan: Option<crate::protect::Plan>,
    pub last_click: [f64; 2],
    /// Words the person said are right.
    pub spell_known: HashSet<String>,
    pub list: UniformListScrollHandle,
    pub areas: crate::access::Areas,
    pub quitting: bool,
    /// All pages side by side instead of the page being read.
    pub grid: bool,
    pub grid_width: Pixels,
    pub split: Option<crate::split::Split>,
    pub task: Option<crate::task::Task>,
    pub diff: Option<crate::compare::Diff>,
    pub waiting: Option<crate::compare::Waiting>,
    pub rescue: crate::rescue::Rescue,
    pub _subs: Vec<Subscription>,
}

/// Where a window opens: in the middle of what the taskbar or menu bar leaves of the screen, all of
/// it to be seen, its frame and title included.
fn opening(free: Bounds<Pixels>) -> Bounds<Pixels> {
    let room = size(free.size.width - px(16.), free.size.height - px(48.));
    let size = size(px(1280.), px(840.)).min(&room);
    Bounds::new(point(free.center().x - size.width / 2., free.center().y - size.height / 2. + px(12.)), size)
}

#[cfg(test)]
#[core::prelude::v1::test]
fn a_window_opens_inside_a_small_screen() {
    let free = Bounds::new(point(px(0.), px(0.)), size(px(1024.), px(720.)));
    let b = opening(free);
    assert_eq!(b.size, size(px(1008.), px(672.)));
    assert!(b.top() >= px(32.) && b.bottom() <= free.bottom() && b.left() >= px(0.));
    let large = Bounds::new(point(px(1920.), px(0.)), size(px(1920.), px(1040.)));
    assert_eq!(opening(large).size, size(px(1280.), px(840.)));
    assert_eq!(opening(large).center().x, large.center().x);
}

/// `first`: the window a run starts with, which offers what a crash left.
pub fn open_window(cx: &mut App, files: Vec<PathBuf>, first: bool) -> Task<Result<WindowHandle<Main>>> {
    let bounds = cx.primary_display().map_or_else(|| Bounds::centered(None, size(px(1280.), px(840.)), cx), |d| opening(d.visible_bounds()));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(720.), px(480.))),
        titlebar: Some(TitlebarOptions { title: Some("Documents".into()), ..Default::default() }),
        app_id: Some("io.github.rahadulx1.documents".into()),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let main = cx.new(|cx| Main::new(window, cx));
        main.update(cx, |m, cx| {
            window.focus(&m.focus, cx);
            m.open_files(files, window, cx);
            if first {
                m.offer_rescue(window, cx);
            }
        });
        main
    })
}

/// Files asked for from outside: in tabs of the window last used, which comes to the front.
pub fn open_asked(files: Vec<PathBuf>, cx: &mut App) {
    let all = cx.active_window().into_iter().chain(cx.window_stack().unwrap_or_default()).chain(cx.windows());
    match all.filter_map(|w| w.downcast::<Main>()).next() {
        Some(w) => drop(w.update(cx, |m, w, cx| {
            m.open_files(files, w, cx);
            w.activate_window();
        })),
        None => open_window(cx, files, false).detach(),
    }
}

impl Main {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Main {
        let (post, jobs) = async_channel::unbounded::<UiJob>();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(job) = jobs.recv().await {
                if this.update_in(cx, |m, w, cx| job(m, w, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let wake = post.clone();
        let tiles = Tiles::new(move || {
            let _ = wake.try_send(Box::new(|_, _, cx| cx.notify()));
        });
        let find_field = cx.new(|cx| Field::new(cx, "Find in document"));
        let page_field = cx.new(|cx| Field::new(cx, "").named("Page number"));
        let note_field = cx.new(|cx| Field::new(cx, "Write a comment").multi());
        let replace_field = cx.new(|cx| Field::new(cx, "Replace with"));
        let subs = vec![
            cx.subscribe(&replace_field, |m, _, e: &crate::field::Event, cx| if matches!(e, crate::field::Event::Submit { .. }) { m.replace_hits(false, cx) }),
            cx.subscribe_in(&find_field, window, |m, _, e, w, cx| m.find_event(e, w, cx)),
            cx.subscribe_in(&page_field, window, |m, f, e: &crate::field::Event, w, cx| {
                if matches!(e, crate::field::Event::Submit { .. }) {
                    let typed = f.read(cx).text().to_string();
                    m.go_to_typed(&typed, cx);
                    w.focus(&m.focus, cx);
                }
            }),
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
        ];
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |w, cx| this.update(cx, |m, cx| m.may_quit(w, cx)).unwrap_or(true));
        let settings = Settings::load();
        let colors = Colors::of(settings.mode, window);
        Main { focus: cx.focus_handle(), tabs: vec![], at: 0, ids: 0, settings, colors, ribbon: 0, panel: Panel::Pages, tool: Tool::Select, draft: None, card: None, drag: None, dialog: None, toast: None, toasts: 0, tiles, thumbs: vec![], post, view: Bounds::default(), find_field, find_bar: cx.focus_handle(), page_field, note_field, words_field: crate::edit::words_field(cx), replace_field, replacing: false, typing: None, grab: None, filling: None, pad: None, signature: None, plan: None, last_click: [0.0; 2], spell_known: HashSet::new(), list: UniformListScrollHandle::new(), areas: crate::access::Areas::new(cx), quitting: false, grid: false, grid_width: px(900.), split: None, task: None, diff: None, waiting: None, rescue: crate::rescue::Rescue::new(), _subs: subs }
    }

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.at)
    }
    pub fn tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.at)
    }
    pub fn by_id(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    pub fn doc(&self) -> Option<&Document> {
        Some(&self.tab()?.snap.as_ref()?.doc)
    }
    pub fn page_theme(&self) -> PageTheme {
        PageTheme::from_dark(self.settings.dark_pages)
    }

    /// Say something for a few seconds.
    pub fn say(&mut self, what: impl Into<SharedString>, bad: bool, cx: &mut Context<Self>) {
        self.toasts += 1;
        let n = self.toasts;
        self.toast = Some((what.into(), bad, n));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(if bad { 8 } else { 3 })).await;
            let _ = this.update(cx, |m, cx| {
                if m.toast.as_ref().is_some_and(|t| t.2 == n) {
                    m.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // ---- Opening ----

    pub fn open_files(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        for f in files {
            let f = std::path::absolute(&f).unwrap_or(f);
            match self.tabs.iter().position(|t| t.path.as_ref() == Some(&f)) {
                Some(i) => self.select_tab(i, window, cx),
                None => self.open_path(f, None, window, cx),
            }
        }
    }

    pub fn open_path(&mut self, path: PathBuf, password: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let name = path.file_name().map_or("Document".into(), |n| n.to_string_lossy().into_owned());
        let p = path.clone();
        self.open_session(name, Some(path), move || Session::open(&p, password.as_deref()), window, cx);
    }

    /// Open what `open` makes, in a tab of its own.
    pub fn open_session(&mut self, name: String, path: Option<PathBuf>, open: impl FnOnce() -> Result<Session, OpenError> + Send + 'static, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_tab();
        self.ids += 1;
        let (id, post) = (self.ids, self.post.clone());
        let handle = Handle::open(open, move |r| {
            let got = r.map(|s| {
                let snap = s.snapshot(Changed::All);
                let sizes = snap.doc.page_sizes();
                (snap, sizes)
            });
            let _ = post.try_send(Box::new(move |m, w, cx| m.opened(id, got, w, cx)));
        });
        let seen = path.as_deref().and_then(|p| self.settings.place_of(p)).cloned();
        let tab = Tab {
            id, name: name.into(), path, state: State::Opening, handle, snap: None, layout: Layout::new(vec![], seen.as_ref().map_or(Spread::One, |s| s.spread), 0),
            zoom: seen.as_ref().map_or(1.0, |s| s.zoom.clamp(MIN_ZOOM, MAX_ZOOM)), fit: seen.as_ref().map_or(Fit::Width, |s| s.fit), x: 0.0, y: 0.0,
            start: Some((seen.map_or(0, |s| s.page), 0.0)), facts: HashMap::new(), reading: HashSet::new(), sel: None, back: vec![], ahead: vec![], outline: None, closed: HashSet::new(), files: None, find: Find::default(), content: Default::default(), form: Default::default(), marks: vec![], signed: None, picked: None, comments: None, gathering: false, busy: None, scales: HashMap::new(), chosen: Default::default(), chosen_from: None, mark: None, over: 0.0, tall: 0.0,
        };
        self.tabs.push(tab);
        self.at = self.tabs.len() - 1;
        self.title(window);
        cx.notify();
    }

    fn opened(&mut self, id: u64, got: Result<(Snapshot, Vec<Size>), OpenError>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.by_id(id) else { return };
        match got {
            Ok((snap, sizes)) => {
                tab.layout = Layout::new(sizes, tab.layout.spread(), 0);
                tab.state = State::Ready;
                let doc = snap.doc.clone();
                tab.snap = Some(snap);
                self.read_outline(id, doc, cx);
                self.opened_to_compare(id, cx);
            }
            Err(OpenError::Password { wrong }) => {
                let Some(path) = tab.path.clone() else { return };
                tab.state = State::Failed("This document needs a password.".into());
                let kept = self.rescue.waiting.remove(&id);
                let ask = Dialog::new("Password needed", &["Open", "Cancel"], move |m, b, v, w, cx| {
                    if let Some(i) = m.tabs.iter().position(|t| t.id == id) {
                        m.remove_tab(i, w, cx);
                    }
                    if b == 0 {
                        let password = Some(v[1].text().to_string());
                        match kept.clone() {
                            Some((left, i)) => m.bring_back(left, i, password, w, cx),
                            None => m.open_path(path.clone(), password, w, cx),
                        }
                    }
                    Said::Close
                }, cx)
                .note(if wrong { "That password didn't open the document. Try again." } else { "This document is protected. Type its password to open it." })
                .secret("Password", cx);
                self.show(ask, window, cx);
            }
            Err(OpenError::Failed(why)) => tab.state = State::Failed(why),
        }
        self.title(window);
        cx.notify();
    }

    fn read_outline(&mut self, id: u64, doc: Document, cx: &mut Context<Self>) {
        let read = crate::task::aside(cx.background_executor(), async move { { let look = doc.engine_pdf().map(Inspector::from_engine); (doc.outline(), look.as_ref().map(|i| i.attachments()).unwrap_or_default(), look.is_some_and(|i| i.signed())) } });
        cx.spawn(async move |this, cx| {
            let (o, files, signed) = read.await;
            let o = Arc::new(o);
            let _ = this.update(cx, |m, cx| {
                if let Some(t) = m.by_id(id) {
                    // As the document asks: branches it keeps closed start closed.
                    let (mut flat, mut closed) = (vec![], HashSet::new());
                    OutlineItem::walk(&o, &mut flat, 0);
                    closed.extend(flat.iter().enumerate().filter(|(_, (_, i))| !i.open && !i.children.is_empty()).map(|(n, _)| n));
                    t.closed = closed;
                    t.files = Some(Arc::new(files));
                    t.outline = Some(o);
                    if signed && t.signed.is_none() && t.path.is_some() && t.snap.as_ref().is_some_and(|s| !s.modified) {
                        m.check_quietly(id);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Read what pages near the view hold, a few at a time, away from the window's thread.
    pub fn read_facts(&mut self, pages: std::ops::Range<usize>, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_mut() else { return };
        let Some(snap) = &tab.snap else { return };
        let (id, revision, doc) = (tab.id, snap.revision, snap.doc.clone());
        for page in pages {
            if tab.reading.len() >= 4 || tab.facts.contains_key(&page) || !tab.reading.insert(page) {
                continue;
            }
            let doc = doc.clone();
            let read = crate::task::aside(cx.background_executor(), async move {
                let text = doc.text_page(page).unwrap_or_else(|_| Arc::new(TextPage::empty(page, doc.page_size(page).unwrap_or(Size::new(0.0, 0.0)))));
                Arc::new(Facts { text, links: doc.links(page), annots: doc.annots(page), fields: doc.form_fields(page) > 0 })
            });
            cx.spawn(async move |this, cx| {
                let facts = read.await;
                let _ = this.update(cx, |m, cx| {
                    if let Some(t) = m.by_id(id) {
                        t.reading.remove(&page);
                        if t.snap.as_ref().is_some_and(|s| s.revision == revision) {
                            if t.facts.len() > 200 {
                                t.facts.clear();
                            }
                            t.facts.insert(page, facts);
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    // ---- Tabs ----

    /// Remember where the reader was in the current tab.
    fn leave_tab(&mut self) {
        let Some(t) = self.tab() else { return };
        if let (Some(path), State::Ready) = (t.path.clone(), &t.state) {
            let r = Recent { path, page: t.page(), zoom: t.zoom, fit: t.fit, spread: t.layout.spread() };
            // Another window may have opened files since.
            self.settings.recent = Settings::load().recent;
            self.settings.visited(r);
            self.settings.save();
        }
        self.draft = None;
        self.card = None;
        self.drag = None;
    }
    pub fn title(&self, window: &mut Window) {
        window.set_window_title(&self.tab().map_or("Documents".into(), |t| format!("{} - Documents", t.name)));
    }
    pub fn select_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i < self.tabs.len() && i != self.at {
            self.keep_typing(window, cx);
            self.keep_filling(window, cx);
            self.leave_tab();
            self.at = i;
        }
        self.title(window);
        window.focus(&self.focus, cx);
        cx.notify();
    }
    pub fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_typing(window, cx);
        self.keep_filling(window, cx);
        let Some(t) = self.tabs.get(i) else { return };
        if !t.snap.as_ref().is_some_and(|s| s.modified) {
            return self.remove_tab(i, window, cx);
        }
        let (id, name) = (t.id, t.name.clone());
        self.select_tab(i, window, cx);
        let ask = Dialog::new("Save changes?", &["Save", "Cancel", "Don't Save"], move |m, b, _, w, cx| {
            match b {
                0 => m.save(None, SaveKind::Normal, true, w, cx),
                2 => {
                    let (post, dir) = (m.post.clone(), m.rescue.dir.clone());
                    // On its thread, after any keeping of changes still under way.
                    if let Some(t) = m.by_id(id) {
                        t.handle.send(move |s| {
                            if let Some(d) = &dir {
                                s.drop_recovery(d);
                            }
                            let _ = post.try_send(Box::new(move |m, w, cx| if let Some(i) = m.tabs.iter().position(|t| t.id == id) {
                                m.remove_tab(i, w, cx);
                                m.go_on_quitting(w, cx);
                            }));
                        });
                    }
                }
                _ => m.quitting = false,
            }
            Said::Close
        }, cx)
        .note(format!("{name} has changes that aren't saved. They will be lost if you don't save them."));
        self.show(ask, window, cx);
    }
    pub fn remove_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i == self.at {
            self.leave_tab();
        }
        let t = self.tabs.remove(i);
        self.stop_task_of(t.id);
        self.diff.take_if(|d| d.old == t.id || d.new == t.id);
        if let Some(s) = &t.snap {
            self.tiles.forget(s.doc.id());
        }
        if self.at > i || self.at >= self.tabs.len() {
            self.at = self.at.saturating_sub(1);
        }
        self.title(window);
        cx.notify();
    }

    /// Whether the window may close now; if not, asks about the first document with changes.
    pub fn may_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.keep_typing(window, cx);
        self.keep_filling(window, cx);
        if self.task_runs(cx) {
            self.quitting = false;
            return false;
        }
        match self.tabs.iter().position(|t| t.busy.is_some() || t.snap.as_ref().is_some_and(|s| s.modified)) {
            Some(i) if self.tabs[i].busy.is_some() => {
                self.say("Still working. The window can close when it's done.", false, cx);
                false
            }
            Some(i) => {
                self.quitting = true;
                self.close_tab(i, window, cx);
                false
            }
            None => {
                self.leave_tab();
                true
            }
        }
    }
    fn go_on_quitting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quitting && self.may_quit(window, cx) {
            window.remove_window();
        }
    }

    // ---- Changing and saving ----

    /// Change the current document on its thread, then show the result. `changed` says which
    /// pages look different, so the others keep their pictures.
    pub fn edit(&mut self, changed: Changed, f: impl FnOnce(&mut Session) -> Done<()> + Send + 'static, cx: &mut Context<Self>) {
        if let Some(id) = self.tab().map(|t| t.id) {
            self.edit_tab(id, changed, f, cx);
        }
    }
    pub fn edit_tab(&mut self, id: u64, changed: Changed, f: impl FnOnce(&mut Session) -> Done<()> + Send + 'static, cx: &mut Context<Self>) {
        if self.held_by_task(id, cx) {
            return;
        }
        let (post, dir) = (self.post.clone(), self.rescue.dir.clone());
        let Some(t) = self.by_id(id) else { return };
        t.busy.get_or_insert("Working");
        t.handle.send(move |s| {
            let r = guarded(|| s.as_one(f));
            let changed = if r.is_ok() { changed } else { Changed::Nothing };
            let (snap, sizes) = seen(s, changed);
            let _ = post.try_send(Box::new(move |m, _, cx| {
                m.changed(id, snap, sizes, cx);
                if let Err(e) = r {
                    m.say(format!("That couldn't be done: {}", e.message), true, cx);
                }
            }));
            // After the result is shown: nobody waits for it.
            crate::rescue::keep(s, &dir);
        });
        cx.notify();
    }

    pub fn changed(&mut self, id: u64, snap: Snapshot, sizes: Vec<(usize, Size)>, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return };
        let t = &mut self.tabs[i];
        t.busy = None;
        if snap.changed != Changed::Nothing {
            t.scales.clear();
            self.diff.take_if(|d| d.old == id || d.new == id);
        }
        let whole = snap.changed == Changed::All;
        let mut all = if whole { vec![] } else { t.layout.sizes().to_vec() };
        if whole || sizes.iter().any(|(p, s)| all.get(*p) != Some(s)) {
            let (page, spread) = (t.page(), t.layout.spread());
            if whole {
                all = sizes.into_iter().map(|s| s.1).collect();
            } else {
                for (p, s) in sizes {
                    if let Some(at) = all.get_mut(p) {
                        *at = s;
                    }
                }
            }
            let down = t.y - t.layout.row_top(t.layout.row_of(page), t.zoom);
            t.layout = Layout::new(all, spread, t.layout.turn());
            t.start = Some((page.min(t.layout.pages().saturating_sub(1)), down));
            t.sel = None;
        }
        let old = t.snap.as_ref().map(|s| s.doc.id());
        match &snap.changed {
            Changed::Pages(p) => p.iter().for_each(|p| {
                t.facts.remove(p);
            }),
            Changed::All => t.facts.clear(),
            Changed::Nothing => {}
        }
        t.content.stale(&snap.changed);
        // They may lie on other pages now.
        let unmarked = whole && !std::mem::take(&mut t.marks).is_empty();
        t.reading.clear();
        t.picked = None;
        if whole {
            t.chosen.clear();
            t.chosen_from = None;
        }
        t.mark = None;
        t.comments = None;
        t.gathering = false;
        let (doc, new) = (snap.doc.clone(), snap.doc.id());
        let how = snap.changed.clone();
        if t.path != snap.path {
            t.path = snap.path.clone();
            if let Some(n) = t.path.as_ref().and_then(|p| p.file_name()) {
                t.name = n.to_string_lossy().into_owned().into();
            }
        }
        t.snap = Some(snap);
        if unmarked && self.toast.is_none() {
            self.say("The pages changed, so the marks to redact were cleared", false, cx);
        }
        if how != Changed::Nothing && self.tab().is_some_and(|t| t.id == id && t.find.open) {
            if self.replacing {
                self.search(cx);
            } else if let Some(t) = self.tab_mut() {
                t.find.forget(&how);
            }
        }
        if let Some(old) = old.filter(|o| *o != new) {
            self.tiles.replace(old, new, |p| match &how {
                Changed::Pages(c) => !c.contains(&p),
                Changed::All => false,
                Changed::Nothing => true,
            });
            if !matches!(how, Changed::Pages(_)) {
                self.read_outline(id, doc, cx);
            }
        }
        cx.notify();
    }

    /// Save, to `to` or in place, away from the window's thread.
    pub fn save(&mut self, to: Option<PathBuf>, kind: SaveKind, then_close: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (post, dir) = (self.post.clone(), self.rescue.dir.clone());
        let Some(t) = self.tab_mut() else { return };
        if to.is_none() && t.path.is_none() {
            return self.save_as(kind, then_close, window, cx);
        }
        let id = t.id;
        t.busy = Some("Saving");
        t.handle.send(move |s| {
            let before = s.path().map(Path::to_path_buf);
            let r = guarded(|| s.save(to.as_deref(), kind));
            if r.is_ok() {
                if let (Some(d), Some(p)) = (&dir, before.filter(|p| s.path() != Some(p))) {
                    documents_core::recovery::forget(d, &p);
                }
                crate::rescue::keep(s, &dir);
            }
            // Saving changes nothing on the pages, though the file may be read afresh.
            let snap = s.snapshot(Changed::Nothing);
            let _ = post.try_send(Box::new(move |m, w, cx| {
                m.changed(id, snap, vec![], cx);
                m.title(w);
                match r {
                    Ok(r) => {
                        m.say(r.warnings.first().map_or("Saved".to_string(), |w| format!("Saved. {w}")), false, cx);
                        if then_close && let Some(i) = m.tabs.iter().position(|t| t.id == id) {
                            m.remove_tab(i, w, cx);
                            m.go_on_quitting(w, cx);
                        }
                    }
                    Err(e) => {
                        m.quitting = false;
                        let d = Dialog::new("Not saved", &["OK"], |_, _, _, _, _| Said::Close, cx)
                            .note(e.message).note("The file on disk is as it was, and your changes are still open here. You can use Save As to keep them somewhere else.");
                        m.show(d, w, cx);
                    }
                }
            }));
        });
        cx.notify();
    }

    pub fn save_as(&mut self, kind: SaveKind, then_close: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tab() else { return };
        let name = if t.name.to_lowercase().ends_with(".pdf") { t.name.to_string() } else { format!("{}.pdf", t.name) };
        self.ask_where(name, window, cx, move |m, path, w, cx| m.save(Some(path), kind, then_close, w, cx));
    }

    /// The system's save dialog, starting in the document's folder.
    pub fn ask_where(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Main, PathBuf, &mut Window, &mut Context<Main>) + 'static) {
        let dir = self.tab().and_then(|t| t.path.as_deref()?.parent().map(Path::to_path_buf)).or_else(|| std::env::home_dir().map(|h| h.join("Documents"))).unwrap_or_default();
        let asked = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let path = asked.await.ok().and_then(|r| r.ok()).flatten();
            let _ = this.update_in(cx, |m, w, cx| match path {
                Some(p) => then(m, p, w, cx),
                None => m.quitting = false,
            });
        })
        .detach();
    }

    /// The system's open dialog.
    pub fn ask_files(&mut self, prompt: &'static str, multiple: bool, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Main, Vec<PathBuf>, &mut Window, &mut Context<Main>) + 'static) {
        let asked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple, prompt: Some(prompt.into()) });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(files))) = asked.await {
                let _ = this.update_in(cx, |m, w, cx| then(m, files, w, cx));
            }
        })
        .detach();
    }

    // ---- Moving about ----

    pub fn view_size(&self) -> (f64, f64) {
        (f32::from(self.view.size.width) as f64, f32::from(self.view.size.height) as f64)
    }
    pub fn go_to(&mut self, page: usize, top: Option<f64>, remember: bool, cx: &mut Context<Self>) {
        let v = self.view_size();
        let Some(t) = self.tab_mut() else { return };
        if t.layout.pages() == 0 {
            return;
        }
        if remember {
            t.back.push(t.here());
            t.ahead.clear();
        }
        let page = page.min(t.layout.pages() - 1);
        t.y = t.layout.place(page, t.zoom, v.0).y - GAP + top.unwrap_or(0.0) * t.zoom;
        t.clamp(v);
        cx.notify();
    }
    /// To where a link or a bookmark points: `top` points down the page.
    pub fn go_to_place(&mut self, page: usize, top: Option<f32>, cx: &mut Context<Self>) {
        let top = top.and_then(|y| { let l = &self.tab()?.layout; Some(l.on(page, [0.0, y as f64, l.sizes().get(page)?.w as f64, y as f64])[1]) });
        self.go_to(page, top, true, cx);
    }
    /// Scroll as little as shows a rectangle of a page.
    pub fn reveal(&mut self, page: usize, r: [f64; 4], cx: &mut Context<Self>) {
        let v = self.view_size();
        let Some(t) = self.tab_mut() else { return };
        let p = t.layout.place(page, t.zoom, t.wide(v.0));
        let r = t.layout.on(page, r);
        let (top, bottom) = (p.y + r[1] * t.zoom, p.y + r[3] * t.zoom);
        if top < t.y + 40.0 || bottom > t.y + v.1 - 40.0 {
            t.y = top - v.1 / 3.0;
        }
        let (left, right) = (p.x + r[0] * t.zoom, p.x + r[2] * t.zoom);
        if left < t.x || right > t.x + v.0 {
            t.x = left - v.0 / 3.0;
        }
        t.clamp(v);
        cx.notify();
    }
    fn go_to_typed(&mut self, typed: &str, cx: &mut Context<Self>) {
        let Some(t) = self.tab() else { return };
        let (n, typed) = (t.layout.pages(), typed.trim());
        // A page's own label first ("iv"), then its number.
        let label = self.doc().and_then(|d| (0..n.min(20_000)).find(|p| d.page_label(*p).is_some_and(|l| l.eq_ignore_ascii_case(typed))));
        match label.or_else(|| typed.parse::<usize>().ok().filter(|p| (1..=n).contains(p)).map(|p| p - 1)) {
            Some(p) => self.go_to(p, None, true, cx),
            None => self.say(format!("There is no page \"{typed}\". This document has {n} pages."), true, cx),
        }
    }
    /// Zoom, keeping the point at `about` (in the view) where it is.
    pub fn zoom_to(&mut self, zoom: f64, about: Option<(f64, f64)>, cx: &mut Context<Self>) {
        let v = self.view_size();
        let Some(t) = self.tab_mut() else { return };
        t.zoom_about(zoom, about.unwrap_or((v.0 / 2.0, v.1 / 2.0)), v);
        t.fit = Fit::Free;
        cx.notify();
    }
    fn fit_to(&mut self, fit: Fit, cx: &mut Context<Self>) {
        let Some(t) = self.tab_mut() else { return };
        t.start = Some((t.page(), 0.0));
        t.x = t.over / 2.0;
        t.fit = fit;
        cx.notify();
    }
    fn walk(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(t) = self.tab_mut() else { return };
        let here = t.here();
        let (from, to) = if back { (&mut t.back, &mut t.ahead) } else { (&mut t.ahead, &mut t.back) };
        if let Some((page, down)) = from.pop() {
            to.push(here);
            self.go_to(page, Some(down), false, cx);
        }
    }

    /// Follow a link. Anything that leaves the document asks first, showing where it goes.
    pub fn follow(&mut self, target: &LinkTarget, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            LinkTarget::Page { page, top } => self.go_to_place(*page, *top, cx),
            LinkTarget::Uri(u) => {
                let safe = ["http://", "https://", "mailto:"].iter().any(|s| u.to_lowercase().starts_with(s));
                let u = u.clone();
                if !safe {
                    return self.say(format!("This link was not opened because it isn't a web or email address: {u}"), true, cx);
                }
                let d = Dialog::new("Open this link?", &["Open", "Cancel"], { let u = u.clone(); move |_, b, _, _, cx| { if b == 0 { cx.open_url(&u) } Said::Close } }, cx)
                    .note("The document asks to open this address outside Documents:").note(u);
                self.show(d, window, cx);
            }
            LinkTarget::Named(NamedAction::GoBack) => self.walk(true, cx),
            LinkTarget::Named(NamedAction::GoForward) => self.walk(false, cx),
            LinkTarget::Named(n) => {
                let here = self.tab().map_or((0, 0), |t| (t.page(), t.layout.pages()));
                if let Some(p) = n.target_page(here.0, here.1) {
                    self.go_to(p, None, true, cx);
                }
            }
            LinkTarget::GoToR { .. } | LinkTarget::Launch { .. } => self.say("This link opens another file. Documents doesn't open files a document asks for.", true, cx),
            _ => self.say("Documents doesn't run what this link does.", true, cx),
        }
    }

    // ---- Commands ----

    pub fn run(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        if self.pad.is_some() {
            if c == Cmd::Escape { self.close_pad(window, cx) }
            if matches!(c, Cmd::NextField | Cmd::PreviousField) { self.tab_within(&self.home(), c == Cmd::PreviousField, window, cx) }
            return;
        }
        if self.dialog.is_some() {
            if matches!(c, Cmd::NextField | Cmd::PreviousField) { self.tab_within(&self.home(), c == Cmd::PreviousField, window, cx) }
            // Enter presses a dialog's main button. In its text fields the field does that itself.
            if c == Cmd::FinishShape { return self.press(0, window, cx) }
            if c == Cmd::Escape {
                self.quitting = false;
                self.close_dialog(window, cx);
            }
            return;
        }
        // Whatever is asked for, what is being typed on the page is kept first; how it looks can
        // change while typing goes on.
        if !matches!(c, Cmd::Bold | Cmd::Italic | Cmd::Bigger | Cmd::Smaller | Cmd::AlignLeft | Cmd::AlignCenter | Cmd::AlignRight | Cmd::TextLook | Cmd::ZoomIn | Cmd::ZoomOut) && self.typing.is_some() {
            self.keep_typing(window, cx);
            if c == Cmd::Escape {
                return;
            }
        }
        if !matches!(c, Cmd::ZoomIn | Cmd::ZoomOut | Cmd::NextField | Cmd::PreviousField) && self.filling.is_some() {
            // Escape leaves the field as it was.
            if c == Cmd::Escape {
                self.filling = None;
                window.focus(&self.focus, cx);
                return cx.notify();
            }
            self.keep_filling(window, cx);
        }
        if !self.may(c, window, cx) {
            return;
        }
        match c {
            Cmd::NextArea | Cmd::PreviousArea => return self.next_area(c == Cmd::PreviousArea, window, cx),
            Cmd::NextField | Cmd::PreviousField if self.next_control(c == Cmd::PreviousField, window, cx) => return,
            // From a control, back to the page. Those of the search panel close it, as its fields do.
            Cmd::Escape if !self.focus.is_focused(window) && self.card.is_none() && !(t_find_open(self) && self.find_bar.contains_focused(window, cx)) => return window.focus(&self.focus, cx),
            Cmd::Open => return self.ask_files("Open", true, window, cx, |m, f, w, cx| m.open_files(f, w, cx)),
            Cmd::Quit => {
                if self.may_quit(window, cx) {
                    window.remove_window();
                }
                return;
            }
            Cmd::Theme(m) => {
                self.settings.mode = m;
                self.settings.save();
                return cx.notify();
            }
            Cmd::Sidebar => {
                self.settings.sidebar = !self.settings.sidebar;
                self.settings.save();
                return cx.notify();
            }
            Cmd::DarkPages => {
                self.settings.dark_pages = !self.settings.dark_pages;
                self.settings.save();
                return cx.notify();
            }
            Cmd::NewWindow => return open_window(cx, vec![], false).detach(),
            Cmd::FullScreen => return window.toggle_fullscreen(),
            Cmd::Escape if window.is_fullscreen() && self.tool == Tool::Select && self.draft.is_none() && self.card.is_none() && !t_find_open(self) => return window.toggle_fullscreen(),
            // The page is opened in the browser: Documents itself never goes online.
            Cmd::Updates => return cx.open_url(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases")),
            Cmd::Shortcuts => {
                let mut d = Dialog::new("Keyboard shortcuts", &["Close"], |_, _, _, _, _| Said::Close, cx);
                let mut seen = HashSet::new();
                for (_, c) in crate::commands::KEYS {
                    let name = crate::commands::name_of(*c);
                    if seen.insert(name) {
                        d = d.fact(name, crate::commands::keys_of(*c).unwrap_or_default());
                    }
                }
                return self.show(d, window, cx);
            }
            Cmd::About => {
                let d = Dialog::new("Documents", &["Close"], |_, _, _, _, _| Said::Close, cx)
                    .fact("Version", env!("CARGO_PKG_VERSION")).note("A fast PDF reader and editor for Windows and Mac. Documents stay on this computer: nothing is sent anywhere.")
                    .note("Built with open-source software; the NOTICE file that comes with Documents names it.");
                return self.show(d, window, cx);
            }
            Cmd::SplitView => {
                self.toggle_split();
                return cx.notify();
            }
            Cmd::NewBlank | Cmd::NewFromPictures | Cmd::NewFromClipboard | Cmd::Scan => {
                self.convert_command(c, window, cx);
                return cx.notify();
            }
            Cmd::Close => return self.close_tab(self.at, window, cx),
            Cmd::NextTab if !self.tabs.is_empty() => return self.select_tab((self.at + 1) % self.tabs.len(), window, cx),
            Cmd::PreviousTab if !self.tabs.is_empty() => return self.select_tab((self.at + self.tabs.len() - 1) % self.tabs.len(), window, cx),
            _ => {}
        }
        let v = self.view_size();
        let Some(t) = self.tab_mut().filter(|t| t.snap.is_some()) else { return };
        let (page, zoom) = (t.page(), t.zoom);
        match c {
            Cmd::Save => {
                if t.snap.as_ref().is_some_and(|s| s.modified) {
                    self.save(None, SaveKind::Normal, false, window, cx);
                } else {
                    self.say("There are no changes to save", false, cx);
                }
            }
            Cmd::Print => self.ask_print(cx),
            Cmd::SaveAs => self.save_as(SaveKind::Normal, false, window, cx),
            Cmd::Undo if t.snap.as_ref().is_some_and(|s| s.can_undo) => self.edit(Changed::All, |s| s.undo(), cx),
            Cmd::Redo if t.snap.as_ref().is_some_and(|s| s.can_redo) => self.edit(Changed::All, |s| s.redo(), cx),
            Cmd::Copy => if !self.copy_held(cx) { self.copy_selection(cx) },
            Cmd::SelectAll => self.select_all(cx),
            Cmd::Delete => if !self.delete_held(cx) { self.delete_picked(cx) },
            Cmd::Replace => self.open_replace(window, cx),
            Cmd::Find => self.open_find(window, cx),
            Cmd::FindNext => self.find_step(false, cx),
            Cmd::FindPrevious => self.find_step(true, cx),
            Cmd::NextField | Cmd::PreviousField => return self.next_field(c == Cmd::PreviousField, window, cx),
            Cmd::UseField => if !self.press_field(window, cx) { return self.run(Cmd::Next, window, cx) },
            Cmd::GoTo => {
                let f = self.page_field.clone();
                f.update(cx, |f, cx| f.set((page + 1).to_string(), cx));
                window.focus(&f.read(cx).focus.clone(), cx);
            }
            Cmd::First => self.go_to(0, None, true, cx),
            Cmd::Last => self.go_to(usize::MAX, None, true, cx),
            Cmd::Next => {
                let row = t.layout.row_of(page) + 1;
                if row < t.layout.rows() {
                    let p = t.layout.first_of(row);
                    self.go_to(p, None, false, cx);
                }
            }
            Cmd::Previous => {
                let p = t.layout.first_of(t.layout.row_of(page).saturating_sub(1));
                self.go_to(p, None, false, cx);
            }
            Cmd::Back => self.walk(true, cx),
            Cmd::Forward => self.walk(false, cx),
            Cmd::ZoomIn => self.zoom_to(step_zoom(zoom, true), None, cx),
            Cmd::ZoomOut => self.zoom_to(step_zoom(zoom, false), None, cx),
            // One point is 1/72 inch and one window pixel 1/96: the size it prints at.
            Cmd::ActualSize => self.zoom_to(96.0 / 72.0, None, cx),
            Cmd::FitWidth => self.fit_to(Fit::Width, cx),
            Cmd::FitPage => self.fit_to(Fit::Page, cx),
            Cmd::Spread(s) => {
                t.layout = Layout::new(t.layout.sizes().to_vec(), s, t.layout.turn());
                t.start = Some((page, 0.0));
                t.clamp(v);
            }
            Cmd::ViewLeft | Cmd::ViewRight => self.turn_view(if c == Cmd::ViewLeft { 3 } else { 1 }, window, cx),
            Cmd::Show(p) => {
                self.panel = p;
                self.settings.sidebar = true;
            }
            Cmd::Use(tool) => {
                self.tool = if self.tool == tool { Tool::Select } else { tool };
                self.draft = None;
                self.plan = None;
                if let Some(t) = self.tab_mut() {
                    t.content.held = None;
                    t.picked = None;
                }
                if self.editing() && let Some(t) = self.tab_mut() {
                    t.sel = None;
                }
                self.use_on_selection(cx);
            }
            Cmd::Properties => self.show_properties(window, cx),
            Cmd::Escape => {
                if self.draft.take().is_none() && self.card.take().is_none() {
                    if t_find_open(self) {
                        self.close_find(window, cx);
                    } else if let Some(t) = self.tab_mut() {
                        if t.content.held.take().is_none() && t.sel.take().is_none() && t.picked.take().is_none() {
                            self.tool = Tool::Select;
                        }
                    }
                }
                window.focus(&self.focus, cx);
            }
            c if self.convert_command(c, window, cx) || self.compare_command(c, window, cx) || self.measure_command(c, window, cx) => {}
            c if self.edit_command(c, window, cx) => {}
            c if self.form_command(c, window, cx) || self.protect_command(c, window, cx) => {}
            c => drop(self.organise(c, window, cx) || self.share_comments(c, window, cx)),
        }
        cx.notify();
    }

    fn show_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((t, d)) = self.tab().zip(self.doc()) else { return };
        let i = d.info();
        let size = d.page_size(t.page()).map_or(String::new(), |s| format!("{:.0} × {:.0} mm", s.w / 72.0 * 25.4, s.h / 72.0 * 25.4));
        let bytes = t.path.as_ref().and_then(|p| std::fs::metadata(p).ok()).map_or("Not saved yet".into(), |m| bytes_text(m.len()));
        let facts = [
            ("File", t.path.as_ref().map_or("Not saved yet".into(), |p| p.display().to_string())),
            ("Size", bytes),
            ("Pages", format!("{} (this one {size})", t.layout.pages())),
            ("PDF version", i.pdf_version),
            ("Protected", if i.encrypted { "Yes" } else { "No" }.into()),
            ("Made with", i.creator.or(i.producer).unwrap_or_else(|| "Not given".into())),
        ];
        let was = [i.title, i.author, i.subject, i.keywords].map(Option::unwrap_or_default);
        let old = was.clone();
        let mut dialog = Dialog::new("Document properties", &["OK", "Cancel"], move |m, b, v, _, cx| {
            let keys = ["Title", "Author", "Subject", "Keywords"];
            let changes: Vec<_> = (0..4).filter(|i| v[*i].text() != old[*i]).map(|i| (keys[i].to_string(), Some(v[i].text().to_string()).filter(|t| !t.is_empty()))).collect();
            if b == 0 && !changes.is_empty() {
                m.edit(Changed::Nothing, move |s| s.apply(documents_core::ops::edit::Op::SetMetadata { changes, clear: false, strip_xmp: false }).map(drop), cx);
            }
            Said::Close
        }, cx);
        for (k, v) in ["Title", "Author", "Subject", "Keywords"].into_iter().zip(&was) {
            dialog = dialog.text(k, v, cx);
        }
        for (k, v) in facts {
            dialog = dialog.fact(k, v);
        }
        self.show(dialog, window, cx);
    }
}

/// A fault inside a job is reported like any failure, so the window never waits for it.
pub fn guarded<T>(f: impl FnOnce() -> Done<T>) -> Done<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(documents_core::core::Error::new(documents_core::core::ErrorKind::Unsupported, "something went wrong inside Documents. Your document on disk is unchanged")))
}

fn t_find_open(m: &Main) -> bool {
    m.tab().is_some_and(|t| t.find.open)
}

pub fn bytes_text(n: u64) -> String {
    match n {
        0..1_000 => format!("{n} bytes"),
        1_000..1_000_000 => format!("{:.0} KB", n as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.2} GB", n as f64 / 1e9),
    }
}

/// The session as the window should show it: a snapshot, and the sizes that may be new.
fn seen(s: &Session, changed: Changed) -> (Snapshot, Vec<(usize, Size)>) {
    let snap = s.snapshot(changed);
    let sizes = match &snap.changed {
        Changed::All => snap.doc.page_sizes().into_iter().enumerate().collect(),
        Changed::Pages(p) => p.iter().filter_map(|p| Some((*p, snap.doc.page_size(*p).ok()?))).collect(),
        Changed::Nothing => vec![],
    };
    (snap, sizes)
}

impl Tab {
    /// The page the reader is on: the one a third of the way down the view.
    pub fn page(&self) -> usize {
        let row = self.layout.row_at(self.y + GAP * 3.0, self.zoom);
        // Nearly scrolled away: the next one is what is being read.
        let next = row + 1;
        let gone = next < self.layout.rows() && self.layout.row_top(row, self.zoom) < self.y && self.layout.row_top(next, self.zoom) - self.y < self.tall / 3.0;
        self.layout.first_of(if gone { next } else { row })
    }
    /// The page and how far down it, in points.
    pub fn turn(&mut self, turn: crate::layout::Turn) {
        self.start = Some((self.page(), 0.0));
        self.layout = Layout::new(self.layout.sizes().to_vec(), self.layout.spread(), turn);
    }
    fn here(&self) -> (usize, f64) {
        let p = self.page();
        (p, (self.y - self.layout.row_top(self.layout.row_of(p), self.zoom) + GAP) / self.zoom)
    }
    /// How wide the document is drawn in a view `v` wide.
    pub fn wide(&self, v: f64) -> f64 {
        self.layout.width(self.zoom).max(v)
    }
    pub fn clamp(&mut self, v: (f64, f64)) {
        self.x = self.x.clamp(0.0, (self.wide(v.0) - v.0).max(0.0));
        self.y = self.y.clamp(0.0, (self.layout.height(self.zoom) - v.1).max(0.0));
    }
    /// Settle zoom and place for a view of this size (after opening, resizing, an edit).
    pub fn settle(&mut self, v: (f64, f64)) {
        if v.0 < 1.0 || self.layout.pages() == 0 {
            return;
        }
        self.tall = v.1;
        let start = self.start.take();
        let page = start.map_or_else(|| self.page(), |s| s.0);
        if let Some(z) = self.layout.fit(self.fit, page, v).filter(|z| (z - self.zoom).abs() > 1e-6) {
            let mid = self.layout.row_top(self.layout.row_of(page), self.zoom);
            let down = (self.y - mid) / self.zoom;
            self.zoom = z;
            self.y = self.layout.row_top(self.layout.row_of(page), z) + down * z;
        }
        if let Some((page, down)) = start {
            self.y = self.layout.row_top(self.layout.row_of(page), self.zoom) - GAP + down;
        }
        // Pages are centred, so when the widest gets wider all of them move: go along.
        let over = (self.wide(v.0) - v.0).max(0.0);
        self.x += (over - std::mem::replace(&mut self.over, over)) / 2.0;
        self.clamp(v);
    }
    pub fn zoom_about(&mut self, zoom: f64, about: (f64, f64), v: (f64, f64)) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let row = self.layout.row_at(self.y + about.1, self.zoom);
        let down = (self.y + about.1 - self.layout.row_top(row, self.zoom)) / self.zoom;
        let side = (self.x + about.0 - self.wide(v.0) / 2.0) / self.zoom;
        self.zoom = zoom;
        self.y = self.layout.row_top(row, zoom) + down * zoom - about.1;
        self.x = self.wide(v.0) / 2.0 + side * zoom - about.0;
        self.over = (self.wide(v.0) - v.0).max(0.0);
        self.clamp(v);
    }
}

impl Focusable for Main {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = Colors::of(self.settings.mode, window);
        self.colors = c;
        cx.set_global(Current(c));
        div()
            // While the keyboard is at no control, a screen reader is told it is at the page.
            .id("window").role(Role::Group).aria_label("Documents")
            .key_context("Main")
            .track_focus(&self.focus)
            .size_full().relative().flex().flex_col()
            .bg(c.surface).text_color(c.text).text_size(px(12.5)).line_height(px(18.))
            .font_family(if cfg!(windows) { "Segoe UI" } else { ".SystemUIFont" })
            .on_action(cx.listener(|m, a: &Run, w, cx| m.run(a.0, w, cx)))
            .on_action(cx.listener(|m, a: &Press, w, cx| m.press(a.0, w, cx)))
            .on_drop(cx.listener(|m, p: &ExternalPaths, w, cx| m.open_files(p.paths().to_vec(), w, cx)))
            .when(!window.is_fullscreen(), |d| d.child(self.tab_bar(c, cx)).child(self.ribbon_view(c, cx)))
            .child(div().flex_1().min_h_0().flex()
                .children(if window.is_fullscreen() { None } else { self.side_view(c, window, cx) })
                .children(self.split_view(c, cx))
                .child(div().flex_1().min_w_0().h_full().flex().flex_col()
                    // Named as the document beside it is, so that both start at one height.
                    .when(self.split.is_some(), |d| d.children(self.tab().map(|t| div().h(px(28.)).flex_none().flex().items_center().px_3().bg(c.surface).border_b_1().border_color(c.line)
                        .child(div().flex_1().truncate().child(t.name.clone())))))
                    .child(div().flex_1().min_h_0().flex().child(if self.grid && self.tab().is_some_and(|t| t.snap.is_some()) { self.page_grid(c, cx) } else { self.page_view(c, window, cx) }))))
            .child(self.status_bar(c, cx))
            .children(self.toast.clone().map(|(t, bad, _)| div().absolute().bottom(px(44.)).left_0().right_0().flex().justify_center()
                .child(div().px_4().py_2().max_w(px(560.)).rounded_lg().shadow_lg().bg(if bad { c.danger } else { c.text }).text_color(c.surface).child(t))))
            .child(self.spoken())
            .children(self.pad_view(c, cx))
            .children(self.dialog_view(c, cx))
    }
}
