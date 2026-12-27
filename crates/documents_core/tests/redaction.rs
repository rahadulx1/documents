//! One word, in every place a document can hold it: redacted on the page, it is nowhere in the
//! saved file. `DOCUMENTS_KEEP=<folder>` keeps the files, to be looked through with other programs.

use documents_core::{SaveKind, Session, protect};
use std::io::{Read, Write};
use std::path::Path;

const SECRET: &str = "Zanzibar";
const LINE: &str = "BT /F1 12 Tf 72 700 Td (The code word is Zanzibar and nothing else.) Tj ET";

/// A document by hand. Objects 1 to 5 are the catalog, the pages, the page, its content and its font.
struct Made {
    catalog: String,
    page: String,
    resources: String,
    font: String,
    content: Vec<u8>,
    filter: &'static str,
    trailer: String,
    /// From object 6 on.
    more: Vec<Vec<u8>>,
}

fn made(content: &str) -> Made {
    Made { catalog: String::new(), page: String::new(), resources: String::new(), font: "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into(), content: content.into(), filter: "", trailer: String::new(), more: vec![] }
}
fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    [format!("<<{dict}/Length {}>>stream\n", data.len()).as_bytes(), data, b"\nendstream"].concat()
}
fn deflate(b: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(vec![], Default::default());
    e.write_all(b).unwrap();
    e.finish().unwrap()
}

