//! Redaction leaves nothing behind, hidden data goes, passwords hold and signatures tell.

use documents_core::ops::edit::annots::{Markup, Shape};
use documents_core::ops::edit::certificate::Placement;
use documents_core::ops::edit::fonts::{FontSpec, StandardFont};
use documents_core::ops::edit::picture::ImageData;
use documents_core::ops::edit::{EncryptOptions, Op, TextBox};
use documents_core::protect::{self, HiddenKind, Private, Signing, Source, Verdict, check_signatures, tell};
use documents_core::{OpenError, SaveKind, Session};
use std::path::Path;
use std::sync::Arc;

const SECRET: &str = "Zanzibar";

fn text(s: &mut Session, at: [f64; 2], words: &str) {
    s.apply(Op::AddText { page: 0, item: TextBox { text: words.into(), rect: [at[0], at[1], at[0] + 400.0, at[1]], font: FontSpec::Standard(StandardFont::Helvetica), size: 12.0, ..Default::default() } }).unwrap();
}
fn page(dir: &Path) -> Session {
    let mut s = Session::from_bytes(documents_core::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    text(&mut s, [72.0, 72.0], &format!("The code word is {SECRET} and nothing else."));
    text(&mut s, [72.0, 200.0], "Write to jo@example.com or call +44 20 7946 0958.");
    s.save(Some(&dir.join("a.pdf")), SaveKind::Normal).unwrap();
    s
}
fn words(s: &Session) -> String {
    let t = s.document().text_page(0).unwrap();
    t.text_range(0..t.chars.len())
}
fn find(s: &Session, w: &str) -> [f64; 4] {
    let t = s.document().text_page(0).unwrap();
    let all: String = t.chars.iter().map(|c| c.c).collect();
    let at = all[..all.find(w).unwrap()].chars().count();
    protect::lines_of(t.chars[at..at + w.chars().count()].iter().map(|c| c.quad.bbox()))[0]
}

/// Whether `word` is anywhere in the file: as it stands, in UTF-16, in hex, in any stream.
fn holds(path: &Path, word: &str) -> bool {
    use std::io::Read;
    let raw = std::fs::read(path).unwrap();
    let wide: Vec<u8> = word.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes();
    let forms = [word.as_bytes().to_vec(), wide.clone(), hex(word.as_bytes()), hex(&wide)];
    let has = |b: &[u8]| {
        let low = b.to_ascii_lowercase();
        forms.iter().any(|f| { let f = f.to_ascii_lowercase(); low.windows(f.len()).any(|w| w == f) })
    };
    if has(&raw) {
        return true;
    }
    let mut i = 0;
    while let Some(n) = raw[i..].windows(6).position(|w| w == b"stream") {
        i += n + 6;
        let from = i + raw[i..].iter().take_while(|b| **b == b'\r' || **b == b'\n').count();
        let mut out = vec![];
        let _ = flate2::read::ZlibDecoder::new(&raw[from..]).read_to_end(&mut out);
        if has(&out) {
            return true;
        }
    }
    false
}

#[test]
fn what_is_redacted_is_nowhere_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let mut s = page(dir.path());
    // The same word out of sight, and a version of it saved before.
    s.apply(Op::SetMetadata { changes: vec![("title".into(), Some(format!("About {SECRET}")))], clear: false, strip_xmp: false }).unwrap();
    let r = find(&s, SECRET);
    s.apply(Op::AddMarkup { page: 0, markup: Markup { shape: Shape::Highlight(vec![r]), contents: Some(SECRET.into()), ..Default::default() }, id: "h".into(), date: "D:20261227000000Z".into() }).unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    assert!(holds(&path, SECRET), "the check finds what is there");
    let before = words(&s);
    let areas = vec![(0, vec![r])];
    assert_eq!(s.text_under(&areas).unwrap(), [SECRET]);
    let did = s.redact(&areas).unwrap();
    assert!(did.letters >= SECRET.len() && did.elsewhere > 0, "{did:?}");
    assert_eq!(words(&s).split_whitespace().collect::<String>(), before.replace(SECRET, "").split_whitespace().collect::<String>());
    // Undone and done again, before it's saved.
    s.undo().unwrap();
    assert!(words(&s).contains(SECRET) && !s.has_redaction());
    s.redact(&areas).unwrap();
    assert!(s.has_redaction());
    s.save(None, SaveKind::Normal).unwrap();
    assert!(!holds(&path, SECRET));
    assert!(!s.snapshot(documents_core::Changed::Nothing).can_undo, "nothing is kept to go back to");
    assert!(words(&Session::open(&path, None).ok().unwrap()).contains("nothing else"));
}

