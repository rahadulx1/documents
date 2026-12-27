//! A word taken out of each of the first pages of real files: it's gone, and what's around it stays.
//!
//!   DOCUMENTS_REAL=<folder of PDFs> [DOCUMENTS_KEEP=<folder>] cargo test --release -p documents_core --test real_redact -- --nocapture
//!
//! `DOCUMENTS_KEEP` saves each redacted file there, with a list of what was marked where, for another
//! program to look for text under the marks (`tools/check-redacted.py`).

use documents_core::Session;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
struct Tally {
    good: usize,
    refused: Vec<String>,
    bad: Vec<String>,
}

fn text(s: &Session, page: usize) -> String {
    s.document().text_page(page).map(|t| t.chars.iter().map(|c| c.c).collect()).unwrap_or_default()
}

fn try_file(path: &Path, tally: &Mutex<Tally>) {
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    let Ok(mut s) = Session::open(path, None) else { return };
    if s.editor().is_err() {
        return;
    }
    for page in 0..s.document().page_count().min(2) {
        let Ok(t) = s.document().text_page(page) else { continue };
        // Words of five letters and more, one from each third of the page's text.
        let mut found: Vec<std::ops::Range<usize>> = vec![];
        let mut from = None;
        for i in 0..=t.chars.len() {
            let letter = t.chars.get(i).is_some_and(|c| c.c.is_alphanumeric());
            match (from, letter) {
                (None, true) => from = Some(i),
                (Some(a), false) => {
                    if i - a >= 5 && t.chars[a..i].iter().all(|c| { let b = c.quad.bbox(); b.x1 - b.x0 > 0.5 && b.y1 - b.y0 > 1.0 }) {
                        found.push(a..i);
                    }
                    from = None;
                }
                _ => {}
            }
        }
        let n = found.len();
        for k in [n / 6, n / 2, n * 5 / 6].into_iter().collect::<std::collections::BTreeSet<_>>() {
            let Some(r) = found.get(k) else { continue };
            let word: String = t.chars[r.clone()].iter().map(|c| c.c).collect();
            let areas: Vec<[f64; 4]> = t.chars[r.clone()].iter().map(|c| { let b = c.quad.bbox(); [b.x0 as f64, b.y0 as f64 + 0.2, b.x1 as f64, b.y1 as f64 - 0.2] }).collect();
            // On one line, one box, as it's dragged.
            let level = areas.iter().all(|a| (a[1] - areas[0][1]).abs() < 2.0 && (a[3] - areas[0][3]).abs() < 2.0);
            let areas = if level { vec![areas.into_iter().reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap()] } else { areas };
            let label = format!("{name} p{} {word:?}", page + 1);
            let before = text(&s, page);
            let marked = areas.iter().map(|a| a.map(|v| v.to_string()).join(" ")).collect::<Vec<_>>().join(",");
            match s.redact(&vec![(page, areas)]) {
                Err(e) => tally.lock().unwrap().refused.push(format!("{label}: {}", e.message)),
                Ok(r) => {
                    let after = text(&s, page);
                    if let Some(dir) = std::env::var_os("DOCUMENTS_KEEP").map(PathBuf::from) {
                        let to = dir.join(format!("{name}-{page}-{k}.pdf"));
                        match s.save_copy(&to, &Default::default()) {
                            Ok(_) => std::fs::write(to.with_extension("txt"), format!("{}\n{}\n{marked}\n{word}\n", path.display(), page + 1)).unwrap(),
                            Err(e) => tally.lock().unwrap().bad.push(format!("{label}: not saved: {}", e.message)),
                        }
                    }
                    // The same word elsewhere on the page may stay; no more than its letters go
                    // (a comment or a field under it goes as a whole).
                    let gone = before.matches(&word).count() as isize - after.matches(&word).count() as isize;
                    let count = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).count() as isize;
                    let lost = count(&before) - count(&after);
                    let mut t = tally.lock().unwrap();
                    if gone < 1 {
                        t.bad.push(format!("{label}: still there"));
                    } else if r.others == 0 && lost > word.chars().count() as isize + 3 {
                        t.bad.push(format!("{label}: {lost} letters gone, not {}", word.chars().count()));
                    } else {
                        t.good += 1;
                    }
                    drop(t);
                    s.undo().unwrap();
                    assert_eq!(text(&s, page), before, "undone");
                }
            }
        }
    }
}

#[test]
fn a_word_goes_from_real_files() {
    let Some(dir) = std::env::var_os("DOCUMENTS_REAL") else { return };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "pdf") && p.metadata().is_ok_and(|m| m.len() < 8 << 20)).collect();
    files.sort();
    let (next, tally) = (AtomicUsize::new(0), Mutex::new(Tally::default()));
    std::thread::scope(|sc| for _ in 0..4 {
        sc.spawn(|| while let Some(f) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| try_file(f, &tally))).is_err() {
                tally.lock().unwrap().bad.push(format!("{}: PANIC", f.display()));
            }
        });
    });
    let t = tally.into_inner().unwrap();
    println!("good {}  refused {}  bad {}", t.good, t.refused.len(), t.bad.len());
    t.refused.iter().for_each(|r| println!("  refused {r}"));
    t.bad.iter().for_each(|r| println!("  bad {r}"));
}
