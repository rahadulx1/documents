//! Keeping things private and proving them: redaction, finding private details, hidden data,
//! passwords and signatures.

use unicode_normalization::UnicodeNormalization;
use crate::Session;
use reader_core::{Error, ErrorKind, Rect, Result};
use reader_ops::edit::certificate::{self, Placement, TimestampServer, Trust};
use reader_ops::edit::redact;
use reader_ops::edit::sign::Signature;
use reader_ops::edit::text::{self, TextTarget};
use reader_ops::edit::{Op, OpResult, annots, links};
use reader_ops::inspect::{Inspector, Security};
use reader_ops::pdf::Ref;
use reader_ops::Bytes;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

pub use reader_ops::edit::certificate::{Identity, SignatureReport, Source, create_local};

pub type Areas = Vec<(usize, Vec<[f64; 4]>)>;

fn no(why: impl Into<String>) -> Error {
    Error::new(ErrorKind::Unsupported, why.into())
}

/// Something private to look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Private {
    Email,
    Phone,
    Card,
    Iban,
    Date,
    Web,
}

impl Private {
    pub const ALL: [(Private, &str); 6] = [(Private::Email, "Email addresses"), (Private::Phone, "Phone numbers"), (Private::Card, "Card numbers"), (Private::Iban, "Bank account numbers (IBAN)"), (Private::Date, "Dates"), (Private::Web, "Web addresses")];

    fn rule(self) -> &'static Regex {
        macro_rules! rule {
            ($r:literal) => {{
                static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($r).expect("it's written right"));
                &R
            }};
        }
        match self {
            Private::Email => rule!(r"(?i)[a-z0-9][a-z0-9._%+'-]*@[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,}"),
            Private::Phone => rule!(r"(?:\+|\b00)?\(?\d{1,4}\)?(?:[ .\-/]?\(?\d{2,5}\)?){2,5}"),
            Private::Card => rule!(r"\b\d(?:[ -]?\d){12,18}\b"),
            Private::Iban => rule!(r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,3})?\b"),
            Private::Date => rule!(r"(?i)\b(?:\d{4}-\d{2}-\d{2}|\d{1,2}[/.]\d{1,2}[/.](?:\d{4}|\d{2})|\d{1,2} (?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]* \d{4}|(?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]* \d{1,2},? \d{4})\b"),
            Private::Web => rule!(r"(?i)\b(?:https?://|www\.)[^\s<>]+"),
        }
    }

    /// Whether what matches the shape is likely the thing: a card number's check digit, and so on.
    fn is(self, s: &str) -> bool {
        let digits: Vec<u32> = s.chars().filter_map(|c| c.to_digit(10)).collect();
        match self {
            Private::Phone => (8..=15).contains(&digits.len()) && !Private::Date.rule().is_match(s) && (s.starts_with('+') || s.starts_with("00") || s.contains([' ', '-', '.', '(', '/']) || digits[0] == 0 || digits.len() == 10),
            Private::Card => {
                let sum: u32 = digits.iter().rev().enumerate().map(|(i, d)| if i % 2 == 1 { let d = d * 2; if d > 9 { d - 9 } else { d } } else { *d }).sum();
                sum % 10 == 0 && digits.iter().any(|d| *d != 0)
            }
            Private::Iban => {
                let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
                t.len() >= 15 && t[4..].chars().chain(t[..4].chars()).try_fold(0u32, |m, c| c.to_digit(36).map(|d| (if d > 9 { m * 100 } else { m * 10 } + d) % 97)) == Some(1)
            }
            _ => true,
        }
    }

    /// Where in `text` such things are, in bytes.
    pub fn find(self, text: &str) -> Vec<std::ops::Range<usize>> {
        let mut out = vec![];
        for m in self.rule().find_iter(text) {
            // An IBAN's shape may run on into the next words: the longest start of it that checks.
            let mut end = m.end();
            loop {
                let t = text[m.start()..end].trim_end_matches(|c: char| self == Private::Web && ".,;:)!?".contains(c));
                if self.is(t) {
                    out.push(m.start()..m.start() + t.len());
                    break;
                }
                match (self == Private::Iban).then(|| text[m.start()..end].rfind(' ')).flatten() {
                    Some(n) if n > 0 => end = m.start() + n,
                    _ => break,
                }
            }
        }
        out
    }
}

fn unseen(c: &char) -> bool {
    matches!(c, '\u{AD}' | '\u{200B}'..='\u{200D}' | '\u{FEFF}')
}