impl Made {
    fn catalog(mut self, s: &str) -> Self { self.catalog += s; self }
    fn page(mut self, s: &str) -> Self { self.page += s; self }
    fn res(mut self, s: &str) -> Self { self.resources += s; self }
    fn obj(mut self, s: impl Into<Vec<u8>>) -> Self { self.more.push(s.into()); self }
    fn objects(&self) -> Vec<Vec<u8>> {
        let size = if self.page.contains("/MediaBox") { "" } else { "/MediaBox[0 0 595 842]" };
        let content = if self.page.contains("/Contents") { "" } else { "/Contents 4 0 R" };
        let mut all = vec![
            format!("<</Type/Catalog/Pages 2 0 R{}>>", self.catalog).into_bytes(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            format!("<</Type/Page/Parent 2 0 R{size}{content}/Resources<</Font<</F1 5 0 R>>{}>>{}>>", self.resources, self.page).into_bytes(),
            stream(self.filter, &self.content),
            self.font.clone().into_bytes(),
        ];
        all.extend(self.more.iter().cloned());
        all
    }
    fn bytes(&self) -> Vec<u8> {
        let all = self.objects();
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut at = vec![];
        for (i, o) in all.iter().enumerate() {
            at.push(out.len());
            out.extend([format!("{} 0 obj\n", i + 1).as_bytes(), o, b"\nendobj\n"].concat());
        }
        let x = out.len();
        write!(out, "xref\n0 {}\n0000000000 65535 f \n", all.len() + 1).unwrap();
        for a in at { write!(out, "{a:010} 00000 n \n").unwrap() }
        write!(out, "trailer<</Size {}/Root 1 0 R{}>>\nstartxref\n{x}\n%%EOF\n", all.len() + 1, self.trailer).unwrap();
        out
    }
    /// The same with everything that isn't a stream packed into one, as most programs write today.
    fn packed(&self) -> Vec<u8> {
        let all = self.objects();
        let n = all.len();
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut rows = vec![(0u8, 0usize, 255u8); n + 3];
        let (mut head, mut body, mut inside) = (String::new(), vec![], 0u8);
        for (i, o) in all.iter().enumerate() {
            if o.windows(7).any(|w| w == b"stream\n") {
                rows[i + 1] = (1, out.len(), 0);
                out.extend([format!("{} 0 obj\n", i + 1).as_bytes(), o, b"\nendobj\n"].concat());
            } else {
                rows[i + 1] = (2, n + 1, inside);
                inside += 1;
                head += &format!("{} {} ", i + 1, body.len());
                body.extend([o.as_slice(), b"\n"].concat());
            }
        }
        rows[n + 1] = (1, out.len(), 0);
        let s = stream(&format!("/Type/ObjStm/N {inside}/First {}/Filter/FlateDecode", head.len()), &deflate(&[head.as_bytes(), &body].concat()));
        out.extend([format!("{} 0 obj\n", n + 1).as_bytes(), &s, b"\nendobj\n"].concat());
        let x = out.len();
        rows[n + 2] = (1, x, 0);
        let table: Vec<u8> = rows.iter().flat_map(|r| [r.0, (r.1 >> 16) as u8, (r.1 >> 8) as u8, r.1 as u8, r.2]).collect();
        let s = stream(&format!("/Type/XRef/W[1 3 1]/Size {}/Root 1 0 R/Filter/FlateDecode{}", n + 3, self.trailer), &deflate(&table));
        out.extend([format!("{} 0 obj\n", n + 2).as_bytes(), &s, format!("\nendobj\nstartxref\n{x}\n%%EOF\n").as_bytes()].concat());
        out
    }
}

/// Everything in the file: as it stands, and each stream unpacked.
fn layers(raw: &[u8]) -> Vec<Vec<u8>> {
    let mut all = vec![raw.to_vec()];
    let mut i = 0;
    while let Some(n) = raw[i..].windows(6).position(|w| w == b"stream") {
        i += n + 6;
        let from = i + raw[i..].iter().take(2).take_while(|b| **b == b'\r' || **b == b'\n').count();
        let mut out = vec![];
        let _ = flate2::read::ZlibDecoder::new(&raw[from..]).read_to_end(&mut out);
        all.push(out);
    }
    all
}
/// All text written in strings, one after the other, with escapes and hex undone.
fn strings(b: &[u8]) -> Vec<u8> {
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        if b[i] == b'(' {
            let mut deep = 1;
            i += 1;
            while i < b.len() && deep > 0 {
                match b[i] {
                    b'\\' if i + 1 < b.len() => {
                        i += 1;
                        let oct: Vec<u8> = b[i..].iter().take(3).take_while(|c| (b'0'..=b'7').contains(c)).copied().collect();
                        if !oct.is_empty() {
                            out.push(oct.iter().fold(0u32, |n, c| n * 8 + (c - b'0') as u32) as u8);
                            i += oct.len() - 1;
                        } else if b[i] != b'\n' {
                            out.push(b[i]);
                        }
                    }
                    b'(' => deep += 1,
                    b')' => deep -= 1,
                    c => out.push(c),
                }
                i += 1;
            }
        } else if b[i] == b'<' && b.get(i + 1) != Some(&b'<') {
            let hex: Vec<u8> = b[i + 1..].iter().take_while(|c| **c != b'>').filter(|c| c.is_ascii_hexdigit()).copied().collect();
            out.extend(hex.chunks(2).filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()));
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}
fn holds(raw: &[u8]) -> bool {
    let has = |b: &[u8]| {
        // Without the zero bytes two-byte text has between its letters.
        let b: Vec<u8> = b.iter().filter(|b| **b != 0).map(u8::to_ascii_lowercase).collect();
        let word = SECRET.to_ascii_lowercase().into_bytes();
        let hex = |w: &[u8]| w.iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes();
        [word.clone(), hex(&word), hex(SECRET.as_bytes())].iter().any(|f| b.windows(f.len()).any(|w| w == f))
    };
    layers(raw).iter().any(|l| has(l) || has(&strings(l)))
}

fn wide(s: &str) -> String {
    format!("<FEFF{}>", s.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>())
}
/// A comment or field with its own look, which says the word too.
fn look(dict: &str) -> [Vec<u8>; 2] {
    [format!("<</Type/Annot{dict}/AP<</N 7 0 R>>>>").into_bytes(), stream("/Type/XObject/Subtype/Form/BBox[0 0 200 20]/Resources<</Font<</F1 5 0 R>>>>", b"BT /F1 12 Tf 2 5 Td (Zanzibar) Tj ET")]
}

fn places() -> Vec<(&'static str, Vec<u8>)> {
    let form = "/Type/XObject/Subtype/Form/BBox[0 0 595 842]/Resources<</Font<</F1 5 0 R>>>>";
    let hex: String = SECRET.bytes().map(|b| format!("{b:02X}")).collect();
    let letters: String = SECRET.chars().map(|c| format!("({c}) Tj ")).collect();
    let octal: String = SECRET.bytes().map(|b| format!("\\{b:03o}")).collect();
    let around = |s: &str| format!("BT /F1 12 Tf 72 700 Td (The code word is ) Tj {s} ( and nothing else.) Tj ET");
    let mut v: Vec<(&'static str, Vec<u8>)> = vec![];
    // How the page itself says it.
    v.push(("plain", made(LINE).bytes()));
    v.push(("packed objects", made(LINE).packed()));
    v.push(("hex", made(&around(&format!("<{hex}> Tj"))).bytes()));
    v.push(("octal", made(&around(&format!("({octal}) Tj"))).bytes()));
    v.push(("broken string", made(&around("(Zan\\\nzibar) Tj")).bytes()));
    v.push(("kerned", made(&around("[(Z) 40 (an) -10 (zi) 5 (bar)] TJ")).bytes()));
    v.push(("letter by letter", made(&around(&letters)).bytes()));
    v.push(("next-line operator", made("BT /F1 12 Tf 14 TL 72 714 Td (The code word is Zanzibar and nothing else.) ' ET").bytes()));
    v.push(("spaced operator", made("BT /F1 12 Tf 14 TL 72 714 Td 1 0 (The code word is Zanzibar and nothing else.) \" ET").bytes()));
    v.push(("unseen text", made(&LINE.replace("(The", "3 Tr (The")).bytes()));
    v.push(("clip text", made(&format!("q {} Q", LINE.replace("(The", "7 Tr (The"))).bytes()));
    v.push(("white text", made(&format!("1 g {LINE}")).bytes()));
    v.push(("covered text", made(&format!("{LINE} 0 g 60 690 400 30 re f")).bytes()));
    v.push(("turned text", made("BT /F1 12 Tf 0 1 -1 0 300 200 Tm (The code word is Zanzibar and nothing else.) Tj ET").bytes()));
    v.push(("turned page", made(LINE).page("/Rotate 90").bytes()));
    v.push(("cropped page", made(LINE).page("/MediaBox[-20 -30 600 850]/CropBox[30 40 580 800]").bytes()));
    v.push(("scaled page", made(LINE).page("/UserUnit 2").bytes()));
    let mut m = made(""); m.content = deflate(LINE.as_bytes()); m.filter = "/Filter/FlateDecode"; v.push(("packed content", m.bytes()));
    let mut m = made(""); m.content = LINE.bytes().map(|b| format!("{b:02x}")).collect::<String>().into_bytes(); m.content.push(b'>'); m.filter = "/Filter/ASCIIHexDecode"; v.push(("hex content", m.bytes()));
    v.push(("content in two parts", made("BT /F1 12 Tf 72 700 Td (The code word is ) Tj (Zanzi) Tj").page("/Contents[4 0 R 6 0 R]").obj(stream("", b"(bar) Tj ( and nothing else.) Tj ET")).bytes()));
    v.push(("form", made("/X Do").res("/XObject<</X 6 0 R>>").obj(stream(form, LINE.as_bytes())).bytes()));
    v.push(("form in a form", made("/X Do").res("/XObject<</X 6 0 R>>").obj(stream(&form.replace(">>>>", ">>/XObject<</Y 7 0 R>>>>"), b"q /Y Do Q")).obj(stream(form, LINE.as_bytes())).bytes()));
    let glyphs = SECRET.chars().chain("The codwrsnutgl.".chars()).collect::<std::collections::BTreeSet<_>>();
    let codes = |s: &str| s.chars().map(|c| format!("{:04X}", 256 + glyphs.iter().position(|g| *g == c).unwrap())).collect::<String>();
    let map = format!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange {} beginbfchar {} endbfchar endcmap end end", glyphs.len(), glyphs.iter().map(|c| format!("<{}> <{:04X}> ", codes(&c.to_string()), *c as u32)).collect::<String>());
    let mut m = made(&format!("BT /F1 12 Tf 72 700 Td <{}> Tj ET", codes("The code word is Zanzibar and nothing else.")));
    m.font = "<</Type/Font/Subtype/Type0/BaseFont/Odd/Encoding/Identity-H/DescendantFonts[6 0 R]/ToUnicode 7 0 R>>".into();
    v.push(("own letter codes", m.obj("<</Type/Font/Subtype/CIDFontType2/BaseFont/Odd/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>/DW 500/FontDescriptor<</Type/FontDescriptor/FontName/Odd/Flags 4/FontBBox[0 -200 1000 800]/ItalicAngle 0/Ascent 800/Descent -200/CapHeight 700/StemV 80>>>>").obj(stream("", map.as_bytes())).bytes()));
    // What is said about it, on the page.
    v.push(("replacement text", made(&around("/Span<</ActualText(Zanzibar)>>BDC (Zanzibar) Tj EMC")).bytes()));
    v.push(("replacement text by name", made(&around("/Span /P1 BDC (Zanzibar) Tj EMC")).res("/Properties<</P1 6 0 R>>").obj("<</ActualText(Zanzibar)>>").bytes()));
    v.push(("structure", made(&around("/Span<</MCID 0>>BDC (Zanzibar) Tj EMC")).catalog("/MarkInfo<</Marked true>>/StructTreeRoot 6 0 R").page("/StructParents 0")
        .obj("<</Type/StructTreeRoot/K 7 0 R/ParentTree<</Nums[0[7 0 R]]>>>>").obj(format!("<</Type/StructElem/S/Span/P 6 0 R/Pg 3 0 R/K 0/Alt(Zanzibar)/ActualText{}/E(Zanzibar)/T(Zanzibar)>>", wide(SECRET))).bytes()));
    // Comments, fields and links.
    let [a, b] = look("/Subtype/Highlight/Rect[70 695 400 715]/QuadPoints[70 715 400 715 70 695 400 695]/Contents(Zanzibar)");
    v.push(("comment on it", made(LINE).page("/Annots[6 0 R]").obj(a).obj(b).bytes()));
    let [a, b] = look("/Subtype/Text/Rect[70 100 90 120]/Contents(See Zanzibar)/RC(<body><p>Zanzibar</p></body>)/Subj(Zanzibar)/T(Zanzibar)");
    v.push(("comment elsewhere", made(LINE).page("/Annots[6 0 R]").obj(a).obj(b).bytes()));
    let [a, b] = look("/Subtype/FreeText/Rect[70 100 270 120]/DA(/F1 12 Tf)/Contents(Zanzibar)");
    v.push(("text box elsewhere", made(LINE).page("/Annots[6 0 R]").obj(a).obj(b).bytes()));
    let [a, b] = look("/Subtype/Widget/FT/Tx/T(f)/Rect[70 100 270 120]/DA(/F1 12 Tf)/V(Zanzibar)/DV(Zanzibar)/TU(Zanzibar)");
    v.push(("field elsewhere", made(LINE).page("/Annots[6 0 R]").catalog("/AcroForm<</Fields[6 0 R]/DR<</Font<</F1 5 0 R>>>>>>").obj(a).obj(b).bytes()));
    let [a, b] = look("/Subtype/Widget/FT/Ch/Ff 131072/T(f)/Rect[70 100 270 120]/DA(/F1 12 Tf)/V(Zanzibar)/Opt[(Zanzibar)[(z)(Zanzibar)](Other)]");
    v.push(("choices elsewhere", made(LINE).page("/Annots[6 0 R]").catalog("/AcroForm<</Fields[6 0 R]/DR<</Font<</F1 5 0 R>>>>>>").obj(a).obj(b).bytes()));
    v.push(("link", made(LINE).page("/Annots[6 0 R]").obj("<</Type/Annot/Subtype/Link/Rect[70 100 270 120]/A<</S/URI/URI(https://example.com/?q=Zanzibar)>>>>").bytes()));
    v.push(("script", made(LINE).catalog("/OpenAction<</S/JavaScript/JS(app.alert\\('Zanzibar'\\))>>").bytes()));
    v.push(("link in percents", made(LINE).page("/Annots[6 0 R]").obj("<</Type/Annot/Subtype/Link/Rect[70 100 270 120]/A<</S/URI/URI(https://example.com/%5Aanzibar)>>>>").bytes()));
    v.push(("long script", made(LINE).catalog("/Names<</JavaScript<</Names[(a)<</S/JavaScript/JS 6 0 R>>]>>>>").obj(stream("", b"var a = 'Zanzibar'; app.alert(a)")).bytes()));
    v.push(("field name and caption", made(LINE).page("/Annots[6 0 R]").catalog("/AcroForm<</Fields[6 0 R]>>").obj(look("/Subtype/Widget/FT/Btn/Ff 65536/T(Zanzibar)/Rect[70 100 270 120]/MK 8 0 R")[0].clone()).obj(look("")[1].clone()).obj("<</CA(Zanzibar)>>").bytes()));
    // The document around the page.
    v.push(("bookmark", made(LINE).catalog("/Outlines 6 0 R").obj("<</Type/Outlines/First 7 0 R/Last 7 0 R/Count 1>>").obj("<</Title(About Zanzibar)/Parent 6 0 R/Dest[3 0 R/Fit]>>").bytes()));
    v.push(("wide bookmark", made(LINE).catalog("/Outlines 6 0 R").obj("<</Type/Outlines/First 7 0 R/Last 7 0 R/Count 1>>").obj(format!("<</Title{}/Parent 6 0 R/Dest[3 0 R/Fit]>>", wide("About Zanzibar"))).bytes()));
    v.push(("named place", made(LINE).catalog("/Names<</Dests<</Names[(Zanzibar)[3 0 R/Fit]]>>>>").bytes()));
    v.push(("old named place", made(LINE).catalog("/Dests<</Zanzibar[3 0 R/Fit]>>").bytes()));
    v.push(("page label", made(LINE).catalog("/PageLabels<</Nums[0<</S/D/P(Zanzibar-)>>]>>").bytes()));
    v.push(("layer name", made(&format!("/OC /L BDC {LINE} EMC")).res("/Properties<</L 6 0 R>>").catalog("/OCProperties<</OCGs[6 0 R]/D<</Order[6 0 R]>>>>").obj("<</Type/OCG/Name(Zanzibar)>>").bytes()));
    let mut m = made(LINE).obj("<</Title(Zanzibar)/Keywords(a, Zanzibar)/Own(Zanzibar)>>"); m.trailer = "/Info 6 0 R".into(); v.push(("properties", m.bytes()));
    let xmp = "<?xpacket begin='' id='W5M0MpCehiHzreSzNTczkc9d'?><x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:title>Zanzibar</dc:title></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end='w'?>";
    v.push(("metadata", made(LINE).catalog("/Metadata 6 0 R").obj(stream("/Type/Metadata/Subtype/XML", xmp.as_bytes())).bytes()));
    let wide_xmp: Vec<u8> = format!("\u{feff}{}", xmp.replace(SECRET, "&#x5A;anzibar")).encode_utf16().flat_map(u16::to_be_bytes).collect();
    v.push(("wide metadata", made(LINE).catalog("/Metadata 6 0 R").obj(stream("/Type/Metadata/Subtype/XML", &wide_xmp)).bytes()));
    v.push(("page metadata", made(LINE).page("/Metadata 6 0 R").obj(stream("/Type/Metadata/Subtype/XML", xmp.as_bytes())).bytes()));
    v.push(("data other programs keep", made(LINE).page("/PieceInfo<</Maker<</LastModified(D:2026)/Private 6 0 R>>>>").obj("<</Text(Zanzibar)>>").bytes()));
    v.push(("data for the whole document", made(LINE).catalog("/PieceInfo<</Maker<</LastModified(D:2026)/Private(Zanzibar)>>>>").bytes()));
    v.push(("article", made(LINE).catalog("/Threads[6 0 R]").obj("<</Type/Thread/I<</Title(Zanzibar)>>/F 7 0 R>>").obj("<</Type/Bead/T 6 0 R/N 7 0 R/V 7 0 R/P 3 0 R/R[70 600 400 720]>>").bytes()));
    v.push(("used by nothing", made(LINE).obj("(Zanzibar)").bytes()));
    let mut old = made(LINE).bytes();
    let (x, first) = (old.len(), String::from_utf8_lossy(&old).rsplit("startxref\n").next().unwrap().lines().next().unwrap().to_string());
    let new = LINE.replace("nothing", "Zanzibar nothing");
    old.extend([b"4 0 obj\n", stream("", LINE.as_bytes()).as_slice(), b"\nendobj\n"].concat());
    let t = old.len();
    write!(old, "xref\n4 1\n{x:010} 00000 n \ntrailer<</Size 6/Root 1 0 R/Prev {first}>>\nstartxref\n{t}\n%%EOF\n").unwrap();
    assert!(new.contains(SECRET));
    v.push(("earlier version", old));
    v
}

/// Takes the word out of the page and saves; what is wrong with the file then, if anything.
fn try_out(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    // The check doesn't see through these: looked at by themselves below.
    if !holds(bytes) && !["own letter codes", "content in two parts", "wide metadata", "link in percents"].contains(&name) { return Err("the check doesn't see it before".into()) }
    let path = dir.join(format!("{}.pdf", name.replace(' ', "-")));
    std::fs::write(&path, bytes).unwrap();
    let mut s = Session::open(&path, None).map_err(|_| "doesn't open")?;
    let t = s.document().text_page(0).map_err(|e| e.message)?;
    let all: String = t.chars.iter().map(|c| c.c).collect();
    let at = all[..all.find(SECRET).ok_or(format!("the page says {all:?}"))?].chars().count();
    let area = protect::lines_of(t.chars[at..at + SECRET.len()].iter().map(|c| c.quad.bbox()));
    s.redact(&vec![(0, area)]).map_err(|e| e.message)?;
    s.save(None, SaveKind::Normal).map_err(|e| e.message)?;
    let raw = std::fs::read(&path).unwrap();
    let mut wrong = vec![];
    if raw.windows(10).any(|w| w == b"/Metadata " ) && name.contains("metadata") { wrong.push("the metadata stays".into()) }
    if raw.windows(8).any(|w| w == b"%5Aanzib") { wrong.push("the link stays".into()) }
    if holds(&raw) { wrong.push("still in the file".to_string()) }
    let s = Session::open(&path, None).map_err(|_| "doesn't open again")?;
    let t = s.document().text_page(0).map_err(|e| e.message)?;
    let left: String = t.chars.iter().map(|c| c.c).filter(|c| !c.is_whitespace()).collect();
    if left.contains(SECRET) { wrong.push("still on the page".into()) }
    if !left.contains("Thecodewordis") || !left.contains("nothingelse.") { wrong.push(format!("the page now says {left:?}")) }
    if wrong.is_empty() { Ok(()) } else { Err(wrong.join("; ")) }
}

#[test]
fn a_redacted_word_is_gone_from_everywhere() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("DOCUMENTS_KEEP").map_or(tmp.path().to_path_buf(), Into::into);
    let all = places();
    assert!(all.len() >= 30);
    let bad: Vec<String> = all.iter().filter_map(|(n, b)| try_out(&dir, n, b).err().map(|e| format!("{n}: {e}"))).collect();
    println!("{} places, {} wrong", all.len(), bad.len());
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// What stays has to go on working: a link to a place whose name went leads to the same page, and
/// what other pages show isn't touched.
#[test]
fn the_rest_of_the_document_goes_on_working() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    let doc = made(LINE).catalog("/Names<</Dests<</Names[(Abc)[3 0 R/Fit](Zanzibar)[3 0 R/XYZ 0 500 0]]>>>>").page("/Annots[6 0 R 7 0 R]")
        .obj("<</Type/Annot/Subtype/Link/Rect[70 100 270 120]/Dest(Zanzibar)>>").obj("<</Type/Annot/Subtype/Link/Rect[70 200 270 220]/A<</S/GoTo/D(Zanzibar)>>>>");
    std::fs::write(&path, doc.bytes()).unwrap();
    let mut s = Session::open(&path, None).ok().unwrap();
    use documents_core::ops::edit::{Op, TextBox, fonts::{FontSpec, StandardFont}};
    s.apply(Op::InsertBlank { at: 1, count: 1, size: [595.0, 842.0] }).unwrap();
    s.apply(Op::AddText { page: 1, item: TextBox { text: format!("{SECRET} may be read here."), rect: [72.0, 72.0, 472.0, 72.0], font: FontSpec::Standard(StandardFont::Helvetica), size: 12.0, ..Default::default() } }).unwrap();
    let before = s.document().text_page(1).unwrap().chars.len();
    let t = s.document().text_page(0).unwrap();
    let all: String = t.chars.iter().map(|c| c.c).collect();
    let at = all.find(SECRET).unwrap();
    let area = protect::lines_of(t.chars[at..at + SECRET.len()].iter().map(|c| c.quad.bbox()));
    s.redact(&vec![(0, area)]).unwrap();
    s.save(None, SaveKind::Normal).unwrap();
    let raw = std::fs::read(&path).unwrap();
    let count = |w: &str| layers(&raw).iter().map(|l| l.windows(w.len()).filter(|x| *x == w.as_bytes()).count()).sum::<usize>();
    assert!(count("removed-1") >= 3, "the place and both links to it");
    let s = Session::open(&path, None).ok().unwrap();
    assert_eq!(s.document().text_page(1).unwrap().chars.len(), before);
}

/// One or two letters are taken off the page, and it is told that they weren't looked for elsewhere.
#[test]
fn short_words_are_told_of() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pdf");
    std::fs::write(&path, made("BT /F1 12 Tf 72 700 Td (Ab) Tj ET").bytes()).unwrap();
    let mut s = Session::open(&path, None).ok().unwrap();
    let area = protect::lines_of(s.document().text_page(0).unwrap().chars.iter().map(|c| c.quad.bbox()));
    let did = s.redact(&vec![(0, area)]).unwrap();
    assert_eq!((did.letters, did.short), (2, vec!["ab".to_string()]));
}

