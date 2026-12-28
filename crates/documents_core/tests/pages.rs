//! Arranging pages and recovering unsaved changes, checked by reading the files back.

use documents_core::core::Document;
use documents_core::ops::edit::fonts::{FontSpec, StandardFont};
use documents_core::ops::edit::{Align, Op, TextBox};
use documents_core::pages::{SplitMode, merge};
use documents_core::{SaveKind, Session, recovery};
use std::path::{Path, PathBuf};

fn text(page: usize, words: &str) -> Op {
    let item = TextBox { text: words.into(), rect: [72.0, 72.0, 500.0, 120.0], font: FontSpec::Standard(StandardFont::Helvetica), size: 14.0, line_height: 0.0, letter_spacing: 0.0, color: [0.0; 3], opacity: 1.0, align: Align::Left, rotate_deg: 0.0, under: false, ocg: None, invisible: false };
    Op::AddText { page, item }
}
fn file(dir: &Path, name: &str, pages: &[&str]) -> PathBuf {
    let path = dir.join(name);
    let mut s = Session::from_bytes(documents_core::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    if pages.len() > 1 {
        s.apply(Op::InsertBlank { at: 1, count: pages.len() - 1, size: [595.0, 842.0] }).unwrap();
    }
    for (p, w) in pages.iter().enumerate() {
        s.apply(text(p, w)).unwrap();
    }
    s.save(Some(&path), SaveKind::Normal).unwrap();
    path
}
fn words(d: &Document) -> Vec<String> {
    (0..d.page_count()).map(|p| d.text_page(p).unwrap().text().trim().to_string()).collect()
}
fn read(p: &Path) -> Vec<String> {
    words(&Document::open(p).unwrap())
}

#[test]
fn pages_move_go_and_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["a", "b", "c", "d"]);
    let mut s = Session::open(&path, None).unwrap();
    s.move_pages(&[0, 2], 4).unwrap();
    assert_eq!(words(s.document()), ["b", "d", "a", "c"]);
    s.move_pages(&[3], 0).unwrap();
    assert_eq!(words(s.document()), ["c", "b", "d", "a"]);
    s.delete_pages(&[1, 3]).unwrap();
    assert_eq!(words(s.document()), ["c", "d"]);
    assert!(s.delete_pages(&[0, 1]).is_err(), "the last page can't go");
    for _ in 0..3 {
        s.undo().unwrap();
    }
    assert_eq!(words(s.document()), ["a", "b", "c", "d"]);
    s.redo().unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    assert_eq!(read(&path), ["b", "d", "a", "c"]);
}

#[test]
fn files_go_in_and_come_out() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (file(dir.path(), "a.pdf", &["a", "b"]), file(dir.path(), "b.pdf", &["x", "y"]));
    let mut s = Session::open(&a, None).unwrap();
    assert_eq!(s.insert_file(&b, None, 1).unwrap(), 2);
    assert_eq!(words(s.document()), ["a", "x", "y", "b"]);
    let out = dir.path().join("out.pdf");
    s.extract(&[1, 3], &out).unwrap();
    assert_eq!(read(&out), ["x", "b"]);
    let parts = s.split(&SplitMode::Every(3), dir.path(), "part").unwrap();
    assert_eq!(parts.iter().map(|p| read(p)).collect::<Vec<_>>(), [vec!["a", "x", "y"], vec!["b"]]);
    assert!(s.split(&SplitMode::Every(3), dir.path(), "part").is_err(), "files there are never replaced");
    s.save(None, SaveKind::Normal).unwrap();
    assert_eq!(read(&a), ["a", "x", "y", "b"]);
}

#[test]
fn joined_files_keep_their_order_and_names() {
    let dir = tempfile::tempdir().unwrap();
    let files = [file(dir.path(), "one.pdf", &["a", "b"]), file(dir.path(), "two.pdf", &["c"])];
    let to = dir.path().join("all.pdf");
    assert_eq!(merge(&files, &to).unwrap(), 3);
    let d = Document::open(&to).unwrap();
    assert_eq!(words(&d), ["a", "b", "c"]);
    assert_eq!(d.outline().iter().map(|o| (o.title.clone(), o.page)).collect::<Vec<_>>(), [("one".into(), Some(0)), ("two".into(), Some(2))]);
    assert!(merge(&files, &files[0]).is_err());
}

