//! Recognising and cleaning scans, other kinds of file, smaller files and comparing.

use documents_core::convert::{self, FileKind, Kind, Level, Reader, Subject};
use documents_core::core::{CancelToken, Document, RenderRequest};
use documents_core::ops::edit::draw::{DrawItem, PaintStyle, ShapeCmd};
use documents_core::ops::edit::fonts::{FontSpec, StandardFont};
use documents_core::ops::edit::{Op, TextBox, blank_pdf};
use documents_core::{SaveKind, Session};
use std::path::Path;

fn write(s: &mut Session, page: usize, at: [f64; 2], size: f64, words: &str) {
    s.apply(Op::AddText { page, item: TextBox { text: words.into(), rect: [at[0], at[1], at[0] + 440.0, at[1]], font: FontSpec::Standard(StandardFont::Helvetica), size, ..Default::default() } }).unwrap();
}
fn line(from: [f64; 2], to: [f64; 2]) -> DrawItem {
    DrawItem { shape: ShapeCmd::Line { from, to }, style: PaintStyle { fill: None, stroke: Some([0.0; 3]), ..Default::default() }, rotate_deg: 0.0, clip_rect: None, under: false, ocg: None }
}
fn with(pages: &[&str]) -> Session {
    let mut s = Session::from_bytes(blank_pdf(595.0, 842.0)).unwrap();
    if pages.len() > 1 {
        s.apply(Op::InsertBlank { at: 1, count: pages.len() - 1, size: [595.0, 842.0] }).unwrap();
    }
    for (i, p) in pages.iter().enumerate() {
        write(&mut s, i, [72.0, 90.0], 14.0, p);
    }
    s
}
fn words(d: &Document, p: usize) -> String {
    let t = d.text_page(p).unwrap();
    t.text_range(0..t.chars.len())
}

/// The page as a scanner would see it at 200 dpi, turned by `turn` degrees.
fn scanned(d: &Document, page: usize, turn: f64) -> Vec<u8> {
    let b = d.render_complete(&RenderRequest::page(page, 200.0 / 72.0), &CancelToken::new()).unwrap();
    let (w, h) = (b.width as i64, b.height as i64);
    let (sin, cos) = turn.to_radians().sin_cos();
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = ((x - w / 2) as f64, (y - h / 2) as f64);
            let (sx, sy) = ((dx * cos + dy * sin) as i64 + w / 2, (dy * cos - dx * sin) as i64 + h / 2);
            out.push(if (0..w).contains(&sx) && (0..h).contains(&sy) { b.data[((sy * w + sx) * 4) as usize] } else { 255 });
        }
    }
    let mut png = vec![];
    let mut e = png::Encoder::new(&mut png, w as u32, h as u32);
    e.set_color(png::ColorType::Grayscale);
    e.set_pixel_dims(Some(png::PixelDimensions { xppu: 7874, yppu: 7874, unit: png::Unit::Meter }));
    e.write_header().unwrap().write_image_data(&out).unwrap();
    png
}

const TEXT: &str = "The quick brown fox jumps over the lazy dog.\nInvoice number 48213 was paid in March.\nEvery page of this letter was scanned.";

#[test]
fn scans_are_read_once_and_can_be_searched() {
    let s = with(&[TEXT, "Second page of the letter\nwith other words on it."]);
    let pictures = (0..2).map(|p| (format!("{p}.png"), scanned(s.document(), p, 0.0))).collect();
    let mut s = Session::from_bytes(convert::from_pictures(pictures, false).unwrap()).unwrap();
    let size = s.document().page_size(0).unwrap();
    assert!((size.w - 595.0).abs() < 2.0 && words(s.document(), 0).is_empty(), "{size:?}");
    let dir = tempfile::tempdir().unwrap();
    let reader = match Reader::new(Some("en"), Some(dir.path().join("cache"))) {
        Ok(r) => r,
        // Windows without any language for recognition, as on some build machines.
        Err(e) if cfg!(windows) => return eprintln!("no recogniser here: {e}"),
        Err(e) => panic!("{e}"),
    };
    let doc = s.document().clone();
    let got = reader.read(&doc, &[0, 1], &CancelToken::new(), &|_| ());
    assert_eq!((got.pages.len(), got.skipped, got.failed), (2, 0, 0));
    s.lay_text(got.pages).unwrap();
    let path = dir.path().join("a.pdf");
    s.save(Some(&path), SaveKind::Normal).unwrap();
    let mut s = Session::open(&path, None).ok().unwrap();
    let w = words(s.document(), 0);
    for word in ["quick brown fox", "48213", "scanned"] {
        assert!(w.contains(word), "{word} in {w}");
    }
    assert!(words(s.document(), 1).contains("Second page"));
    // Again, there is nothing left to read.
    let doc = s.document().clone();
    let again = reader.read(&doc, &[0, 1], &CancelToken::new(), &|_| ());
    assert_eq!((again.pages.len(), again.skipped), (0, 2));
    assert!(s.lay_text(vec![]).is_ok());
}