/// The places on `page` of `doc` that hold any of `kinds`, or `words` whatever their case.
/// `None` for a page without any text, such as a scan: nothing can be found on it.
pub fn find_private(doc: &reader_core::Document, page: usize, kinds: &[Private], words: &str) -> Result<Option<Vec<[f64; 4]>>> {
    let t = doc.text_page(page)?;
    // A line's end as a space: an address or number may break there.
    let mut text = String::new();
    let mut at = vec![];
    for (i, c) in t.chars.iter().enumerate() {
        // Taken apart, and without joiners: the same word can be stored either way.
        for c in (if c.c.is_whitespace() { ' ' } else { c.c }).nfd().filter(|c| !unseen(c)) {
            at.resize(text.len() + c.len_utf8(), i);
            text.push(c);
        }
    }
    if text.trim().is_empty() {
        return Ok(None);
    }
    let words: String = words.nfd().filter(|c| !unseen(c)).collect();
    let words = words.split_whitespace().map(regex::escape).collect::<Vec<_>>().join(r"\s+");
    let words = (!words.is_empty()).then(|| Regex::new(&format!("(?i){words}"))).transpose().map_err(|_| no("those words are too long to look for"))?;
    let mut out: Vec<[f64; 4]> = vec![];
    for r in words.iter().flat_map(|w| w.find_iter(&text).map(|m| m.range())).chain(kinds.iter().flat_map(|k| k.find(&text))) {
        let (first, last) = (at[r.start], at[r.end - 1]);
        out.extend(lines_of(t.chars[first..=last].iter().filter(|c| !c.c.is_whitespace()).map(|c| c.quad.bbox())));
    }
    Ok(Some(out))
}

/// `areas` with the whole of each joined letter they mark a part of, in the scripts of India and
/// Bangladesh: it is drawn as one, so it goes as one.
fn whole_letters(doc: &reader_core::Document, areas: &Areas) -> Result<Areas> {
    let mut out = areas.clone();
    for (page, rects) in &mut out {
        let t = doc.text_page(*page)?;
        let of = |c: char| ('\u{0900}'..'\u{0D80}').contains(&c);
        // On from the letter before: a sign on it, or joined to it.
        let on = |a: char, b: char| of(a) && of(b) && (!b.is_alphabetic() && !b.is_numeric() && !matches!(b, '\u{0964}' | '\u{0965}') || is_sign(b) || is_virama(a));
        let mut more = vec![];
        for letter in t.chars.chunk_by(|a, b| on(a.c, b.c)).filter(|l| l.len() > 1) {
            let boxes: Vec<Rect> = letter.iter().map(|c| c.quad.bbox()).collect();
            let all = boxes.iter().skip(1).fold(boxes[0], |a, b| Rect { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) });
            let [x0, y0, x1, y1] = [all.x0, all.y0, all.x1, all.y1].map(f64::from);
            let marked = |r: &&[f64; 4]| boxes.iter().any(|b| { let m = b.center(); (r[0]..=r[2]).contains(&f64::from(m.x)) && (r[1]..=r[3]).contains(&f64::from(m.y)) });
            for r in rects.iter().filter(marked) {
                if x0 < r[0] || x1 > r[2] {
                    more.push([x0, y0.max(r[1]), x1, y1.min(r[3])]);
                }
            }
        }
        rects.extend(more);
    }
    Ok(out)
}
fn is_virama(c: char) -> bool {
    matches!(c as u32, 0x094D | 0x09CD | 0x0A4D | 0x0ACD | 0x0B4D | 0x0BCD | 0x0C4D | 0x0CCD | 0x0D4D)
}
fn is_sign(c: char) -> bool {
    unicode_normalization::char::is_combining_mark(c)
}

/// One box for each line of these letters.
pub fn lines_of(letters: impl Iterator<Item = Rect>) -> Vec<[f64; 4]> {
    let mut out: Vec<[f64; 4]> = vec![];
    for b in letters {
        let b = [b.x0, b.y0, b.x1, b.y1].map(f64::from);
        match out.last_mut() {
            Some(l) if b[1] < (l[1] + l[3]) / 2.0 && b[3] > (l[1] + l[3]) / 2.0 && b[0] >= l[0] - 1.0 => *l = [l[0], l[1].min(b[1]), l[2].max(b[2]), l[3].max(b[3])],
            _ => out.push(b),
        }
    }
    out
}

