//! Damaged and hostile files: real documents broken at random, then opened, drawn, read, changed
//! and saved in processes of their own, watched for crashes, hangs and runaway memory. Only when
//! asked:
//!
//!   DOCUMENTS_CORPUS=<folder of PDFs> DOCUMENTS_FOUND=<folder for what fails> DOCUMENTS_MINUTES=10 \
//!     cargo test --release -p documents_core --test hostile -- --nocapture
//!
//! Each file that fails is kept, with what happened in its name. `DOCUMENTS_ONE=<file>` tries one.

use documents_core::convert::{self, FileKind};
use documents_core::core::{CancelToken, RenderRequest};
use documents_core::ops::edit::annots::{self, Markup, Shape, stamp};
use documents_core::ops::edit::Op;
use documents_core::{SaveKind, Session};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}

fn break_it(b: &mut Vec<u8>, d: &mut Dice) {
    for _ in 0..1 + d.roll(12) {
        if b.len() < 64 { return }
        let at = d.roll(b.len() - 32);
        match d.roll(9) {
            0 => b[at] ^= 1 << d.roll(8),
            1 => b[at] = [0, 255, b'(', b')', b'<', b'>', b'[', b']', b'/', b'%', b'-'][d.roll(11)],
            // A number in the file's own structure: a length, a reference, an offset, a size.
            2..=5 => {
                let Some(i) = b[at..].iter().take(4000).position(u8::is_ascii_digit).map(|i| i + at) else { continue };
                let end = i + b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
                let new = ["0", "1", "-1", "2147483647", "4294967296", "99999999999999999999", "65536", "3", "7", "0.0000001"][d.roll(10)];
                b.splice(i..end, new.bytes());
            }
            6 => { let n = d.roll(2000).min(b.len() - at); b.drain(at..at + n); }
            7 => {
                let n = d.roll(2000).min(b.len() - at);
                let (piece, to) = (b[at..at + n].to_vec(), d.roll(b.len()));
                b.splice(to..to, piece);
            }
            _ => if d.roll(6) == 0 { b.truncate(at) },
        }
    }
}

/// Everything a person might do with it. Errors are fine; stopping isn't. How many of its pages
/// could be drawn.
fn use_it(file: &Path, dir: &Path, step: &dyn Fn(&str)) -> usize {
    let mut drawn = 0;
    step("open");
    let Ok(mut s) = Session::open(file, None) else { return 0 };
    let doc = s.document().clone();
    let n = doc.page_count();
    for p in (0..n.min(3)).chain((n > 3).then(|| n - 1)) {
        step("draw");
        let go = CancelToken::new();
        let stop = go.clone();
        // As a person scrolling on would.
        let timer = std::thread::spawn(move || { std::thread::park_timeout(Duration::from_secs(8)); stop.cancel() });
        let size = doc.page_size(p).map_or(600.0, |s| s.w.max(s.h));
        drawn += usize::from(doc.render_complete(&RenderRequest::page(p, (800.0 / size).clamp(0.001, 2.0)), &go).is_ok());
        timer.thread().unpark();
        let _ = timer.join();
        step("text");
        let _ = doc.text_page(p);
        step("parts");
        let _ = s.parts(p, &[]);
        step("comments");
        if let Ok(e) = s.editor() { let _ = annots::list(e, p); }
    }
    step("fields");
    let _ = s.fields();
    step("hidden");
    let _ = s.hidden_data();
    step("signatures");
    let _ = s.signatures();
    step("export");
    let _ = convert::export(&doc, &(0..n.min(2)).collect::<Vec<_>>(), FileKind::Word, &dir.join("out.docx"), &CancelToken::new());
    if n == 0 { return 0 }
    step("change");
    let (id, date) = stamp();
    let _ = s.apply(Op::AddMarkup { page: 0, markup: Markup { shape: Shape::Note([50.0, 50.0]), contents: Some("a note".into()), ..Default::default() }, id, date });
    for (kind, name) in [(SaveKind::Normal, "a.pdf"), (SaveKind::Compact, "b.pdf")] {
        step("save");
        let to = dir.join(name);
        if s.save(Some(&to), kind).is_ok() {
            step("reopen");
            let again = Session::open(&to, None);
            assert!(again.is_ok(), "saved, but it doesn't open again");
        }
    }
    // To see that each kind of fault is noticed.
    match std::env::var("DOCUMENTS_FAULT").as_deref() {
        Ok("panic") => panic!("a fault"),
        Ok("crash") => std::process::abort(),
        Ok("hang") => loop { std::thread::sleep(Duration::from_secs(1)) },
        Ok("memory") => { let v = std::hint::black_box(vec![1u8; 2200 << 20]); std::thread::sleep(Duration::from_secs(20)); drop(v) }
        _ => {}
    }
    drawn
}