#[test]
fn a_crooked_scan_is_straightened() {
    let s = with(&[&[TEXT; 9].join("\n")]);
    for turn in [2.5, 0.0] {
        let made = convert::from_pictures(vec![("a.png".into(), scanned(s.document(), 0, turn))], false).unwrap();
        let mut s = Session::from_bytes(made).unwrap();
        let ed = s.copy_to_read().unwrap();
        let fixed = convert::clean_scan(&ed, s.document(), 0).unwrap();
        assert_eq!(fixed.is_some(), turn != 0.0);
        let Some(fixed) = fixed else { continue };
        s.put_scans(vec![fixed]).unwrap();
        // Rows of ink now have white between them all the way across.
        let b = s.document().render_complete(&RenderRequest::page(0, 1.0), &CancelToken::new()).unwrap();
        let inked: Vec<bool> = (90..150).map(|y| (80..350).any(|x| b.data[((y * b.width + x) * 4) as usize] < 128)).collect();
        assert!(inked.windows(2).filter(|w| w[0] != w[1]).count() >= 4, "{inked:?}");
        s.undo().unwrap();
        assert!(convert::clean_scan(&s.copy_to_read().unwrap(), s.document(), 0).unwrap().is_some());
    }
}

fn unzip(path: &Path, name: &str) -> String {
    let o = std::process::Command::new("unzip").arg("-p").arg(path).arg(name).output().unwrap();
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn other_programs_files_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = with(&["A heading\n\nA first paragraph with some words in it, and a few more so that it runs on.", ""]);
    // A ruled table.
    let mut items = vec![];
    for i in 0..4 {
        items.push(line([72.0, 300.0 + 30.0 * i as f64], [372.0, 300.0 + 30.0 * i as f64]));
        items.push(line([72.0 + 100.0 * i as f64, 300.0], [72.0 + 100.0 * i as f64, 390.0]));
    }
    s.apply(Op::Draw { page: 0, items }).unwrap();
    for (r, row) in [["Item", "Count", "Price"], ["Pens", "12", "3.50"], ["Ink", "4", "11.25"]].iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            write(&mut s, 0, [80.0 + 100.0 * c as f64, 308.0 + 30.0 * r as f64], 11.0, cell);
        }
    }
    let (doc, go) = (s.document().clone(), CancelToken::new());
    let out = |n: &str| dir.path().join(n);
    let r = convert::export(&doc, &[0, 1], FileKind::Word, &out("a.docx"), &go).unwrap();
    assert_eq!((r.tables, r.without_text), (1, 1));
    convert::export(&doc, &[0], FileKind::Excel, &out("a.xlsx"), &go).unwrap();
    convert::export(&doc, &[0], FileKind::Text, &out("a.txt"), &go).unwrap();
    convert::export(&doc, &[0], FileKind::Markdown, &out("a.md"), &go).unwrap();
    let read = |n: &str| std::fs::read_to_string(out(n)).unwrap();
    assert!(read("a.txt").contains("A first paragraph with some words"));
    assert!(read("a.md").contains("| Pens"), "{}", read("a.md"));
    // To be opened in Office by hand.
    if let Some(to) = std::env::var_os("DOCUMENTS_EXPORTS") {
        for n in ["a.docx", "a.xlsx"] { std::fs::copy(out(n), std::path::Path::new(&to).join(n)).unwrap(); }
    }
    if cfg!(unix) {
        let w = unzip(&out("a.docx"), "word/document.xml");
        roxmltree::Document::parse(&w).unwrap();
        assert!(w.contains("first paragraph") && w.contains("<w:tbl>") && w.contains("11.25"));
        let x = unzip(&out("a.xlsx"), "xl/worksheets/sheet1.xml");
        assert!(x.contains("<v>11.25</v>"), "numbers are numbers: {x}");
    }
    assert!(convert::export(&doc, &[1], FileKind::Word, &out("b.docx"), &go).is_err() && !out("b.docx").exists());
    convert::export_pictures(&doc, &[0, 1], true, 72.0, &out("pictures"), &go, &|_| ()).unwrap();
    assert_eq!(std::fs::read_dir(out("pictures")).unwrap().count(), 2);
    assert!(convert::export_pictures(&doc, &[0], true, 72.0, &out("pictures"), &go, &|_| ()).is_err(), "nothing is written over");
    go.cancel();
    assert!(convert::export(&doc, &[0], FileKind::Word, &out("c.docx"), &go).is_err() && !out("c.docx").exists());
}