#[test]
fn part_of_a_picture_is_redacted() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = page(dir.path());
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, 20, 10);
    e.set_color(png::ColorType::Rgb);
    e.write_header().unwrap().write_image_data(&[200u8, 30, 30].repeat(200)).unwrap();
    s.add_image(0, [100.0, 300.0, 300.0, 400.0], ImageData { name: "a.png".into(), bytes: Arc::new(out) }).unwrap();
    assert!(s.redact(&vec![(0, vec![[100.0, 300.0, 200.0, 400.0]])]).unwrap().pictures == 1);
    s.save(None, SaveKind::Normal).unwrap();
    let (bytes, _) = s.image_file(0, 0).unwrap();
    let mut r = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut px = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut px).unwrap();
    let n = info.color_type.samples();
    assert!(px[..info.line_size].chunks(n).take(9).all(|p| p[0] < 40), "the pixels themselves are gone");
    assert!(px[info.line_size - n] > 150, "the rest of it stays");
}

#[test]
fn private_details_are_found_on_a_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = page(dir.path());
    let at = protect::find_private(s.document(), 0, &[Private::Email, Private::Phone], "CODE  word").unwrap().unwrap();
    assert_eq!(at.len(), 3);
    s.redact(&vec![(0, at)]).unwrap();
    let w = words(&s);
    assert!(!w.contains("example") && !w.contains("7946") && w.contains("Write to") && !w.contains("code"), "{w}");
}

#[test]
fn hidden_data_is_listed_and_goes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let mut s = page(dir.path());
    s.apply(Op::SetMetadata { changes: vec![("author".into(), Some("Somebody Private".into()))], clear: false, strip_xmp: false }).unwrap();
    s.apply(Op::AddMarkup { page: 0, markup: Markup { shape: Shape::Note([300.0, 300.0]), contents: Some("A remark kept back".into()), ..Default::default() }, id: "n".into(), date: "D:20261227000000Z".into() }).unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    let mut s = Session::open(&path, None).ok().unwrap();
    let found: Vec<HiddenKind> = s.hidden_data().unwrap().into_iter().map(|h| h.kind).collect();
    for k in [HiddenKind::Properties, HiddenKind::Comments, HiddenKind::EarlierVersions] {
        assert!(found.contains(&k), "{k:?} in {found:?}");
    }
    s.remove_hidden(&found).unwrap();
    assert!(s.is_modified());
    s.save(None, SaveKind::Normal).unwrap();
    assert!(!holds(&path, "Somebody Private") && !holds(&path, "remark kept back"));
    let left = s.hidden_data().unwrap();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_password_is_needed_and_what_is_allowed_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let mut s = page(dir.path());
    let o = EncryptOptions { user_password: "open".into(), owner_password: "change".into(), print: true, print_high_quality: true, modify: false, copy: false, annotate: true, fill_forms: true, accessibility: true, assemble: false, encrypt_metadata: true };
    s.save(None, SaveKind::Encrypt(o)).unwrap();
    assert!(!holds(&path, SECRET));
    assert!(matches!(Session::open(&path, None), Err(OpenError::Password { wrong: false })));
    assert!(matches!(Session::open(&path, Some("no")), Err(OpenError::Password { wrong: true })));
    let mut s = Session::open(&path, Some("open")).ok().unwrap();
    let k = s.security().unwrap();
    assert_eq!((k.method.as_str(), k.permissions.copy, k.permissions.print), ("AES-256", false, true));
    assert!(words(&s).contains(SECRET));
    text(&mut s, [72.0, 500.0], "Added later");
    s.save(None, SaveKind::Normal).unwrap();
    assert!(matches!(Session::open(&path, None), Err(OpenError::Password { .. })), "still protected");
}

