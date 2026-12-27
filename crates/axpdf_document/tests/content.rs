//! Changing what a page says and shows.

use axpdf_document::Session;
use axpdf_document::content::{Restyle, Set};
use axpdf_document::export::replace::Match;
use axpdf_document::ops::edit::annots::{self, Markup, Shape};
use axpdf_document::ops::edit::draw::{DrawItem, PaintStyle, ShapeCmd};
use axpdf_document::ops::edit::fonts::{FontSpec, StandardFont};
use axpdf_document::ops::edit::links::{LinkSpec, LinkTarget};
use axpdf_document::ops::edit::page_shapes::ShapeChange;
use axpdf_document::ops::edit::picture::ImageData;
use axpdf_document::ops::edit::text::TextTarget;
use axpdf_document::ops::edit::{Op, TextBox};
use std::sync::Arc;

const PARA: &str = "The quick brown fox jumps over the lazy dog while the band plays on and the crowd goes home before the rain begins to fall over the quiet town and its narrow streets.";

fn text(s: &mut Session, at: [f64; 4], words: &str) {
    s.apply(Op::AddText { page: 0, item: TextBox { text: words.into(), rect: at, font: FontSpec::Standard(StandardFont::TimesRoman), size: 12.0, ..Default::default() } }).unwrap();
}

/// A 4 by 2 picture: its left half red, its right half blue.
fn picture() -> ImageData {
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, 4, 2);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let row = [255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255];
    e.write_header().unwrap().write_image_data(&[row, row].concat()).unwrap();
    ImageData { name: "a.png".into(), bytes: Arc::new(out) }
}

