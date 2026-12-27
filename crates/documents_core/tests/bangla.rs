//! Bangla, as typed, read, found, changed and taken out.

use documents_core::Session;
use documents_core::content::{Restyle, TextPart};
use documents_core::export::replace::Match;
use documents_core::ops::edit::fonts::{FontSpec, StandardFont};
use documents_core::ops::edit::{Op, TextBox};

const WORDS: &str = "আমি বাংলায় গান গাই। শিক্ষা প্রতিষ্ঠানের কর্মক্ষেত্রে স্ত্রী ও পুরুষ সমান কৌশলে কাজ করেন, এবং পৃথিবীর সবচেয়ে বড় নদীর পাড়ে তাঁরা বাস করেন।";

/// Text at a place of a page, or `None` where no font of the computer has Bangla.
fn page(texts: &[([f64; 4], &str)]) -> Option<Session> {
    let mut s = Session::from_bytes(documents_core::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    for (rect, words) in texts {
        let item = TextBox { text: words.to_string(), rect: *rect, font: FontSpec::Standard(StandardFont::Helvetica), size: 14.0, line_height: 1.5, ..Default::default() };
        if let Err(e) = s.apply(Op::AddText { page: 0, item }) {
            assert!(!cfg!(any(windows, target_os = "macos")), "{e}");
            return None;
        }
    }
    Some(s)
}
fn words(s: &Session) -> String {
    let t = s.document().text_page(0).unwrap();
    t.text_range(0..t.chars.len()).split_whitespace().collect::<Vec<_>>().join(" ")
}
fn part(s: &mut Session, with: &str) -> TextPart {
    s.parts(0, &[]).unwrap().text.into_iter().find(|p| p.text.contains(with)).unwrap_or_else(|| panic!("no part with {with}"))
}
fn hits(s: &Session, word: &str) -> Vec<Match> {
    let t = s.document().text_page(0).unwrap();
    let (all, word): (Vec<char>, Vec<char>) = (t.chars.iter().map(|c| c.c).collect(), word.chars().collect());
    (0..all.len()).filter(|i| all[*i..].starts_with(&word)).map(|start| Match { page: 0, start, end: start + word.len(), rects: vec![] }).collect()
}

#[test]
fn it_reads_back_as_typed_and_is_typed_in_again() {
    let Some(mut s) = page(&[([72.0, 72.0, 400.0, 72.0], WORDS), ([72.0, 140.0, 560.0, 140.0], "নিচের লাইন এখানে, যা অনুচ্ছেদটির চেয়ে অনেক বেশি চওড়া এবং এক লাইনেই থাকে")]) else { return };
    assert!(words(&s).contains(WORDS), "{}", words(&s));
    let (p, below) = (part(&mut s, "গান"), part(&mut s, "নিচের").rect);
    assert!(p.shaped);
    assert_eq!(p.text, WORDS);
    let more = WORDS.replace("গান গাই", "গান গাই, কবিতা লিখি, ছবি আঁকি আর প্রতিদিন বিকেলে নদীর ধারে বন্ধুদের সঙ্গে হাঁটতে যাই");
    s.set_words(0, &p, &more).unwrap();
    let now = part(&mut s, "গান");
    assert_eq!(now.text, more);
    assert!((now.rect[1] - p.rect[1]).abs() < 0.1 && now.rect[2] <= p.rect[2].max(400.0) + 1.0, "{:?} {:?}", now.rect, p.rect);
    let moved = part(&mut s, "নিচের");
    assert!(moved.text.ends_with("এক লাইনেই থাকে"), "all of it: {}", moved.text);
    let moved = moved.rect;
    assert!(moved[1] > below[1] + 10.0 && moved[1] > now.rect[3], "the line below made room: {below:?} {moved:?}");
    // Once more, on what was just set.
    s.set_words(0, &now, &more.replace("ছবি আঁকি", "মাছ ধরি")).unwrap();
    assert!(part(&mut s, "মাছ ধরি").text.contains("কর্মক্ষেত্রে স্ত্রী"));
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(part(&mut s, "গান"), p);
    assert_eq!(part(&mut s, "নিচের").rect, below);
}

#[test]
fn its_look_and_width_change() {
    let Some(mut s) = page(&[([72.0, 72.0, 400.0, 72.0], WORDS)]) else { return };
    let p = part(&mut s, "গান");
    s.restyle(0, &p, &Restyle { size: Some(18.0), color: Some([1.0, 0.0, 0.0]), ..Default::default() }).unwrap();
    let big = part(&mut s, "গান");
    assert_eq!((big.text.as_str(), big.look.size.round(), big.look.color), (WORDS, 18.0, [1.0, 0.0, 0.0]));
    assert!(big.rect[3] > p.rect[3] + 20.0);
    s.widen(0, &big, [72.0, 250.0]).unwrap();
    let narrow = part(&mut s, "গান");
    assert!(narrow.rect[2] < 252.0 && narrow.rect[3] > big.rect[3] + 20.0, "{:?}", narrow.rect);
    assert_eq!(narrow.text, WORDS);
}

#[test]
fn words_of_it_are_replaced() {
    let Some(mut s) = page(&[([72.0, 72.0, 400.0, 72.0], WORDS), ([72.0, 300.0, 72.0, 300.0], "English করেন too")]) else { return };
    let h = hits(&s, "করেন");
    assert_eq!(h.len(), 3);
    let (n, why) = s.replace(&h, "করেছিলেন").unwrap();
    assert_eq!((n, why.len()), (3, 0), "{why:?}");
    assert!(words(&s).contains(&WORDS.replace("করেন", "করেছিলেন")) && words(&s).contains("English করেছিলেন too"), "{}", words(&s));
    s.undo().unwrap();
    assert!(words(&s).contains(WORDS), "one step back");
}

#[test]
fn a_word_of_it_is_redacted_however_its_letters_are_stored() {
    use documents_core::protect::find_private;
    let Some(mut s) = page(&[([72.0, 72.0, 400.0, 72.0], WORDS)]) else { return };
    let before = words(&s);
    // One letter, and two, for the same.
    for word in ["ব\u{9DC}", "ব\u{9A1}\u{9BC}"] {
        assert_eq!(find_private(s.document(), 0, &[], word).unwrap().unwrap().len(), 1, "{word}");
    }
    let areas = find_private(s.document(), 0, &[], "প্রতিষ্ঠানের").unwrap().unwrap();
    s.redact(&vec![(0, areas)]).unwrap();
    let after = words(&s);
    assert!(!after.contains("প্রতিষ্ঠানের") && !after.contains("তিষ্ঠা"), "{after}");
    assert!(after.contains("শিক্ষা") && after.contains("কর্মক্ষেত্রে"), "its neighbours stay: {before} / {after}");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    s.save(Some(&path), documents_core::SaveKind::Normal).unwrap();
    let again = Session::open(&path, None).ok().unwrap();
    assert!(!words(&again).contains("ষ্ঠা"));
    // Nor is it recorded anywhere: every stream of the file, unpacked.
    let raw = std::fs::read(&path).unwrap();
    let mut streams = 0;
    for i in (0..raw.len()).filter(|i| raw[*i..].starts_with(b"stream")) {
        let mut out = vec![];
        let at = i + 6 + raw[i + 6..].iter().take_while(|b| b"\r\n".contains(b)).count();
        let _ = std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(&raw[at..]), &mut out);
        streams += usize::from(!out.is_empty());
        // (A font's own list still says which letter each of its shapes is.)
        assert!(!String::from_utf8_lossy(&out).contains("09B709CD09A009BE"), "{}", String::from_utf8_lossy(&out));
    }
    assert!(streams > 1);
}