#[test]
fn a_signature_tells_who_and_whether_it_changed() {
    let dir = tempfile::tempdir().unwrap();
    let id = dir.path().join("id.pem");
    std::fs::write(&id, &*protect::create_local("Robin Example", "secret").unwrap()).unwrap();
    assert!(Source::Pem { certificates: id.clone(), key: None }.identities("wrong").is_err());
    let ids = Source::Pem { certificates: id, key: None }.identities("secret").unwrap();
    let mut s = page(dir.path());
    let signed = dir.path().join("signed.pdf");
    let how = Signing { identity: &ids[0], place: Placement::New { page: 0, rect: [300.0, 600.0, 500.0, 660.0] }, look: None, reason: "Agreed", location: "", time: None, certify: false };
    s.sign_copy(&signed, &how).unwrap();
    assert!(s.sign_copy(&signed, &how).is_err(), "an existing file is never replaced");
    let told = |p: &Path| { let r = check_signatures(p, None).unwrap(); assert_eq!(r.len(), 1); tell(&r[0]) };
    let t = told(&signed);
    assert_eq!(t.verdict, Verdict::Unknown, "{:?}", t.lines);
    assert!(t.who.contains("Robin Example") && t.lines[0].starts_with("Not changed"), "{} {:?}", t.who, t.lines);
    // Another program's opinion, where there is one here.
    if let Ok(o) = std::process::Command::new("pdfsig").arg("-nocert").arg(&signed).output() {
        let o = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.contains("Signature is Valid"), "{o}");
    }
    // Words added to it afterwards.
    let mut later = Session::open(&signed, None).ok().unwrap();
    later.apply(Op::AddMarkup { page: 0, markup: Markup { shape: Shape::FreeText { rect: [72.0, 400.0, 300.0, 430.0], size: 12.0, align: None, border_color: None, fill_color: None, font: Default::default(), fit: false }, contents: Some("Not what was signed".into()), ..Default::default() }, id: "x".into(), date: "D:20261227000000Z".into() }).unwrap();
    assert!(later.save(None, SaveKind::Normal).is_err(), "a signed file isn't changed under its signature");
    assert!(told(&signed).lines[0].starts_with("Not changed"));
    // A second person signs it too.
    let twice = dir.path().join("twice.pdf");
    Session::open(&signed, None).ok().unwrap().sign_copy(&twice, &Signing { place: Placement::Invisible, ..how }).unwrap();
    let r = check_signatures(&twice, None).unwrap();
    assert_eq!(r.len(), 2);
    let t = tell(&r[0]);
    assert!(t.verdict == Verdict::Unknown && t.lines[0].contains("added to since: further signatures"), "{:?}", t.lines);
    // A byte of it altered.
    let mut b = std::fs::read(&signed).unwrap();
    let at = b.windows(4).position(|w| w == b"/Med").unwrap() + 11;
    let n = b[at..].iter().position(u8::is_ascii_digit).unwrap() + at;
    b[n] = if b[n] == b'0' { b'1' } else { b'0' };
    let bad = dir.path().join("bad.pdf");
    std::fs::write(&bad, b).unwrap();
    let t = told(&bad);
    assert_eq!(t.verdict, Verdict::Bad, "{:?}", t.lines);
    assert!(t.lines[0].contains("changed after"), "{:?}", t.lines);
}

