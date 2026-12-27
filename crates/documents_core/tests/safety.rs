//! Never damage a document: long random runs of edits, undo, saving and reopening, and saves cut
//! short by killing the program.

use documents_core::ops::edit::annots::{self, Markup, Shape, stamp};
use documents_core::ops::edit::{Anchor, Op, StampFont, StampSpec, blank_pdf};
use documents_core::{SaveKind, Session};
use std::path::Path;

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}

/// What a reader would see of each page: its words, its size as turned, its comments; then what
/// the form holds and how many links and pictures there are.
fn look(s: &mut Session) -> Vec<(String, [i32; 2], Vec<String>)> {
    let mut all = pages(s);
    let mut form: Vec<String> = s.fields().unwrap().iter().map(|f| format!("{} = {}", f.name, documents_core::forms::text_of(&f.value))).collect();
    form.sort();
    let parts: Vec<_> = (0..all.len()).map(|p| s.parts(p, &[]).map_or("can't be edited".into(), |p| format!("{} links, {} pictures", p.links.len(), p.images.len()))).collect();
    all.push((form.join("; "), [0, 0], parts));
    all
}
fn pages(s: &mut Session) -> Vec<(String, [i32; 2], Vec<String>)> {
    let doc = s.document().clone();
    (0..doc.page_count())
        .map(|p| {
            let size = doc.page_size(p).unwrap();
            let words = doc.text_page(p).unwrap().chars.iter().map(|c| c.c).filter(|c| !c.is_whitespace()).collect();
            let notes = annots::list(s.editor().unwrap(), p).unwrap().iter().map(|a| format!("{} {:?}", a.subtype, a.markup.as_ref().and_then(|m| m.contents.clone()))).collect();
            (words, [size.w.round() as i32, size.h.round() as i32], notes)
        })
        .collect()
}

fn spec() -> StampSpec {
    StampSpec { font: StampFont::Helvetica, size: 20.0, color: [0.0; 3], opacity: 1.0, rotate: 0.0, anchor: Anchor::Center, margin: 20.0, offset: (0.0, 0.0), under: false, face: None, origin: None, invisible: false, letter_spacing: 0.0, ocg: None, artifact_subtype: None }
}

fn note(page: usize, words: String) -> Op {
    let (id, date) = stamp();
    Op::AddMarkup { page, markup: Markup { shape: Shape::Note([50.0, 50.0]), contents: Some(words), ..Default::default() }, id, date }
}

fn change(s: &mut Session, d: &mut Dice, n: usize) {
    let pages = s.document().page_count();
    let page = d.roll(pages);
    match d.roll(8) {
        0 => s.apply(Op::Rotate { pages: vec![page], degrees: 90, absolute: false }).map(drop),
        1 if pages > 1 => s.delete_pages(&[page]),
        2 => s.move_pages(&[page], d.roll(pages + 1)),
        3 if pages < 12 => s.apply(Op::InsertBlank { at: page, count: 1, size: [300.0, 400.0] }).map(drop),
        4 | 5 => s.apply(note(page, format!("note {n}"))).map(drop),
        6 => {
            let mut list = annots::list(s.editor().unwrap(), page).unwrap();
            list.retain(|a| a.subtype != "Widget");
            if list.is_empty() { Ok(()) } else { s.apply(Op::DeleteAnnots { items: vec![(page, list[d.roll(list.len())].annot)] }).map(drop) }
        }
        // Several at once, one step to undo.
        _ => s.as_one(|s| {
            s.apply(Op::Stamp { items: vec![(page, format!("w{n}"))], spec: spec() })?;
            s.apply(note(page, format!("with w{n}"))).map(drop)
        }),
    }
    .unwrap_or_else(|e| panic!("change {n}: {}", e.message));
}

fn plain_look() -> documents_core::content::Look {
    documents_core::content::Look { family: "Helvetica".into(), size: 12.0, bold: false, italic: false, color: [0.0; 3], align: documents_core::content::Set::Left, leading: 1.2 }
}