/// A protected document's changes are kept too, readable only with its password.
#[test]
fn a_protected_documents_changes_survive_a_crash() {
    use documents_core::{OpenError, ops::edit::EncryptOptions};
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("recovery");
    let path = file(dir.path(), "a.pdf", &["a", "b"]);
    let o = EncryptOptions { user_password: "open".into(), owner_password: "change".into(), print: true, print_high_quality: true, modify: true, copy: true, annotate: true, fill_forms: true, accessibility: true, assemble: true, encrypt_metadata: true };
    Session::open(&path, None).ok().unwrap().save(None, SaveKind::Encrypt(o)).unwrap();
    for saved in [false, true] {
        let mut s = Session::open(&path, Some("open")).ok().unwrap();
        if saved {
            s.apply(text(1, "kept")).unwrap();
            s.save(None, SaveKind::Normal).unwrap();
        }
        s.apply(text(0, "Zanzibar")).unwrap();
        s.keep_recovery(&keep).unwrap();
        let want = words(s.document());
        drop(s);
        for f in std::fs::read_dir(&keep).unwrap().flatten() {
            let b = std::fs::read(f.path()).unwrap();
            let base64 = b"WmFuemliYX";
            assert!(!b.windows(8).any(|w| w == b"Zanzibar") && !b.windows(base64.len()).any(|w| w == base64), "in the clear in {:?}", f.path());
        }
        let found = recovery::left(&keep, |_| false);
        assert!(found.len() == 1 && found[0].protected && found[0].lost.is_none());
        assert!(matches!(found[0].restore(None), Err(OpenError::Password { wrong: false })));
        assert!(matches!(found[0].restore(Some("no")), Err(OpenError::Password { wrong: true })));
        let mut back = found[0].restore(Some("open")).ok().unwrap();
        assert_eq!(words(back.document()), want);
        back.save(None, SaveKind::Normal).unwrap();
        back.keep_recovery(&keep).unwrap();
        assert!(recovery::left(&keep, |_| false).is_empty());
        assert!(matches!(Session::open(&path, None), Err(OpenError::Password { .. })), "still protected");
        assert_eq!(words(Session::open(&path, Some("open")).ok().unwrap().document()), want);
    }
}

#[test]
fn unsaved_changes_survive_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("recovery");
    let path = file(dir.path(), "a.pdf", &["a", "b"]);
    let left = || recovery::left(&keep, |_| false);

    // Killed before any save, then after one with more changes on top.
    for saved in [false, true] {
        let mut s = Session::open(&path, None).unwrap();
        if saved {
            s.apply(text(1, "kept")).unwrap();
            s.save(None, SaveKind::Normal).unwrap();
        }
        s.apply(Op::Rotate { pages: vec![0], degrees: 90, absolute: false }).unwrap();
        s.move_pages(&[1], 0).unwrap();
        s.keep_recovery(&keep).unwrap();
        let (want, before) = (words(s.document()), std::fs::read(&path).unwrap());
        drop(s);
        let found = left();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].document.as_path(), &found[0].lost), (path.as_path(), &None));
        let mut back = found[0].restore(None).ok().unwrap();
        assert_eq!(words(back.document()), want);
        assert!(back.is_modified());
        assert_eq!(std::fs::read(&path).unwrap(), before, "recovering writes nothing to the document");
        back.save(None, SaveKind::Normal).unwrap();
        assert_eq!(read(&path), want);
        back.keep_recovery(&keep).unwrap();
        assert!(left().is_empty(), "saved: nothing to recover");
    }

    // Changed by another program since: say so instead of guessing.
    let mut s = Session::open(&path, None).unwrap();
    s.apply(text(0, "lost")).unwrap();
    s.keep_recovery(&keep).unwrap();
    file(dir.path(), "a.pdf", &["other"]);
    let found = left();
    assert!(found[0].lost.is_some());
    found[0].discard().unwrap();
    assert!(left().is_empty());
}

