//! The drawn pages: the engine draws tiles on its own threads, another thread turns them into
//! images, and the window only places them. A page that changed keeps its old picture until the
//! new one is ready.

use crate::layout::Place;
use axpdf_document::core::{Document, PageRenderer, PageTheme, TILE, TileJob, TileKey, TileKind};
use gpui::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};

struct Shown {
    image: Arc<RenderImage>,
    w: u32,
    h: u32,
    used: u64,
    /// The page has changed since: drawn until its new picture arrives.
    old: bool,
}

struct Ready {
    key: TileKey,
    image: Arc<RenderImage>,
    w: u32,
    h: u32,
}

/// Images held for the window. The engine's own cache is only a passage: tiles are taken out.
const BUDGET: usize = 224 << 20;
const PREVIEW: f32 = 400.0;

pub struct Tiles {
    renderer: Arc<PageRenderer>,
    shown: HashMap<TileKey, Shown>,
    bytes: usize,
    tick: u64,
    wanted: Arc<Mutex<Vec<TileKey>>>,
    ready: mpsc::Receiver<Ready>,
    asked: Vec<TileKey>,
    dead: Vec<Arc<RenderImage>>,
}

impl Tiles {
    /// `wake` is called from another thread when tiles are ready to place.
    pub fn new(wake: impl Fn() + Send + 'static) -> Tiles {
        let renderer = Arc::new(PageRenderer::new(0, 64 << 20));
        let wanted: Arc<Mutex<Vec<TileKey>>> = Default::default();
        let (ring, rung) = mpsc::channel::<()>();
        let ring = Mutex::new(ring);
        renderer.set_notify(move || {
            let _ = ring.lock().unwrap().send(());
        });
        let (tx, ready) = mpsc::channel();
        let (r, w) = (Arc::downgrade(&renderer), wanted.clone());
        std::thread::Builder::new()
            .name("tiles".into())
            .spawn(move || {
                while rung.recv().is_ok() {
                    while rung.try_recv().is_ok() {}
                    let Some(r) = r.upgrade() else { return };
                    let keys = w.lock().unwrap().clone();
                    let mut any = false;
                    for key in keys {
                        let Some(t) = r.take(&key) else { continue };
                        let (w, h) = (t.bitmap.width, t.bitmap.height);
                        let mut d = t.bitmap.data;
                        if let (true, Some(c)) = (d.is_empty(), t.solid) {
                            d = c.repeat((w * h) as usize);
                        }
                        for q in d.as_chunks_mut::<4>().0 {
                            q.swap(0, 2); // the window's pixels are blue first
                        }
                        let Some(buf) = image::RgbaImage::from_raw(w, h, d) else { continue };
                        let image = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)]));
                        if tx.send(Ready { key, image, w, h }).is_err() {
                            return;
                        }
                        any = true;
                    }
                    if any {
                        wake();
                    }
                }
            })
            .expect("a thread for tiles");
        Tiles { renderer, shown: HashMap::new(), bytes: 0, tick: 0, wanted, ready, asked: vec![], dead: vec![] }
    }

    fn size(s: &Shown) -> usize {
        (s.w * s.h * 4) as usize
    }
    fn drop_shown(&mut self, s: Shown) {
        self.bytes -= Self::size(&s);
        self.dead.push(s.image);
    }

    /// An edit replaced document `from` with `to`. `same(page)` says whether that page looks as it did.
    pub fn replace(&mut self, from: u64, to: u64, same: impl Fn(usize) -> bool) {
        let keys: Vec<_> = self.shown.keys().filter(|k| k.doc == from).copied().collect();
        for k in keys {
            let mut s = self.shown.remove(&k).expect("listed");
            s.old |= !same(k.page as usize);
            if let Some(gone) = self.shown.insert(TileKey { doc: to, ..k }, s) {
                self.drop_shown(gone);
            }
        }
        self.renderer.forget(from);
    }

    pub fn forget(&mut self, doc: u64) {
        let keys: Vec<_> = self.shown.keys().filter(|k| k.doc == doc).copied().collect();
        for k in keys {
            let s = self.shown.remove(&k).expect("listed");
            self.drop_shown(s);
        }
        self.renderer.forget(doc);
    }

    /// Start a frame: take in what is ready.
    pub fn begin(&mut self, window: &mut Window) {
        self.tick += 1;
        self.asked.clear();
        for i in self.dead.drain(..) {
            let _ = window.drop_image(i);
        }
        while let Ok(r) = self.ready.try_recv() {
            let new = Shown { image: r.image, w: r.w, h: r.h, used: self.tick, old: false };
            self.bytes += Self::size(&new);
            if let Some(s) = self.shown.insert(r.key, new) {
                self.drop_shown(s);
            }
        }
    }

    fn place(&mut self, key: TileKey, at: Bounds<Pixels>, clip: Bounds<Pixels>, window: &mut Window) -> (bool, bool) {
        let Some(s) = self.shown.get_mut(&key) else { return (false, false) };
        s.used = self.tick;
        if at.intersects(&clip) {
            let _ = window.paint_image(at, at, Corners::default(), s.image.clone(), 0, false);
        }
        (true, !s.old)
    }

    fn preview_key(doc: &Document, page: usize, w: f32, h: f32, theme: PageTheme) -> TileKey {
        TileKey::preview(doc.id(), page, (PREVIEW / w.max(h)).min(1.0)).with_theme(theme).with_layers(doc.layer_generation())
    }

    /// Draw `page` at `r` (from `origin`), and add to `jobs` what isn't ready.
    /// Returns whether everything on screen is sharp.
    pub fn page(&mut self, doc: &Document, page: usize, r: Place, origin: Point<Pixels>, clip: Bounds<Pixels>, zoom: f64, theme: PageTheme, window: &mut Window, jobs: &mut Vec<TileJob>) -> bool {
        let sf = window.scale_factor();
        let (w, h) = ((r.w / zoom) as f32, (r.h / zoom) as f32);
        // Whole device pixels, or every tile is blurred by half a pixel.
        let snap = |v: f64| px(((v as f32) * sf).round() / sf);
        let o = point(origin.x + snap(r.x), origin.y + snap(r.y));
        let whole = Bounds::new(o, size(px(r.w as f32), px(r.h as f32)));
        window.paint_quad(fill(whole, { let [r, g, b, _] = theme.paper(); rgb(u32::from_be_bytes([0, r, g, b])) }));
        let pk = Self::preview_key(doc, page, w, h, theme);
        if !self.place(pk, whole, clip, window).1 {
            jobs.push(TileJob { doc: doc.clone(), key: pk });
        }
        let scale = TileKey::quantize(zoom as f32 * sf) as f32 / 256.0;
        let t = TILE as f32 * (zoom as f32) / scale; // a tile's side in window pixels
        let (cols, rows) = (((w * scale).ceil() as u32).div_ceil(TILE).max(1), ((h * scale).ceil() as u32).div_ceil(TILE).max(1));
        let range = |a: Pixels, b: Pixels, at: Pixels, n: u32| {
            let first = (f32::from(a - at) / t).floor().max(0.0) as u32;
            let last = (f32::from(b - at) / t).floor().max(0.0) as u32;
            first..(last + 1).min(n)
        };
        let mut sharp = true;
        for row in range(clip.top(), clip.bottom(), o.y, rows) {
            for col in range(clip.left(), clip.right(), o.x, cols) {
                let k = TileKey::tile(doc.id(), page, scale, col, row).with_theme(theme).with_layers(doc.layer_generation());
                let (tw, th) = self.shown.get(&k).map_or((0, 0), |s| (s.w, s.h));
                let to_px = zoom as f32 / scale;
                let at = Bounds::new(o + point(px(col as f32 * t), px(row as f32 * t)), size(px(tw as f32 * to_px), px(th as f32 * to_px)));
                if !self.place(k, at, clip, window).1 {
                    sharp = false;
                    jobs.push(TileJob { doc: doc.clone(), key: k });
                }
            }
        }
        sharp
    }

    /// A small picture of a page, for the page list.
    pub fn thumb(&mut self, doc: &Document, page: usize, points: (f32, f32), at: Bounds<Pixels>, theme: PageTheme, window: &mut Window, jobs: &mut Vec<TileJob>) {
        let k = Self::preview_key(doc, page, points.0, points.1, theme);
        if !self.place(k, at, at, window).1 {
            jobs.push(TileJob { doc: doc.clone(), key: k });
        }
    }

    /// Ask for a page's small picture before it scrolls into view.
    pub fn ahead(&self, doc: &Document, page: usize, points: (f32, f32), theme: PageTheme, jobs: &mut Vec<TileJob>) {
        let k = Self::preview_key(doc, page, points.0, points.1, theme);
        if !self.shown.get(&k).is_some_and(|s| !s.old) {
            jobs.push(TileJob { doc: doc.clone(), key: k });
        }
    }

    /// End a frame: small pictures first, so that nothing is blank, then the sharp tiles.
    pub fn end(&mut self, mut jobs: Vec<TileJob>) {
        jobs.sort_by_key(|j| !matches!(j.key.kind, TileKind::Preview));
        *self.wanted.lock().unwrap() = jobs.iter().map(|j| j.key).collect();
        self.renderer.want(jobs);
        if self.bytes > BUDGET {
            let mut old: Vec<_> = self.shown.iter().filter(|(_, s)| s.used < self.tick).map(|(k, s)| (s.used, *k)).collect();
            old.sort_by_key(|o| o.0);
            for (_, k) in old {
                if self.bytes <= BUDGET * 9 / 10 {
                    break;
                }
                let s = self.shown.remove(&k).expect("listed");
                self.drop_shown(s);
            }
        }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }
}
