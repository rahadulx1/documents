//! Reading the text of scans, cleaning them, writing other kinds of file, making documents from
//! pictures, making files smaller, and comparing two documents. Everything here that can take
//! long can be cancelled, and none of it needs the session's thread but the last step that
//! changes the document.

use crate::Session;
use reader_core::compare::{self, Data, Event, PagePair};
use reader_core::document::OcrParams;
use reader_core::ocr::{OcrCache, OcrEngine};
use reader_core::{CancelToken, Document, Error, ErrorKind, RenderRequest, Result};
use reader_export::images::{PageImageFormat, render_page_image};
use reader_ops::edit::{ImageInput, PageSize, images_to_pdf};
use reader_ops::edit::page_images;
use reader_ops::edit::{LayerWord, Op, SaveOptions, ScanPage};
use reader_ops::inspect::{ExtractMode, Inspector, PixelData};
use reader_ops::pdf::{Data as Stored, EditDoc, durable};
use reader_ops::Bytes;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

pub use reader_core::compare::{Kind, Subject};
pub use reader_ops::edit::compress::{Level, Reduced};
pub use reader_scan as scan;

type Box4 = [f64; 4];

fn io(e: impl ToString) -> Error {
    Error::new(ErrorKind::Io, e.to_string())
}

// ---- Recognising text ----

/// Reads scanned pages with the recogniser of the system.
pub struct Reader {
    engine: OcrEngine,
    cache: Option<OcrCache>,
}

/// What recognising made of the pages asked for.
#[derive(Default)]
pub struct Recognised {
    pub pages: Vec<(usize, Vec<LayerWord>)>,
    /// Pages that already have text, or no picture to read.
    pub skipped: usize,
    /// Pictures of pages in which no word was found.
    pub blank: usize,
    pub failed: usize,
    pub cancelled: bool,
}

impl Reader {
    /// `language`: a tag such as `de`, or none to have it told by the text. Pages read are kept in
    /// `cache` (only for a document that [`Session::is_untouched`]), so a crash or another try doesn't read them again.
    pub fn new(language: Option<&str>, cache: Option<PathBuf>) -> Result<Reader> {
        let engine = OcrEngine::platform_default(None, language.map(str::to_owned).into_iter().collect(), false).map_err(|e| {
            let why = if cfg!(windows) { "Windows can't recognise text in this language yet. Its text recognition is added in Settings, under Time & language, Language & region, in the language's options".to_string() } else { e.message };
            Error::new(ErrorKind::Unsupported, why)
        })?;
        Ok(Reader { engine, cache: cache.map(|d| OcrCache::new(d, OcrCache::DEFAULT_MAX_BYTES)) })
    }

    /// Read `pages`, two at a time: more would hold more of these large pictures at once. When
    /// cancelled, what was read until then is returned.
    pub fn read(&self, doc: &Document, pages: &[usize], cancel: &CancelToken, at: &(dyn Fn(usize) + Sync)) -> Recognised {
        let (next, done, out) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(Recognised::default()));
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    while !cancel.is_cancelled() {
                        let Some(&p) = pages.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                        let read = || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.page(doc, p, cancel))).unwrap_or_else(|_| Err(Error::new(ErrorKind::Unsupported, "the page can't be read")));
                        let mut got = read();
                        // The system's recogniser refuses now and then when the computer is short of
                        // memory or still getting it ready: once more, a little later.
                        if got.as_ref().is_err_and(|e| e.kind != ErrorKind::Cancelled) && !cancel.is_cancelled() {
                            std::thread::sleep(std::time::Duration::from_secs(1));
                            got = read();
                        }
                        let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
                        match got {
                            Ok(None) => o.skipped += 1,
                            Ok(Some(w)) if w.is_empty() => o.blank += 1,
                            Ok(Some(w)) => o.pages.push((p, w)),
                            Err(e) if e.kind == ErrorKind::Cancelled => {}
                            Err(_) => o.failed += 1,
                        }
                        drop(o);
                        at(done.fetch_add(1, Ordering::Relaxed) + 1);
                    }
                });
            }
        });
        let mut o = out.into_inner().unwrap_or_else(|e| e.into_inner());
        o.pages.sort_by_key(|p| p.0);
        o.cancelled = cancel.is_cancelled();
        o
    }

    fn page(&self, doc: &Document, page: usize, cancel: &CancelToken) -> Result<Option<Vec<LayerWord>>> {
        if doc.ocr_regions(page)?.is_empty() {
            return Ok(None);
        }
        let got = doc.recognize_cached(page, &self.engine, OcrParams::default(), self.cache.as_ref(), cancel)?;
        let words = LayerWord::from_ocr(&got);
        doc.forget_ocr(page);
        Ok(Some(words))
    }
}

