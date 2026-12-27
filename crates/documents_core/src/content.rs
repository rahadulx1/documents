//! What a page is made of, as someone editing it sees it: paragraphs and lines of text,
//! pictures, shapes and links; and the changes made to them.

use crate::Session;
use reader_core::{CancelToken, Error, ErrorKind, Result};
use reader_export::replace::{self, Match};
use reader_export::{Pass, text_blocks};
use reader_ops::edit::forms::FormField;
use reader_ops::edit::fonts::{self, FontSpec, StandardFont, TextBox};
use reader_ops::edit::links::{self, LinkSpec, LinkView};
use reader_ops::edit::page_images::{self, PageImage};
use reader_ops::edit::page_shapes::{self, PageShape, ShapeChange};
use reader_ops::edit::picture::{ImageData, PlaceOpts};
use reader_ops::edit::text::{self, Grow, Manual, PageText, Setting, TextTarget};
use reader_ops::edit::{Align, Op, OpResult};
use reader_ops::inspect::{ExtractMode, Inspector, PixelData};
use std::sync::Arc;

pub use reader_ops::edit::text::Align as Set;

/// How a piece of text looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The family, as the person would name it.
    pub family: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub color: [f64; 3],
    pub align: Set,
    /// From one baseline to the next, in multiples of the size.
    pub leading: f64,
}

/// A paragraph, or a line of text that isn't part of one.
#[derive(Clone, Debug, PartialEq)]
pub struct TextPart {
    pub target: TextTarget,
    pub runs: Vec<usize>,
    pub rect: [f64; 4],
    pub text: String,
    pub look: Look,
    /// Written in letters that take shape together, as Bangla does: a change sets all of it anew.
    pub shaped: bool,
    /// Why its words can't be changed, or it can't be moved, if so.
    pub fixed: Option<String>,
    pub stuck: Option<String>,
}

#[derive(Default)]
pub struct Parts {
    pub text: Vec<TextPart>,
    pub images: Vec<PageImage>,
    pub links: Vec<LinkView>,
    pub shapes: Vec<PageShape>,
    pub fields: Vec<FieldPart>,
}

/// A form field's box on a page.
#[derive(Clone)]
pub struct FieldPart {
    pub field: FormField,
    /// Which of its boxes.
    pub widget: usize,
    pub rect: [f64; 4],
}

/// What to change about a piece of text; what is `None` stays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restyle {
    pub family: Option<String>,
    pub size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub color: Option<[f64; 3]>,
    pub align: Option<Align>,
    pub leading: Option<f64>,
    /// Extra room between letters, in points.
    pub spacing: Option<f64>,
}

fn no(why: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidArgument, why.into())
}

/// The family in a PDF's font name: "TimesNewRomanPS-BoldMT" is Times New Roman.
fn family_of(font: &str) -> String {
    let base = font.split(['-', ',']).next().unwrap_or(font);
    let base = ["PSMT", "MT", "PS"].iter().find_map(|e| base.strip_suffix(e)).unwrap_or(base);
    let mut plain = base.to_string();
    for word in ["BoldItalic", "BoldOblique", "Bold", "Italic", "Oblique", "Regular"] {
        plain = plain.strip_suffix(word).unwrap_or(&plain).trim_end().to_string();
    }
    if plain.is_empty() {
        return font.to_string();
    }
    reader_core::fonts::canonical_family(&plain).unwrap_or(plain)
}

/// A family's face to set text in, and whether it is the one asked for: one that isn't on this
/// computer is replaced by the closest every reader has.
pub fn face(family: &str, bold: bool, italic: bool) -> (FontSpec, bool) {
    use StandardFont::*;
    let standard = |set: [StandardFont; 4]| FontSpec::Standard(set[usize::from(bold) + 2 * usize::from(italic)]);
    let (sans, serif, mono) = ([Helvetica, HelveticaBold, HelveticaOblique, HelveticaBoldOblique], [TimesRoman, TimesBold, TimesItalic, TimesBoldItalic], [Courier, CourierBold, CourierOblique, CourierBoldOblique]);
    match family {
        "Helvetica" => return (standard(sans), true),
        "Times" => return (standard(serif), true),
        "Courier" => return (standard(mono), true),
        _ => {}
    }
    if let Some((bytes, index)) = reader_core::fonts::family(family, bold, italic) {
        return (FontSpec::Embedded { bytes: Arc::new((*bytes).as_ref().to_vec()), index, name: Some(family.to_string()) }, true);
    }
    let l = family.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| l.contains(w));
    let set = if has(&["cour", "mono", "consol", "typewriter", "cmtt"]) {
        mono
    } else if has(&["times", "roman", "serif", "garamond", "georgia", "cambria", "minion", "book", "cmr", "palat"]) && !l.contains("sans") {
        serif
    } else {
        sans
    };
    (standard(set), false)
}

/// Told after a change that set letters in another font than the text's own.
fn borrowed(s: &Setting) -> Option<String> {
    let mut names: Vec<_> = s.fallbacks.iter().map(|f| f.font.clone()).collect();
    names.dedup();
    (!names.is_empty()).then(|| format!("The text's own font doesn't have some of these letters, so they are set in {}.", names.join(" and ")))
}