/// How long it takes in a large file: `DOCUMENTS_LARGE=<file>`.
#[test]
fn a_large_file_is_redacted_in_good_time() {
    let Some(f) = std::env::var_os("DOCUMENTS_LARGE") else { return };
    let mut s = Session::open(Path::new(&f), None).ok().unwrap();
    let t = s.document().text_page(0).unwrap();
    let word: Vec<_> = t.chars.iter().skip_while(|c| !c.c.is_alphanumeric()).take_while(|c| c.c.is_alphanumeric()).collect();
    let area = protect::lines_of(word.iter().map(|c| c.quad.bbox()));
    let from = std::time::Instant::now();
    let did = s.redact(&vec![(0, area)]).unwrap();
    println!("{} pages: {:?}, {did:?}", s.document().page_count(), from.elapsed());
}

/// A standard font may leave its letters' widths out: a word after quotes, dashes and bullets is
/// where the page draws it, and only it goes.
#[test]
fn a_word_after_letters_without_widths_goes() {
    let some = "/FirstChar 97/LastChar 122/Widths[556 556 500 556 556 278 556 556 222 222 500 222 833 556 556 556 556 333 500 278 556 500 722 500 500 500]";
    for (font, before) in [("Helvetica/Encoding/WinAnsiEncoding", "\\223\\223\\223\\223\\223\\224\\224\\224\\224"), ("Helvetica-Bold/Encoding/WinAnsiEncoding", "\\226\\226\\226\\226\\227\\227\\227\\227"), ("Helvetica/Encoding/MacRomanEncoding", "\\245\\245\\245\\245\\245\\245\\245"), ("Times-Roman/Encoding/MacRomanEncoding", "\\245\\245\\322\\322\\323\\321\\321"), (&format!("Helvetica/Encoding/WinAnsiEncoding{some}"), "PPPP PPPP")] {
        let mut m = made(&format!("BT /F1 12 Tf 72 700 Td ({before} public Zanzibar ending words) Tj ET"));
        m.font = format!("<</Type/Font/Subtype/Type1/BaseFont/{font}>>");
        let mut s = Session::from_bytes(m.bytes()).unwrap();
        let t = s.document().text_page(0).unwrap();
        let at = t.chars.iter().position(|c| c.c == 'Z').unwrap();
        let (a, b) = (t.chars[at].quad.bbox(), t.chars[at + SECRET.len() - 1].quad.bbox());
        s.redact(&vec![(0, vec![[a.x0 as f64 - 0.5, a.y0 as f64, b.x1 as f64 + 0.5, a.y1 as f64]])]).unwrap();
        let left = s.document().text_page(0).unwrap().text();
        assert!(!left.contains(SECRET) && left.contains("public") && left.contains("ending words"), "{font}: {left}");
    }
}