/// Pages redacted since the document was opened, for checking the file they are saved in.
#[derive(Default)]
pub(crate) struct Redacted {
    pages: Vec<Ref>,
    /// The mark the editor had before the first, so that undoing it takes the check back.
    since: Option<usize>,
}

/// What a redaction did, for telling the person.
#[derive(Default, Debug)]
pub struct Redaction {
    pub letters: usize,
    pub pictures: usize,
    pub drawings: usize,
    /// Comments and fields that lay under an area.
    pub others: usize,
    /// Places outside the pages that held the same words, now removed.
    pub elsewhere: usize,
    /// Files attached to the document, which may hold the same things and aren't looked into.
    pub attached: usize,
    /// Words under three letters, which are only taken off the page: elsewhere they'd match too much.
    pub short: Vec<String>,
}

/// A kind of data a reader doesn't see but anyone can take out of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HiddenKind {
    Properties,
    Scripts,
    Attachments,
    Comments,
    Fields,
    Links,
    Bookmarks,
    InvisibleText,
    EarlierVersions,
    /// Can't be taken out here, only told of.
    HiddenLayers,
}

#[derive(Clone, Debug)]
pub struct HiddenData {
    pub kind: HiddenKind,
    pub what: String,
    /// Whether it's usually wanted gone; the rest the document may need.
    pub usual: bool,
}

/// Whether an annotation of this kind is a comment: not a link, a form's field or a printer's mark.
pub fn is_comment(subtype: &str) -> bool {
    !matches!(subtype, "Link" | "Widget" | "Popup" | "TrapNet" | "PrinterMark")
}

/// How to sign.
pub struct Signing<'a> {
    pub identity: &'a Identity,
    /// Where it shows, if it does.
    pub place: Placement,
    pub look: Option<&'a Signature>,
    pub reason: &'a str,
    pub location: &'a str,
    /// A time service's address.
    pub time: Option<&'a str>,
    /// Only filling in forms and signing are allowed after it.
    pub certify: bool,
}

/// A signature's state in a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Good,
    /// Nothing is wrong with the document, but who signed can't be confirmed.
    Unknown,
    Bad,
}

/// What a signature says, in plain words: who, whether the document changed since, and whether
/// the certificate is trusted.
pub struct Told {
    pub verdict: Verdict,
    pub who: String,
    pub lines: Vec<String>,
}

/// The name in a certificate's subject or issuer.
pub fn person(subject: &str) -> &str {
    subject.split(',').find_map(|p| p.trim().strip_prefix("CN=")).unwrap_or(subject)
}
fn when(t: &str) -> String {
    t.trim_end_matches('Z').replacen('T', " at ", 1) + " UTC"
}

pub fn tell(r: &SignatureReport) -> Told {
    let v = &r.verification;
    let who = v.signer_name().unwrap_or("Someone unknown").to_string();
    let mut lines = vec![];
    let intact = v.integrity == "valid" && !v.content_changed();
    let c = r.changes.as_ref();
    let changed = match (r.later_revision, c) {
        _ if v.content_changed() => { lines.push("The document was changed after it was signed. This signature no longer holds.".to_string()); true }
        _ if !intact => { lines.push(format!("The signature can't be checked{}", v.error.as_ref().map_or(".".into(), |e| format!(": {e}.")))); true }
        (Some(false), _) => { lines.push("Not changed since it was signed.".into()); false }
        (Some(true), Some(c)) => {
            let mut w = vec![];
            if c.page_content { w.push("what its pages show") }
            if c.annotations { w.push("comments") }
            if !c.form_fields.is_empty() { w.push("form fields") }
            if !c.signatures.is_empty() || !c.document_timestamps.is_empty() { w.push("further signatures") }
            if c.other { w.push("other parts") }
            let what = if w.is_empty() { "nothing that shows".to_string() } else { w.join(", ") };
            let allowed = matches!(c.permissions.as_str(), "unrestricted" | "permitted");
            lines.push(format!("The signed version is whole, but the document was added to since: {what}."));
            if !allowed { lines.push("The signer did not allow these changes.".into()) }
            // Whatever the rules in the file say, a page that looks different is not what was signed.
            !allowed || c.page_content || c.other || !c.locked_fields.is_empty()
        }
        _ => { lines.push("Whether the document changed since can't be told.".into()); true }
    };
    let trusted = v.trust == "trusted";
    let usable = v.certificate_valid != Some(false) && v.certificate_usage != Some(false) && v.revocation != "revoked";
    lines.push(if v.revocation == "revoked" { "The certificate was withdrawn by its issuer.".into() }
        else if v.certificate_valid == Some(false) { "The certificate was out of date when this was signed.".into() }
        else if v.certificate_usage == Some(false) { "The certificate is not meant for signing documents.".into() }
        else if trusted { "The certificate is trusted by this computer.".into() }
        else { "The certificate is not one this computer trusts, so who signed isn't confirmed.".to_string() });
    match (v.timestamp.as_str(), &v.timestamp_time, &v.signing_time) {
        ("valid", Some(t), _) => lines.push(format!("Signed {}, confirmed by a time service.", when(t))),
        (_, _, Some(t)) => lines.push(format!("Signed {}, by the signer's own clock.", when(t))),
        _ => lines.push("It doesn't say when it was signed.".into()),
    }
    if let Some(c) = &v.certificate {
        lines.push(format!("Certificate from {}.", person(&c.issuer)));
    }
    for (n, t) in [("Reason", &r.reason), ("Place", &r.location)] {
        if let Some(t) = t.as_ref().filter(|t| !t.is_empty()) {
            lines.push(format!("{n}: {t}"));
        }
    }
    let verdict = if changed || !usable || v.timestamp == "invalid" { Verdict::Bad } else if trusted && r.valid() { Verdict::Good } else { Verdict::Unknown };
    Told { verdict, who, lines }
}

