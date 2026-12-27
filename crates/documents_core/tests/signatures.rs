//! Nothing can be changed in a signed file without its signature saying so.

use documents_core::Session;
use documents_core::ops::edit::certificate::Placement;
use documents_core::protect::{self, Signing, Source, Told, Verdict, tell};
use std::path::{Path, PathBuf};

/// A page by hand, its objects known by number: 2 the pages, 3 the page, 4 its content, 5 its font.
fn signed(dir: &Path) -> PathBuf {
    let content = "BT /F1 12 Tf 72 700 Td (Pay 100 to Robin) Tj ET";
    let all = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>".into(),
        format!("<</Length {}>>stream\n{content}\nendstream", content.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into(),
    ];
    let mut out = "%PDF-1.7\n".to_string();
    let mut at = vec![];
    for (i, o) in all.iter().enumerate() {
        at.push(out.len());
        out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let x = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", all.len() + 1);
    for a in at { out += &format!("{a:010} 00000 n \n") }
    out += &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{x}\n%%EOF\n", all.len() + 1);
    let plain = dir.join("plain.pdf");
    std::fs::write(&plain, out).unwrap();
    let id = dir.join("id.pem");
    std::fs::write(&id, &*protect::create_local("Robin Example", "secret").unwrap()).unwrap();
    let ids = Source::Pem { certificates: id, key: None }.identities("secret").unwrap();
    let to = dir.join("signed.pdf");
    let how = Signing { identity: &ids[0], place: Placement::New { page: 0, rect: [300.0, 600.0, 500.0, 660.0] }, look: None, reason: "", location: "", time: None, certify: false };
    Session::open(&plain, None).ok().unwrap().sign_copy(&to, &how).unwrap();
    to
}
fn told(b: &[u8]) -> Vec<Told> {
    static TRUST: std::sync::LazyLock<documents_core::ops::edit::certificate::Trust> = std::sync::LazyLock::new(|| protect::trusted().unwrap());
    let b = std::sync::Arc::new(documents_core::ops::Bytes::Owned(b.to_vec()));
    protect::check_with(b, None, &TRUST).unwrap_or_default().iter().map(tell).collect()
}
/// Whether someone reading this would take the file for what was signed.
fn fooled(t: &[Told]) -> bool {
    t.iter().any(|t| t.verdict != Verdict::Bad)
}
fn find(b: &[u8], w: &str) -> usize {
    b.windows(w.len()).position(|x| x == w.as_bytes()).unwrap_or_else(|| panic!("no {w}"))
}
/// The file with newer versions of some objects added to its end, as an ordinary later change is.
fn later(b: &[u8], objects: &[(u32, String)]) -> Vec<u8> {
    let text = String::from_utf8_lossy(b);
    let before = text.rsplit("startxref").next().unwrap().trim().lines().next().unwrap().to_string();
    let root = text.rmatch_indices("/Root ").next().unwrap().0;
    let root: String = text[root + 6..].chars().take_while(|c| c.is_ascii_digit()).collect();
    let mut out = b.to_vec();
    if !out.ends_with(b"\n") { out.push(b'\n') }
    let mut table = String::from("xref\n");
    for (n, o) in objects {
        table += &format!("{n} 1\n{:010} 00000 n \n", out.len());
        out.extend(format!("{n} 0 obj\n{o}\nendobj\n").bytes());
    }
    let x = out.len();
    out.extend(format!("{table}trailer<</Size 60/Root {root} 0 R/Prev {before}>>\nstartxref\n{x}\n%%EOF\n").bytes());
    out
}

#[test]
fn a_copy_without_the_signature_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = Session::open(&signed(tmp.path()), None).ok().unwrap();
    let copy = tmp.path().join("copy.pdf");
    let r = s.save(Some(&copy), documents_core::SaveKind::Compact).unwrap();
    assert!(r.warnings[0].contains("not signed"), "{:?}", r.warnings);
    assert!(protect::check_signatures(&copy, None).unwrap().is_empty());
    // Saved again, there is nothing more to say.
    assert!(s.save(None, documents_core::SaveKind::Compact).unwrap().warnings.is_empty());
}