fn same_line(a: &[f64; 4], b: &[f64; 4]) -> bool {
    let shared = a[3].min(b[3]) - a[1].max(b[1]);
    shared > 0.5 * (a[3] - a[1]).min(b[3] - b[1])
}

fn center(r: &[f64; 4]) -> [f64; 2] {
    [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]
}

fn field_parts(d: &reader_ops::edit::EditDoc, page: usize) -> Vec<FieldPart> {
    let all = reader_ops::edit::forms::fields(d);
    all.iter().flat_map(|f| f.widgets.iter().enumerate().filter(|(_, w)| w.page == Some(page)).map(|(i, w)| FieldPart { field: f.clone(), widget: i, rect: w.rect })).collect()
}

/// Whether a line starts as an item of a list does: its mark, then a space.
fn marked(line: &str) -> bool {
    let line = line.trim();
    line.split_whitespace().next().is_some_and(|first| first.len() < line.len() && text::list_mark(first))
}

/// Whether `c` is of a script whose letters take shape together, and which is set anew as a whole:
/// those of India and Bangladesh.
fn joins(c: char) -> bool {
    ('\u{0900}'..'\u{0D80}').contains(&c) && !matches!(c, '\u{0964}' | '\u{0965}')
}

/// How `lines` stand to one another.
fn aligned(lines: &[[f64; 4]], size: f64) -> Set {
    let even = |f: &dyn Fn(&[f64; 4]) -> f64| {
        let (a, b) = lines.iter().map(f).fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        b - a < 0.3 * size
    };
    if lines.len() < 2 || even(&|l| l[0]) { Set::Left } else if even(&|l| l[2]) { Set::Right } else if even(&|l| l[0] + l[2]) { Set::Center } else { Set::Left }
}

/// What a paragraph's lines (what each says in `said`) say as one text: a line ends by itself where
/// the next one's first word would still have fitted, before `right`.
fn flowed(lines: &[[f64; 4]], said: &[String], right: f64) -> String {
    let mut out = String::new();
    for (i, t) in said.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
        if let (false, Some(before)) = (out.is_empty(), i.checked_sub(1)) {
            let first = t.split_whitespace().next().unwrap_or_default().chars().count() as f64;
            let each = (lines[i][2] - lines[i][0]) / t.chars().count().max(1) as f64;
            let ended = lines[before][2] + (first + 2.0) * each < right;
            out.push_str(if ended { "\n" } else if out.ends_with('-') { "" } else { " " });
        }
        out.push_str(t);
    }
    out
}