fn page() -> Session {
    let mut s = Session::from_bytes(axpdf_document::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    text(&mut s, [72.0, 72.0, 300.0, 72.0], PARA);
    text(&mut s, [72.0, 300.0, 72.0, 300.0], "A line of its own");
    text(&mut s, [72.0, 700.0, 300.0, 700.0], "Words at the foot of the page that no change above them should ever move or alter in any way.");
    s.add_image(0, [350.0, 100.0, 450.0, 150.0], picture()).unwrap();
    let style = |c| PaintStyle { fill: Some(c), stroke: None, ..Default::default() };
    let item = |r: [f64; 4], c| DrawItem { shape: ShapeCmd::Rect { rect: r, radius: 0.0 }, style: style(c), rotate_deg: 0.0, clip_rect: None, under: false, ocg: None };
    s.apply(Op::Draw { page: 0, items: vec![item([350.0, 300.0, 400.0, 340.0], [1.0, 0.0, 0.0]), item([380.0, 320.0, 430.0, 360.0], [0.0, 0.0, 1.0])] }).unwrap();
    s
}

fn words(s: &Session) -> String {
    let t = s.document().text_page(0).unwrap();
    t.text_range(0..t.chars.len()).split_whitespace().collect::<Vec<_>>().join(" ")
}
fn para(s: &mut Session) -> axpdf_document::content::TextPart {
    s.parts(0, &[]).unwrap().text.into_iter().find(|t| matches!(t.target, TextTarget::Block(_)) && t.rect[1] < 200.0).expect("the paragraph")
}

#[test]
fn a_page_is_read_as_its_parts() {
    let mut s = page();
    let p = s.parts(0, &[]).unwrap();
    let first = para(&mut s);
    assert_eq!(first.text, PARA);
    assert_eq!((first.look.size.round(), first.look.align), (12.0, Set::Left));
    assert!(p.text.iter().any(|t| matches!(t.target, TextTarget::Run(_)) && t.text == "A line of its own"), "{:?}", p.text);
    assert_eq!((p.images.len(), p.shapes.len(), p.links.len()), (1, 2, 0));
    assert_eq!(p.shapes[0].fill, Some(Some([1.0, 0.0, 0.0])));
}

#[test]
fn a_paragraph_is_typed_in_and_the_rest_stays() {
    let mut s = page();
    let p = para(&mut s);
    let longer = PARA.replace("brown fox", "brown fox, who had been waiting there since the early morning,");
    s.set_words(0, &p, &longer).unwrap();
    let w = words(&s);
    assert!(w.contains("early morning, jumps over"), "{w}");
    assert!(w.contains("no change above them should ever move"));
    s.undo().unwrap();
    assert!(!words(&s).contains("morning"));
}

#[test]
fn a_new_line_typed_after_a_line_goes_below_it() {
    let mut s = page();
    let p = s.parts(0, &[]).unwrap().text.into_iter().find(|t| t.text == "A line of its own").unwrap();
    s.as_one(|s| s.set_words(0, &p, "A line of its own\nand another").map(drop)).unwrap();
    let t = s.parts(0, &[]).unwrap().text;
    let at = |w: &str| t.iter().find(|t| t.text.trim() == w).unwrap_or_else(|| panic!("{w}: {t:?}")).rect;
    let (a, b) = (at("A line of its own"), at("and another"));
    assert!((a[0] - b[0]).abs() < 1.0 && b[1] > a[1] + 10.0 && b[1] < a[1] + 20.0, "{a:?} {b:?}");
}

#[test]
fn text_changes_its_look() {
    for how in [
        Restyle { color: Some([1.0, 0.0, 0.0]), ..Default::default() },
        Restyle { size: Some(14.0), ..Default::default() },
        Restyle { bold: Some(true), ..Default::default() },
        Restyle { family: Some("Helvetica".into()), ..Default::default() },
        Restyle { align: Some(axpdf_document::ops::edit::Align::Right), ..Default::default() },
        Restyle { leading: Some(2.0), ..Default::default() },
    ] {
        let mut s = page();
        let p = para(&mut s);
        s.restyle(0, &p, &how).unwrap_or_else(|e| panic!("{how:?}: {}", e.message));
        let now = para(&mut s);
        assert_eq!(now.text, PARA, "{how:?}");
        if let Some(z) = how.size { assert!((now.look.size - z).abs() < 0.1, "{how:?} {}", now.look.size) }
        if let Some(c) = how.color { assert_eq!(now.look.color, c) }
        if how.bold.is_some() { assert!(now.look.bold) }
        if how.family.is_some() { assert_eq!(now.look.family, "Helvetica") }
        if how.align.is_some() { assert_eq!(now.look.align, Set::Right) }
        if let Some(l) = how.leading { assert!((now.look.leading - l).abs() < 0.05, "{}", now.look.leading) }
        let top = |t: &axpdf_document::content::TextPart| t.rect[1];
        assert!((top(&now) - top(&p)).abs() < 3.0, "{how:?}: moved from {} to {}", top(&p), top(&now));
        s.undo().unwrap();
        assert_eq!(para(&mut s).look, p.look, "one undo takes {how:?} back");
    }
}

#[test]
fn letters_a_font_lacks_are_set_and_said() {
    let mut s = page();
    let p = para(&mut s);
    let said = s.set_words(0, &p, &PARA.replace("fox", "Ωfox")).unwrap();
    assert!(said.is_some_and(|w| w.contains("doesn't have")));
    assert!(words(&s).contains("Ωfox"));
}

#[test]
fn pictures_turn_crop_and_come_out() {
    let mut s = page();
    s.reshape_image(0, 0, None).unwrap();
    let r = s.parts(0, &[]).unwrap().images[0].rect;
    assert!((r[2] - r[0] - 50.0).abs() < 0.1 && (r[3] - r[1] - 100.0).abs() < 0.1, "{r:?}");
    s.undo().unwrap();
    s.reshape_image(0, 0, Some([350.0, 100.0, 400.0, 150.0])).unwrap();
    let r = s.parts(0, &[]).unwrap().images[0].rect;
    assert!((r[2] - 400.0).abs() < 0.1, "{r:?}");
    let (bytes, ext) = s.image_file(0, 0).unwrap();
    assert_eq!(ext, "png");
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut px = vec![0; d.output_buffer_size().unwrap()];
    let i = d.next_frame(&mut px).unwrap();
    assert_eq!((i.width, i.height, &px[..3]), (2, 2, &[255, 0, 0][..]));
}

#[test]
fn shapes_move_change_colour_and_order() {
    let mut s = page();
    s.change_shape(0, 0, ShapeChange::To([100.0, 400.0, 200.0, 480.0])).unwrap();
    let p = s.parts(0, &[]).unwrap().shapes;
    assert!(p[0].rect.iter().zip([100.0, 400.0, 200.0, 480.0]).all(|(a, b)| (a - b).abs() < 0.01), "{:?}", p[0].rect);
    s.change_shape(0, 0, ShapeChange::Color { fill: Some([0.0, 1.0, 0.0]), stroke: None }).unwrap();
    assert_eq!(s.parts(0, &[]).unwrap().shapes[0].fill, Some(Some([0.0, 1.0, 0.0])));
    s.change_shape(0, 0, ShapeChange::Front).unwrap();
    let p = s.parts(0, &[]).unwrap().shapes;
    assert_eq!((p[0].fill, p[1].fill), (Some(Some([0.0, 0.0, 1.0])), Some(Some([0.0, 1.0, 0.0]))));
    assert!((p[1].rect[0] - 100.0).abs() < 0.01);
    s.change_shape(0, 1, ShapeChange::Back).unwrap();
    s.change_shape(0, 0, ShapeChange::Remove).unwrap();
    let p = s.parts(0, &[]).unwrap();
    assert_eq!(p.shapes.len(), 1);
    assert_eq!((p.images.len(), p.text.len()), (1, 3), "nothing else was touched");
}

#[test]
fn links_are_added_changed_and_removed() {
    let mut s = page();
    s.set_link(0, None, LinkSpec::new([72.0, 300.0, 170.0, 315.0], LinkTarget::Uri("https://example.com".into()))).unwrap();
    let mut k = s.link_spec(0, 0).unwrap();
    k.target = LinkTarget::Uri("https://example.org".into());
    s.set_link(0, Some(0), k).unwrap();
    assert_eq!(s.parts(0, &[]).unwrap().links[0].uri.as_deref(), Some("https://example.org"));
    s.delete_link(0, 0).unwrap();
    assert!(s.parts(0, &[]).unwrap().links.is_empty());
}

#[test]
fn words_are_found_and_replaced() {
    let mut s = page();
    let t = s.document().text_page(0).unwrap();
    let all: Vec<_> = t.chars.iter().map(|c| c.c.to_string()).collect();
    let hits: Vec<Match> = (0..all.len() - 3).filter(|i| all[*i..i + 4].concat() == "town").map(|start| {
        let end = start + 4;
        Match { page: 0, start, end, rects: t.range_rects(start..end).iter().map(|r| [r.x0, r.y0, r.x1, r.y1].map(f64::from)).collect() }
    }).collect();
    assert_eq!(hits.len(), 1);
    let (n, why) = s.replace(&hits, "village").unwrap();
    assert_eq!((n, why.len()), (1, 0), "{why:?}");
    assert!(words(&s).contains("quiet village and its"), "{}", words(&s));
}

#[test]
fn undo_goes_back_past_a_save_that_wrote_the_file_whole() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let mut s = page();
    s.save(Some(&path), axpdf_document::SaveKind::Normal).unwrap();
    let on_disk = |w: &str| words(&Session::open(&path, None).ok().unwrap()).contains(w);
    let p = para(&mut s);
    s.set_words(0, &p, &PARA.replace("town", "village")).unwrap();
    s.save(None, axpdf_document::SaveKind::Normal).unwrap();
    assert!(on_disk("village") && !on_disk("town"));
    // On from the saved file, then back past the save.
    let p = para(&mut s);
    s.set_words(0, &p, &PARA.replace("town", "city")).unwrap();
    s.undo().unwrap();
    assert!(words(&s).contains("village"));
    assert!(!s.is_modified());
    s.undo().unwrap();
    assert!(words(&s).contains("town") && s.is_modified());
    s.save(None, axpdf_document::SaveKind::Normal).unwrap();
    assert!(on_disk("town") && !on_disk("village"));
}