/// Changes to what pages say, forms, links and pictures. One that is refused says so.
fn rich_change(s: &mut Session, d: &mut Dice, n: usize) -> documents_core::core::Result<()> {
    use documents_core::content::Restyle;
    use documents_core::ops::edit::forms::{Kind, Value};
    let page = d.roll(s.document().page_count());
    let parts = s.parts(page, &[])?;
    match d.roll(9) {
        0 | 1 if !parts.text.is_empty() => s.set_words(page, &parts.text[d.roll(parts.text.len())], &format!("Changed to say {n} here, which is somewhat longer than it was")).map(drop),
        2 if !parts.text.is_empty() => s.restyle(page, &parts.text[d.roll(parts.text.len())], &Restyle { size: Some(9.0 + d.roll(9) as f64), bold: Some(d.roll(2) == 0), ..Default::default() }).map(drop),
        3 => {
            let all = s.fields()?;
            let Some(f) = (!all.is_empty()).then(|| all[d.roll(all.len())].clone()) else { return Ok(()) };
            let v = match f.kind { Kind::Text { .. } => Value::Text(format!("typed {n}")), _ => return Ok(()) };
            s.fill(&[(f.name, v)]).map(drop)
        }
        4 => {
            let t = s.document().text_page(page)?;
            let word: Vec<_> = t.chars.iter().skip(d.roll(t.chars.len().max(1))).skip_while(|c| !c.c.is_alphanumeric()).take_while(|c| c.c.is_alphanumeric()).collect();
            if word.is_empty() { return Ok(()) }
            s.redact(&vec![(page, documents_core::protect::lines_of(word.iter().map(|c| c.quad.bbox())))]).map(drop)
        }
        5 => {
            let mut out = vec![];
            let mut e = png::Encoder::new(&mut out, 4, 4);
            e.set_color(png::ColorType::Grayscale);
            e.write_header().unwrap().write_image_data(&[n as u8 * 9; 16]).unwrap();
            s.add_image(page, [20.0, 200.0, 60.0, 240.0], documents_core::ops::edit::picture::ImageData { name: "a.png".into(), bytes: std::sync::Arc::new(out) })
        }
        6 => s.add_words(page, [40.0, 250.0, 280.0, 250.0], &format!("Added {n}"), &plain_look(), 1.2).map(drop),
        7 if !parts.links.is_empty() => s.delete_link(page, 0),
        8 if !parts.images.is_empty() => s.reshape_image(page, 0, Some([25.0, 205.0, 55.0, 235.0])),
        _ => { change(s, d, n); Ok(()) }
    }
}

/// A form with words, comments and links, kept with a password now and then.
fn rich_start(path: &Path) -> Session {
    use documents_core::ops::edit::form_author::{FieldKindSpec, FieldSpec};
    let mut s = Session::from_bytes(blank_pdf(300.0, 400.0)).unwrap();
    s.apply(Op::InsertBlank { at: 1, count: 2, size: [300.0, 400.0] }).unwrap();
    for p in 0..3 {
        for (y, w) in [(40.0, "The first paragraph of page"), (90.0, "Another one with other words on page")] {
            s.add_words(p, [40.0, y, 280.0, y], &format!("{w} {p}."), &plain_look(), 1.2).unwrap();
        }
    }
    let field = |name: &str, page: usize| FieldSpec { name: name.into(), label: None, page, rect: [40.0, 300.0, 240.0, 320.0], kind: FieldKindSpec::Text { multiline: false, password: false, comb: false, max_len: None, default: None }, read_only: false, required: false, hidden: false, no_export: false, look: Default::default() };
    s.apply(Op::AddFields { specs: vec![field("name", 0), field("town", 2)] }).unwrap();
    s.save(Some(path), SaveKind::Normal).unwrap();
    Session::open(path, None).ok().unwrap()
}

