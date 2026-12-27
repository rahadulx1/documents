//! Commands that make something else of a document: recognised text, other kinds of file, a
//! smaller copy; and new documents from pictures and the scanner.

use crate::app::{Main, bytes_text};
use crate::commands::Cmd;
use crate::dialog::{Dialog, Said};
use documents_core::convert::{self, FileKind, Level, Reader, Shelf, scan};
use documents_core::core::{Document, Error, ErrorKind, Result as Done};
use documents_core::ops::edit::Op;
use documents_core::{Changed, OpenError, Session};
use gpui::{prelude::*, *};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Languages text can be recognised in, those of the Latin alphabet.
const LANGUAGES: [(&str, Option<&str>); 14] = [
    ("Any", None), ("English", Some("en")), ("German", Some("de")), ("French", Some("fr")), ("Spanish", Some("es")), ("Italian", Some("it")), ("Portuguese", Some("pt")),
    ("Dutch", Some("nl")), ("Polish", Some("pl")), ("Czech", Some("cs")), ("Swedish", Some("sv")), ("Danish", Some("da")), ("Norwegian", Some("nb")), ("Turkish", Some("tr")),
];
const PAPERS: [(&str, [f64; 2]); 5] = [("A4", [595.28, 841.89]), ("Letter", [612.0, 792.0]), ("Legal", [612.0, 1008.0]), ("A3", [841.89, 1190.55]), ("A5", [419.53, 595.28])];
const DPI: [(&str, u32); 4] = [("150", 150), ("200", 200), ("300", 300), ("600", 600)];