/// A scan straightened and cleaned, and its page.
pub type Cleaned = (usize, ScanPage);

/// The scan that is all of page `page`, straightened, or `None` when there is nothing to do: no
/// scan, text already laid over it, or a scan that is straight.
pub fn clean_scan(ed: &EditDoc, doc: &Document, page: usize) -> Result<Option<Cleaned>> {
    use reader_scan::process::{ColourChoice, Options, process};
    let size = doc.page_size(page)?;
    let (w, h) = (size.w as f64, size.h as f64);
    let drawn = page_images::list(ed, page)?;
    let [one] = &drawn[..] else { return Ok(None) };
    let r = one.rect;
    if one.inline || one.in_form || !one.axis_aligned || (r[2] - r[0]) * (r[3] - r[1]) < 0.8 * w * h || !doc.text_page(page)?.chars.is_empty() {
        return Ok(None);
    }
    let look = Inspector::from_document(doc).ok_or_else(|| io("the page can't be read"))?;
    let hits = look.page_image_hits(page)?;
    let Some(hit) = hits.first() else { return Ok(None) };
    let id = hit.info.id.clone();
    let get = |mode| look.extract_image(page, &id, mode, Some(120_000_000));
    let raw = |p| if let Some((_, PixelData::Raw { width, height, channels: c @ (1 | 3), data })) = p {
        Some(scan::Image { format: scan::Format::Raw(if c == 1 { scan::Pixels::Grey8 } else { scan::Pixels::Rgb8 }), width, height, data })
    } else {
        None
    };
    let image = match get(ExtractMode::Original)? {
        Some((_, PixelData::Encoded { bytes, ext })) if ext.contains("jp") && !ext.contains("jp2") && !ext.contains("jpx") => scan::Image::jpeg(bytes),
        p => raw(p),
    };
    let Some(image) = (match image { Some(i) => Some(i), None => raw(get(ExtractMode::Decoded)?) }) else { return Ok(None) };
    // A page shown on its side was scanned that way.
    let across = if (image.width > image.height) == (r[2] - r[0] > r[3] - r[1]) { r[2] - r[0] } else { r[3] - r[1] };
    let dpi = (image.width as f64 * 72.0 / across.max(1.0)) as f32;
    let scanned = scan::Page { page: 0, side: scan::Side::Front, image, dpi: [dpi, dpi], blank: None };
    let made = process(&scanned, &Options { straighten: true, crop: false, upright: false, detect_blank: true, colour: ColourChoice::Auto, keep_device_images: false }).map_err(io)?;
    Ok((made.skew != 0.0).then(|| (page, made.scan_page())))
}

/// Pictures made one after another, kept in a file rather than in memory: a long document's scans
/// together are larger than what there is.
#[derive(Default)]
pub struct Shelf {
    file: Option<std::fs::File>,
    len: usize,
    pages: Vec<(usize, ScanPage, usize)>,
}

impl Shelf {
    pub fn add(&mut self, page: usize, mut scan: ScanPage) -> Result<()> {
        let Stored::Bytes(b) = std::mem::replace(&mut scan.data, Stored::Bytes(Vec::new().into())) else { return Err(io("the picture isn't in memory")) };
        if self.file.is_none() {
            self.file = Some(tempfile::tempfile().map_err(io)?);
        }
        self.file.as_mut().expect("just made").write_all(&b).map_err(io)?;
        self.pages.push((page, scan, b.len()));
        self.len += b.len();
        Ok(())
    }
    pub fn len(&self) -> usize {
        self.pages.len()
    }
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }
    /// The pictures in the order of their pages, their bytes read from the file as needed.
    pub fn done(self) -> Result<Vec<Cleaned>> {
        let Some(file) = self.file else { return Ok(vec![]) };
        // The file is this program's alone, and gone when the last picture is.
        let bytes = std::sync::Arc::new(Bytes::Mapped(unsafe { memmap2::Mmap::map(&file) }.map_err(io)?));
        let mut off = 0;
        let mut out: Vec<Cleaned> = self.pages.into_iter().map(|(p, scan, len)| {
            let data = Stored::Shared { bytes: bytes.clone(), off, len };
            off += len;
            (p, ScanPage { data, ..scan })
        }).collect();
        out.sort_by_key(|p| p.0);
        Ok(out)
    }
}

