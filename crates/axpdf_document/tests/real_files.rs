//! Edits on real files, everything outside each compared before and after:
//!
//!   AXPDF_REAL=<folder of PDFs> [AXPDF_BAD=<folder for pictures>] cargo test -p axpdf_document --test real_files -- --nocapture

use axpdf_document::Session;
use axpdf_document::content::{Parts, TextPart};
use axpdf_document::core::{CancelToken, Document, RenderRequest};
use axpdf_document::ops::edit::text::TextTarget;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

fn most(usual: usize, name: &str) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual)
}

const SCALE: f32 = 1.5;

fn draw(d: &Document, page: usize) -> (usize, usize, Vec<u8>) {
    let b = d.render(&RenderRequest::page(page, SCALE), &CancelToken::new()).unwrap();
    (b.width as usize, b.height as usize, b.data)
}

fn close(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.05)
}

/// Pixels that differ outside the text that was changed or that moved out of its way.
fn differ(a: &(usize, usize, Vec<u8>), b: &(usize, usize, Vec<u8>), skip: &[[f64; 4]]) -> (usize, [usize; 4]) {
    if (a.0, a.1) != (b.0, b.1) {
        return (usize::MAX, [0; 4]);
    }
    let inside = |x: usize, y: usize| {
        let (x, y) = (x as f64 / SCALE as f64, y as f64 / SCALE as f64);
        skip.iter().any(|r| x >= r[0] - 4.0 && x <= r[2] + 4.0 && y >= r[1] - 5.0 && y <= r[3] + 5.0)
    };
    let mut at = [usize::MAX, usize::MAX, 0, 0];
    let n = (0..a.0 * a.1).filter(|i| a.2[i * 4..i * 4 + 3].iter().zip(&b.2[i * 4..]).any(|(p, q)| p.abs_diff(*q) > 24) && !inside(i % a.0, i / a.0)).inspect(|i| {
        let (x, y) = (i % a.0, i / a.0);
        at = [at[0].min(x), at[1].min(y), at[2].max(x), at[3].max(y)];
    }).count();
    (n, at)
}

fn squeeze(t: &str) -> String {
    t.chars().filter(|c| !c.is_whitespace() && *c != '\u{AD}').collect()
}

#[derive(Default)]
struct Tally {
    good: usize,
    refused: Vec<String>,
    bad: Vec<String>,
}

fn try_file(path: &Path, done: &AtomicUsize, tally: &Mutex<Tally>) {
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    let Ok(mut s) = Session::open(path, None) else { return };
    if s.editor().is_err() {
        return;
    }
    let mut here = 0;
    for page in 0..s.document().page_count().min(3) {
        let Ok(before) = s.parts(page, &[]) else { continue };
        let long = |t: &&TextPart| t.fixed.is_none() && t.text.split(' ').filter(|w| w.len() > 2).count() >= 4 && t.text.is_ascii();
        // Paragraphs first, spread over the page.
        let mut pick: Vec<&TextPart> = before.text.iter().filter(long).collect();
        pick.sort_by_key(|t| matches!(t.target, TextTarget::Run(_)));
        let step = (pick.len() / 3).max(1);
        for part in pick.into_iter().step_by(step).take(3) {
            if here >= most(6, "AXPDF_EACH") || done.fetch_add(1, Ordering::Relaxed) >= most(200, "AXPDF_MOST") {
                return;
            }
            here += 1;
            one(&mut s, &name, page, &before, part, tally);
        }
    }
}

