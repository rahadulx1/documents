//! AxPDF: the last step of a redaction. The steps before it know the usual places that repeat what
//! a page says; this one goes through everything else the document reaches, whatever it is called:
//! links, scripts, names of places, tips and choices of fields, page labels, articles.
//!
//! What pages show is left alone: the same word on another page is there to be read, and is marked
//! there if it should go.

use super::redact::{Hidden, blot, holds};
use super::EditDoc;
use super::content::parse;
use crate::pdf::{Data, Dict, Obj, Ref, StreamObj};
use crate::util::{decode_text, encode_text};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Take every string holding a term out of what the catalog and the properties reach.
pub(super) fn sweep(d: &mut EditDoc, terms: &[String]) -> Vec<Hidden> {
    if terms.is_empty() {
        return vec![];
    }
    let mut s = Sweep { terms, places: HashMap::new(), todo: vec![], seen: HashSet::new(), found: vec![] };
    s.rename_places(d);
    let info = d.info_ref();
    s.todo.extend(d.root().into_iter().chain(info).map(|r| (r, vec![])));
    while let Some((r, key)) = s.todo.pop() {
        if !s.seen.insert(r) {
            continue;
        }
        let Some(mut o) = d.get(r) else { continue };
        if s.clean(d, &key, &mut o, 0) {
            d.set(r, o);
        }
    }
    s.found
}

/// Whether a comment's or field's look shows any text.
pub(super) fn look_says(d: &EditDoc, annot: &Dict) -> bool {
    fn says(d: &EditDoc, o: &Obj, depth: usize) -> bool {
        // Too deep to tell: taken to.
        if depth > 6 {
            return true;
        }
        match d.resolve(o) {
            Obj::Dict(m) => m.iter().any(|(_, v)| says(d, v, depth + 1)),
            Obj::Stream(s) => {
                let Some(c) = d.stream_decoded(&s) else { return true };
                let forms = d.dget(&s.dict, b"Resources").and_then(|r| d.dget(r.as_dict()?, b"XObject")).and_then(|x| x.as_dict().cloned()).unwrap_or_default();
                parse(&c).iter().any(|op| match op.operator.as_str() {
                    "Tj" | "TJ" | "'" | "\"" => true,
                    "Do" => matches!(op.operands.first(), Some(Obj::Name(n)) if forms.get(n).is_some_and(|f| matches!(d.resolve(f), Obj::Stream(x) if x.dict.name(b"Subtype") == Some(b"Form")) && says(d, f, depth + 1))),
                    _ => false,
                })
            }
            _ => false,
        }
    }
    annot.get(b"AP").is_some_and(|a| says(d, a, 0))
}

/// Text with its marks (`<b>`) taken out and its `&amp;`s undone, from bytes in either width.
pub(super) fn plain(b: &[u8]) -> String {
    let wide = |f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>());
    let text = match b {
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        _ => String::from_utf8_lossy(b).into_owned(),
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(i) = rest.find(['<', '&']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = if rest.starts_with('<') { rest.find('>') } else { rest.find(';').filter(|e| *e < 12) };
        let Some(e) = end else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
            continue;
        };
        if let Some(name) = rest[..e].strip_prefix('&') {
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => name.strip_prefix('#').and_then(|n| match n.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok(),
                    None => n.parse().ok(),
                }).and_then(char::from_u32),
            };
            out.extend(c);
        }
        rest = &rest[e + 1..];
    }
    out + rest
}

fn percents_undone(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let two = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], two) {
            (b'%', Some(v)) => { out.push(v); i += 2 }
            (b'+', _) => out.push(b' '),
            (c, _) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

struct Sweep<'a> {
    terms: &'a [String],
    /// Places renamed (`/Names /Dests` and the older `/Dests`), so that links still lead there.
    places: HashMap<Vec<u8>, Vec<u8>>,
    todo: Vec<(Ref, Vec<u8>)>,
    seen: HashSet<Ref>,
    found: Vec<Hidden>,
}