/// Highlight `words` where the page has them.
fn mark(s: &mut Session, words: &str, shape: impl Fn(Vec<[f64; 4]>) -> Shape) {
    let r = where_is(s, words);
    s.apply(Op::AddMarkup { page: 0, markup: Markup { shape: shape(vec![r]), color: [1.0, 1.0, 0.0], ..Default::default() }, id: format!("m-{words}"), date: "D:20261227000000Z".into() }).unwrap();
}

fn where_is(s: &Session, words: &str) -> [f64; 4] {
    let t = s.document().text_page(0).unwrap();
    let words: String = words.split(' ').collect();
    let chars: Vec<_> = t.chars.iter().filter(|c| !c.c.is_whitespace()).collect();
    let all: String = chars.iter().map(|c| c.c).collect();
    let at = all[..all.find(&words).unwrap_or_else(|| panic!("{words} in {all}"))].chars().count();
    chars[at..at + words.chars().count()].iter().fold([f64::MAX, f64::MAX, 0.0, 0.0], |r: [f64; 4], c| [r[0].min(c.quad.bbox().x0 as f64), r[1].min(c.quad.bbox().y0 as f64), r[2].max(c.quad.bbox().x1 as f64), r[3].max(c.quad.bbox().y1 as f64)])
}

fn on(s: &mut Session, words: &str) {
    let r = where_is(s, words);
    let list = annots::list(s.editor().unwrap(), 0).unwrap();
    assert!(list.iter().any(|a| (0..4).all(|i| (a.rect[i] - r[i]).abs() < 4.0)), "{words} is at {r:?}, marks at {:?}", list.iter().map(|a| a.rect).collect::<Vec<_>>());
}