/// Straighten the scans among `pages`, two at a time. Also how many couldn't be read.
pub fn clean_scans(ed: &EditDoc, doc: &Document, pages: &[usize], cancel: &CancelToken, at: &(dyn Fn(usize) + Sync)) -> Result<(Vec<Cleaned>, usize)> {
    let (next, done, bad, shelf) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new((Shelf::default(), None)));
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| {
                while !cancel.is_cancelled() {
                    let Some(&p) = pages.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| clean_scan(ed, doc, p))) {
                        Ok(Ok(Some((p, scan)))) => {
                            let mut g = shelf.lock().unwrap_or_else(|e| e.into_inner());
                            if let Err(e) = g.0.add(p, scan) {
                                g.1 = Some(e);
                                return;
                            }
                        }
                        Ok(Ok(None)) => {}
                        _ => _ = bad.fetch_add(1, Ordering::Relaxed),
                    }
                    at(done.fetch_add(1, Ordering::Relaxed) + 1);
                }
            });
        }
    });
    match shelf.into_inner().unwrap_or_else(|e| e.into_inner()) {
        (_, Some(e)) => Err(e),
        (s, None) => Ok((s.done()?, bad.into_inner())),
    }
}

/// A page as it came from the scanner, made ready for a document. `None`: it is blank, and those
/// aren't wanted.
pub fn ready_scan(page: &scan::Page, straighten: bool, keep_blank: bool) -> Result<Option<ScanPage>> {
    use reader_scan::process::{ColourChoice, Options, process};
    let made = process(page, &Options { straighten, crop: straighten, upright: false, detect_blank: !keep_blank, colour: ColourChoice::Auto, keep_device_images: !straighten }).map_err(io)?;
    Ok((keep_blank || !made.blank).then(|| made.scan_page()))
}

impl Session {
    /// Lay recognised words unseen over their scans: one step to undo.
    pub fn lay_text(&mut self, pages: Vec<(usize, Vec<LayerWord>)>) -> Result<()> {
        self.at_once(pages.into_iter().map(|(page, words)| Op::AddTextLayer { page, words }).collect())
    }

    pub fn put_scans(&mut self, scans: Vec<Cleaned>) -> Result<()> {
        self.at_once(vec![Op::ReplaceScans(scans)])
    }

    /// Many changes, shown once at the end; all of them or none.
    fn at_once(&mut self, ops: Vec<Op>) -> Result<()> {
        self.as_one(|s| {
            let before = s.steps();
            let mut r = Ok(());
            for op in ops {
                r = s.editor()?.apply(op).map(drop);
                if r.is_err() { break }
            }
            let made = s.steps().saturating_sub(before);
            s.shown_or_undone(made)?;
            r
        })
    }

    /// Whether nothing was changed since the file was opened: then what is kept by the file's
    /// contents holds for its pages.
    pub fn is_untouched(&self) -> bool {
        let s = self.snapshot(crate::Changed::Nothing);
        !s.modified && !s.can_undo && !s.can_redo
    }

    /// The document as it is now, to work on elsewhere: cheap, its data is shared.
    pub fn copy_to_read(&mut self) -> Result<EditDoc> {
        Ok(self.editor()?.clone())
    }
}

// ---- Other kinds of file ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Word,
    Excel,
    /// In reading order, a paragraph a line.
    Text,
    /// Columns and gaps kept with spaces.
    TextAsLaidOut,
    Markdown,
}

#[derive(Debug, Default)]
pub struct Exported {
    pub tables: usize,
    /// Pages without text to write: scans, drawings.
    pub without_text: usize,
    pub failed: usize,
}

/// Put a copy of the file `from` at `to` in one step.
pub fn put_file(from: &Path, to: &Path) -> Result<()> {
    let (tmp, mut f) = durable::create_beside(to, "copy").map_err(io)?;
    let r = std::fs::File::open(from).and_then(|mut s| std::io::copy(&mut s, &mut f)).and_then(|_| f.sync_all());
    drop(f);
    let r = r.and_then(|_| durable::replace(&tmp, to));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.map_err(io)
}