#[test]
fn comments_move_between_copies_even_when_one_is_turned() {
    use documents_core::ops::edit::annots::{self, LineEnding, Markup, Shape, stamp};
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "a.pdf", &["a", "b"]);
    let shapes = vec![
        Shape::Highlight(vec![[72.0, 72.0, 200.0, 90.0], [72.0, 92.0, 150.0, 110.0]]),
        Shape::Note([300.0, 100.0]),
        Shape::Square([100.0, 200.0, 180.0, 260.0]),
        Shape::Line { from: [100.0, 300.0], to: [200.0, 340.0], start_end: LineEnding::None, end_end: LineEnding::OpenArrow },
        Shape::Ink(vec![vec![[10.0, 400.0], [20.0, 410.0], [30.0, 405.0]]]),
        Shape::Polygon(vec![[300.0, 300.0], [350.0, 300.0], [320.0, 350.0]]),
        Shape::FreeText { rect: [100.0, 500.0, 300.0, 560.0], size: 14.0, align: Some(1), border_color: None, fill_color: None, font: None, fit: false },
    ];
    let mut s = Session::open(&path, None).unwrap();
    for shape in &shapes {
        let (id, date) = stamp();
        let markup = Markup { shape: shape.clone(), color: [0.2, 0.4, 0.6], width: 2.0, author: Some("A & B".into()), contents: Some("see <this>\n\"here\"".into()), ..Default::default() };
        s.apply(Op::AddMarkup { page: 1, markup, id, date }).unwrap();
    }
    let first = annots::list(s.editor().unwrap(), 1).unwrap()[0].annot;
    let (id, date) = stamp();
    let answer = Markup { shape: Shape::Note([72.0, 72.0]), contents: Some("agreed".into()), in_reply_to: Some(first), flags: Some(documents_core::xfdf::REPLY), ..Default::default() };
    s.apply(Op::AddMarkup { page: 1, markup: answer, id, date }).unwrap();
    let (xml, n) = s.comments_out().unwrap();
    assert_eq!(n, shapes.len() + 1);
    for turned in [false, true] {
        let mut t = Session::open(&path, None).unwrap();
        if turned {
            t.apply(Op::Rotate { pages: vec![1], degrees: 90, absolute: false }).unwrap();
        }
        assert_eq!(t.comments_in(&xml).unwrap(), (shapes.len() + 1, 0));
        if turned {
            // Turned back, everything is where it was.
            t.apply(Op::Rotate { pages: vec![1], degrees: 0, absolute: true }).unwrap();
        }
        let got = annots::list(t.editor().unwrap(), 1).unwrap();
        assert_eq!(got.last().unwrap().markup.as_ref().unwrap().in_reply_to, Some(got[0].annot));
        for (a, want) in got.iter().zip(&shapes) {
            let m = a.markup.as_ref().unwrap();
            assert_eq!(m.author.as_deref(), Some("A & B"));
            assert_eq!(m.contents.as_deref(), Some("see <this>\n\"here\""));
            if let (Some(x), Some(y)) = (m.shape.extent(), want.extent()) {
                assert!(x.iter().zip(&y).all(|(p, q)| (p - q).abs() < 0.1), "{turned} {:?} {want:?}", m.shape);
            }
        }
    }
    let mut once = Session::open(&path, None).unwrap();
    once.comments_in(&xml).unwrap();
    once.undo().unwrap();
    assert!(annots::list(once.editor().unwrap(), 1).unwrap().is_empty(), "one undo takes them all back");
    assert!(s.comments_in("<xfdf><annots><text page='9' rect='1,1,2,2'/></annots></xfdf>").unwrap() == (0, 1));
    assert!(s.comments_in("not xml").is_err());
}

/// A page whose size is damaged is shown as Letter. It is printed and stamped so too.
#[test]
fn a_page_without_a_size_prints_as_it_shows() {
    let dir = tempfile::tempdir().unwrap();
    let (path, out) = (dir.path().join("a.pdf"), dir.path().join("out.pdf"));
    std::fs::write(&path, "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 0 0]/Resources<</Font<</F 5 0 R>>>>/Contents 4 0 R>>endobj\n4 0 obj<</Length 41>>stream\nBT /F 24 Tf 72 700 Td (Shown) Tj ET      \nendstream endobj\n5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\ntrailer<</Root 1 0 R/Size 6>>\n").unwrap();
    use documents_core::ops::print::{PrintOptions, print_document};
    for ours in [false, true] {
        let mut s = Session::open(&path, None).ok().unwrap();
        assert!(s.document().text_page(0).unwrap().chars.iter().map(|c| c.c).collect::<String>().contains("Shown"));
        let o = PrintOptions { pages: vec![0], drawn_by_us: ours, ..PrintOptions::all(1) };
        print_document(s.editor().unwrap(), &o, &out).unwrap();
        let printed = Session::open(&out, None).ok().unwrap();
        let page = printed.document().render_complete(&documents_core::core::RenderRequest::page(0, 1.0), &Default::default()).unwrap();
        assert_eq!((page.width, page.height), (612, 792));
        assert!(page.data.as_chunks::<4>().0.iter().any(|p| p[0] < 60), "blank, drawn by us: {ours}");
    }
}