fn pages(n: usize) -> String {
    if n == 1 { "1 page".into() } else { format!("{n} pages") }
}
/// `n` pages and what about them, or nothing for none.
fn also(n: usize, what: &str) -> String {
    if n == 0 { String::new() } else { format!(" {} {what}.", pages(n)) }
}
fn names<T>(of: &[(&'static str, T)]) -> Vec<&'static str> {
    of.iter().map(|o| o.0).collect()
}
/// A smaller copy waiting to be saved.
type Made = Arc<RefCell<Option<tempfile::TempPath>>>;

impl Main {
    /// The document's name without its ending, for files made from it.
    fn stem(&self) -> String {
        self.tab().map_or("Document".into(), |t| t.name.strip_suffix(".pdf").or(t.name.strip_suffix(".PDF")).unwrap_or(&t.name).to_string())
    }
    pub fn failed(&mut self, what: &str, e: Error, cx: &mut Context<Self>) {
        if e.kind == ErrorKind::Cancelled {
            return self.say("Stopped. Nothing was changed.", false, cx);
        }
        self.say(format!("{what}: {}.", e.message.trim_end_matches('.')), true, cx);
    }

    pub fn convert_command(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match c {
            Cmd::NewBlank => self.ask_blank(window, cx),
            Cmd::NewFromPictures => self.ask_files("Choose", true, window, cx, |m, files, w, cx| m.ask_pictures(files, w, cx)),
            Cmd::NewFromClipboard => {
                let picture = cx.read_from_clipboard().and_then(|i| i.entries().iter().find_map(|e| if let ClipboardEntry::Image(i) = e { Some(i.bytes.clone()) } else { None }));
                let Some(bytes) = picture else { self.say("There is no picture on the clipboard", true, cx); return true };
                self.open_made("Clipboard", move || convert::from_pictures(vec![("the clipboard".into(), bytes)], false), window, cx);
            }
            Cmd::Scan => self.find_scanners(cx),
            _ if self.tab().is_none_or(|t| t.snap.is_none()) => return false,
            Cmd::Recognise => self.ask_recognise(window, cx),
            Cmd::Straighten => self.ask_straighten(window, cx),
            Cmd::Export(kind) => self.ask_export(kind, window, cx),
            Cmd::ExportPictures => self.ask_export_pictures(window, cx),
            Cmd::MakeSmaller => self.ask_smaller(window, cx),
            _ => return false,
        }
        true
    }

    fn prepared(&mut self, id: u64) {
        if let Some(t) = self.by_id(id) { t.busy = None }
    }

    // ---- New documents ----

    /// Open a document that has no file yet, made off the window's thread.
    pub fn open_made(&mut self, name: &str, make: impl FnOnce() -> Done<Vec<u8>> + Send + 'static, window: &mut Window, cx: &mut Context<Self>) {
        self.open_session(name.into(), None, move || crate::app::guarded(make).and_then(Session::from_bytes).map_err(|e| OpenError::Failed(e.message)), window, cx);
    }

    fn ask_blank(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = Dialog::new("New document", &["Create", "Cancel"], |m, b, v, w, cx| {
            if b != 0 { return Said::Close }
            let Some(n) = v[2].text().trim().parse::<usize>().ok().filter(|n| (1..=5000).contains(n)) else { return Said::Wrong("Type how many pages, from 1 to 5000.".into()) };
            let mut size = PAPERS[v[0].pick()].1;
            if v[1].pick() == 1 { size.reverse() }
            m.open_session("Untitled".into(), None, move || {
                let make = || {
                    let mut s = Session::from_bytes(documents_core::ops::edit::blank_pdf(size[0], size[1]))?;
                    if n > 1 { s.apply(Op::InsertBlank { at: 1, count: n - 1, size })?; }
                    Ok(s)
                };
                crate::app::guarded(make).map_err(|e| OpenError::Failed(e.message))
            }, w, cx);
            Said::Close
        }, cx).choice("Paper", &names(&PAPERS), 0).choice("Direction", &["Upright", "Sideways"], 0).text("Pages", "1", cx);
        self.show(d, window, cx);
    }

    fn ask_pictures(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let n = files.len();
        let d = Dialog::new("New document from pictures", &["Create", "Cancel"], move |m, b, v, w, cx| {
            if b == 0 {
                let (files, a4) = (files.clone(), v[1].pick() == 1);
                m.open_made("Pictures", move || {
                    let mut list = vec![];
                    for f in &files {
                        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        let bytes = std::fs::read(f).map_err(|e| Error::new(ErrorKind::Io, format!("{name}: {e}")))?;
                        list.push((name, bytes));
                    }
                    convert::from_pictures(list, a4)
                }, w, cx);
            }
            Said::Close
        }, cx).note(format!("{n} JPEG or PNG {}, a page each, in the order they were chosen.", if n == 1 { "picture" } else { "pictures" })).choice("Page size", &["As the picture", "A4"], 0);
        self.show(d, window, cx);
    }

    // ---- The scanner ----

    fn find_scanners(&mut self, cx: &mut Context<Self>) {
        self.start("Looking for scanners", None, 0, |cancel, _| {
            let (go, stop) = scan_stop(cancel);
            let all = scan::Scanners::platform().discover(Duration::from_secs(6), &go, &mut |_| ());
            stop.cancel();
            going(cancel)?;
            Ok(all)
        }, |m, r, w, cx| match r {
            Err(e) => m.failed("Scanners couldn't be looked for", e, cx),
            Ok(all) if all.is_empty() => m.say(if cfg!(windows) { "No scanner was found. On Windows, Documents reaches scanners on the network, not those on a cable." } else { "No scanner was found. Check that it's on, and connected to this Mac or its network." }, true, cx),
            Ok(all) => m.ask_scan(all, w, cx),
        }, cx);
    }

    fn ask_scan(&mut self, all: Vec<scan::DeviceInfo>, window: &mut Window, cx: &mut Context<Self>) {
        let list: Vec<SharedString> = all.iter().map(|d| d.name.clone().into()).collect();
        let here = self.tab().filter(|t| t.snap.is_some()).map(|t| t.id);
        let d = Dialog::new("Scan", &["Scan", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 { return Said::Close }
            let settings = scan::Settings {
                source: if v[1].pick() == 0 { scan::Source::Flatbed } else { scan::Source::Feeder },
                duplex: v[1].pick() == 2,
                colour: [scan::ColourMode::Colour, scan::ColourMode::Grey, scan::ColourMode::BlackAndWhite][v[2].pick()],
                dpi: DPI[v[3].pick()].1,
                size: None,
            };
            let into = here.filter(|_| v.get(6).is_some_and(|v| v.pick() == 1));
            m.scan(all[v[0].pick()].id.clone(), settings, v[4].yes(), v[5].yes(), into, cx);
            Said::Close
        }, cx).choice("Scanner", &list, 0).choice("Paper", &["On the glass", "In the feeder", "In the feeder, both sides"], 0).choice("Colour", &["Colour", "Grey", "Black and white"], 0).choice("Dots per inch", &names(&DPI), 2)
            .check("Straighten the pages and trim their edges", true).check("Leave out blank pages", false);
        let d = if here.is_some() { d.choice("Put the pages in", &["A new document", "This document, at its end"], 0) } else { d };
        self.show(d, window, cx);
    }

    fn scan(&mut self, id: scan::DeviceId, settings: scan::Settings, straighten: bool, drop_blank: bool, into: Option<u64>, cx: &mut Context<Self>) {
        self.start("Scanning page", into.map(|i| (i, true)), 0, move |cancel, far| {
            let (go, stop) = scan_stop(cancel);
            let (mut shelf, mut bad, mut told, mut n) = (Shelf::default(), None, None, 0);
            let r = scan::Scanners::platform().open(&id).and_then(|mut d| d.scan(&settings, &go, &mut |e| match e {
                scan::Event::PageStarted { page, .. } => far.at(page as usize + 1),
                scan::Event::Page(p) => match convert::ready_scan(&p, straighten, !drop_blank).and_then(|p| p.map_or(Ok(()), |p| shelf.add(n, p))) {
                    Ok(()) => n += 1,
                    Err(e) => bad = Some(e),
                },
                scan::Event::Warning(w) => told = Some(w.message),
                scan::Event::Done(_) => {}
            }));
            stop.cancel();
            if let Some(e) = bad { return Err(e) }
            // Pages that came before it stopped are kept.
            match r {
                Err(e) if shelf.is_empty() => { going(cancel)?; return Err(Error::new(ErrorKind::Io, e.to_string())) }
                Err(e) if !cancel.is_cancelled() => told = Some(format!("The scanner stopped: {e}")),
                _ => {}
            }
            let pages: Vec<_> = shelf.done()?.into_iter().map(|p| p.1).collect();
            if pages.is_empty() { return Err(Error::new(ErrorKind::InvalidArgument, "every page was blank")) }
            Ok((pages, told))
        }, move |m, r, w, cx| match r {
            Err(e) => m.failed("The scan didn't work", e, cx),
            Ok((list, told)) => {
                let n = list.len();
                m.say(told.map_or(format!("Scanned {}", pages(n)), |t| format!("Scanned {}. {t}", pages(n))), false, cx);
                match into.and_then(|id| m.tabs.iter().position(|t| t.id == id)) {
                    Some(i) => {
                        m.select_tab(i, w, cx);
                        let at = m.tabs[i].layout.pages();
                        m.edit(Changed::All, move |s| s.apply(Op::InsertScans { at, pages: list }).map(drop), cx);
                    }
                    None => m.open_made("Scan", move || convert::from_scans(&list), w, cx),
                }
            }
        }, cx);
    }

    // ---- Recognising text ----

    fn ask_recognise(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = Dialog::new("Recognise text", &["Recognise", "Cancel"], |m, b, v, _, cx| {
            if b != 0 { return Said::Close }
            let pages = match m.where_of(v[0].pick(), v[1].text()) { Ok(p) => p, Err(e) => return Said::Wrong(e) };
            let language = LANGUAGES[v[2].pick()].1;
            if v[3].yes() { m.straighten(pages, Some(language), cx) } else { m.recognise(pages, language, cx) }
            Said::Close
        }, cx);
        let d = self.where_rows(d, cx).choice("Language", &names(&LANGUAGES), 0).check("Straighten crooked scans first", false)
            .note("Scanned pages can then be searched, selected and copied. They look the same: the words lie unseen over the picture. Pages that already have text are left alone. It happens on this computer.");
        self.show(d, window, cx);
    }

    fn recognise(&mut self, which: Vec<usize>, language: Option<&'static str>, cx: &mut Context<Self>) {
        if self.task_runs(cx) { return }
        let (post, cache) = (self.post.clone(), crate::settings::beside("recognised"));
        let Some(t) = self.tab_mut() else { return };
        let id = t.id;
        t.busy = Some("Preparing");
        // Asked of its thread, so pages just straightened are what is read.
        t.handle.send(move |s| {
            let doc = s.document().clone();
            let cache = cache.filter(|_| s.is_untouched());
            let _ = post.try_send(Box::new(move |m, _, cx| {
                m.prepared(id);
                m.recognise_in(id, doc, which, language, cache, cx);
            }));
        });
    }

    fn recognise_in(&mut self, id: u64, doc: Document, which: Vec<usize>, language: Option<&'static str>, cache: Option<PathBuf>, cx: &mut Context<Self>) {
        let (n, dir) = (which.len(), crate::settings::beside("recognised"));
        self.start("Recognising text", Some((id, true)), n, move |cancel, far| Ok(Reader::new(language, cache)?.read(&doc, &which, cancel, &|n| far.at(n))), move |m, r, _, cx| {
            let r = match r { Ok(r) => r, Err(e) => return m.failed("Text couldn't be recognised", e, cx) };
            let done = r.pages.len();
            let rest = format!("{}{}{}", also(r.skipped, "already had text, or nothing to read"), also(r.blank, "had no words in them"), also(r.failed, "couldn't be read"));
            let said = if r.cancelled { format!("Stopped. Text was recognised on {}; run it again for the rest.", pages(done)) } else { format!("Text was recognised on {}.{rest}", pages(done)) };
            m.say(said, r.failed > 0, cx);
            if done == 0 { return }
            let changed = Changed::Pages(r.pages.iter().map(|p| p.0).collect());
            m.edit_tab(id, changed, move |s| {
                s.lay_text(r.pages)?;
                // Only kept in case Documents stops before this point.
                if let Some(d) = dir { let _ = std::fs::remove_dir_all(d); }
                Ok(())
            }, cx);
        }, cx);
    }

    fn ask_straighten(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = Dialog::new("Straighten scans", &["Straighten", "Cancel"], |m, b, v, _, cx| {
            if b != 0 { return Said::Close }
            match m.where_of(v[0].pick(), v[1].text()) {
                Ok(p) => m.straighten(p, None, cx),
                Err(e) => return Said::Wrong(e),
            }
            Said::Close
        }, cx);
        let d = self.where_rows(d, cx).note("Pages that are one crooked scan are turned straight and their paper made even. The picture of each is stored anew. Pages with text over their scan are left alone.");
        self.show(d, window, cx);
    }

    /// `then`: recognise text afterwards, in this language.
    fn straighten(&mut self, which: Vec<usize>, then: Option<Option<&'static str>>, cx: &mut Context<Self>) {
        if self.task_runs(cx) { return }
        let post = self.post.clone();
        let Some(t) = self.tab_mut() else { return };
        let id = t.id;
        t.busy = Some("Preparing");
        t.handle.send(move |s| {
            let got = crate::app::guarded(|| Ok((s.copy_to_read()?, s.document().clone())));
            let _ = post.try_send(Box::new(move |m, _, cx| {
                m.prepared(id);
                let (ed, doc) = match got { Ok(g) => g, Err(e) => return m.failed("The scans couldn't be straightened", e, cx) };
                let (n, list) = (which.len(), which.clone());
                m.start("Straightening scans", Some((id, true)), n, move |cancel, far| {
                    let r = convert::clean_scans(&ed, &doc, &list, cancel, &|n| far.at(n))?;
                    Ok((r.0, r.1, cancel.is_cancelled()))
                }, move |m, r, _, cx| {
                    let (scans, bad, stopped) = match r { Ok(r) => r, Err(e) => return m.failed("The scans couldn't be straightened", e, cx) };
                    let n = scans.len();
                    m.say(if n == 0 && !stopped { format!("No crooked scans were found.{}", also(bad, "couldn't be read")) } else { format!("{}Straightened {}.{}", if stopped { "Stopped. " } else { "" }, pages(n), also(bad, "couldn't be read")) }, bad > 0, cx);
                    if n > 0 {
                        m.edit_tab(id, Changed::Pages(scans.iter().map(|s| s.0).collect()), move |s| s.put_scans(scans), cx);
                    }
                    if let Some(language) = then.filter(|_| !stopped && m.tab().is_some_and(|t| t.id == id)) {
                        m.recognise(which, language, cx);
                    }
                }, cx);
            }));
        });
    }

    // ---- Other kinds of file ----

    fn ask_export(&mut self, kind: FileKind, window: &mut Window, cx: &mut Context<Self>) {
        let (title, ending, about) = match kind {
            FileKind::Word => ("Export to Word", "docx", "Text, headings, lists, tables and pictures, set so they can be edited. Pages won't break at the same places."),
            FileKind::Excel => ("Export to Excel", "xlsx", "The tables found on the pages, a sheet for each. Numbers become numbers."),
            FileKind::Markdown => ("Export to Markdown", "md", "Text with its headings, lists and tables. Pictures go into a folder beside it."),
            _ => ("Export to text", "txt", "Only the words."),
        };
        let d = Dialog::new(title, &["Export…", "Cancel"], move |m, b, v, w, cx| {
            if b != 0 { return Said::Close }
            let which = match m.where_of(v[0].pick(), v[1].text()) { Ok(p) => p, Err(e) => return Said::Wrong(e) };
            let kind = if kind == FileKind::Text && v[2].pick() == 1 { FileKind::TextAsLaidOut } else { kind };
            m.ask_where(format!("{}.{ending}", m.stem()), w, cx, move |m, to, _, cx| {
                let Some((id, doc)) = m.tab().map(|t| t.id).zip(m.doc().cloned()) else { return };
                let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
                m.start("Exporting", Some((id, false)), 0, move |cancel, _| convert::export(&doc, &which, kind, &to, cancel), move |m, r, _, cx| match r {
                    Ok(r) => m.say(format!("Saved {name}.{}{}{}", if kind == FileKind::Excel { format!(" It has {} tables.", r.tables) } else { String::new() }, also(r.without_text, "had no text to take"), also(r.failed, "couldn't be read")), r.failed > 0, cx),
                    Err(e) => m.failed("Nothing was exported", e, cx),
                }, cx);
            });
            Said::Close
        }, cx);
        let d = self.where_rows(d, cx);
        let d = if kind == FileKind::Text { d.choice("Lines", &["A paragraph each", "Set out as on the page"], 0) } else { d };
        self.show(d.note(about), window, cx);
    }

    fn ask_export_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = Dialog::new("Export pages as pictures", &["Export…", "Cancel"], |m, b, v, w, cx| {
            if b != 0 { return Said::Close }
            let which = match m.where_of(v[0].pick(), v[1].text()) { Ok(p) => p, Err(e) => return Said::Wrong(e) };
            let (jpeg, dpi) = (v[2].pick() == 1, DPI[v[3].pick()].1 as f32);
            m.ask_where(format!("{} pages", m.stem()), w, cx, move |m, to, _, cx| {
                let Some((id, doc)) = m.tab().map(|t| t.id).zip(m.doc().cloned()) else { return };
                let n = which.len();
                m.start("Exporting page", Some((id, false)), n, move |cancel, far| convert::export_pictures(&doc, &which, jpeg, dpi, &to, cancel, &|n| far.at(n)), move |m, r, _, cx| match r {
                    Ok(()) => m.say(format!("Saved {} as pictures", pages(n)), false, cx),
                    Err(e) if e.kind == ErrorKind::Cancelled => m.say("Stopped. The pictures made so far are in the folder.", false, cx),
                    Err(e) => m.failed("Not every page was exported", e, cx),
                }, cx);
            });
            Said::Close
        }, cx);
        let d = self.where_rows(d, cx).choice("Kind", &["PNG", "JPEG"], 0).choice("Dots per inch", &names(&DPI), 0).note("They go into a new folder, which you name next.");
        self.show(d, window, cx);
    }

    // ---- A smaller copy ----

    fn ask_smaller(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = Dialog::new("Make a smaller copy", &["Try", "Cancel"], |m, b, v, _, cx| {
            if b == 0 { m.make_smaller([Level::Balanced, Level::Smallest, Level::Lossless][v[0].pick()], cx) }
            Said::Close
        }, cx).choice("Pictures", &["Good (150 dots per inch)", "Small (72 dots per inch)", "Unchanged"], 0)
            .note("You see how small it gets before anything is saved. Text and lines stay sharp. This document stays as it is.");
        self.show(d, window, cx);
    }

    fn make_smaller(&mut self, level: Level, cx: &mut Context<Self>) {
        if self.task_runs(cx) { return }
        let post = self.post.clone();
        let Some(t) = self.tab_mut() else { return };
        let id = t.id;
        t.busy = Some("Preparing");
        t.handle.send(move |s| {
            let ed = crate::app::guarded(|| s.copy_to_read());
            let _ = post.try_send(Box::new(move |m, _, cx| {
                m.prepared(id);
                let ed = match ed { Ok(e) => e, Err(e) => return m.failed("No smaller copy was made", e, cx) };
                m.start("Making a smaller copy", Some((id, false)), 0, move |cancel, _| {
                    let f = tempfile::Builder::new().prefix("documents-").suffix(".pdf").tempfile().map_err(|e| Error::new(ErrorKind::Io, e.to_string()))?.into_temp_path();
                    let r = convert::reduce(&ed, level, &f, cancel)?;
                    Ok((f, r))
                }, |m, r, w, cx| match r {
                    Ok((f, r)) if r.after < r.before || r.before == 0 => m.show_smaller(f, r.before, r.after, w, cx),
                    Ok(_) => m.say("This document is already as small as this makes it", false, cx),
                    Err(e) => m.failed("No smaller copy was made", e, cx),
                }, cx);
            }));
        });
    }

    fn show_smaller(&mut self, file: tempfile::TempPath, before: u64, after: u64, window: &mut Window, cx: &mut Context<Self>) {
        let file: Made = Arc::new(RefCell::new(Some(file)));
        let d = Dialog::new("A smaller copy", &["Save copy…", "Cancel"], move |m, b, _, w, cx| {
            let Some(f) = file.borrow_mut().take().filter(|_| b == 0) else { return Said::Close };
            m.ask_where(format!("{} smaller.pdf", m.stem()), w, cx, move |m, to, _, cx| {
                if m.tabs.iter().any(|t| t.path.as_ref() == Some(&to)) {
                    return m.say("That file is open here. Save the copy under another name.", true, cx);
                }
                let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
                m.start("Saving the copy", None, 0, move |_, _| convert::put_file(&f, &to), move |m, r, _, cx| match r {
                    Ok(()) => m.say(format!("Saved {name}"), false, cx),
                    Err(e) => m.failed("The copy wasn't saved", e, cx),
                }, cx);
            });
            Said::Close
        }, cx);
        let d = if before > 0 { d.fact("Now", bytes_text(before)) } else { d };
        let d = d.fact("The copy", if before > 0 { format!("{} ({:.0}% smaller)", bytes_text(after), 100.0 - after as f64 * 100.0 / before as f64) } else { bytes_text(after) });
        self.show(d, window, cx);
    }
}

fn going(cancel: &documents_core::core::CancelToken) -> Done<()> {
    if cancel.is_cancelled() { Err(Error::new(ErrorKind::Cancelled, "cancelled")) } else { Ok(()) }
}

/// The scanner's own way to be stopped, following `cancel`; and what ends that.
fn scan_stop(cancel: &documents_core::core::CancelToken) -> (scan::Cancel, scan::Cancel) {
    let (go, over, cancel) = (scan::Cancel::new(), scan::Cancel::new(), cancel.clone());
    let (g, o) = (go.clone(), over.clone());
    std::thread::spawn(move || while !o.is_cancelled() {
        if cancel.is_cancelled() {
            return g.cancel();
        }
        o.sleep(Duration::from_millis(100));
    });
    (go, over)
}