/// A one-page file made by hand: a grey 100 × 100 picture `Im`, Helvetica as `F1`, and `content`.
fn by_hand(path: &Path, content: &str) {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Contents 4 0 R/Resources<</XObject<</Im 5 0 R>>/Font<</F1 6 0 R>>>>>>".into(),
        format!("<</Length {}>>stream\n{content}\nendstream", content.len() + 1),
        format!("<</Type/XObject/Subtype/Image/Width 100/Height 100/BitsPerComponent 8/ColorSpace/DeviceGray/Length 10001>>stream\n{}\nendstream", "~".repeat(10_000)),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
    ];
    let (mut out, mut at) = ("%PDF-1.7\n".to_string(), vec![]);
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        out += &format!("{} 0 obj{o}endobj\n", i + 1);
    }
    let xref = out.len();
    out += "xref\n0 7\n0000000000 65535 f \n";
    at.iter().for_each(|a| out += &format!("{a:010} 00000 n \n"));
    out += &format!("trailer<</Size 7/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n");
    std::fs::write(path, out).unwrap();
}

/// What text recognition lays unseen over a scan goes along with the scan's own pixels.
#[test]
fn unseen_text_over_a_scan_is_redacted_with_the_scan() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    by_hand(&path, &format!("q 600 0 0 800 0 0 cm /Im Do Q BT 3 Tr /F1 20 Tf 72 700 Td (Scanned {SECRET} line) Tj ET"));
    let mut s = Session::open(&path, None).ok().unwrap();
    assert!(holds(&path, SECRET) && words(&s).contains(SECRET));
    let r = find(&s, SECRET);
    let did = s.redact(&vec![(0, vec![r])]).unwrap();
    assert!(did.letters >= SECRET.len() && did.pictures == 1, "{did:?}");
    s.save(None, SaveKind::Normal).unwrap();
    assert!(!holds(&path, SECRET));
    assert!(words(&s).contains("Scanned") && words(&s).contains("line"));
    let (bytes, _) = s.image_file(0, 0).unwrap();
    let mut r = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut px = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut px).unwrap();
    assert!(px[..info.buffer_size()].contains(&0), "the scan is blank there");
}

/// Each mark once cut every piece of a drawing up to four ways again, without end.
#[test]
fn many_marks_on_a_dense_drawing_take_no_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let zigzag: String = (0..400).map(|i| format!("{} {} l ", 50 + i, if i % 2 == 0 { 100 } else { 700 })).collect();
    by_hand(&path, &format!("9 9 l h f 50 100 m {zigzag}h f"));
    let mut s = Session::open(&path, None).ok().unwrap();
    let marks: Vec<[f64; 4]> = (0..40).map(|i| { let (x, y) = (60.0 + (i % 8) as f64 * 45.0, 150.0 + (i / 8) as f64 * 90.0); [x, y, x + 20.0, y + 10.0] }).collect();
    let start = std::time::Instant::now();
    s.redact(&vec![(0, marks)]).unwrap();
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

/// Asks a real time service, so only when told to: `DOCUMENTS_ONLINE=1`.
#[test]
fn a_time_service_confirms_the_time() {
    if std::env::var_os("DOCUMENTS_ONLINE").is_none() { return }
    let dir = tempfile::tempdir().unwrap();
    let id = dir.path().join("id.pem");
    std::fs::write(&id, &*protect::create_local("Test Person", "secret").unwrap()).unwrap();
    let ids = Source::Pem { certificates: id, key: None }.identities("secret").unwrap();
    let to = dir.path().join("signed.pdf");
    let mut s = Session::from_bytes(documents_core::ops::edit::blank_pdf(300.0, 400.0)).unwrap();
    s.sign_copy(&to, &Signing { identity: &ids[0], place: Placement::Invisible, look: None, reason: "", location: "", time: Some(documents_core::ops::edit::certificate::TimestampServer::DIGICERT_URL), certify: false }).unwrap();
    let told = tell(&check_signatures(&to, None).unwrap()[0]);
    println!("{:?} {:?}", told.verdict, told.lines);
    assert!(told.lines.iter().any(|l| l.contains("confirmed by a time service")));
}