/// A drawing that draws itself twice, or a long chain of drawings each drawing the next twice, would
/// take for ever: it's drawn and read soon all the same, and what else is on the page is there.
#[test]
fn drawings_inside_one_another_end() {
    let form = |next: usize, group: &str| format!("<</Type/XObject/Subtype/Form/BBox[0 0 100 100]{group}/Resources<</XObject<</G {next} 0 R>>>>/Length 44>>stream\n/G Do q 0.5 0 0 0.5 25 25 cm /G Do Q       \nendstream");
    for group in ["", "/Group<</S/Transparency>>", "/Group<</S/Transparency/K true>>", "/Group<</S/Transparency/I true>>"] {
        for long in [false, true] {
            let count = if long { 45 } else { 2 };
            let page = "BT /F 12 Tf 72 700 Td (Still here) Tj ET /G Do";
            let mut all = vec![
                "<</Type/Catalog/Pages 2 0 R>>".to_string(),
                "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F 5 0 R>>/XObject<</G 6 0 R>>>>/Contents 4 0 R>>".into(),
                format!("<</Length {}>>stream\n{page}\nendstream", page.len()),
                "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into(),
            ];
            // The last goes back to the first, or (the long chain) paints a square.
            all.extend((0..count - 1).map(|i| form(7 + i, group)));
            all.push(if long { "<</Type/XObject/Subtype/Form/BBox[0 0 100 100]/Length 14>>stream\n0 0 50 50 re f\nendstream".into() } else { form(6, group) });
            let mut pdf = String::from("%PDF-1.7\n");
            for (i, o) in all.iter().enumerate() {
                pdf += &format!("{} 0 obj{o}\nendobj\n", i + 1);
            }
            pdf += &format!("trailer<</Root 1 0 R/Size {}>>\n", all.len() + 1);
            let began = std::time::Instant::now();
            let s = Session::from_bytes(pdf.into_bytes()).unwrap();
            assert!(s.document().text_page(0).unwrap().text().contains("Still here"));
            let _ = documents_core::export::images::render_page_image(s.document(), 0, 72.0, None, documents_core::export::images::PageImageFormat::Png, 100, &Default::default());
            println!("{group} long {long}: {:?}", began.elapsed());
            assert!(began.elapsed().as_secs() < if cfg!(debug_assertions) { 200 } else { 5 });
        }
    }
}

/// A small fax picture that says it's two billion dots wide shows soon, and in little memory.
#[test]
fn a_fax_picture_with_a_damaged_width_shows_soon() {
    for width in ["421", "2147483647"] {
        let data = "\0\u{1}".repeat(40);
        let pdf = format!("%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</XObject<</I 5 0 R>>>>/Contents 4 0 R>>endobj\n4 0 obj<</Length 32>>stream\nq 250 0 0 190 40 400 cm /I Do Q \nendstream endobj\n5 0 obj<</Type/XObject/Subtype/Image/ImageMask true/BitsPerComponent 1/Width {width}/Height 320/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns 99999999999999999999>>/Length {}>>stream\n{data}\nendstream endobj\ntrailer<</Root 1 0 R/Size 6>>\n", data.len());
        let s = Session::from_bytes(pdf.into_bytes()).unwrap();
        let began = std::time::Instant::now();
        let page = s.document().render_complete(&documents_core::core::RenderRequest::page(0, 1.0), &Default::default());
        println!("width {width}: {} in {:?}", page.is_ok(), began.elapsed());
        assert!(began.elapsed().as_secs() < 20);
    }
}

/// Dashes of a line of a damaged width, sixty billion points long, aren't made one by one.
#[test]
fn a_dashed_line_with_a_damaged_width_shows_soon() {
    let show = "/G gs 50 62147483647 m 400 200 l S";
    let pdf = format!("%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</ExtGState<</G 5 0 R>>>>/Contents 4 0 R>>endobj\n4 0 obj<</Length {}>>stream\n{show}\nendstream endobj\n5 0 obj<</LW 99999999999999999999/D[[0.0917 183.33]0]>>endobj\ntrailer<</Root 1 0 R/Size 6>>\n", show.len());
    let s = Session::from_bytes(pdf.into_bytes()).unwrap();
    let began = std::time::Instant::now();
    let page = s.document().render_complete(&documents_core::core::RenderRequest::page(0, 1.0), &Default::default());
    println!("{} in {:?}", page.is_ok(), began.elapsed());
    assert!(began.elapsed().as_secs() < 20);
}

