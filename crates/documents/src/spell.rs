//! The system's own spelling checker, in the languages the person has set up there. Nothing
//! leaves the computer.

use std::collections::HashSet;
use std::sync::{LazyLock, mpsc};

/// Work for the checker's own thread: the system can take half a second to answer.
type Job = Box<dyn FnOnce() + Send>;
static THREAD: LazyLock<mpsc::Sender<Job>> = LazyLock::new(|| {
    let (send, jobs) = mpsc::channel::<Job>();
    let run = move || {
        system::start();
        jobs.into_iter().for_each(|j| drop(crate::app::guarded(|| Ok(j()))));
    };
    if let Err(e) = std::thread::Builder::new().name("spelling".into()).spawn(run) {
        eprintln!("no spelling: {e}");
    }
    send
});

/// Do `job` where `ready` and `first` may be called. False when it can't be done at all.
pub fn aside(job: impl FnOnce() + Send + 'static) -> bool {
    THREAD.send(Box::new(job)).is_ok()
}

pub struct Miss {
    /// Bytes of the text checked.
    pub range: std::ops::Range<usize>,
    pub guesses: Vec<String>,
}

/// Where UTF-16 place `at` is in `text`, in bytes.
fn byte_at(text: &str, at: usize) -> usize {
    let mut n = 0;
    for (i, c) in text.char_indices() {
        if n >= at {
            return i;
        }
        n += c.len_utf16();
    }
    text.len()
}

#[cfg(target_os = "macos")]
mod system {
    use super::{HashSet, Miss, byte_at};
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSRange, NSString};

    pub fn ready() -> bool {
        true
    }
    pub fn start() {}
    pub fn first(text: &str, known: &HashSet<String>) -> Option<Miss> {
        objc2::rc::autoreleasepool(|_| look(text, known))
    }
    fn look(text: &str, known: &HashSet<String>) -> Option<Miss> {
        let checker = NSSpellChecker::sharedSpellChecker();
        let s = NSString::from_str(text);
        let mut from = 0isize;
        loop {
            let r = checker.checkSpellingOfString_startingAt(&s, from);
            // It starts over at the end.
            if r.length == 0 || (r.location as isize) < from {
                return None;
            }
            from = (r.location + r.length) as isize;
            let bytes = byte_at(text, r.location)..byte_at(text, r.location + r.length);
            if known.contains(&text[bytes.clone()]) {
                continue;
            }
            let range = NSRange::new(r.location, r.length);
            #[allow(deprecated)]
            let guesses = checker.guessesForWordRange_inString_language_inSpellDocumentWithTag(range, &s, None, 0).map_or(vec![], |g| g.iter().map(|g| g.to_string()).collect());
            return Some(Miss { range: bytes, guesses });
        }
    }
}

#[cfg(windows)]
mod system {
    use super::{HashSet, Miss, byte_at};
    use windows::Win32::Globalization::{GetUserDefaultLocaleName, ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
    use windows::core::{HSTRING, PCWSTR};

    fn checker() -> Option<ISpellChecker> {
        // SAFETY: plain calls into the system's spelling service, on the thread where `start` has
        // started COM.
        unsafe {
            let f: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut name = [0u16; 85];
            let n = GetUserDefaultLocaleName(&mut name);
            let own = HSTRING::from_wide(&name[..(n.max(1) - 1) as usize]);
            [own, HSTRING::from("en-US")].iter().find(|l| f.IsSupported(*l).is_ok_and(|b| b.as_bool())).and_then(|l| f.CreateSpellChecker(l).ok())
        }
    }
    pub fn start() {
        // SAFETY: once, first thing on a thread of our own. When it fails there is no checker.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    }
    pub fn ready() -> bool {
        checker().is_some()
    }
    pub fn first(text: &str, known: &HashSet<String>) -> Option<Miss> {
        let c = checker()?;
        // SAFETY: the strings passed live through each call, and those given back are freed once
        // copied, as the service asks.
        unsafe {
            let all = c.Check(&HSTRING::from(text)).ok()?;
            let mut e = None;
            while all.Next(&mut e).is_ok() {
                let Some(e) = e.take() else { break };
                let (Ok(at), Ok(len)) = (e.StartIndex(), e.Length()) else { continue };
                let range = byte_at(text, at as usize)..byte_at(text, (at + len) as usize);
                if known.contains(&text[range.clone()]) { continue }
                let mut guesses = vec![];
                if let Ok(list) = c.Suggest(&HSTRING::from(&text[range.clone()])) {
                    let mut w = [windows::core::PWSTR::null()];
                    while guesses.len() < 6 && list.Next(&mut w, None).is_ok() && !w[0].is_null() {
                        guesses.extend(PCWSTR(w[0].0).to_string());
                        CoTaskMemFree(Some(w[0].0 as *const _));
                        w[0] = windows::core::PWSTR::null();
                    }
                }
                return Some(Miss { range, guesses });
            }
        }
        None
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    pub fn ready() -> bool {
        false
    }
    pub fn start() {}
    pub fn first(_: &str, _: &super::HashSet<String>) -> Option<super::Miss> {
        None
    }
}

/// `first`: the first word of a text that isn't known to the system, nor among those given.
pub use system::{first, ready};

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn places_count_letters_outside_the_basic_plane_twice() {
        let t = "é😀ab";
        assert_eq!((byte_at(t, 0), byte_at(t, 1), byte_at(t, 3), byte_at(t, 9)), (0, 2, 6, 8));
    }

    /// Only where the system has an English dictionary, as a build machine may not.
    #[test]
    fn a_misspelled_word_is_found_with_a_guess() {
        let (tell, told) = mpsc::channel();
        assert!(aside(move || {
            let text = "This sentense has two mistaks.";
            let _ = tell.send((first(text, &HashSet::new()), first(text, &["sentense".to_string()].into())));
        }));
        if let (Some(m), Some(next)) = told.recv().unwrap() {
            assert_eq!((m.range, next.range), (5..13, 22..29));
            assert!(m.guesses.iter().any(|g| g == "sentence"), "{:?}", m.guesses);
        }
    }
}