/// Write `made` as `to` in one step, so a file there is replaced whole or not at all.
fn put(to: &Path, made: &[u8]) -> Result<()> {
    let (tmp, mut f) = durable::create_beside(to, "export").map_err(io)?;
    let r = f.write_all(made).and_then(|_| f.sync_all());
    drop(f);
    let r = r.and_then(|_| durable::replace(&tmp, to));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.map_err(io)
}

pub fn export(doc: &Document, pages: &[usize], kind: FileKind, to: &Path, cancel: &CancelToken) -> Result<Exported> {
    use reader_export::{Format, Options, TextMode, files::ImageFiles};
    let mut o = Options::default();
    // A few at a time: each page read holds memory.
    o.threads = 4;
    match kind {
        FileKind::Word => o.format = Format::Docx,
        FileKind::Excel => o.format = Format::Xlsx,
        FileKind::Markdown => o.format = Format::Markdown,
        FileKind::Text => o.format = Format::Text,
        FileKind::TextAsLaidOut => (o.format, o.text_mode, o.page_breaks) = (Format::Text, TextMode::Layout, true),
    }
    let without_text = pages.iter().take_while(|_| !cancel.is_cancelled()).filter(|p| doc.text_page(**p).map_or(true, |t| t.chars.is_empty())).count();
    if without_text == pages.len() {
        return Err(Error::new(ErrorKind::InvalidArgument, "these pages have no text. Recognise it first, with Convert, Recognise text"));
    }
    let look = (kind == FileKind::Markdown).then(|| Inspector::from_document(doc)).flatten();
    let folder = to.with_file_name(format!("{} pictures", to.file_stem().unwrap_or_default().to_string_lossy()));
    let pictures = look.as_ref().map(|i| ImageFiles::for_output(i, &folder, to));
    let mut out = vec![];
    let r = reader_export::export(doc, pages, &o, pictures.as_ref().map(|p| p as &dyn reader_export::ImageWriter), cancel, &mut out)?;
    if kind == FileKind::Excel && r.tables.is_empty() {
        return Err(Error::new(ErrorKind::InvalidArgument, "no tables were found on these pages, and Excel files are made from tables"));
    }
    put(to, &out)?;
    Ok(Exported { tables: r.tables.len(), without_text, failed: r.failed_pages.len() })
}

/// Each page as a picture in the new folder `into`.
pub fn export_pictures(doc: &Document, pages: &[usize], jpeg: bool, dpi: f32, into: &Path, cancel: &CancelToken, at: &dyn Fn(usize)) -> Result<()> {
    std::fs::create_dir(into).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { io("something with that name is there already") } else { io(e) })?;
    let format = if jpeg { PageImageFormat::Jpeg } else { PageImageFormat::Png };
    let wide = doc.page_count().to_string().len();
    for (n, &p) in pages.iter().enumerate() {
        // A poster at 300 dpi would need more memory than there is.
        let size = doc.page_size(p)?;
        let dpi = dpi.min(12_000.0 * 72.0 / size.w.max(size.h).max(1.0));
        let (bytes, _, _) = render_page_image(doc, p, dpi, None, format, 90, cancel)?;
        std::fs::write(into.join(format!("page {:0wide$}.{}", p + 1, format.extension())), bytes).map_err(io)?;
        at(n + 1);
    }
    Ok(())
}

// ---- New documents ----

/// PNG and JPEG pictures as a document, a page each: of the picture's own size, or fitted on A4.
pub fn from_pictures(pictures: Vec<(String, Vec<u8>)>, a4: bool) -> Result<Vec<u8>> {
    let list: Vec<ImageInput> = pictures.into_iter().map(|(name, bytes)| ImageInput { name, bytes }).collect();
    let size = if a4 { PageSize::Fixed { w: 595.28, h: 841.89, margin: 28.0 } } else { PageSize::Natural };
    bytes_of(&images_to_pdf(&list, size)?)
}

/// Scanned pages as a document.
pub fn from_scans(pages: &[ScanPage]) -> Result<Vec<u8>> {
    bytes_of(&reader_ops::edit::scans_to_pdf(pages)?)
}

fn bytes_of(d: &EditDoc) -> Result<Vec<u8>> {
    let mut out = vec![];
    d.save_to(&mut out, &SaveOptions { mode: reader_ops::edit::SaveMode::Rewrite, new_file: true, ..Default::default() })?;
    Ok(out)
}

// ---- Smaller files ----