/// Most programs give the letters as they are drawn: a vowel sign before its consonants, an r above
/// them after.
#[test]
fn letters_stored_as_they_are_drawn_read_as_they_are_spelled() {
    // Code: letters (one joined letter as older fonts give it). Drawn: ি আ... as `আিম েকান কমর্`.
    let map = ["আ", "\u{9BF}", "ম", "\u{9C7}", "ক", "\u{9BE}", "ন", "র\u{9CD}", "পর\u{9CD}", "ত"];
    let chars: String = map.iter().enumerate().map(|(i, t)| format!("<{:02X}> <{}>\n", 65 + i, t.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>())).collect();
    let cmap = format!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapType 2 def 1 begincodespacerange <00> <FF> endcodespacerange {} beginbfchar\n{chars}endbfchar endcmap end end", map.len());
    let show = "BT /F 24 Tf 72 700 Td (ABC DEFG ECH BIJ) Tj ET";
    let pdf = format!("%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F 5 0 R>>>>/Contents 4 0 R>>endobj\n4 0 obj<</Length {}>>stream\n{show}\nendstream endobj\n5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Courier/ToUnicode 6 0 R>>endobj\n6 0 obj<</Length {}>>stream\n{cmap}\nendstream endobj\ntrailer<</Root 1 0 R/Size 7>>\n", show.len(), cmap.len());
    let s = Session::from_bytes(pdf.into_bytes()).unwrap();
    assert_eq!(words(&s), "আমি কোন কর্ম প্রিত");
}