/// Taking the comments out leaves the form and the links, which aren't comments.
#[test]
fn taking_comments_out_leaves_the_form() {
    use documents_core::ops::edit::form_author::{FieldKindSpec, FieldSpec};
    use documents_core::ops::edit::links::{LinkSpec, LinkTarget};
    let dir = tempfile::tempdir().unwrap();
    let mut s = page(dir.path());
    s.apply(Op::AddFields { specs: vec![FieldSpec { name: "name".into(), label: None, page: 0, rect: [40.0, 300.0, 240.0, 320.0], kind: FieldKindSpec::Text { multiline: false, password: false, comb: false, max_len: None, default: None }, read_only: false, required: false, hidden: false, no_export: false, look: Default::default() }] }).unwrap();
    s.set_link(0, None, LinkSpec { rect: [10.0, 10.0, 60.0, 30.0], target: LinkTarget::Uri("https://example.com".into()), border_width: 0.0, border_color: None, highlight: None, ocg: None }).unwrap();
    s.apply(Op::AddMarkup { page: 0, markup: Markup { shape: Shape::Note([50.0, 50.0]), contents: Some("a remark".into()), ..Default::default() }, id: "x".into(), date: "D:20261227000000Z".into() }).unwrap();
    s.remove_hidden(&[HiddenKind::Comments]).unwrap();
    assert!(!s.hidden_data().unwrap().iter().any(|h| h.kind == HiddenKind::Comments));
    let fields = s.fields().unwrap();
    assert!(fields.len() == 1 && fields[0].widgets.len() == 1 && fields[0].widgets[0].in_annots, "the field is still on the page");
    assert_eq!(s.parts(0, &[]).unwrap().links.len(), 1);
}