#[test]
fn no_byte_can_be_changed_unseen() {
    let tmp = tempfile::tempdir().unwrap();
    let b = std::fs::read(signed(tmp.path())).unwrap();
    let t = told(&b);
    assert!(t.len() == 1 && t[0].verdict == Verdict::Unknown && t[0].lines[0].starts_with("Not changed"), "{:?}", t[0].lines);
    // The signature itself lies between these; its unused end is zeros that mean nothing.
    let from = find(&b, "/Contents<");
    let to = from + b[from..].iter().position(|c| *c == b'>').unwrap();
    let b = &b;
    let part = &|of: usize| {
        let mut unseen = vec![];
        for i in (0..b.len()).filter(|i| *i < from || *i > to).skip(of).step_by(4) {
            let mut c = b.clone();
            c[i] ^= 1 << (i % 7);
            if fooled(&told(&c)) { unseen.push((i, String::from_utf8_lossy(&b[i.saturating_sub(12)..(i + 6).min(b.len())]).into_owned())) }
        }
        unseen
    };
    let unseen: Vec<_> = std::thread::scope(|s| (0..4).map(|of| s.spawn(move || part(of))).collect::<Vec<_>>().into_iter().flat_map(|t| t.join().unwrap()).collect());
    assert!(unseen.is_empty(), "{} of {}: {unseen:?}", unseen.len(), b.len());
}

#[test]
fn what_is_added_later_is_told() {
    let tmp = tempfile::tempdir().unwrap();
    let b = std::fs::read(signed(tmp.path())).unwrap();
    let fake = "BT /F1 12 Tf 72 700 Td (Pay 999 to Robin) Tj ET";
    let content = format!("<</Length {}>>stream\n{fake}\nendstream", fake.len());
    let page = "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 50 0 R/Resources<</Font<</F1 5 0 R>>>>>>";
    let cases: Vec<(&str, Vec<(u32, String)>)> = vec![
        ("other words", vec![(4, content.clone())]),
        ("another page in its place", vec![(2, "<</Type/Pages/Kids[51 0 R]/Count 1>>".into()), (50, content.clone()), (51, page.into())]),
        ("a page more", vec![(2, "<</Type/Pages/Kids[3 0 R 51 0 R]/Count 2>>".into()), (50, content.clone()), (51, page.into())]),
        ("a font that shows other letters", vec![(5, "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding<</Type/Encoding/Differences[49/nine 48/nine]>>>>".into())]),
        ("another document", vec![(1, "<</Type/Catalog/Pages 52 0 R>>".into()), (50, content), (51, page.replace("2 0 R/M", "52 0 R/M")), (52, "<</Type/Pages/Kids[51 0 R]/Count 1>>".into())]),
    ];
    for (what, objects) in cases {
        let c = later(&b, &objects);
        // As a reader sees it now.
        let p = tmp.path().join("look.pdf");
        std::fs::write(&p, &c).unwrap();
        let s = Session::open(&p, None).ok().unwrap_or_else(|| panic!("{what}: doesn't open"));
        let says: String = (0..s.document().page_count()).flat_map(|p| s.document().text_page(p).unwrap().chars.iter().map(|c| c.c).collect::<Vec<_>>()).collect();
        assert!(says.contains("999"), "{what}: a reader sees {says}");
        let t = told(&c);
        assert!(!fooled(&t), "{what}: {:?}", t[0].lines);
    }
    // Something after its end, and its end cut off.
    let mut c = b.clone();
    c.extend(b"\nanything at all");
    assert!(told(&c).iter().all(|t| !t.lines[0].starts_with("Not changed")));
    assert!(!fooled(&told(&b[..b.len() - 40])));
}

/// The parts a signature covers are named in the file itself, where they can be changed too.
#[test]
fn a_signature_that_covers_less_is_told() {
    let tmp = tempfile::tempdir().unwrap();
    let b = std::fs::read(signed(tmp.path())).unwrap();
    let r = find(&b, "/ByteRange");
    let end = r + b[r..].iter().position(|c| *c == b']').unwrap() + 1;
    let old = String::from_utf8_lossy(&b[r..end]).into_owned();
    let n: Vec<usize> = old.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    assert_eq!(n.len(), 4);
    let with = |new: String| {
        let mut c = b.clone();
        assert!(new.len() <= old.len(), "{new} for {old}");
        c[r..end].copy_from_slice(format!("{new:<w$}", w = old.len()).as_bytes());
        c
    };
    for new in [format!("/ByteRange[0 {} {} 0]", n[1], n[2]), "/ByteRange[0 0 0 0]".into(), format!("/ByteRange[0 {}]", n[1]), "/ByteRange[]".into(), String::new()] {
        assert!(!fooled(&told(&with(new.clone()))), "{new}");
    }
    // The signed end moved away and other things put where it was, the range pointing to it still.
    let tail = &b[n[2]..];
    let mut c = b[..n[2]].to_vec();
    let more = b"\n4 0 obj\n<</Length 0>>stream\n\nendstream\nendobj\n";
    c.extend(more);
    c.extend(tail);
    let new = format!("/ByteRange[0 {} {} {}]", n[1], n[2] + more.len(), n[3]);
    if new.len() <= old.len() {
        c[r..end].copy_from_slice(format!("{new:<w$}", w = old.len()).as_bytes());
        assert!(!fooled(&told(&c)), "moved");
    }
}