/// A smaller copy of the document at `to`, opened again to check it.
pub fn reduce(ed: &EditDoc, level: Level, to: &Path, cancel: &CancelToken) -> Result<Reduced> {
    Ok(reader_ops::edit::compress::reduce(ed, level, to, cancel)?)
}

// ---- Comparing ----

/// One difference: what it is, and where on each side (page, places in page space).
#[derive(Clone, Debug)]
pub struct Difference {
    pub kind: Kind,
    pub on: Subject,
    pub old: String,
    pub new: String,
    pub a: Vec<(usize, Vec<Box4>)>,
    pub b: Vec<(usize, Vec<Box4>)>,
}

impl Difference {
    /// The page it's on: the new document's, or the old one's for what is gone.
    pub fn page(&self) -> usize {
        self.b.first().or(self.a.first()).map_or(0, |s| s.0)
    }
}

/// How pages of the two belong together.
#[derive(Clone, Debug, Default)]
pub struct Compared {
    pub list: Vec<Difference>,
    pub pairs: Vec<(Option<usize>, Option<usize>)>,
}

fn boxes(spans: &[compare::Span]) -> Vec<(usize, Vec<Box4>)> {
    spans.iter().map(|s| (s.page, s.rects.iter().map(|r| [r.x0, r.y0, r.x1, r.y1].map(f64::from)).collect())).collect()
}

fn data_of(doc: &Document) -> Data {
    let comments = |p| doc.annots(p).iter().filter(|a| !matches!(a.subtype.as_str(), "Link" | "Widget" | "Popup")).map(|a| compare::Annotation { page: p, subtype: a.subtype.clone(), rect: reader_core::Rect::new(a.rect[0], a.rect[1], a.rect[2], a.rect[3]), contents: a.contents.clone().unwrap_or_default() }).collect::<Vec<_>>();
    Data { forms: vec![], annotations: (0..doc.page_count()).flat_map(comments).collect() }
}

/// Compare `a` (the old one) with `b`: their words and comments, or with `looks` how the pages
/// look, pixel by pixel. `at` is told how much is done, of how much.
pub fn compare_documents(a: &Document, b: &Document, looks: bool, cancel: &CancelToken, at: &dyn Fn(usize, usize)) -> Result<Compared> {
    let o = compare::Options { graphics: !looks, forms: false, annotations: !looks, threads: 4, ..Default::default() };
    let (da, db) = if looks { Default::default() } else { (data_of(a), data_of(b)) };
    let diff = compare::compare(a, b, &da, &db, &o, cancel, |e| if let Event::Progress { done, total } = e { at(done, total) })?;
    let mut out = Compared { list: vec![], pairs: diff.alignment.pages.iter().map(|p| (p.a, p.b)).collect() };
    for c in diff.changes {
        if looks && c.on != Subject::Page {
            continue;
        }
        let side = |s: &Option<compare::Side>| s.as_ref().map(|s| (s.text.clone(), boxes(&s.spans))).unwrap_or_default();
        let ((old, a), (new, b)) = (side(&c.a), side(&c.b));
        out.list.push(Difference { kind: c.kind, on: c.on, old, new, a, b });
    }
    if looks {
        use compare::visual::{self, Gray, MIN_PIXELS, THRESHOLD, TOLERANCE};
        const SCALE: f32 = 100.0 / 72.0;
        let both: Vec<(usize, usize)> = diff.alignment.pages.iter().filter_map(|p: &PagePair| Some((p.a?, p.b?))).collect();
        for (n, (pa, pb)) in both.iter().enumerate() {
            let draw = |d: &Document, p| d.render_complete(&RenderRequest::page(p, SCALE), cancel).map(|b| Gray::from_bitmap(&b));
            let (ga, gb) = (draw(a, *pa)?, draw(b, *pb)?);
            let (_, regions) = visual::diff(&ga, &gb, THRESHOLD, TOLERANCE, MIN_PIXELS, &[]);
            if !regions.is_empty() {
                let r: Vec<Box4> = regions.iter().map(|r| [r.x0, r.y0, r.x1, r.y1].map(|v| v as f64 / SCALE as f64)).collect();
                out.list.push(Difference { kind: Kind::Change, on: Subject::Graphic, old: String::new(), new: String::new(), a: vec![(*pa, r.clone())], b: vec![(*pb, r)] });
            }
            at(n + 1, both.len());
        }
        out.list.sort_by_key(Difference::page);
    }
    Ok(out)
}