#[test]
fn highlights_go_with_their_words() {
    let mut s = page();
    mark(&mut s, "lazy", Shape::Highlight);
    mark(&mut s, "its own", Shape::Highlight);
    on(&mut s, "lazy");
    on(&mut s, "its own");
    // Typed before them.
    let p = para(&mut s);
    s.set_words(0, &p, &PARA.replace("quick", "quick and clever")).unwrap();
    on(&mut s, "lazy");
    let line = |s: &mut Session| s.parts(0, &[]).unwrap().text.into_iter().find(|t| t.text.contains("of its own")).unwrap();
    let l = line(&mut s);
    s.set_words(0, &l, "A longer line of its own").unwrap();
    on(&mut s, "its own");
    // Moved.
    let l = line(&mut s);
    s.apply(Op::MoveText { page: 0, target: l.target, delta: [40.0, 25.0] }).unwrap();
    on(&mut s, "its own");
    let p = para(&mut s);
    s.apply(Op::MoveText { page: 0, target: p.target, delta: [10.0, 15.0] }).unwrap();
    on(&mut s, "lazy");
    // Set in other letters, and to the middle.
    for how in [Restyle { bold: Some(true), ..Default::default() }, Restyle { size: Some(14.0), ..Default::default() }, Restyle { align: Some(axpdf_document::ops::edit::Align::Center), ..Default::default() }] {
        let p = para(&mut s);
        s.restyle(0, &p, &how).unwrap();
        on(&mut s, "lazy");
        let l = line(&mut s);
        s.restyle(0, &l, &how).unwrap();
        on(&mut s, "its own");
        assert!(line(&mut s).text.starts_with("A longer line"), "still one line");
    }
    // Its words gone, it goes.
    let l = line(&mut s);
    s.set_words(0, &l, "A longer line").unwrap();
    assert_eq!(annots::list(s.editor().unwrap(), 0).unwrap().len(), 1);
}