/// As `sequences`, with every kind of change, passwords set and taken off, and what is kept
/// against a crash brought back and compared.
fn rich_sequences(from: u64, count: u64) {
    use documents_core::ops::edit::EncryptOptions;
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("recovery");
    let (mut refused, mut brought_back) = (0, 0);
    for seed in from..from + count {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let path = dir.path().join("a.pdf");
        let _ = std::fs::remove_file(&path);
        documents_core::recovery::forget(&keep, &path);
        let mut s = rich_start(&path);
        let mut password: Option<&str> = None;
        let (mut past, mut at) = (vec![look(&mut s)], 0);
        for n in 0..10 {
            let now = s.snapshot(documents_core::Changed::Nothing);
            match d.roll(12) {
                0 | 1 if at > 0 && now.can_undo => { s.undo().unwrap(); at -= 1 }
                2 if at + 1 < past.len() && now.can_redo => { s.redo().unwrap(); at += 1 }
                3 | 4 => {
                    let kind = match d.roll(6) {
                        0 => SaveKind::Compact,
                        1 => {
                            password = Some("open");
                            SaveKind::Encrypt(EncryptOptions { user_password: "open".into(), owner_password: "change".into(), print: true, print_high_quality: true, modify: true, copy: true, annotate: true, fill_forms: true, accessibility: true, assemble: true, encrypt_metadata: true })
                        }
                        2 if password.is_some() => { password = None; SaveKind::Unprotect }
                        _ => SaveKind::Normal,
                    };
                    s.save(None, kind).unwrap_or_else(|e| panic!("sequence {seed}, step {n}: {}", e.message));
                    let mut again = Session::open(&path, password).unwrap_or_else(|_| panic!("sequence {seed}, step {n}: doesn't open again"));
                    assert_eq!(look(&mut again), past[at], "sequence {seed}, step {n}: the saved file differs");
                    // Going on from the file; undoing past a save is `sequences`' to try.
                    (s, past, at) = (again, vec![past.swap_remove(at)], 0);
                }
                5 | 6 => {
                    s.keep_recovery(&keep).unwrap_or_else(|e| panic!("sequence {seed}, step {n}: {}", e.message));
                    if let Some(l) = documents_core::recovery::left(&keep, |_| false).first().filter(|_| s.is_modified() && !s.has_redaction()) {
                        assert_eq!(l.lost, None, "sequence {seed}, step {n}");
                        let mut back = l.restore(password).unwrap_or_else(|_| panic!("sequence {seed}, step {n}: not brought back"));
                        assert_eq!(look(&mut back), past[at], "sequence {seed}, step {n}: brought back differently");
                        brought_back += 1;
                    }
                }
                _ => match rich_change(&mut s, &mut d, n) {
                    Ok(()) => if s.snapshot(documents_core::Changed::Nothing).revision != now.revision {
                        past.truncate(at + 1);
                        past.push(look(&mut s));
                        at += 1;
                    },
                    Err(_) => refused += 1,
                },
            }
            assert_eq!(look(&mut s), past[at], "sequence {seed}, step {n}");
        }
    }
    println!("{count} sequences, {refused} changes refused, {brought_back} brought back");
}

fn sequences(from: u64, count: u64) {
    let dir = tempfile::tempdir().unwrap();
    for seed in from..from + count {
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let path = dir.path().join("a.pdf");
        let mut s = Session::from_bytes(blank_pdf(300.0, 400.0)).unwrap();
        s.apply(Op::InsertBlank { at: 1, count: 3, size: [300.0, 400.0] }).unwrap();
        s.save(Some(&path), SaveKind::Normal).unwrap();
        // Every state since the file was opened afresh, and where in them we are.
        let (mut past, mut at) = (vec![look(&mut s)], 0);
        // Where a save wrote the file whole. Undo goes on past it; what was done after it can't
        // then be redone.
        let mut walls: Vec<usize> = vec![];
        let can = |s: &Session| { let k = s.snapshot(documents_core::Changed::Nothing); (k.can_undo, k.can_redo) };
        for n in 0..10 {
            match d.roll(10) {
                0 | 1 if at > 0 && can(&s).0 => {
                    s.undo().unwrap();
                    while walls.last().is_some_and(|w| *w >= at) {
                        past.truncate(at + 1);
                        walls.pop();
                    }
                    at -= 1;
                }
                2 if at + 1 < past.len() => {
                    assert!(can(&s).1, "sequence {seed}, step {n}: nothing to redo");
                    s.redo().unwrap();
                    at += 1;
                }
                3 | 4 => {
                    let was = s.document().id();
                    s.save(None, if d.roll(4) == 0 { SaveKind::Compact } else { SaveKind::Normal }).unwrap();
                    let mut again = Session::open(&path, None).unwrap();
                    assert_eq!(look(&mut again), past[at], "sequence {seed}, step {n}: the saved file differs");
                    if s.document().id() != was {
                        past.truncate(at + 1);
                        walls.push(at);
                    }
                    if d.roll(2) == 0 || !s.snapshot(documents_core::Changed::Nothing).can_undo {
                        (s, past, at) = (again, vec![past.swap_remove(at)], 0);
                        walls.clear();
                    }
                }
                _ => {
                    let was = s.snapshot(documents_core::Changed::Nothing).revision;
                    change(&mut s, &mut d, n);
                    if s.snapshot(documents_core::Changed::Nothing).revision != was {
                        past.truncate(at + 1);
                        past.push(look(&mut s));
                        at += 1;
                    }
                }
            }
            assert_eq!(look(&mut s), past[at], "sequence {seed}, step {n}");
        }
    }
}