/// Every signature in the file at `path`, checked against the certificates this computer trusts.
pub fn check_signatures(path: &Path, password: Option<&str>) -> Result<Vec<SignatureReport>> {
    check_with(Arc::new(Bytes::open(path)?), password, &trusted()?)
}
/// The certificates this computer trusts. Reading them takes a while.
pub fn trusted() -> Result<Trust> {
    Trust::new(None, None).map_err(|e| no(e.to_string()))
}
pub fn check_with(file: Arc<Bytes>, password: Option<&str>, trust: &Trust) -> Result<Vec<SignatureReport>> {
    certificate::verify_bytes(file, password, trust)
}

impl Session {
    pub fn security(&self) -> Option<Security> {
        Inspector::from_document(self.document())?.security()
    }

    fn attached(&self) -> Vec<String> {
        Inspector::from_document(self.document()).map_or(vec![], |i| i.attachments().into_iter().map(|a| a.key.unwrap_or(a.filename)).collect())
    }

    /// The signatures in the file as it was last saved, checked.
    pub fn signatures(&self) -> Result<Vec<SignatureReport>> {
        let path = self.path().ok_or_else(|| no("save the document first"))?;
        check_signatures(path, self.password())
    }

    /// The text the areas cover, as it will be taken out.
    pub fn text_under(&self, areas: &Areas) -> Result<Vec<String>> {
        redact::text_under(self.document(), areas)
    }

    /// Take out everything under the areas for good and cover them in black: letters, the parts
    /// of pictures and drawings, comments and fields; and the same words where they're kept out
    /// of sight (properties, bookmarks, alternate text). Checked before it's kept.
    pub fn redact(&mut self, areas: &Areas) -> Result<Redaction> {
        if areas.iter().all(|a| a.1.is_empty()) {
            return Err(no("nothing is marked"));
        }
        let areas = &whole_letters(self.document(), areas)?;
        let terms = redact::text_under(self.document(), areas)?;
        let images = redact::images_under(self.editor()?, areas)?;
        let refs: Vec<Ref> = { let all = self.editor()?.pages(); areas.iter().filter_map(|a| all.get(a.0).copied()).collect() };
        let before = self.steps();
        let mut out = Redaction { attached: self.attached().len(), ..Default::default() };
        let doc_areas = areas.clone();
        self.as_one(|s| {
            let r = match s.apply(Op::Redact { areas: doc_areas, images, fill: Some([0.0; 3]), terms, remove_hidden: true })? {
                OpResult::Redacted(r) => r,
                _ => Default::default(),
            };
            let (left, sample) = redact::leftover(s.document(), areas)?;
            let media = redact::leftover_media(s.document(), areas)?;
            if left > 0 || media > 0 {
                return Err(no(format!("some of it could not be taken out ({}), so nothing was changed", if left > 0 { format!("“{sample}”") } else { "a video or sound".into() })));
            }
            out.letters = r.glyphs_removed;
            out.pictures = r.images_redacted + r.inline_images_removed;
            out.drawings = r.paths_redacted + r.regions_rasterised;
            out.others = r.annotations_removed + r.fields_cleared;
            out.short = r.short_terms.clone();
            out.elsewhere = r.hidden.iter().filter(|h| h.removed).count() + r.alt_texts_removed;
            Ok(())
        })?;
        self.redacted.since = self.redacted.since.or(Some(before));
        self.redacted.pages.extend(refs);
        Ok(out)
    }

