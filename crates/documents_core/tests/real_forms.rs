//! Forms and redaction on a folder of real files: `DOCUMENTS_REAL=<folder>`. Prints what went wrong.

use documents_core::Session;
use documents_core::forms::text_of;
use documents_core::ops::edit::forms::{Kind, Value};
use documents_core::{SaveKind, protect};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

#[test]
fn real_files_are_filled_and_redacted() {
    let Some(dir) = std::env::var_os("DOCUMENTS_REAL") else { return };
    let part: usize = std::env::var("DOCUMENTS_PART").ok().and_then(|p| p.parse().ok()).unwrap_or(0);
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().filter_map(|f| Some(f.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "pdf") && p.metadata().is_ok_and(|m| m.len() < 3_000_000)).collect();
    files.sort();
    let start = Instant::now();
    let (mut filled, mut taken, mut refused, mut bad, mut seen) = (0, 0, 0, 0, 0);
    for f in files.iter().skip(part).step_by(3) {
        if start.elapsed().as_secs() > 55 { break }
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("a.pdf");
        std::fs::copy(f, &path).unwrap();
        let r = catch_unwind(AssertUnwindSafe(|| -> Result<(usize, usize, usize), String> {
            let Ok(mut s) = Session::open(&path, None) else { return Ok((0, 0, 0)) };
            let mut n = (0, 0, 0);
            if let Some(f) = s.fields().map_err(|e| e.message)?.into_iter().find(|f| matches!(f.kind, Kind::Text { .. }) && !f.read_only && f.max_len.is_none_or(|m| m > 4)) {
                match s.fill(&[(f.name.clone(), Value::Text("4242".into()))]) {
                    Ok(_) => {
                        let now = s.fields().unwrap().into_iter().find(|g| g.name == f.name).map(|f| text_of(&f.value)).unwrap_or_default();
                        if !now.contains("42") { return Err(format!("field {} says {now:?}", f.name)) }
                        n.0 = 1;
                    }
                    Err(_) => n.2 += 1,
                }
            }
            // The first word of the first page, taken out and looked for in the saved file.
            let t = s.document().text_page(0).map_err(|e| e.message)?;
            let word: Vec<_> = t.chars.iter().skip_while(|c| !c.c.is_alphanumeric()).take_while(|c| c.c.is_alphanumeric()).collect();
            let size = s.document().page_size(0).map_err(|e| e.message)?;
            let boxes: Vec<[f64; 4]> = protect::lines_of(word.iter().map(|c| c.quad.bbox())).into_iter().filter(|b| b[2] - b[0] > 1.0 && b[3] - b[1] > 1.0 && b[0] >= 0.0 && b[1] >= 0.0 && b[2] <= size.w as f64 && b[3] <= size.h as f64).collect();
            if word.len() > 2 && !boxes.is_empty() {
                let areas = vec![(0, boxes.clone())];
                match s.redact(&areas) {
                    Ok(_) => {
                        if let Err(e) = s.save(None, SaveKind::Normal) { if e.message.contains("read back") { return Err(e.message) } n.2 += 1; return Ok(n) }
                        let s = Session::open(&path, None).map_err(|_| "doesn't open again")?;
                        let left = s.text_under(&areas).map_err(|e| e.message)?;
                        if !left.is_empty() { return Err(format!("still there: {left:?}")) }
                        n.1 = 1;
                    }
                    Err(_) => n.2 += 1,
                }
            }
            Ok(n)
        }));
        seen += 1;
        match r {
            Ok(Ok(n)) => { filled += n.0; taken += n.1; refused += n.2 }
            Ok(Err(e)) => { bad += 1; println!("BAD {name}: {e}") }
            Err(_) => { bad += 1; println!("PANIC {name}") }
        }
    }
    println!("{seen} files, {filled} filled, {taken} redacted, {refused} refused, {bad} bad");
}