// A thousand, in parts that run side by side.
#[test]
fn rich_runs_1() {
    rich_sequences(first(), many());
}
#[test]
fn rich_runs_2() {
    rich_sequences(first() + many(), many());
}
#[test]
fn rich_runs_3() {
    rich_sequences(first() + 2 * many(), many());
}
/// `DOCUMENTS_RUNS=<n>` tries that many in each part, `DOCUMENTS_FIRST=<n>` starts elsewhere.
fn many() -> u64 {
    std::env::var("DOCUMENTS_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(12)
}
fn first() -> u64 {
    std::env::var("DOCUMENTS_FIRST").ok().and_then(|n| n.parse().ok()).unwrap_or(1)
}
#[test]
fn random_runs_1() {
    sequences(1, 250);
}
#[test]
fn random_runs_2() {
    sequences(251, 250);
}
#[test]
fn random_runs_3() {
    sequences(501, 250);
}
#[test]
fn random_runs_4() {
    sequences(751, 250);
}

/// Not a test of its own: what `a_save_cut_short_leaves_a_whole_file` starts and kills.
#[test]
fn child_that_saves() {
    let Some(path) = std::env::var_os("DOCUMENTS_SAVE_LOOP") else { return };
    let mut s = Session::open(Path::new(&path), None).unwrap();
    for n in 0.. {
        s.apply(note(0, format!("{n}"))).unwrap();
        let kind = if n % 3 == 0 { SaveKind::Compact } else { SaveKind::Normal };
        s.save(None, kind).unwrap();
    }
}

#[test]
fn a_save_cut_short_leaves_a_whole_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let mut s = Session::from_bytes(blank_pdf(300.0, 400.0)).unwrap();
    s.save(Some(&path), SaveKind::Normal).unwrap();
    let mut d = Dice(77);
    let mut notes = 0;
    for round in 0..40 {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_that_saves"])
            .env("DOCUMENTS_SAVE_LOOP", &path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(60 + d.roll(140) as u64));
        child.kill().unwrap();
        child.wait().unwrap();
        let mut now = Session::open(&path, None).unwrap_or_else(|e| {
            let there: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|f| (f.file_name(), f.metadata().map(|m| m.len()).ok())).collect();
            panic!("round {round}: the file no longer opens: {e:?}; its folder holds {there:?}")
        });
        let n = look(&mut now)[0].2.len();
        assert!(n >= notes, "round {round}: saved notes were lost ({notes}, then {n})");
        notes = n;
    }
    assert!(notes > 0, "nothing was ever saved");
}

/// Windows marks files from the internet; a save must not wash that off.
#[cfg(windows)]
#[test]
fn a_save_keeps_the_mark_of_the_web() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let mut s = Session::from_bytes(blank_pdf(300.0, 400.0)).unwrap();
    s.save(Some(&path), SaveKind::Normal).unwrap();
    let zone = dir.path().join("a.pdf:Zone.Identifier");
    std::fs::write(&zone, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    for kind in [SaveKind::Normal, SaveKind::Compact] {
        s.apply(note(0, "kept".into())).unwrap();
        s.save(None, kind).unwrap();
        assert!(std::fs::read_to_string(&zone).unwrap().contains("ZoneId=3"));
    }
}