impl Sweep<'_> {
    fn tell(&mut self, key: &[u8]) {
        if self.found.len() < 10_000 {
            self.found.push(Hidden { place: "other".into(), name: String::from_utf8_lossy(key).into_owned(), removed: false });
        }
    }

    /// Whether `o`, found under `key`, was changed. What it refers to is left for later.
    fn clean(&mut self, d: &mut EditDoc, key: &[u8], o: &mut Obj, depth: usize) -> bool {
        if depth > 64 {
            // Deeper than any program writes: gone rather than not looked at.
            *o = Obj::Null;
            return true;
        }
        match o {
            Obj::Name(n) | Obj::Str(n) if matches!(key, b"Dest" | b"D") && self.places.contains_key(n.as_slice()) => {
                *n = self.places[n.as_slice()].clone();
                true
            }
            Obj::Str(s) => {
                let text = decode_text(s);
                let new = if key == b"URI" {
                    // An address stays plain letters.
                    if holds(&text, self.terms) {
                        blot(&text, self.terms).replace('█', "-").into_bytes()
                    } else if holds(&percents_undone(&text), self.terms) {
                        b"-".to_vec()
                    } else {
                        return false;
                    }
                } else if holds(&text, self.terms) {
                    encode_text(&blot(&text, self.terms))
                } else {
                    return false;
                };
                *s = new;
                self.tell(key);
                true
            }
            Obj::Array(a) => a.iter_mut().fold(false, |did, x| self.clean(d, key, x, depth + 1) | did),
            Obj::Dict(x) => self.clean_dict(d, x, depth),
            Obj::Stream(s) => {
                let mut did = self.clean_dict(d, &mut s.dict, depth);
                if key == b"JS"
                    && let Some(b) = d.stream_decoded(s)
                    && holds(&decode_text(&b), self.terms)
                {
                    let mut dict = s.dict.clone();
                    for k in [b"Filter".as_slice(), b"DecodeParms", b"Length"] {
                        dict.remove(k);
                    }
                    dict.set("Filter", Obj::Name(b"FlateDecode".to_vec()));
                    let new = encode_text(&blot(&decode_text(&b), self.terms));
                    **s = StreamObj { dict, data: Data::Bytes(crate::pdf::write::deflate(&new, 6).into()) };
                    self.tell(key);
                    did = true;
                }
                did
            }
            Obj::Ref(r) => {
                self.todo.push((*r, key.to_vec()));
                false
            }
            _ => false,
        }
    }

    fn clean_dict(&mut self, d: &mut EditDoc, x: &mut Dict, depth: usize) -> bool {
        // A signature is only its bytes, and what it signed has changed anyway.
        if x.has(b"ByteRange") {
            return false;
        }
        let mut did = false;
        // Text with marks inside its words, which readers have the plain text of as well.
        for k in [b"RC".as_slice(), b"RV"] {
            let b = match x.get(k).map(|v| d.resolve(v)) {
                Some(Obj::Str(s)) => plain(decode_text(&s).as_bytes()),
                Some(Obj::Stream(s)) => d.stream_decoded(&s).map(|b| plain(&b)).unwrap_or_default(),
                _ => continue,
            };
            if holds(&b, self.terms) {
                x.remove(k);
                self.tell(k);
                did = true;
            }
        }
        let mut drawn = false;
        for i in 0..x.0.len() {
            let (k, mut v) = std::mem::replace(&mut x.0[i], (vec![], Obj::Null));
            // What draws a page or a comment is no text to go through.
            let skip = matches!(k.as_slice(), b"Resources" | b"AP" | b"Filter");
            let mut now = !skip && self.clean(d, &k, &mut v, depth + 1);
            // Choices and captions are drawn too; often they are objects of their own.
            if matches!(k.as_slice(), b"Opt" | b"MK")
                && !now
                && let Obj::Ref(r) = v
                && let Some(mut own) = d.get(r)
                && self.clean(d, &k, &mut own, depth + 1)
            {
                d.set(r, own);
                now = true;
            }
            drawn |= now && matches!(k.as_slice(), b"Opt" | b"MK");
            did |= now;
            x.0[i] = (k, v);
        }
        if drawn {
            let kids: Vec<Ref> = match x.get(b"Kids").map(|k| d.resolve(k)) {
                Some(Obj::Array(a)) => a.iter().filter_map(|k| k.as_ref()).collect(),
                _ => vec![],
            };
            for k in kids {
                if let Some(mut w) = d.get_dict(k).filter(|w| look_says(d, w)) {
                    w.remove(b"AP");
                    d.set(k, Obj::Dict(w));
                }
            }
            if look_says(d, x) {
                x.remove(b"AP");
            }
        }
        did
    }

    /// Give each name that holds a term another, in the lists of names, which are kept in order.
    fn rename_places(&mut self, d: &mut EditDoc) {
        let Some(root) = d.root() else { return };
        let Some(mut cat) = d.get_dict(root) else { return };
        let mut n = 0;
        let mut fresh = |taken: &dyn Fn(&[u8]) -> bool| loop {
            n += 1;
            let name = format!("removed-{n}").into_bytes();
            if !taken(&name) {
                return name;
            }
        };
        let mut cat_changed = false;
        if let Some(old) = cat.get(b"Dests").cloned()
            && let Some(mut m) = d.resolve(&old).as_dict().cloned()
        {
            let hits: Vec<usize> = (0..m.0.len()).filter(|i| holds(&String::from_utf8_lossy(&m.0[*i].0), self.terms)).collect();
            for i in &hits {
                let new = fresh(&|k| m.has(k));
                self.places.insert(m.0[*i].0.clone(), new.clone());
                m.0[*i].0 = new;
                self.tell(b"Dests");
            }
            match old {
                _ if hits.is_empty() => {}
                Obj::Ref(r) => d.set(r, Obj::Dict(m)),
                _ => {
                    cat.set("Dests", Obj::Dict(m));
                    cat_changed = true;
                }
            }
        }
        if let Some(old) = cat.get(b"Names").cloned()
            && let Some(mut trees) = d.resolve(&old).as_dict().cloned()
        {
            let mut changed = false;
            for i in 0..trees.0.len() {
                let mut all: BTreeMap<Vec<u8>, Obj> = BTreeMap::new();
                entries(d, &trees.0[i].1, &mut all, &mut HashSet::new(), 0);
                let hits: Vec<Vec<u8>> = all.keys().filter(|k| holds(&decode_text(k), self.terms)).cloned().collect();
                if hits.is_empty() {
                    continue;
                }
                for k in hits {
                    let new = fresh(&|k| all.contains_key(k));
                    if let Some(v) = all.remove(&k) {
                        all.insert(new.clone(), v);
                    }
                    if trees.0[i].0 == b"Dests" {
                        self.places.insert(k, new);
                    }
                    self.tell(b"Names");
                }
                let mut flat = Dict::new();
                flat.set("Names", Obj::Array(all.into_iter().flat_map(|(k, v)| [Obj::Str(k), v]).collect()));
                trees.0[i].1 = Obj::Ref(d.add(Obj::Dict(flat)));
                changed = true;
            }
            match old {
                _ if !changed => {}
                Obj::Ref(r) => d.set(r, Obj::Dict(trees)),
                _ => {
                    cat.set("Names", Obj::Dict(trees));
                    cat_changed = true;
                }
            }
        }
        if cat_changed {
            d.set(root, Obj::Dict(cat));
        }
    }
}

/// The names in a tree of them, with what each stands for.
fn entries(d: &EditDoc, node: &Obj, out: &mut BTreeMap<Vec<u8>, Obj>, seen: &mut HashSet<Ref>, depth: usize) {
    if depth > 32 || matches!(node, Obj::Ref(r) if !seen.insert(*r)) {
        return;
    }
    let Some(n) = d.resolve(node).as_dict().cloned() else { return };
    if let Some(Obj::Array(a)) = n.get(b"Names").map(|a| d.resolve(a)) {
        for p in a.chunks_exact(2) {
            if let Obj::Str(k) = d.resolve(&p[0]) {
                out.entry(k).or_insert_with(|| p[1].clone());
            }
        }
    }
    if let Some(Obj::Array(kids)) = n.get(b"Kids").map(|k| d.resolve(k)) {
        kids.iter().for_each(|k| entries(d, k, out, seen, depth + 1));
    }
}