/// Each choice takes out its own kind and nothing else.
#[test]
fn each_kind_of_hidden_data_goes_alone() {
    let content = "BT /F1 12 Tf 72 700 Td (Plain words) Tj ET BT 3 Tr /F1 12 Tf 72 600 Td (Unseen words) Tj ET";
    let data = "attached";
    let all = [
        "<</Type/Catalog/Pages 2 0 R/Outlines 12 0 R/OpenAction 11 0 R/AcroForm<</Fields[7 0 R]/DA(/F1 12 Tf 0 g)/DR<</Font<</F1 5 0 R>>>>>>/Names<</EmbeddedFiles<</Names[(a.txt) 9 0 R]>>>>>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Annots[6 0 R 7 0 R 8 0 R]/Resources<</Font<</F1 5 0 R>>>>>>".into(),
        format!("<</Length {}>>stream\n{content}\nendstream", content.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into(),
        "<</Type/Annot/Subtype/Text/Rect[10 10 30 30]/Contents(A remark)/P 3 0 R>>".into(),
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(name)/V(Ann)/DA(/F1 12 Tf 0 g)/Rect[40 300 240 320]/F 4/P 3 0 R>>".into(),
        "<</Type/Annot/Subtype/Link/Rect[72 690 140 712]/Border[0 0 0]/A<</S/URI/URI(https://example.com/)>>>>".into(),
        "<</Type/Filespec/F(a.txt)/UF(a.txt)/EF<</F 10 0 R>>>>".into(),
        format!("<</Type/EmbeddedFile/Length {}>>stream\n{data}\nendstream", data.len()),
        "<</S/JavaScript/JS(app.alert\\(1\\))>>".into(),
        "<</Type/Outlines/First 13 0 R/Last 13 0 R/Count 1>>".into(),
        "<</Title(A bookmark)/Parent 12 0 R/Dest[3 0 R/Fit]>>".into(),
        "<</Title(A title)/Author(Somebody)>>".into(),
    ];
    let mut b = "%PDF-1.7\n".to_string();
    let mut at = vec![];
    for (i, o) in all.iter().enumerate() {
        at.push(b.len());
        b += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let x = b.len();
    b += &format!("xref\n0 {}\n0000000000 65535 f \n", all.len() + 1);
    for a in at { b += &format!("{a:010} 00000 n \n") }
    b += &format!("trailer<</Size {}/Root 1 0 R/Info 14 0 R>>\nstartxref\n{x}\n%%EOF\n", all.len() + 1);
    let kinds = |s: &mut Session| s.hidden_data().unwrap().into_iter().map(|h| (h.kind, h.what)).collect::<Vec<_>>();
    let open = || Session::from_bytes(b.clone().into_bytes()).unwrap();
    let was = kinds(&mut open());
    assert_eq!(was.len(), 8, "{was:?}");
    let dir = tempfile::tempdir().unwrap();
    for (k, _) in &was {
        let mut s = open();
        s.remove_hidden(&[*k]).unwrap();
        let to = dir.path().join("out.pdf");
        s.save(Some(&to), SaveKind::Compact).unwrap();
        let mut s = Session::open(&to, None).ok().unwrap();
        let left: Vec<_> = kinds(&mut s).into_iter().filter(|(k, _)| *k != HiddenKind::EarlierVersions).collect();
        let want: Vec<_> = was.iter().filter(|w| w.0 != *k).cloned().collect();
        assert_eq!(left, want, "taking out {k:?}");
        let w = words(&s);
        assert!(w.contains("Plain words") && w.contains("Unseen words") == (*k != HiddenKind::InvisibleText), "{k:?}: {w}");
        assert!(*k != HiddenKind::Fields || w.contains("Ann"), "what was filled in stays to be read: {w}");
        let on_page = s.fields().unwrap().iter().filter(|f| f.widgets.iter().all(|w| w.in_annots)).count();
        assert_eq!(on_page, (*k != HiddenKind::Fields) as usize, "{k:?}");
    }
}

/// Values no program has drawn yet are drawn when the form is made part of the page, and seen
/// before that; hidden ones stay unseen.
#[test]
fn flattening_keeps_what_was_filled_in() {
    let mut b = "%PDF-1.7\n".to_string();
    let all = [
        "<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[5 0 R 6 0 R 7 0 R 8 0 R]/NeedAppearances true/DA(/Helv 12 Tf 0 g)/DR<</Font<</Helv 4 0 R>>>>>>>>",
        "<</Type/Pages/Kids[3 0 R]/Count 1>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Annots[5 0 R 6 0 R 7 0 R 8 0 R]/Resources<<>>>>",
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>",
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(name)/V(Ann)/Rect[40 700 240 720]/F 4/P 3 0 R>>",
        "<</Type/Annot/Subtype/Widget/FT/Ch/Ff 131072/T(land)/Opt[(Norway)(Sweden)]/V(Sweden)/Rect[40 600 240 620]/F 4/P 3 0 R>>",
        "<</Type/Annot/Subtype/Widget/FT/Tx/T(hidden)/V(Unseen)/Rect[40 500 240 520]/F 2/P 3 0 R>>",
        "<</Type/Annot/Subtype/Widget/FT/Btn/T(agree)/V/Yes/AS/Yes/Rect[40 400 60 420]/F 4/P 3 0 R>>",
    ];
    let mut at = vec![];
    for (i, o) in all.iter().enumerate() {
        at.push(b.len());
        b += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let x = b.len();
    b += &format!("xref\n0 {}\n0000000000 65535 f \n", all.len() + 1);
    for a in at { b += &format!("{a:010} 00000 n \n") }
    b += &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{x}\n%%EOF\n", all.len() + 1);
    let mut s = Session::from_bytes(b.into_bytes()).unwrap();
    // Ink in a field's box, at one pixel to the point.
    let ink = |s: &Session, y: usize| {
        let p = s.document().render(&documents_core::core::RenderRequest::page(0, 1.0), &documents_core::core::CancelToken::new()).unwrap();
        let row = |r: usize| p.data[(r * p.width as usize + 42) * 4..(r * p.width as usize + 100) * 4].chunks(4).filter(|c| c[0] < 128).count();
        (y..y + 18).map(row).sum::<usize>()
    };
    let rows = [842 - 719, 842 - 619, 842 - 419, 842 - 519];
    let before = rows.map(|y| ink(&s, y));
    s.apply(Op::FlattenForm { pages: None }).unwrap();
    let after = rows.map(|y| ink(&s, y));
    let w = words(&s);
    assert!(w.contains("Ann") && w.contains("Sweden") && !w.contains("Unseen"), "{w}");
    assert!(after[..3].iter().all(|n| *n > 5) && after[3] == 0, "after: {after:?}");
    assert!(before[..3].iter().all(|n| *n > 5) && before[3] == 0, "before: {before:?}");
}