/// A page that can't be read keeps its place on the screen and has none in the editor. A change
/// meant for the page after it must not land one page on.
#[test]
fn a_document_with_an_unreadable_page_isnt_changed() {
    let page = |t: &str| format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]{t}>>");
    let all = ["<</Type/Catalog/Pages 2 0 R>>".to_string(), "<</Type/Pages/Kids[3 0 R 4 0 R 5 0 R]/Count 3>>".into(), page(""), page("/Contents 9 0 R )"), page("")];
    let (mut b, mut at) = ("%PDF-1.7\n".to_string(), vec![]);
    for (i, o) in all.iter().enumerate() {
        at.push(b.len());
        b += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let x = b.len();
    b += "xref\n0 6\n0000000000 65535 f \n";
    for a in at { b += &format!("{a:010} 00000 n \n") }
    b += &format!("trailer<</Size 6/Root 1 0 R>>\nstartxref\n{x}\n%%EOF\n");
    let mut s = Session::from_bytes(b.into_bytes()).unwrap();
    let r = s.apply(note(2, "for the last page".into()));
    // Either every page is there for the editor too, or nothing is changed.
    match r {
        Ok(_) => assert_eq!(s.editor().unwrap().page_count(), 3),
        Err(e) => assert!(e.message.contains("damaged"), "{}", e.message),
    }
    assert_eq!(s.document().page_count(), 3);
}

/// Files damaged the way old programs, mail and downloads damage them: what opens can be changed
/// and saved.
#[test]
fn a_damaged_file_that_opens_can_be_saved() {
    let whole = {
        let all = ["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>", "<</Length 41>>stream\nBT /F1 12 Tf 72 300 Td (Still here) Tj ET  \nendstream", "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"];
        let (mut b, mut at) = ("%PDF-1.7\n".to_string(), vec![]);
        for (i, o) in all.iter().enumerate() {
            at.push(b.len());
            b += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let x = b.len();
        b += "xref\n0 6\n0000000000 65535 f \n";
        for a in at { b += &format!("{a:010} 00000 n \n") }
        b + &format!("trailer<</Size 6/Root 1 0 R>>\nstartxref\n{x}\n%%EOF\n")
    };
    let x = whole.rfind("xref\n0 6").unwrap();
    let start = |to: &str| format!("{}startxref\n{to}\n%%EOF\n", &whole[..whole.find("startxref").unwrap()]);
    let damaged = [
        ("sound", whole.clone()),
        ("a start that is off", start(&(x + 3).to_string())),
        ("a start before the table", start(&(x - 9).to_string())),
        ("a start past the end", start("999999")),
        ("a start of nothing", start("0")),
        ("words before it", format!("Mail header: x\r\n\r\n{whole}")),
        ("words after it", format!("{whole}{}", "\0".repeat(3000))),
        ("cut before the table", whole[..x].to_string()),
        ("cut in the table", whole[..x + 60].to_string()),
        ("a table that is off", whole.replace("%PDF-1.7\n", "%PDF-1.7\n%%%%%%%\n")),
        ("lines ended otherwise", whole.replace('\n', "\r\n")),
        ("a table numbered from one", whole.replace("xref\n0 6", "xref\n1 6")),
        ("a table in the line of an object", whole.replace("endobj\nxref", "endobj xref")),
    ];
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = vec![];
    for (what, b) in damaged {
        let path = dir.path().join("a.pdf");
        std::fs::write(&path, b).unwrap();
        let mut go = || -> Result<(), String> {
            let mut s = Session::open(&path, None).map_err(|_| "doesn't open")?;
            let was = pages(&mut s)[0].0.clone();
            // Twice, the second on top of the first, then from the file.
            for n in 0..2 {
                s.apply(note(0, format!("note {n}"))).map_err(|e| e.message)?;
                s.save(None, SaveKind::Normal).map_err(|e| e.message)?;
            }
            let mut s = Session::open(&path, None).map_err(|_| "doesn't open again")?;
            s.apply(note(0, "note 2".into())).map_err(|e| e.message)?;
            s.save(None, SaveKind::Normal).map_err(|e| e.message)?;
            let now = pages(&mut Session::open(&path, None).map_err(|_| "doesn't open at last")?);
            if was != "Stillhere" || now[0].0 != was || now[0].2.len() != 3 { return Err(format!("{was:?} became {now:?}")) }
            Ok(())
        };
        if let Err(e) = go() { wrong.push(format!("{what}: {e}")) }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// 1 KB whose picture asked for 2.7 GB and 7 seconds.
#[test]
fn a_damaged_scan_is_drawn_at_once() {
    let s = documents_core::Session::open(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/symbols-without-end.pdf")), None).ok().unwrap();
    let from = std::time::Instant::now();
    let _ = s.document().text_page(0);
    let _ = s.document().render(&documents_core::core::RenderRequest::page(0, 1.0), &Default::default());
    assert!(from.elapsed().as_secs() < 5, "{:?}", from.elapsed());
}