impl Session {
    /// Page `page`'s parts. `manual`: paragraphs split or joined by hand.
    pub fn parts(&mut self, page: usize, manual: &[Manual]) -> Result<Parts> {
        let doc = self.document().clone();
        let cancel = CancelToken::new();
        if self.pass.is_none() {
            self.pass = Some(Arc::new(Pass::sample(&doc, &cancel)?));
        }
        let pass = self.pass.clone().expect("just made");
        let found = text_blocks(&doc, page, &pass, &cancel).unwrap_or_default();
        let words = doc.text_page(page).ok();
        let found: Vec<(Vec<[f64; 4]>, Option<String>)> = found.iter().flat_map(|b| {
            let starts = |l: &reader_export::Source| words.as_ref().and_then(|w| w.chars.get(l.chars.clone())).is_some_and(|c| marked(&c.iter().map(|c| c.c).collect::<String>()));
            // Each item of a list is a paragraph, its number or bullet with it.
            let list = b.kind == reader_export::TextKind::List || b.lines.first().is_some_and(starts) && b.lines.iter().filter(|l| starts(l)).count() > 1;
            let mut items: Vec<(Vec<[f64; 4]>, Option<String>)> = vec![];
            for l in &b.lines {
                let r = [l.rect.x0, l.rect.y0, l.rect.x1, l.rect.y1].map(f64::from);
                let first = list && starts(l);
                match items.last_mut() {
                    Some(i) if !first => i.0.push(r),
                    _ => items.push((vec![r], if first { None } else { b.line_only().map(str::to_string) })),
                }
            }
            items
        }).collect();
        // What each line says, as it's spelled.
        let said: Vec<Vec<String>> = found.iter().map(|(lines, _)| lines.iter().map(|l| words.as_ref().map(|w| {
            let on = |c: &&reader_core::text::TextChar| { let b = c.quad.bbox(); let (x, y) = (f64::from(b.x0 + b.x1) / 2.0, f64::from(b.y0 + b.y1) / 2.0); x > l[0] - 0.5 && x < l[2] + 0.5 && y > l[1] && y < l[3] };
            w.chars.iter().filter(on).map(|c| c.c).collect::<String>().trim().to_string()
        }).unwrap_or_default()).collect()).collect();
        let d = self.editor()?;
        let runs = text::runs(d, page).unwrap_or_default();
        let mut parts = Parts {
            images: page_images::list(d, page).unwrap_or_default(),
            links: links::list(d, page).unwrap_or_default(),
            shapes: page_shapes::list(d, page).unwrap_or_default(),
            fields: field_parts(d, page),
            ..Default::default()
        };
        let look = |k: &text::Run| {
            let l = k.font.to_lowercase();
            Look {
                family: family_of(&k.font), size: k.size, bold: l.contains("bold") || l.contains("black") || l.contains("cmbx"), italic: l.contains("italic") || l.contains("oblique"),
                color: k.color.map(f64::from), align: Set::Left, leading: 1.2,
            }
        };
        let mut taken = vec![false; runs.len()];
        let (shaped, found): (Vec<_>, Vec<_>) = found.into_iter().zip(said).partition(|(_, said)| said.iter().any(|l| l.chars().any(joins)));
        for ((lines, _), said) in shaped {
            let on = |r: &text::Run| { let [x, y] = center(&r.rect); lines.iter().position(|l| (l[0] - 1.0..=l[2] + 1.0).contains(&x) && (l[1]..=l[3]).contains(&y)) };
            let own: Vec<usize> = runs.iter().filter(|r| !taken[r.index] && r.visible && on(r).is_some()).map(|r| r.index).collect();
            let Some(first) = own.iter().map(|i| &runs[*i]).find(|r| r.text.chars().any(joins)).or(own.first().map(|i| &runs[*i])) else { continue };
            own.iter().for_each(|i| taken[*i] = true);
            let mut bases: Vec<f64> = own.iter().map(|i| runs[*i].baseline).collect();
            bases.sort_by(f64::total_cmp);
            bases.dedup_by(|a, b| (*a - *b).abs() < 0.4 * first.size);
            let steps = bases.len().saturating_sub(1);
            let leading = if steps > 0 { ((bases[steps] - bases[0]) / steps as f64 / first.size.max(0.1)).clamp(0.8, 5.0) } else { 1.4 };
            let rect = lines.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, l| [r[0].min(l[0]), r[1].min(l[1]), r[2].max(l[2]), r[3].max(l[3])]);
            let look = Look { align: aligned(&lines, first.size), leading, ..look(first) };
            parts.text.push(TextPart { target: TextTarget::Block(lines.clone()), runs: own, rect, text: flowed(&lines, &said, rect[2]), look, shaped: true, fixed: None, stuck: None });
        }
        let found = found.into_iter().map(|f| f.0).collect();
        let blocks = text::page_blocks(d, page, found, manual).unwrap_or_default();
        if blocks.iter().any(|b| b.why.is_none()) {
            let all = PageText::new(d, page)?;
            let lines: Vec<_> = blocks.iter().map(|b| b.lines.clone()).collect();
            for (b, set) in blocks.into_iter().zip(all.blocks(&lines)) {
                let (None, Ok(words)) = (&b.why, all.block_text(&b.lines)) else { continue };
                let own: Vec<usize> = set.lines.iter().flat_map(|l| l.runs.iter().copied()).collect();
                let Some(first) = own.first().and_then(|i| runs.get(*i)) else { continue };
                own.iter().for_each(|i| if let Some(t) = taken.get_mut(*i) { *t = true });
                let look = Look { align: set.align.unwrap_or(Set::Left), leading: (set.leading / b.size.max(0.1)).clamp(0.8, 5.0), size: b.size, ..look(first) };
                parts.text.push(TextPart { target: TextTarget::Block(b.lines), runs: own, rect: b.rect, text: words, look, shaped: false, fixed: None, stuck: b.move_why });
            }
        }
        for r in runs.iter().filter(|r| !taken[r.index] && r.visible && !r.text.trim().is_empty()) {
            parts.text.push(TextPart { target: TextTarget::Run(r.index), runs: vec![r.index], rect: r.rect, text: r.text.clone(), look: look(r), shaped: false, fixed: r.blocked.clone(), stuck: None });
        }
        Ok(parts)
    }

    /// Change a piece of text's words. What the person should know about how it was done, if
    /// anything.
    pub fn set_words(&mut self, page: usize, part: &TextPart, words: &str) -> Result<Option<String>> {
        if words.trim().is_empty() {
            return self.apply(Op::DeleteText { page, target: part.target.clone() }).map(|_| None);
        }
        if part.shaped {
            return self.set_shaped(page, part, words, &part.look, [part.rect[0], part.rect[2]], 0.0);
        }
        let mut crowded = false;
        let done = match &part.target {
            TextTarget::Run(index) => {
                let mut lines = words.trim_end().split('\n');
                let first = lines.next().unwrap_or_default().to_string();
                let rest: Vec<&str> = lines.collect();
                if first.trim().is_empty() {
                    return Err(no("the first line can't be empty"));
                }
                let follow = self.following(page, *index)?;
                let marks = self.marks_on(page, &part.text, part.rect)?;
                let now = first.clone();
                let r = self.apply(Op::EditText { page, index: *index, text: first, font: None, size: None, color: None })?;
                self.keep_marks(page, marks, &now)?;
                crowded = self.keep_up(page, *index, part.rect, follow)?;
                if !rest.is_empty() {
                    let step = part.look.size * part.look.leading;
                    let (left, top) = (part.rect[0], part.rect[1] + step);
                    self.add_words(page, [left, top, left, top], &rest.join("\n"), &part.look, 0.0)?;
                }
                r
            }
            TextTarget::Block(lines) => {
                let op = |grow| Op::EditBlock { page, lines: lines.clone(), text: words.to_string(), grow };
                // Making room below comes first, then slightly smaller letters, then running over.
                self.apply(op(Grow::Push)).or_else(|_| self.apply(op(Grow::Fit(0.92)))).or_else(|e| {
                    crowded = true;
                    self.apply(op(Grow::Overlap)).map_err(|_| e)
                })?
            }
        };
        if crowded && matches!(part.target, TextTarget::Run(_)) {
            return Ok(Some("There wasn't room for all of this text, so it runs over what's next to it.".into()));
        }
        if crowded {
            return Ok(Some("There wasn't room for all of this text, so it runs over what's below it.".into()));
        }
        Ok(if let OpResult::Text(s) = done { borrowed(&s) } else { None })
    }

    /// Set `part` anew as `words`, between `x`, its first line on the baseline it has. Text below makes
    /// room.
    fn set_shaped(&mut self, page: usize, part: &TextPart, words: &str, look: &Look, x: [f64; 2], spacing: f64) -> Result<Option<String>> {
        let size = self.document().page_size(page)?;
        let (width, height) = (f64::from(size.w), f64::from(size.h));
        let mut told = None;
        self.as_one(|s| {
            let marks = s.marks_on(page, &part.text, part.rect)?;
            let all = text::runs(s.editor()?, page)?;
            let own: Vec<&text::Run> = part.runs.iter().filter_map(|i| all.get(*i)).collect();
            let (Some(first), Some(last)) = (own.iter().map(|r| r.baseline).min_by(f64::total_cmp), own.iter().map(|r| r.baseline).max_by(f64::total_cmp)) else { return Err(no("the text isn't there any more")) };
            // Several looks in one paragraph become the first.
            let plain = |r: &&text::Run| !r.text.trim().is_empty();
            let mixed = own.iter().filter(|r| plain(r)).any(|r| (r.size - part.look.size).abs() > 0.1 * part.look.size || r.color.iter().zip(part.look.color).any(|(a, b)| (f64::from(*a) - b).abs() > 0.02));
            s.apply(Op::DeleteText { page, target: part.target.clone() })?;
            let left = text::runs(s.editor()?, page)?;
            if left.iter().any(|r| r.visible && part.runs.iter().any(|i| all[*i].text == r.text && all[*i].rect == r.rect && !r.text.trim().is_empty())) {
                return Err(no("some of its letters are drawn together with other text"));
            }
            let (font, _) = face(&look.family, look.bold, look.italic);
            let top = first - fonts::vertical_metrics(&font, look.size).0;
            let [mut l, mut r] = x;
            // One line grows as far as the page goes, to the side it isn't held by.
            if matches!(&part.target, TextTarget::Block(lines) if lines.len() == 1) {
                let edge = 0.04 * width;
                match look.align {
                    Set::Center => { let room = ((l + r) / 2.0 - edge).min(width - edge - (l + r) / 2.0).max((r - l) / 2.0); (l, r) = ((l + r) / 2.0 - room, (l + r) / 2.0 + room) }
                    Set::Right => l = l.min(edge),
                    _ => r = r.max(width - edge),
                }
            } else {
                // Letters are measured a hair wider or narrower than they were.
                r += 0.5;
            }
            told = s.add_words(page, [l, top, r, top], words, look, spacing)?.filter(|_| !look.family.is_empty());
            let now = text::runs(s.editor()?, page)?;
            let end = now.iter().skip(left.len()).map(|r| r.baseline).fold(first, f64::max);
            let by = end - last;
            if by > 0.5 {
                // Text is moved by where it is: these words mustn't be there yet.
                let ed = s.editor()?;
                ed.undo_many(1)?;
                ed.forget_redo();
                s.refresh()?;
                if !s.make_room(page, part.rect, by, height)? {
                    told = told.take().or(Some("There wasn't room for all of this text, so it runs over what's below it.".into()));
                }
                s.add_words(page, [l, top, r, top], words, look, spacing)?;
            }
            if mixed && told.is_none() {
                told = Some("This text had several colours or sizes. All of it now has the first.".into());
            }
            s.keep_marks(page, marks, words)
        })?;
        Ok(told)
    }

    /// Move the text below `rect`, in its column, down `by`: as much of it as has to go.
    /// Whether there was room.
    fn make_room(&mut self, page: usize, rect: [f64; 4], by: f64, height: f64) -> Result<bool> {
        let d = self.editor()?;
        let across = |r: &[f64; 4]| r[0] < rect[2] && r[2] > rect[0] && r[3] > rect[3];
        // Whole lines, with their spaces, however far they reach beside the paragraph.
        let mut runs: Vec<_> = text::runs(d, page)?.into_iter().filter(|r| r.visible && r.baseline > rect[3]).collect();
        runs.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
        let mut lines: Vec<([f64; 4], f64)> = vec![];
        for r in runs {
            match lines.iter_mut().find(|(l, base)| (r.baseline - base).abs() < 0.3 * r.size && r.rect[0] - l[2] < 1.5 * r.size) {
                Some((l, _)) => *l = [l[0], l[1].min(r.rect[1]), l[2].max(r.rect[2]), l[3].max(r.rect[3])],
                None => lines.push((r.rect, r.baseline)),
            }
        }
        let mut below: Vec<[f64; 4]> = lines.into_iter().map(|l| l.0).filter(across).collect();
        below.sort_by(|a, b| a[1].total_cmp(&b[1]));
        let (mut go, mut end) = (vec![], rect[3]);
        for r in below {
            // A paragraph's gap is kept.
            if r[1] - end > by + 0.8 * (r[3] - r[1]) {
                break;
            }
            end = end.max(r[3]);
            go.push(r);
        }
        let drawn = page_images::list(d, page)?.into_iter().map(|i| i.rect).chain(page_shapes::list(d, page)?.into_iter().map(|s| s.rect));
        // What isn't text stays, and text isn't put over it or taken out of its frame.
        let held = drawn.into_iter().any(|r| across(&r) && r[1] < end + by);
        if held || end + by > height - 0.02 * height {
            return Ok(false);
        }
        Ok(go.is_empty() || self.apply(Op::MoveText { page, target: TextTarget::Block(go), delta: [0.0, by] }).is_ok())
    }

    /// Set a paragraph between `x`: its lines break anew.
    pub fn widen(&mut self, page: usize, part: &TextPart, x: [f64; 2]) -> Result<Option<String>> {
        if part.shaped {
            // Of one line too: it wraps where it's made narrower.
            return self.set_shaped(page, part, &part.text, &part.look, x, 0.0);
        }
        let TextTarget::Block(lines) = &part.target else { return Ok(None) };
        self.apply(Op::ReflowText { page, lines: lines.clone(), x, grow: Grow::Push }).map(|_| None)
    }

    /// The runs that go on with run `index`'s line, a word space or less apart, in order.
    fn following(&mut self, page: usize, index: usize) -> Result<Vec<usize>> {
        let runs = text::runs(self.editor()?, page)?;
        let Some(own) = runs.get(index).cloned() else { return Ok(vec![]) };
        let mut line: Vec<_> = runs.iter().filter(|r| r.index != index && r.visible && !r.text.trim().is_empty() && same_line(&own.rect, &r.rect) && r.rect[0] > own.rect[0] + 0.5).collect();
        line.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
        let mut end = own.rect[2];
        Ok(line.into_iter().take_while(|r| {
            // Not what only stands by the line: it starts where the line had got to.
            let near = (-0.3..0.6).contains(&((r.rect[0] - end) / own.size.max(0.1)));
            end = end.max(r.rect[2]);
            near
        }).map(|r| r.index).collect())
    }

    /// Run `index`'s text got longer or shorter: what followed it on its line moves along. Whether
    /// it now runs over something else, or off the page.
    fn keep_up(&mut self, page: usize, index: usize, old: [f64; 4], follow: Vec<usize>) -> Result<bool> {
        let runs = text::runs(self.editor()?, page)?;
        let Some(now) = runs.get(index).map(|r| r.rect) else { return Ok(false) };
        let by = now[2] - old[2];
        if by.abs() < 0.2 {
            return Ok(false);
        }
        let end = follow.iter().filter_map(|i| runs.get(*i)).map(|r| r.rect[2] + by).fold(now[2], f64::max);
        let width = self.document().page_size(page)?.w as f64;
        let hit = |r: &text::Run| r.index != index && !follow.contains(&r.index) && r.visible && !r.text.trim().is_empty() && same_line(&now, &r.rect) && r.rect[0] < end - 0.5 && r.rect[0] > old[2] - 0.5;
        let crowded = by > 0.0 && (end > width || runs.iter().any(hit));
        // All of them or none: a line torn apart is worse than one that overlaps.
        let moved = self.as_one(|s| {
            for i in follow.iter().rev() {
                s.apply(Op::MoveText { page, target: TextTarget::Run(*i), delta: [by, 0.0] })?;
            }
            Ok(())
        });
        Ok(crowded || moved.is_err() && by > 0.0)
    }

    /// New text with its top-left at the box's; it wraps at the box's width, if it has one.
    pub fn add_words(&mut self, page: usize, rect: [f64; 4], words: &str, look: &Look, spacing: f64) -> Result<Option<String>> {
        let (font, own) = face(&look.family, look.bold, look.italic);
        let align = match look.align {
            Set::Right => Align::Right,
            Set::Center => Align::Center,
            _ => Align::Left,
        };
        // No bottom: text is never cut off for want of room.
        let rect = [rect[0], rect[1], rect[2], rect[1]];
        self.apply(Op::AddText { page, item: TextBox { text: words.trim_end().into(), rect, font, size: look.size, line_height: look.leading, color: look.color, align, letter_spacing: spacing, ..Default::default() } })?;
        Ok((!own).then(|| format!("{} isn't on this computer, so the closest font was used.", look.family)))
    }

    /// Change how a piece of text looks.
    pub fn restyle(&mut self, page: usize, part: &TextPart, how: &Restyle) -> Result<Option<String>> {
        let mut said = None;
        self.as_one(|s| {
            let marks = s.marks_on(page, &part.text, part.rect)?;
            said = s.set_again(page, part, how)?;
            s.keep_marks(page, marks, &part.text)
        })?;
        Ok(said)
    }

    fn set_again(&mut self, page: usize, part: &TextPart, how: &Restyle) -> Result<Option<String>> {
        let old = &part.look;
        let faced = how.family.is_some() || how.bold.is_some_and(|b| b != old.bold) || how.italic.is_some_and(|i| i != old.italic);
        let set = how.align.is_some() || how.leading.is_some() || how.spacing.is_some();
        let look = Look {
            family: how.family.clone().unwrap_or_else(|| old.family.clone()), size: how.size.unwrap_or(old.size), bold: how.bold.unwrap_or(old.bold), italic: how.italic.unwrap_or(old.italic),
            color: how.color.unwrap_or(old.color), leading: how.leading.unwrap_or(old.leading),
            align: match how.align { Some(Align::Left) => Set::Left, Some(Align::Center) => Set::Center, Some(Align::Right) => Set::Right, None => old.align },
        };
        let (font, own) = if faced { let (f, own) = face(&look.family, look.bold, look.italic); (Some(f), own) } else { (None, true) };
        let missing = (!own).then(|| format!("{} isn't on this computer, so the closest font was used.", look.family));
        if part.shaped {
            return Ok(self.set_shaped(page, part, &part.text, &look, [part.rect[0], part.rect[2]], how.spacing.unwrap_or(0.0))?.or(missing));
        }
        if !set {
            let mut told = None;
            let done = self.as_one(|s| {
                let words = text::runs(s.editor()?, page)?;
                // From the last, so that those still to come keep their places.
                for i in part.runs.iter().rev() {
                    let Some(r) = words.get(*i).filter(|r| !r.text.trim().is_empty()) else { continue };
                    let op = Op::EditText { page, index: *i, text: r.text.clone(), font: font.clone(), size: how.size, color: how.color };
                    if let OpResult::Text(t) = s.apply(op)? {
                        told = told.take().or(borrowed(&t));
                    }
                }
                // Letters of another width break lines elsewhere.
                if let (TextTarget::Block(old), true) = (&part.target, faced || how.size.is_some()) {
                    let now = text::runs(s.editor()?, page)?;
                    let lines: Vec<_> = part.runs.iter().filter_map(|i| now.get(*i)).filter(|r| !r.text.trim().is_empty()).map(|r| r.rect).collect();
                    if lines.len() != old.len() {
                        return Err(no("its lines are in several pieces"));
                    }
                    s.apply(Op::ReflowText { page, lines, x: [part.rect[0], part.rect[2]], grow: Grow::Push })?;
                }
                Ok(())
            });
            if done.is_ok() || matches!(part.target, TextTarget::Run(_)) {
                return done.map(|_| missing.or(told));
            }
        }
        // Set again from its words.
        self.as_one(|s| {
            s.apply(Op::DeleteText { page, target: part.target.clone() })?;
            let (font, _) = face(&look.family, look.bold, look.italic);
            // Its first line stays on its baseline.
            let base = match &part.target {
                TextTarget::Block(l) => l.first().map_or(part.rect[1], |l| l[1]),
                TextTarget::Run(_) => part.rect[1],
            } + 0.8 * old.size;
            let top = base - fonts::vertical_metrics(&font, look.size).0;
            // A line of its own keeps its left edge, unless it's to be placed by its middle or right.
            let (mut left, mut right) = (part.rect[0], part.rect[2]);
            if matches!(part.target, TextTarget::Run(_)) {
                // With room to spare on the sides it may grow to, or its last word would wrap.
                let room = (right - left) / 2.0 + look.size;
                match look.align {
                    Set::Center => (left, right) = (left - room, right + room),
                    Set::Right => left -= room,
                    _ => right = left,
                }
            }
            let words = part.text.replace('\u{AD}', "");
            s.add_words(page, [left, top, right, top], &words, &look, how.spacing.unwrap_or(0.0)).map(drop)
        })?;
        let lost = (old.align == Set::Justified && look.align != old.align || old.align == Set::Justified && set).then(|| "The paragraph no longer reaches both edges: newly set text can't be justified yet.".to_string());
        Ok(missing.or(lost))
    }

    /// The picture's own pixels, as a file: its stored JPEG where it is one, else a PNG.
    pub fn image_file(&mut self, page: usize, index: usize) -> Result<(Vec<u8>, &'static str)> {
        Ok(match self.pixels(page, index, ExtractMode::Original)? {
            PixelData::Encoded { bytes, ext } => (bytes, ext),
            PixelData::Raw { width, height, channels, data } => (png(width, height, channels, &data)?, "png"),
        })
    }

    fn pixels(&mut self, page: usize, index: usize, mode: ExtractMode) -> Result<PixelData> {
        let gone = || no("the picture is no longer there");
        let at = page_images::list(self.editor()?, page)?.into_iter().nth(index).ok_or_else(gone)?;
        let look = Inspector::from_document(self.document()).ok_or_else(gone)?;
        let c = center(&at.rect);
        let far = |b: &[f32; 4]| { let b = center(&b.map(f64::from)); (b[0] - c[0]).hypot(b[1] - c[1]) };
        let hits = look.page_image_hits(page)?;
        let same = hits.iter().filter(|h| at.object.as_ref().is_none_or(|o| *o == h.info.id)).min_by(|a, b| far(&a.placement.bbox).total_cmp(&far(&b.placement.bbox)));
        let id = same.or_else(|| hits.iter().find(|h| far(&h.placement.bbox) < 1.0)).ok_or_else(gone)?.info.id.clone();
        look.extract_image(page, &id, mode, Some(120_000_000))?.map(|p| p.1).ok_or_else(|| Error::new(ErrorKind::Unsupported, "the picture is too large, or of a kind that can't be read"))
    }

    /// Turn a picture a quarter turn clockwise, or keep only part of it (`keep`: page space).
    pub fn reshape_image(&mut self, page: usize, index: usize, keep: Option<[f64; 4]>) -> Result<()> {
        let at = page_images::list(self.editor()?, page)?.into_iter().nth(index).ok_or_else(|| no("the picture is no longer there"))?;
        if let Some(why) = at.fixed {
            return Err(no(why));
        }
        if !at.axis_aligned {
            return Err(no("the picture is drawn at an angle"));
        }
        let PixelData::Raw { width, height, channels, data } = self.pixels(page, index, ExtractMode::Decoded)? else { return Err(no("the picture can't be read")) };
        let (w, h, n) = (width as usize, height as usize, channels as usize);
        let r = at.rect;
        let (bytes, to) = match keep {
            None => {
                let mut out = Vec::with_capacity(data.len());
                for y in 0..w {
                    for x in 0..h {
                        let from = ((h - 1 - x) * w + y) * n;
                        out.extend_from_slice(&data[from..from + n]);
                    }
                }
                let (c, a, b) = (center(&r), (r[3] - r[1]) / 2.0, (r[2] - r[0]) / 2.0);
                (png(height, width, channels, &out)?, [c[0] - a, c[1] - b, c[0] + a, c[1] + b])
            }
            Some(k) => {
                let k = [k[0].max(r[0]), k[1].max(r[1]), k[2].min(r[2]), k[3].min(r[3])];
                let (sx, sy) = (w as f64 / (r[2] - r[0]), h as f64 / (r[3] - r[1]));
                let (x0, x1) = ((((k[0] - r[0]) * sx).round()).max(0.0) as usize, (((k[2] - r[0]) * sx).round() as usize).min(w));
                let (y0, y1) = ((((k[1] - r[1]) * sy).round()).max(0.0) as usize, (((k[3] - r[1]) * sy).round() as usize).min(h));
                if x1 <= x0 || y1 <= y0 {
                    return Err(no("nothing of the picture would be left"));
                }
                let out: Vec<u8> = (y0..y1).flat_map(|y| data[(y * w + x0) * n..(y * w + x1) * n].iter().copied()).collect();
                (png((x1 - x0) as u32, (y1 - y0) as u32, channels, &out)?, k)
            }
        };
        self.as_one(|s| {
            s.apply(Op::ReplacePageImage { page, index, image: ImageData { name: "picture.png".into(), bytes: Arc::new(bytes) } })?;
            s.apply(Op::MovePageImage { page, index, rect: to }).map(drop)
        })
    }

    pub fn add_image(&mut self, page: usize, rect: [f64; 4], image: ImageData) -> Result<()> {
        let id = format!("ax-{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        self.apply(Op::AddImage { page, rect, image, id, opts: PlaceOpts::default() }).map(drop)
    }

    pub fn change_shape(&mut self, page: usize, index: usize, change: ShapeChange) -> Result<()> {
        self.apply(Op::ChangeShape { page, index, change }).map(drop)
    }

    /// Add a link, or change the one at place `index` of the page's.
    pub fn set_link(&mut self, page: usize, index: Option<usize>, spec: LinkSpec) -> Result<()> {
        let op = match index {
            None => Op::AddLink { page, spec },
            Some(i) => Op::EditLink { page, annot: self.link(page, i)?, spec },
        };
        self.apply(op).map(drop)
    }
    pub fn link_spec(&mut self, page: usize, index: usize) -> Result<LinkSpec> {
        let r = self.link(page, index)?;
        links::spec_of(self.editor()?, page, r)
    }
    pub fn delete_link(&mut self, page: usize, index: usize) -> Result<()> {
        let r = self.link(page, index)?;
        self.apply(Op::DeleteLinks { items: vec![(page, r)] }).map(drop)
    }
    fn link(&mut self, page: usize, index: usize) -> Result<reader_ops::pdf::Ref> {
        links::list(self.editor()?, page)?.get(index).map(|l| l.annot).ok_or_else(|| no("the link is no longer there"))
    }

    /// Replace matches with other words: how many were, and why others weren't.
    pub fn replace(&mut self, hits: &[Match], with: &str) -> Result<(usize, Vec<String>)> {
        let mut pages: Vec<usize> = hits.iter().map(|h| h.page).collect();
        pages.dedup();
        let (mut rest, mut n, mut why) = (hits.to_vec(), 0, vec![]);
        self.as_one(|s| {
            for page in pages {
                s.replace_shaped(page, &mut rest, with, &mut n, &mut why)?;
            }
            if rest.is_empty() {
                return Ok(());
            }
            let doc = s.document().clone();
            let r = replace::replace(s.editor()?, &doc, &rest, with, &CancelToken::new());
            // Shown whatever happened: some may have been replaced before it went wrong.
            s.show()?;
            let r = r?;
            n += r.replaced;
            why.extend(r.refused.into_iter().map(|f| f.reason));
            Ok(())
        })?;
        Ok((n, why))
    }

    /// Replace those of `hits` that are in paragraphs of `page` set as a whole, and take them out of
    /// `hits`; the page's others are told where they are now.
    fn replace_shaped(&mut self, page: usize, hits: &mut Vec<Match>, with: &str, n: &mut usize, why: &mut Vec<String>) -> Result<()> {
        let t = self.document().text_page(page)?;
        let mut parts: Vec<TextPart> = self.parts(page, &[])?.text.into_iter().filter(|p| p.shaped).collect();
        if parts.is_empty() {
            return Ok(());
        }
        // From the foot of the page: a paragraph that grows moves only those below it.
        parts.sort_by(|a, b| b.rect[1].total_cmp(&a.rect[1]));
        let mut changed = false;
        for p in parts {
            let TextTarget::Block(lines) = &p.target else { continue };
            // The page's letters that are the paragraph's, in its order, and where each is in its text.
            let on = |l: &[f64; 4], i: &usize| { let b = t.chars[*i].quad.bbox(); let (x, y) = (f64::from(b.x0 + b.x1) / 2.0, f64::from(b.y0 + b.y1) / 2.0); x > l[0] - 0.5 && x < l[2] + 0.5 && y > l[1] && y < l[3] };
            let own: Vec<usize> = lines.iter().flat_map(|l| (0..t.chars.len()).filter(move |i| on(l, i))).filter(|i| !t.chars[*i].c.is_whitespace()).collect();
            let at: Vec<(usize, char)> = p.text.char_indices().filter(|c| !c.1.is_whitespace()).collect();
            if own.len() != at.len() || own.iter().zip(&at).any(|(i, a)| t.chars[*i].c != a.1) {
                continue;
            }
            let mut spans: Vec<std::ops::Range<usize>> = vec![];
            hits.retain(|h| {
                if h.page != page {
                    return true;
                }
                let of = |i: &usize| (h.start..h.end).contains(i);
                let (Some(a), Some(b)) = (own.iter().position(of), own.iter().rposition(of)) else { return true };
                spans.push(at[a].0..at[b].0 + at[b].1.len_utf8());
                false
            });
            if spans.is_empty() {
                continue;
            }
            spans.sort_by_key(|r| r.start);
            let mut words = p.text.clone();
            for r in spans.iter().rev() {
                words.replace_range(r.clone(), with);
            }
            match self.set_words(page, &p, &words) {
                Ok(_) => (*n, changed) = (*n + spans.len(), true),
                Err(e) => why.push(e.message),
            }
        }
        if changed {
            // The letters of the page are numbered anew.
            let now = self.document().text_page(page)?;
            for h in hits.iter_mut().filter(|h| h.page == page) {
                let said: Vec<char> = t.chars[h.start..h.end].iter().map(|c| c.c).collect();
                let old = t.chars[h.start].quad.bbox();
                let far = |i: &usize| { let b = now.chars[*i].quad.bbox(); (b.x0 - old.x0).hypot(b.y0 - old.y0) };
                let found = (0..(now.chars.len() + 1).saturating_sub(said.len())).filter(|i| now.chars[*i..i + said.len()].iter().map(|c| c.c).eq(said.iter().copied())).min_by(|a, b| far(a).total_cmp(&far(b)));
                if let Some(i) = found {
                    (h.start, h.end) = (i, i + said.len());
                    h.rects = now.range_rects(h.start..h.end).iter().map(|r| [r.x0, r.y0, r.x1, r.y1].map(f64::from)).collect();
                }
            }
        }
        Ok(())
    }
}

fn png(w: u32, h: u32, channels: u8, data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_depth(png::BitDepth::Eight);
    e.set_color(match channels {
        1 => png::ColorType::Grayscale,
        2 => png::ColorType::GrayscaleAlpha,
        3 => png::ColorType::Rgb,
        _ => png::ColorType::Rgba,
    });
    let bad = |e: png::EncodingError| Error::new(ErrorKind::Io, e.to_string());
    e.write_header().and_then(|mut w| w.write_image_data(data)).map_err(bad)?;
    Ok(out)
}