#[test]
fn a_file_is_made_smaller() {
    let dir = tempfile::tempdir().unwrap();
    // A photo's worth of noise that packs badly.
    let (mut seed, n) = (1u32, 1200usize);
    let px: Vec<u8> = (0..n * n * 3).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 26) as u8 + 100 }).collect();
    let mut png = vec![];
    let mut e = png::Encoder::new(&mut png, n as u32, n as u32);
    e.set_color(png::ColorType::Rgb);
    e.write_header().unwrap().write_image_data(&px).unwrap();
    let path = dir.path().join("a.pdf");
    let mut s = Session::from_bytes(convert::from_pictures(vec![("a.png".into(), png)], true).unwrap()).unwrap();
    s.save(Some(&path), SaveKind::Normal).unwrap();
    let r = convert::reduce(&s.copy_to_read().unwrap(), Level::Smallest, &dir.path().join("b.pdf"), &CancelToken::new()).unwrap();
    assert!(r.after * 3 < r.before && r.images == 1, "{r:?}");
    assert_eq!(Document::open(dir.path().join("b.pdf")).unwrap().page_count(), 1);
}

#[test]
fn two_versions_are_compared() {
    let a = with(&[TEXT, "This page stays as it was, every word of it, from the first to the very last one there is."]);
    let mut b = with(&[&TEXT.replace("48213", "99999"), "This page stays as it was, every word of it, from the first to the very last one there is."]);
    let go = CancelToken::new();
    let r = convert::compare_documents(a.document(), b.document(), false, &go, &|_, _| ()).unwrap();
    assert_eq!(r.list.len(), 1, "{:?}", r.list);
    let d = &r.list[0];
    assert_eq!((d.kind, d.on, d.old.as_str(), d.new.as_str(), d.page()), (Kind::Change, Subject::Text, "48213", "99999", 0));
    assert!(!d.a[0].1.is_empty() && !d.b[0].1.is_empty());
    // A drawing changes no word, but how the page looks.
    b = with(&[TEXT, "This page stays as it was, every word of it, from the first to the very last one there is."]);
    b.apply(Op::Draw { page: 1, items: vec![line([100.0, 500.0], [300.0, 500.0])] }).unwrap();
    assert!(convert::compare_documents(a.document(), b.document(), false, &go, &|_, _| ()).unwrap().list.is_empty());
    let r = convert::compare_documents(a.document(), b.document(), true, &go, &|_, _| ()).unwrap();
    assert_eq!(r.list.len(), 1);
    assert_eq!((r.list[0].on, r.list[0].page()), (Subject::Graphic, 1));
    let q = r.list[0].b[0].1[0];
    assert!(q[1] > 480.0 && q[3] < 520.0, "{q:?}");
}

/// Found by `hostile.rs`: a line set at a place without an end was a running head without a height.
#[test]
fn text_set_nowhere_is_exported() {
    let text = "BT /F1 12 Tf 99999999999999999999 TL 50 750 Td (before) Tj (nowhere) ' (after) ' ET";
    let file = format!("%PDF-1.7\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [3 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n4 0 obj\n<< /Length {} >>\nstream\n{text}\nendstream\nendobj\n5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\ntrailer\n<< /Size 6 /Root 1 0 R >>\n%%EOF\n", text.len());
    let dir = tempfile::tempdir().unwrap();
    let s = Session::from_bytes(file.into_bytes()).unwrap();
    let doc = s.document().clone();
    let (done, is_done) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = done.send(convert::export(&doc, &[0], FileKind::Word, &dir.path().join("a.docx"), &CancelToken::new()).is_ok()); });
    assert!(is_done.recv_timeout(std::time::Duration::from_secs(60)).expect("it comes to an end"));
}

/// Not a test of its own: writes `DOCUMENTS_FILE` for Word and Excel into `DOCUMENTS_EXPORTS`, to be
/// opened in Office by hand.
#[test]
fn exports_to_look_at() {
    let (Some(file), Some(to)) = (std::env::var_os("DOCUMENTS_FILE"), std::env::var_os("DOCUMENTS_EXPORTS")) else { return };
    let s = Session::open(std::path::Path::new(&file), None).ok().unwrap();
    let doc = s.document().clone();
    let all: Vec<usize> = (0..doc.page_count()).collect();
    for (kind, n) in [(FileKind::Word, "file.docx"), (FileKind::Excel, "file.xlsx")] {
        let r = convert::export(&doc, &all, kind, &std::path::Path::new(&to).join(n), &CancelToken::new());
        println!("{n}: {:?}", r.map(|r| (r.tables, r.without_text)).map_err(|e| e.to_string()));
    }
}