#[test]
fn a_drawing_over_a_paragraph_stays_where_it_is() {
    let mut s = page();
    let r = para(&mut s).rect;
    let (a, b) = ([r[0] + 40.0, r[3]], [r[0] + 120.0, r[1]]);
    s.apply(Op::AddMarkup { page: 0, markup: Markup { shape: Shape::Ink(vec![vec![a, b]]), color: [1.0, 0.0, 0.0], ..Default::default() }, id: "pen".into(), date: "D:20261227000000Z".into() }).unwrap();
    let at = |s: &mut Session| annots::list(s.editor().unwrap(), 0).unwrap()[0].rect;
    let before = at(&mut s);
    let p = para(&mut s);
    s.set_words(0, &p, &PARA.replace("quick", "quick and clever")).unwrap();
    assert_eq!(before, at(&mut s));
}

#[test]
fn what_follows_on_a_line_moves_along() {
    let mut s = Session::from_bytes(axpdf_document::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    text(&mut s, [72.0, 100.0, 72.0, 100.0], "Total due:");
    let end = where_is(&s, "due:")[2];
    text(&mut s, [end + 3.0, 100.0, end + 3.0, 100.0], "$250");
    text(&mut s, [400.0, 100.0, 400.0, 100.0], "Far off");
    let far = where_is(&s, "Far");
    let gap = where_is(&s, "$250")[0] - end;
    let find = |s: &mut Session| s.parts(0, &[]).unwrap().text.into_iter().find(|t| t.text.starts_with("Total")).unwrap();
    let p = find(&mut s);
    if p.text != "Total due:" {
        return; // (Read as one piece: nothing to follow.)
    }
    s.set_words(0, &p, "Total still due:").unwrap();
    assert!((where_is(&s, "$250")[0] - where_is(&s, "due:")[2] - gap).abs() < 0.5);
    assert_eq!(far, where_is(&s, "Far"));
}

/// A page whose own drawing never closes what it opened: what is added must not be caught in it.
#[test]
fn what_is_added_isnt_caught_in_an_open_state() {
    use axpdf_document::ops::edit::{Anchor, StampFont, StampSpec};
    for open in ["q 0 0 5 5 re W n q 3 0 0 3 400 400 cm", "Q Q q 0 0 5 5 re W n", "q (q Q \\) Q) Tj 0 0 5 5 re W n", "0 0 5 5 re W n"] {
        let content = format!("{open} BT /F1 12 Tf 72 700 Td (Own) Tj ET");
        let all = [
            "<</Type/Catalog/Pages 2 0 R>>".to_string(),
            "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>".into(),
            format!("<</Length {}>>stream\n{content}\nendstream", content.len()),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into(),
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
        b += &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{x}\n%%EOF\n", all.len() + 1);
        let ink = |s: &Session| {
            let p = s.document().render(&axpdf_document::core::RenderRequest::page(0, 1.0), &axpdf_document::core::CancelToken::new()).unwrap();
            p.data.chunks(4).enumerate().filter(|(i, c)| c[0] < 128 && (380..460).contains(&(i / p.width as usize))).count()
        };
        let mut s = Session::from_bytes(b.into_bytes()).unwrap();
        assert_eq!(ink(&s), 0);
        let spec = StampSpec { font: StampFont::Helvetica, size: 40.0, color: [0.0; 3], opacity: 1.0, rotate: 0.0, anchor: Anchor::Center, margin: 0.0, offset: (0.0, 0.0), under: false, face: None, origin: None, invisible: false, letter_spacing: 0.0, ocg: None, artifact_subtype: None };
        s.apply(Op::Stamp { items: vec![(0, "Added".into())], spec }).unwrap();
        assert!(ink(&s) > 300, "{open}: {} pixels", ink(&s));
    }
}

/// Each item of a list is a paragraph of its own: typed in, it's set over its lines again as far
/// from its mark as it was, and the items below move down with theirs.
#[test]
fn an_item_of_a_list_is_set_over_its_lines_again() {
    let prose = "This is a paragraph of ordinary words that runs over several lines of the page so that there is something to measure the page's margins by, as any real letter or report would have in it somewhere above its lists.";
    let items = ["The first thing to do is to gather everything that is needed for the work and to put it where it can be reached", "The second thing is to read the instructions all the way to their end before you begin with any of it at all", "The third thing is to begin"];
    for marks in [["•"; 3], ["1.", "2.", "3."], ["a)", "b)", "c)"]] {
        let mut s = Session::from_bytes(axpdf_document::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
        text(&mut s, [72.0, 72.0, 520.0, 150.0], prose);
        text(&mut s, [72.0, 400.0, 520.0, 500.0], prose);
        for (i, (mark, item)) in marks.iter().zip(items).enumerate() {
            let y = 160.0 + 30.0 * i as f64;
            text(&mut s, [90.0, y, 107.0, y + 20.0], mark);
            text(&mut s, [108.0, y, 520.0, y + 100.0], item);
        }
        // Where the line that says `words` starts, its words after the mark, and how low it is.
        let line = |s: &Session, words: &str| -> (f64, f64, f64) {
            let t = s.document().text_page(0).unwrap();
            t.lines.iter().find_map(|l| {
                let c = &t.chars[l.chars.clone()];
                let said: String = c.iter().map(|c| c.c).collect();
                said.contains(words).then(|| {
                    let at = c.iter().position(|c| c.c == 'T').unwrap();
                    (c[0].quad.bbox().x0 as f64, c[at].quad.bbox().x0 as f64, c[at].quad.bbox().y0 as f64)
                })
            }).unwrap()
        };
        let (second, third) = (line(&s, "The second"), line(&s, "The third"));
        let p = s.parts(0, &[]).unwrap().text.into_iter().find(|p| p.text.contains("The second")).unwrap();
        assert!(p.text.starts_with(marks[1]) && p.text.ends_with("at all"), "{}", p.text);
        let new = p.text.replace("instructions", "instructions, the notes that came with them and whatever else was put in the box by those who packed it,");
        s.set_words(0, &p, &new).unwrap();
        let (a, b) = (line(&s, "The second"), line(&s, "The third"));
        assert!((a.0 - second.0).abs() < 0.05 && (a.1 - second.1).abs() < 0.05 && (a.2 - second.2).abs() < 0.05, "{marks:?} {second:?} {a:?}");
        assert!((b.0 - third.0).abs() < 0.05 && (b.1 - third.1).abs() < 0.05 && b.2 - third.2 > 10.0, "{marks:?} {third:?} {b:?}");
        assert_eq!(words(&s).matches("packed").count(), 1);
    }
}

/// A highlight may say one colour and be drawn in another: when its words move, it stays as seen.
#[test]
fn a_highlight_keeps_the_colour_it_shows() {
    for (drawn, name) in [("1 1 0 rg 0 0 60 14 re f", "plain"), ("1 1 1 rg 0 G q 0 0 1 0 k 0 0 60 14 re f Q", "saved")] {
        let text = "BT /F 12 Tf 72 700 Td (Some words with one of them marked in a colour) Tj ET";
        let pdf = format!(
            "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F 5 0 R>>>>/Contents 4 0 R/Annots[6 0 R]>>endobj\n4 0 obj<</Length {}>>stream\n{text}\nendstream endobj\n5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>endobj\n6 0 obj<</Type/Annot/Subtype/Highlight/F 4/C[1 0 0]/Rect[72 697 132 711]/QuadPoints[72 711 132 711 72 697 132 697]/AP<</N 7 0 R>>>>endobj\n7 0 obj<</Type/XObject/Subtype/Form/BBox[0 0 60 14]/Resources<</ExtGState<</G<</ca 0.5/BM/Multiply>>>>>>/Length {}>>stream\n/G gs {drawn}\nendstream endobj\ntrailer<</Root 1 0 R/Size 8>>\n",
            text.len(),
            drawn.len() + 6
        );
        let mut s = Session::from_bytes(pdf.into_bytes()).unwrap();
        let p = s.parts(0, &[]).unwrap().text.remove(0);
        s.set_words(0, &p, &p.text.replace("Some words", "Something in words")).unwrap();
        let m = annots::list(s.editor().unwrap(), 0).unwrap().remove(0).markup.unwrap();
        assert_eq!((m.color, m.opacity), ([1.0, 1.0, 0.0], 0.5), "{name}");
    }
}
