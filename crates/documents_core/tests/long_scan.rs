//! A long scan recognised, stopped halfway and gone on with, its memory watched. Slow, so only
//! when asked:
//!
//!   DOCUMENTS_PAGES=1000 cargo test --release -p documents_core --test long_scan -- --nocapture

use documents_core::convert::{self, Reader};
use documents_core::core::{CancelToken, RenderRequest};
use documents_core::ops::edit::fonts::{FontSpec, StandardFont};
use documents_core::ops::edit::{Op, TextBox, blank_pdf};
use documents_core::{SaveKind, Session};

fn memory() -> u64 {
    let o = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().unwrap_or(0) / 1024
}

#[test]
fn a_long_scan_is_stopped_and_gone_on_with() {
    let Some(n) = std::env::var("DOCUMENTS_PAGES").ok().and_then(|n| n.parse::<usize>().ok()) else { return };
    let dir = tempfile::tempdir().unwrap();
    // Every page has a picture of its own, so nothing is read once for all.
    let pictures = (0..n).map(|p| {
        let mut s = Session::from_bytes(blank_pdf(595.0, 842.0)).unwrap();
        let text = (0..24).map(|l| format!("Page {p} line {l}: the goods arrived on time and were paid for in full.")).collect::<Vec<_>>().join("\n");
        s.apply(Op::AddText { page: 0, item: TextBox { text, rect: [60.0, 80.0, 560.0, 80.0], font: FontSpec::Standard(StandardFont::Helvetica), size: 12.0, ..Default::default() } }).unwrap();
        let b = s.document().render_complete(&RenderRequest::page(0, 200.0 / 72.0), &CancelToken::new()).unwrap();
        let grey: Vec<u8> = b.data.chunks(4).map(|p| p[0]).collect();
        let mut png = vec![];
        let mut e = png::Encoder::new(&mut png, b.width as u32, b.height as u32);
        e.set_color(png::ColorType::Grayscale);
        e.set_pixel_dims(Some(png::PixelDimensions { xppu: 7874, yppu: 7874, unit: png::Unit::Meter }));
        e.write_header().unwrap().write_image_data(&grey).unwrap();
        (format!("{p}.png"), png)
    }).collect();
    let path = dir.path().join("long.pdf");
    std::fs::write(&path, convert::from_pictures(pictures, false).unwrap()).unwrap();
    println!("made {n} pages, {} MB; memory {} MB", std::fs::metadata(&path).unwrap().len() >> 20, memory());

    let mut s = Session::open(&path, None).ok().unwrap();
    let reader = Reader::new(Some("en"), None).unwrap();
    let all: Vec<usize> = (0..n).collect();
    let mut left = n;
    for (round, stop) in [n * 2 / 5, usize::MAX].into_iter().enumerate() {
        let (go, doc, t) = (CancelToken::new(), s.document().clone(), std::time::Instant::now());
        let seen = std::sync::Mutex::new(vec![]);
        let r = reader.read(&doc, &all, &go, &|k| {
            if k % (n / 10).max(1) == 0 { seen.lock().unwrap().push(memory()) }
            if k >= stop { go.cancel() }
        });
        println!("round {round}: read {} pages in {:.0} s, {} already had text; memory along the way {:?} MB", r.pages.len(), t.elapsed().as_secs_f32(), r.skipped, seen.lock().unwrap());
        assert_eq!(r.cancelled, round == 0);
        assert_eq!((r.failed, r.blank), (0, 0));
        left -= r.pages.len();
        let t = std::time::Instant::now();
        s.lay_text(r.pages).unwrap();
        println!("  put in the document in {:.1} s; memory {} MB", t.elapsed().as_secs_f32(), memory());
        let m = seen.into_inner().unwrap();
        if m.len() > 4 {
            let (early, late) = (m[1], *m.last().unwrap());
            assert!(late < early * 3 / 2 + 150, "memory grew from {early} to {late} MB");
        }
    }
    assert_eq!(left, 0);
    let t = std::time::Instant::now();
    s.save(None, SaveKind::Normal).unwrap();
    println!("saved in {:.1} s", t.elapsed().as_secs_f32());
    let s = Session::open(&path, None).ok().unwrap();
    for p in [0, n / 2, n - 1] {
        let t = s.document().text_page(p).unwrap();
        let w = t.text_range(0..t.chars.len());
        assert!(w.contains(&format!("Page {p}")) && w.contains("arrived on time"), "{p}: {w}");
    }
}