/// Signs set higher or lower than their letter, in the scripts that have them.
#[test]
fn text_after_a_raised_or_lowered_sign_is_kept() {
    for text in ["ধু ক", "বন্ধুদের সঙ্গে", "রুপা দূরে শুধু পূর্ণ হৃদয়", "بِسْمِ اللَّهِ الرَّحْمَٰنِ", "น้ำที่นี่ ก็ดี"] {
        let Some(s) = page(&[([72.0, 72.0, 500.0, 72.0], text)]) else { return };
        let (got, want) = (words(&s), text);
        let letters = |t: &str| { let mut v: Vec<char> = t.chars().filter(|c| !c.is_whitespace()).collect(); v.sort(); v };
        assert_eq!(letters(&got), letters(want), "{got} for {want}");
        if text.starts_with(|c: char| ('\u{980}'..'\u{A00}').contains(&c)) {
            assert_eq!(got, want);
        }
    }
}

#[test]
fn it_is_found_as_it_is_spelled() {
    use documents_core::core::search::{Query, SearchOptions};
    let Some(s) = page(&[([72.0, 72.0, 500.0, 72.0], "বাংলা গান বড় শিক্ষা")]) else { return };
    for exact in [false, true] {
        // The dotted letter as one and as two; a word half typed.
        for (word, n) in [("গান", 1), ("গন", 0), ("ব\u{9DC}", 1), ("ব\u{9A1}\u{9BC}", 1), ("বাংল", 1), ("শিক্ষা", 1), ("শক্ষ", 0)] {
            let q = Query::new(word, SearchOptions { ignore_diacritics: !exact, case_sensitive: exact, ..Default::default() }).unwrap();
            assert_eq!(s.document().find_on_page(0, &q, 9).unwrap().0, n, "{word}, exactly: {exact}");
        }
    }
}

#[test]
fn a_mark_over_part_of_a_joined_letter_takes_all_of_it() {
    let Some(mut s) = page(&[([72.0, 72.0, 500.0, 72.0], "আমি প্রকাশনী দেখি")]) else { return };
    let t = s.document().text_page(0).unwrap();
    let all: Vec<char> = t.chars.iter().map(|c| c.c).collect();
    let b = |c: char| { let b = t.chars[all.iter().position(|x| *x == c).unwrap()].quad.bbox(); [b.x0, b.y0, b.x1, b.y1].map(f64::from) };
    // From within the joined letter to the word's end.
    let (from, to) = (b('র'), b('শ'));
    s.redact(&vec![(0, vec![[from[0], from[1], to[2], to[3]]])]).unwrap();
    let after = words(&s);
    assert!(!after.contains('প') && !after.contains('র') && after.starts_with("আমি") && after.ends_with("দেখি"), "{after}");
}