    /// Whether changes not saved yet include a redaction.
    pub fn has_redaction(&self) -> bool {
        self.redacted.since.is_some_and(|n| self.steps() > n)
    }

    /// Where redacted pages are now and what they say, before a save.
    pub(crate) fn redacted_pages(&mut self) -> Result<Vec<(usize, String)>> {
        if !self.has_redaction() {
            return Ok(vec![]);
        }
        let all = self.editor()?.pages().to_vec();
        let mut at: Vec<usize> = self.redacted.pages.iter().filter_map(|r| all.iter().position(|p| p == r)).collect();
        at.sort_unstable();
        at.dedup();
        at.into_iter().map(|p| Ok((p, page_text(self.document(), p)?))).collect()
    }

    /// The saved file read back: its redacted pages say no more than the checked ones did, and
    /// nothing earlier is left in it.
    pub(crate) fn prove_redacted(doc: &reader_core::Document, pages: &[(usize, String)]) -> Result<()> {
        let bad = || no("the saved file was read back and may still hold what you took out. Don't share it; save it again under another name");
        for (p, said) in pages {
            if page_text(doc, *p).map_err(|_| bad())? != *said {
                return Err(bad());
            }
        }
        match Inspector::from_document(doc) {
            Some(i) if i.summary().incremental_updates == 0 => Ok(()),
            _ => Err(bad()),
        }
    }

    /// What the file holds that its pages don't show.
    pub fn hidden_data(&mut self) -> Result<Vec<HiddenData>> {
        let look = Inspector::from_document(self.document()).ok_or_else(|| no("this document can't be looked into"))?;
        let s = look.summary();
        let many = |n: usize, one: &str, more: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {more}") };
        let mut out = vec![];
        let mut add = |kind, usual, what: String| out.push(HiddenData { kind, usual, what });
        let info = self.document().info();
        let mut said: Vec<&str> = vec![];
        for (v, n) in [(&info.title, "title"), (&info.author, "author"), (&info.subject, "subject"), (&info.keywords, "keywords"), (&info.creator, "program"), (&info.producer, "program")] {
            if v.as_ref().is_some_and(|v| !v.is_empty()) && !said.contains(&n) {
                said.push(n);
            }
        }
        if !said.is_empty() || s.xmp_bytes.is_some() {
            add(HiddenKind::Properties, true, format!("Document properties{}", if said.is_empty() { String::new() } else { format!(": {}", said.join(", ")) }));
        }
        if s.javascript {
            add(HiddenKind::Scripts, true, "Scripts".into());
        }
        if s.attachments > 0 {
            add(HiddenKind::Attachments, true, many(s.attachments, "attached file", "attached files"));
        }
        if s.incremental_updates > 0 {
            add(HiddenKind::EarlierVersions, true, many(s.incremental_updates, "earlier version", "earlier versions"));
        }
        let comments: usize = s.annotation_types.iter().filter(|(k, _)| is_comment(k)).map(|(_, n)| n).sum();
        if comments > 0 {
            add(HiddenKind::Comments, true, many(comments, "comment", "comments"));
        }
        let mut unseen = 0;
        for p in 0..self.document().page_count() {
            unseen += text::runs(self.editor()?, p).unwrap_or_default().iter().filter(|r| !r.visible && !r.text.trim().is_empty()).count();
        }
        if unseen > 0 {
            add(HiddenKind::InvisibleText, false, format!("{} (in a scan, this is what makes it searchable)", many(unseen, "piece of invisible text", "pieces of invisible text")));
        }
        if s.form_fields > 0 {
            add(HiddenKind::Fields, false, format!("{} (their values stay on the page, no longer fillable)", many(s.form_fields, "form field", "form fields")));
        }
        if s.links > 0 {
            add(HiddenKind::Links, false, many(s.links, "link", "links"));
        }
        if !self.document().outline().is_empty() {
            add(HiddenKind::Bookmarks, false, "Bookmarks".into());
        }
        if let Some(l) = self.document().layer_snapshot() {
            let off = l.inactive.len();
            if off > 0 {
                add(HiddenKind::HiddenLayers, false, many(off, "hidden layer. It can't be taken out here: print to a new PDF to leave it behind", "hidden layers. They can't be taken out here: print to a new PDF to leave them behind"));
            }
        }
        Ok(out)
    }