/// Not a test of its own: what `broken_files_do_no_harm` starts.
#[test]
fn child_that_reads() {
    let Some(dir) = std::env::var_os("DOCUMENTS_HOSTILE").map(PathBuf::from) else { return };
    let began = Instant::now();
    let step = |what: &str| std::fs::write(dir.join("step"), format!("{what} {}", began.elapsed().as_millis())).unwrap();
    if let Some(one) = std::env::var_os("DOCUMENTS_ONE") {
        use_it(Path::new(&one), &dir, &|s| { eprintln!("{s} at {:?}", began.elapsed()); step(s) });
        return;
    }
    let mut files: Vec<_> = std::fs::read_dir(std::env::var_os("DOCUMENTS_CORPUS").unwrap()).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "pdf") && p.metadata().is_ok_and(|m| m.len() < 3_000_000)).collect();
    files.sort();
    let seed: u64 = std::env::var("DOCUMENTS_SEED").unwrap().parse().unwrap();
    let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let at = dir.join("in.pdf");
    let said = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let hear = said.clone();
    std::panic::set_hook(Box::new(move |i| *hear.lock().unwrap() = i.location().map(|l| format!("{}-{}", Path::new(l.file()).file_name().unwrap().to_string_lossy(), l.line())).unwrap_or_default()));
    let (mut opened, mut slowest) = (0, Duration::ZERO);
    for n in 1.. {
        let mut b = std::fs::read(&files[d.roll(files.len())]).unwrap();
        break_it(&mut b, &mut d);
        std::fs::write(&at, b).unwrap();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| use_it(&at, &dir, &step)));
        opened += usize::from(!matches!(r, Ok(0)));
        if r.is_err() {
            // The program goes on after these, but the command fails.
            let to = PathBuf::from(std::env::var_os("DOCUMENTS_FOUND").unwrap()).join(format!("panic {}.pdf", said.lock().unwrap()));
            if !to.exists() { std::fs::copy(&at, to).unwrap(); }
        }
        if n % 50 == 0 {
            // As the program does when a document closes: what is left is what is really held.
            let began = Instant::now();
            documents_core::core::trim_caches(false);
            slowest = slowest.max(began.elapsed());
            std::fs::write(dir.join("trim"), format!("{slowest:?}")).unwrap();
        }
        std::fs::write(dir.join("count"), format!("{n} {opened}")).unwrap();
    }
}

/// In MB. On a Mac its footprint: memory that lies idle is compressed, and `ps` leaves it out.
fn memory(pid: u32) -> u64 {
    if cfg!(target_os = "macos") {
        let o = std::process::Command::new("footprint").args(["-f", "bytes", "-p", &pid.to_string()]).output().unwrap();
        let o = String::from_utf8_lossy(&o.stdout).into_owned();
        return o.split("Footprint: ").nth(1).and_then(|r| r.split(' ').next()).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0) >> 20;
    }
    let o = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().unwrap_or(0) / 1024
}

#[test]
fn broken_files_do_no_harm() {
    let Some(minutes) = std::env::var("DOCUMENTS_MINUTES").ok().and_then(|m| m.parse::<f64>().ok()) else { return };
    let found = PathBuf::from(std::env::var_os("DOCUMENTS_FOUND").expect("DOCUMENTS_FOUND"));
    std::fs::create_dir_all(&found).unwrap();
    let (end, seed) = (Instant::now() + Duration::from_secs_f64(minutes * 60.0), std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos() as u64);
    let (tried, opened) = std::thread::scope(|scope| {
        let all: Vec<_> = (0..std::env::var("DOCUMENTS_WORKERS").ok().and_then(|n| n.parse().ok()).unwrap_or(3u64)).map(|w| {
            let found = &found;
            scope.spawn(move || {
                let mut tried = (0, 0);
                for round in 0.. {
                    if Instant::now() >= end { break }
                    let dir = tempfile::tempdir().unwrap();
                    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                        .args(["--exact", "child_that_reads"])
                        .env("DOCUMENTS_HOSTILE", dir.path()).env("DOCUMENTS_SEED", (seed + w * 1_000_003 + round * 7919).to_string())
                        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
                    let (mut last, mut since, mut weighed) = (String::new(), Instant::now(), Instant::now());
                    let wrong = loop {
                        std::thread::sleep(Duration::from_millis(200));
                        let now = std::fs::read_to_string(dir.path().join("step")).unwrap_or_default();
                        if now != last { (last, since) = (now, Instant::now()) }
                        let what = last.split(' ').next().unwrap_or_default().to_string();
                        if let Some(code) = child.try_wait().unwrap() { break Some(format!("crash in {what} {code}")) }
                        if since.elapsed() > Duration::from_secs(25) { break Some(format!("hang in {what}")) }
                        if weighed.elapsed() > Duration::from_secs(1) {
                            if memory(child.id()) > 2000 { break Some(format!("memory in {what}")) }
                            weighed = Instant::now();
                        }
                        if Instant::now() >= end { break None }
                    };
                    let _ = child.kill();
                    let _ = child.wait();
                    let count = std::fs::read_to_string(dir.path().join("count")).unwrap_or_default();
                    let mut n = count.split(' ').map(|n| n.parse::<usize>().unwrap_or(0));
                    tried = (tried.0 + n.next().unwrap_or(0), tried.1 + n.next().unwrap_or(0));
                    if let Some(what) = wrong {
                        let _ = std::fs::copy(dir.path().join("in.pdf"), found.join(format!("{} {w}-{round}.pdf", what.replace([':', '/'], ""))));
                    }
                }
                tried
            })
        }).collect();
        all.into_iter().map(|t| t.join().unwrap()).fold((0, 0), |a: (usize, usize), b| (a.0 + b.0, a.1 + b.1))
    });
    let mut bad: Vec<_> = std::fs::read_dir(&found).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
    bad.sort();
    println!("{tried} broken files tried, {opened} of them could still be drawn; kept: {bad:#?}");
    assert!(bad.is_empty());
}
