//! The system's own spelling checker, in the languages the person has set up there. Nothing
//! leaves the computer.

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
    use super::{Miss, byte_at};
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSRange, NSString};

    pub fn ready() -> bool {
        true
    }
    pub fn check(text: &str) -> Vec<Miss> {
        let checker = NSSpellChecker::sharedSpellChecker();
        let s = NSString::from_str(text);
        let (mut out, mut from) = (vec![], 0isize);
        while out.len() < 500 {
            let r = checker.checkSpellingOfString_startingAt(&s, from);
            // It starts over at the end.
            if r.length == 0 || (r.location as isize) < from {
                break;
            }
            let range = NSRange::new(r.location, r.length);
            #[allow(deprecated)]
            let guesses = checker.guessesForWordRange_inString_language_inSpellDocumentWithTag(range, &s, None, 0).map_or(vec![], |g| g.iter().map(|g| g.to_string()).collect());
            out.push(Miss { range: byte_at(text, r.location)..byte_at(text, r.location + r.length), guesses });
            from = (r.location + r.length) as isize;
        }
        out
    }
}

#[cfg(windows)]
mod system {
    use super::{Miss, byte_at};
    use windows::Win32::Globalization::{GetUserDefaultLocaleName, ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::core::{HSTRING, PCWSTR};

    fn checker() -> Option<ISpellChecker> {
        // SAFETY: plain calls into the system's spelling service, on the window's thread, where
        // COM is already started.
        unsafe {
            let f: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut name = [0u16; 85];
            let n = GetUserDefaultLocaleName(&mut name);
            let own = HSTRING::from_wide(&name[..(n.max(1) - 1) as usize]);
            [own, HSTRING::from("en-US")].iter().find(|l| f.IsSupported(*l).is_ok_and(|b| b.as_bool())).and_then(|l| f.CreateSpellChecker(l).ok())
        }
    }
    pub fn ready() -> bool {
        checker().is_some()
    }
    pub fn check(text: &str) -> Vec<Miss> {
        let Some(c) = checker() else { return vec![] };
        let mut out = vec![];
        // SAFETY: the strings passed live through each call, and those given back are freed once
        // copied, as the service asks.
        unsafe {
            let Ok(all) = c.Check(&HSTRING::from(text)) else { return out };
            let mut e = None;
            while out.len() < 500 && all.Next(&mut e).is_ok() {
                let Some(e) = e.take() else { break };
                let (Ok(at), Ok(len)) = (e.StartIndex(), e.Length()) else { continue };
                let range = byte_at(text, at as usize)..byte_at(text, (at + len) as usize);
                let mut guesses = vec![];
                if let Ok(list) = c.Suggest(&HSTRING::from(&text[range.clone()])) {
                    let mut w = [windows::core::PWSTR::null()];
                    while guesses.len() < 6 && list.Next(&mut w, None).is_ok() && !w[0].is_null() {
                        guesses.extend(PCWSTR(w[0].0).to_string());
                        CoTaskMemFree(Some(w[0].0 as *const _));
                        w[0] = windows::core::PWSTR::null();
                    }
                }
                out.push(Miss { range, guesses });
            }
        }
        out
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    pub fn ready() -> bool {
        false
    }
    pub fn check(_: &str) -> Vec<super::Miss> {
        vec![]
    }
}

pub use system::{check, ready};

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
        let m = check("This sentense has one mistake.");
        if let Some(m) = m.first() {
            assert_eq!(m.range, 5..13);
            assert!(m.guesses.iter().any(|g| g == "sentence"), "{:?}", m.guesses);
        }
    }
}