/// Text said in every way a page can say it: the word marked goes, the rest of its line stays.
#[test]
fn only_the_word_goes_however_its_said() {
    let line = "public Zanzibar ending words";
    let wide = "<</Type/Font/Subtype/Type1/BaseFont/Courier/Encoding/WinAnsiEncoding>>";
    let hex: String = line.bytes().map(|b| format!("{b:02x}")).collect();
    // One-byte codes to the glyphs of a composite font, by a character map of its own.
    let map = stream("/Type/CMap/CMapName/Own/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>", b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Own def /CMapType 1 def 1 begincodespacerange <00> <ff> endcodespacerange 1 begincidrange <00> <ff> 0 endcidrange endcmap end end");
    let unicode = stream("", b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /U def /CMapType 2 def 1 begincodespacerange <00> <ff> endcodespacerange 1 beginbfrange <20> <7e> <0020> endbfrange endcmap end end");
    let under = b"<</Type/Font/Subtype/CIDFontType2/BaseFont/Arial/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>/DW 620/FontDescriptor 9 0 R>>".to_vec();
    let descriptor = b"<</Type/FontDescriptor/FontName/Arial/Flags 32/FontBBox[0 -200 1000 900]/ItalicAngle 0/Ascent 900/Descent -200/CapHeight 700/StemV 80>>".to_vec();
    let own = |encoding: &str| format!("<</Type/Font/Subtype/Type0/BaseFont/Arial/Encoding {encoding}/ToUnicode 7 0 R/DescendantFonts[8 0 R]>>");
    let mapped = made(&format!("BT /F1 12 Tf 72 700 Td <{hex}> Tj ET")).obj(map.clone()).obj(unicode.clone()).obj(under.clone()).obj(descriptor.clone());
    let form = |font: usize, y: usize| stream(&format!("/Type/XObject/Subtype/Form/BBox[0 0 612 792]/Resources<</Font<</F1 {font} 0 R>>>>"), format!("BT /F1 12 Tf 72 {y} Td ({line}) Tj ET").as_bytes());
    let cases: Vec<(&str, Made)> = vec![
        ("by a map of its own", Made { font: own("6 0 R"), ..mapped }),
        ("in a font a graphics state sets", made(&format!("BT /G gs 72 700 Td ({line}) Tj ET")).res("/ExtGState<</G<</Font[5 0 R 14]>>>>")),
        ("with a sign alone among its gaps", made("BT /F1 12 Tf 72 700 Td [(public Zan)-(zibar)-4( ending words)] TJ ET")),
        ("with an operator among its gaps", made("BT /F1 12 Tf 72 700 Td [(public ) 0 Tc -9 (Zanzibar) 0 Tc -9 ( ending words)] TJ ET")),
        ("in a font without widths", Made { font: "<</Type/Font/Subtype/TrueType/BaseFont/Tahoma/Encoding/WinAnsiEncoding>>".into(), ..made(&format!("BT /F1 12 Tf 72 700 Td ({line}) Tj ET")) }),
        ("in two forms that name two fonts alike", made("/A Do /B Do").res("/XObject<</A 7 0 R/B 8 0 R>>").obj(wide).obj(form(5, 600)).obj(form(6, 700))),
    ];
    for (how, m) in cases {
        let mut s = Session::from_bytes(m.bytes()).unwrap();
        let t = s.document().text_page(0).unwrap();
        let text: String = t.chars.iter().map(|c| c.c).collect();
        assert!(text.contains(SECRET), "{how}: {text}");
        let count = text.matches(SECRET).count();
        // The last of them, as it's drawn.
        let at = t.chars.iter().rposition(|c| c.c == 'Z').unwrap();
        let (a, b) = (t.chars[at].quad.bbox(), t.chars[at + SECRET.len() - 1].quad.bbox());
        s.redact(&vec![(0, vec![[a.x0 as f64, a.y0 as f64, b.x1 as f64, a.y1 as f64]])]).unwrap_or_else(|e| panic!("{how}: {}", e.message));
        let left = s.document().text_page(0).unwrap().text();
        assert!(left.matches(SECRET).count() < count && left.matches("public").count() == count && left.matches("ending words").count() == count, "{how}: {left}");
    }
}