    /// Take these out, as one step. Earlier versions go when the document is next saved.
    pub fn remove_hidden(&mut self, kinds: &[HiddenKind]) -> Result<()> {
        let pages = self.document().page_count();
        self.as_one(|s| {
            for k in kinds {
                match k {
                    HiddenKind::Properties => { s.apply(Op::SetMetadata { changes: vec![], clear: true, strip_xmp: true })?; }
                    HiddenKind::Scripts => { s.apply(Op::StripScripts)?; }
                    HiddenKind::Attachments => for name in s.attached() {
                        s.apply(Op::RemoveAttachment { name })?;
                    },
                    HiddenKind::Comments => {
                        let mut items = vec![];
                        for p in 0..pages {
                            items.extend(annots::list(s.editor()?, p)?.into_iter().filter(|a| is_comment(&a.subtype)).map(|a| (p, a.annot)));
                        }
                        if !items.is_empty() { s.apply(Op::DeleteAnnots { items })?; }
                    }
                    HiddenKind::Fields => { s.apply(Op::FlattenForm { pages: None })?; }
                    HiddenKind::Links => {
                        let mut items = vec![];
                        for p in 0..pages {
                            items.extend(links::list(s.editor()?, p)?.into_iter().map(|l| (p, l.annot)));
                        }
                        if !items.is_empty() { s.apply(Op::DeleteLinks { items })?; }
                    }
                    HiddenKind::Bookmarks => { s.apply(Op::SetOutline { items: vec![] })?; }
                    HiddenKind::InvisibleText => for p in 0..pages {
                        let runs = text::runs(s.editor()?, p)?;
                        for r in runs.iter().rev().filter(|r| !r.visible && !r.text.trim().is_empty()) {
                            s.apply(Op::DeleteText { page: p, target: TextTarget::Run(r.index) })?;
                        }
                    },
                    HiddenKind::EarlierVersions => {}
                    HiddenKind::HiddenLayers => return Err(no("hidden layers can't be taken out")),
                }
            }
            Ok(())
        })?;
        self.whole |= kinds.contains(&HiddenKind::EarlierVersions);
        Ok(())
    }

    /// Write a signed copy to a new file. This document stays as it is.
    pub fn sign_copy(&mut self, to: &Path, how: &Signing) -> Result<PathBuf> {
        let time = how.time.map(|u| TimestampServer::new(u, None)).transpose().map_err(|e| no(e.to_string()))?;
        let doc = self.editor()?.clone();
        let o = certificate::Options {
            certify: how.certify.then_some(2), pkcs7: false, long_term: None, identity: how.identity, pin: None, timestamp: time.as_ref(),
            placement: how.place.clone(), appearance: how.look, reason: how.reason, location: how.location, contact: "", show_details: true,
        };
        certificate::sign_copy(doc, to, o)?;
        Ok(to.to_path_buf())
    }
}

fn page_text(doc: &reader_core::Document, page: usize) -> Result<String> {
    let t = doc.text_page(page)?;
    Ok(t.chars.iter().map(|c| c.c).filter(|c| !c.is_whitespace()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(k: Private, t: &str) -> Vec<&str> {
        k.find(t).into_iter().map(|r| &t[r]).collect()
    }

    #[test]
    fn private_details_are_told_from_other_numbers() {
        assert_eq!(found(Private::Email, "Write to jo.o'neil+x@mail.example.co.uk, or not@all"), ["jo.o'neil+x@mail.example.co.uk"]);
        assert_eq!(found(Private::Card, "Card 4111 1111 1111 1111, order 4111 1111 1111 1112"), ["4111 1111 1111 1111"]);
        assert_eq!(found(Private::Iban, "Pay GB82 WEST 1234 5698 7654 32 NOW please"), ["GB82 WEST 1234 5698 7654 32"]);
        assert_eq!(found(Private::Phone, "Call +44 20 7946 0958 or (555) 010-9999 on 2024-05-01, page 12"), ["+44 20 7946 0958", "(555) 010-9999"]);
        assert_eq!(found(Private::Date, "Born 3 March 1980, seen 2024-05-01 and 1/2/24."), ["3 March 1980", "2024-05-01", "1/2/24"]);
        assert_eq!(found(Private::Web, "See https://example.com/a?b=1, then."), ["https://example.com/a?b=1"]);
    }
}