fn one(s: &mut Session, name: &str, page: usize, before: &Parts, part: &TextPart, tally: &Mutex<Tally>) {
    let mut w: Vec<&str> = part.text.split(' ').collect();
    let mid = w.len() / 2;
    w.splice(mid..mid + 1, ["some", "other"]);
    let words = w.join(" ");
    let label = format!("{name} p{} \"{}\"", page + 1, part.text.chars().take(30).collect::<String>());
    let old = draw(s.document(), page);
    let raw = |s: &mut Session| -> Vec<String> { axpdf_document::ops::edit::text::runs(s.editor().unwrap(), page).unwrap().into_iter().map(|r| r.text).collect() };
    let raw_before = raw(s);
    // One step to undo, as the window makes it.
    let mut said = None;
    match s.as_one(|s| { said = s.set_words(page, part, &words)?; Ok(()) }) {
        Ok(()) => {}
        Err(e) => return tally.lock().unwrap().refused.push(format!("{label}: {}", e.message)),
    };
    let after = s.parts(page, &[]).unwrap();
    let new = draw(s.document(), page);
    let mut wrong = vec![];
    // The words are there, and nobody else's changed.
    let all = |p: &Parts| p.text.iter().map(|t| squeeze(&t.text)).collect::<Vec<_>>();
    let b = all(&after);
    if !b.concat().contains(&squeeze(&words)) {
        wrong.push("doesn't read back".to_string());
    }
    // By the page's runs, not its parts: how they're grouped may change with where they are.
    let sorted = |t: String| { let mut c: Vec<char> = squeeze(&t).chars().collect(); c.sort_unstable(); c };
    let mut had = sorted(raw_before.concat());
    let mut own = true;
    for c in squeeze(&part.text).chars() {
        match had.iter().position(|h| *h == c) { Some(i) => { had.remove(i); } None => own = false }
    }
    let want = sorted(had.into_iter().collect::<String>() + &words);
    let have = sorted(raw(s).concat());
    if own && want != have {
        let extra = |x: &[char], y: &[char]| { let mut y = y.to_vec(); x.iter().filter(|c| match y.iter().position(|d| d == *c) { Some(i) => { y.remove(i); false } None => true }).collect::<String>() };
        wrong.push(format!("other text changed: lost {:?}, new {:?}", extra(&want, &have), extra(&have, &want)));
    }
    // Text over other text that wasn't before, without a word said about it.
    let crossings = |p: &Parts| {
        let r: Vec<[f64; 4]> = p.text.iter().map(|t| t.rect).collect();
        (0..r.len()).flat_map(|i| (0..i).map(move |j| (i, j))).filter(|&(i, j)| r[i][2].min(r[j][2]) - r[i][0].max(r[j][0]) > 2.0 && r[i][3].min(r[j][3]) - r[i][1].max(r[j][1]) > 0.45 * (r[i][3] - r[i][1]).min(r[j][3] - r[j][1])).count()
    };
    if said.as_ref().is_none_or(|s| !s.contains("room")) && crossings(&after) > crossings(before) {
        wrong.push("runs over other text".into());
    }
    // What isn't where it was, before and after.
    let mut skip = vec![part.rect];
    skip.extend(before.text.iter().filter(|t| !after.text.iter().any(|u| close(u.rect, t.rect) && u.text == t.text)).map(|t| t.rect));
    skip.extend(after.text.iter().filter(|t| !before.text.iter().any(|u| close(u.rect, t.rect) && u.text == t.text)).map(|t| t.rect));
    let (off, at) = differ(&old, &new, &skip);
    if off > 40 {
        wrong.push(format!("{off} pixels outside it differ, within {at:?}"));
    }
    if !wrong.is_empty() && let Some(dir) = std::env::var_os("AXPDF_BAD") {
        let n = tally.lock().unwrap().bad.len();
        for (which, (w, h, px)) in [("a", &old), ("b", &new)] {
            let f = std::fs::File::create(PathBuf::from(&dir).join(format!("{n:03}-{which}.png"))).unwrap();
            let mut e = png::Encoder::new(f, *w as u32, *h as u32);
            e.set_color(png::ColorType::Rgba);
            e.write_header().unwrap().write_image_data(px).unwrap();
        }
    }
    let mut t = tally.lock().unwrap();
    if wrong.is_empty() { t.good += 1 } else { t.bad.push(format!("{label}: {}{}", wrong.join("; "), said.map_or(String::new(), |s| format!(" [{s}]")))) }
    drop(t);
    s.undo().unwrap();
    if differ(&old, &draw(s.document(), page), &[]).0 > 0 {
        tally.lock().unwrap().bad.push(format!("{label}: undo doesn't bring the page back"));
    }
}

#[test]
fn edits_leave_the_rest_alone() {
    let Some(dir) = std::env::var_os("AXPDF_REAL") else { return };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "pdf") && p.metadata().is_ok_and(|m| m.len() < 8 << 20)).collect();
    files.sort();
    let (next, done, tally) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(Tally::default()));
    std::thread::scope(|sc| for _ in 0..4 {
        sc.spawn(|| while let Some(f) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
            if done.load(Ordering::Relaxed) >= most(200, "AXPDF_MOST") {
                break;
            }
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| try_file(f, &done, &tally))).is_err() {
                tally.lock().unwrap().bad.push(format!("{}: PANIC", f.display()));
            }
        });
    });
    let t = tally.into_inner().unwrap();
    println!("good {}  refused {}  bad {}", t.good, t.refused.len(), t.bad.len());
    t.refused.iter().for_each(|r| println!("  refused {r}"));
    t.bad.iter().enumerate().for_each(|(i, r)| println!("  bad {i:03} {r}"));
}