/// One page with this content and these resources, and an object 5.
fn damaged_file(show: &str, resources: &str, five: &str) -> Vec<u8> {
    let pdf = format!("%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<<{resources}>>/Contents 4 0 R>>endobj\n4 0 obj<</Length {}>>stream\n{show}\nendstream endobj\n5 0 obj{five}endobj\ntrailer<</Root 1 0 R/Size 6>>\n", show.len());
    pdf.into_bytes()
}

/// What eight hours of damaged files found: each of these crashed, went on for minutes or took
/// gigabytes. On GitHub's Windows machines, unoptimised, they are far slower than here.
#[test]
fn absurd_numbers_do_no_harm() {
    let font = "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/Courier>>/T<</Type/Font/Subtype/Type1/BaseFont/Times-Italic>>>>";
    let images = "BI /W 1 /H 1 /BPC 8 /CS /G ID a EI 1 EI ".repeat(60);
    // Each letter drawn three times, a hair apart, and one of the gaps damaged.
    let thrice = |text: &str, gap: &str| text.char_indices().map(|(i, c)| format!("({c}) 580 ({c}) {} ({c}) 40 ", if i == 10 { gap } else { "580" })).collect::<String>();
    let gap = format!("BT /F 16 Tf 50 544 Td [{}] TJ ET\nBT /F 16 Tf 50 508 Td [{}] TJ ET", thrice("Each glyph drawn three times", "99999999999999999999"), thrice("Each glyph by its own", "580"));
    let fax = "<</Type/XObject/Subtype/Image/Width 81/Height 2147483647/BitsPerComponent 1/ColorSpace/DeviceGray/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns 81>>/Length 8>>stream\n\0\u{1}\0\u{1}\0\u{1}\0\u{1}\nendstream ";
    for (what, show, resources, five) in [
        ("letters of a vast size", "BT /T 499999999999999999999 Tf 10 15 Td (fore word) Tj ET", font, "null "),
        ("a line of a vast width", "0.12 0 0 0.12 0 0 cm 1 J 99999999999999999999 w 1280 4014 m 2624 4014 l S", font, "null "),
        ("letters outlined at a vast size", "BT 1 Tr /T 499999999999999999999 Tf 10 15 Td (fore word) Tj ET", font, "null "),
        ("a line of code with a vast gap", &gap, font, "null "),
        ("inline pictures that don't end", &images, font, "null "),
        ("a font that starts at letter two billion", "BT /W 12 Tf 10 15 Td (fore word) Tj ET", "/Font<</W<</Type/Font/Subtype/Type1/BaseFont/Helvetica/FirstChar 2147483647/LastChar 2147483647/Widths[500 500]>>>>", "null "),
        ("a TrueType font that starts at letter two billion", "BT /W 12 Tf 10 15 Td (fore word) Tj ET", "/Font<</W<</Type/Font/Subtype/TrueType/BaseFont/Arial/FirstChar 2147483647/LastChar 2147483647/Widths[500 500]>>>>", "null "),
        ("a fax picture of two billion rows", "q 324 0 0 7 50 315 cm /I Do Q", "/XObject<</I 5 0 R>>", fax),
    ] {
        let began = std::time::Instant::now();
        if let Ok(dir) = std::env::var("DOCUMENTS_KEEP") {
            std::fs::write(std::path::Path::new(&dir).join(format!("{what}.pdf")), damaged_file(show, resources, five)).unwrap();
        }
        let mut s = Session::from_bytes(damaged_file(show, resources, five)).unwrap();
        let page = s.document().render_complete(&documents_core::core::RenderRequest::page(0, 1.0), &Default::default());
        let _ = s.document().text_page(0);
        let _ = s.parts(0, &[]);
        println!("{what}: {} in {:?}", page.is_ok(), began.elapsed());
        assert!(began.elapsed().as_secs() < 60, "{what}: {:?}", began.elapsed());
    }
}
