//! Keeps highlights, underlines and links on the words they mark while those are changed.

use crate::Session;
use reader_core::Result;
use reader_ops::edit::annots::{self, Markup, Shape};
use reader_ops::edit::links;
use reader_ops::edit::Op;
use reader_ops::pdf::Ref;

type Rect = [f64; 4];

/// The marks on a piece of text, by the letters of it each covers.
pub(crate) struct Marks {
    letters: Vec<char>,
    start: Rect,
    on: Vec<On>,
}

struct On {
    annot: Ref,
    markup: Option<Markup>,
    /// The first letter and the last.
    span: (usize, usize),
    /// How far it reaches past its letters: left, top, right, bottom.
    pad: Rect,
}

fn letters_of(t: &str) -> Vec<char> {
    t.chars().filter(|c| !c.is_whitespace() && *c != '\u{AD}').collect()
}

fn quads(m: &Markup) -> Option<&Vec<Rect>> {
    match &m.shape {
        Shape::Highlight(q) | Shape::Underline(q) | Shape::StrikeOut(q) => Some(q),
        _ => None,
    }
}

impl Session {
    /// Where the letters of `text` are on the page: of the places it's written, the one that
    /// starts nearest `near`.
    fn letters_at(&self, page: usize, text: &[char], near: [f64; 2]) -> Result<Option<Vec<Rect>>> {
        let t = self.document().text_page(page)?;
        let all: Vec<(char, Rect)> = t.chars.iter().filter(|c| !c.c.is_whitespace() && c.c != '\u{AD}').map(|c| {
            let b = c.quad.bbox();
            (c.c, [b.x0, b.y0, b.x1, b.y1].map(f64::from))
        }).collect();
        if text.is_empty() {
            return Ok(None);
        }
        let far = |r: &Rect| (r[0] - near[0]).hypot(r[1] - near[1]);
        Ok(all.windows(text.len()).filter(|w| w.iter().zip(text).all(|(a, b)| a.0 == *b)).min_by(|a, b| far(&a[0].1).total_cmp(&far(&b[0].1))).map(|w| w.iter().map(|c| c.1).collect()))
    }

    /// The marks on `text`, which is at `rect`; none if there are none, or none that can be told.
    pub(crate) fn marks_on(&mut self, page: usize, text: &str, rect: Rect) -> Result<Option<Marks>> {
        let mut found: Vec<(Ref, Option<Markup>, Vec<Rect>)> = annots::list(self.editor()?, page)?.into_iter().filter_map(|a| {
            let m = a.markup?;
            let q = quads(&m)?.clone();
            Some((a.annot, Some(m), q))
        }).collect();
        found.extend(links::list(self.editor()?, page)?.into_iter().map(|l| (l.annot, None, vec![l.rect])));
        if found.is_empty() {
            return Ok(None);
        }
        let letters = letters_of(text);
        let Some(at) = self.letters_at(page, &letters, [rect[0], rect[1]])? else { return Ok(None) };
        let on = found.into_iter().filter_map(|(annot, markup, quads)| {
            let mut hit = vec![];
            for q in &quads {
                let own: Vec<usize> = (0..at.len()).filter(|&i| {
                    let (r, mid) = (at[i], (at[i][1] + at[i][3]) / 2.0);
                    mid > q[1] && mid < q[3] && r[2].min(q[2]) - r[0].max(q[0]) > 0.5 * (r[2] - r[0])
                }).collect();
                let (a, b) = (at[*own.first()?], at[*own.last()?]);
                let em = a[3] - a[1];
                // One that also marks what's beside this text stays with that.
                if a[0] - q[0] > em || q[2] - b[2] > em {
                    return None;
                }
                hit.push((own, *q));
            }
            let (first, last) = (hit.first()?, hit.last()?);
            let span = (first.0[0], *last.0.last()?);
            let (a, b) = (at[span.0], at[span.1]);
            Some(On { annot, markup, span, pad: [first.1[0] - a[0], first.1[1] - a[1], last.1[2] - b[2], first.1[3] - a[3]] })
        }).collect::<Vec<_>>();
        Ok((!on.is_empty()).then_some(Marks { letters, start: at[0], on }))
    }

    /// The text now reads `text`: put its marks where their letters went. One whose letters are
    /// all gone goes too.
    pub(crate) fn keep_marks(&mut self, page: usize, marks: Option<Marks>, text: &str) -> Result<()> {
        let Some(marks) = marks else { return Ok(()) };
        let (old, new) = (&marks.letters, letters_of(text));
        let Some(at) = self.letters_at(page, &new, [marks.start[0], marks.start[1]])? else { return Ok(()) };
        let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
        let (old_end, new_end) = (old.len() - tail, new.len() - tail);
        for m in marks.on {
            let from = if m.span.0 < head { m.span.0 } else if m.span.0 >= old_end { m.span.0 - old_end + new_end } else { head };
            // One past the last.
            let to = if m.span.1 < head { m.span.1 + 1 } else if m.span.1 >= old_end { m.span.1 - old_end + new_end + 1 } else { new_end };
            if from >= to {
                self.apply(if m.markup.is_some() { Op::DeleteAnnots { items: vec![(page, m.annot)] } } else { Op::DeleteLinks { items: vec![(page, m.annot)] } })?;
                continue;
            }
            // A piece for each line.
            let mut lines: Vec<Rect> = vec![];
            for r in &at[from..to] {
                match lines.last_mut() {
                    Some(l) if r[1] < (l[1] + l[3]) / 2.0 && r[3] > (l[1] + l[3]) / 2.0 => *l = [l[0].min(r[0]), l[1].min(r[1]), l[2].max(r[2]), l[3].max(r[3])],
                    _ => lines.push(*r),
                }
            }
            let n = lines.len();
            for (i, l) in lines.iter_mut().enumerate() {
                l[1] += m.pad[1];
                l[3] += m.pad[3];
                l[0] += if i == 0 { m.pad[0] } else { 0.0 };
                l[2] += if i + 1 == n { m.pad[2] } else { 0.0 };
            }
            match m.markup {
                Some(k) => {
                    let shape = match &k.shape {
                        Shape::Underline(_) => Shape::Underline(lines),
                        Shape::StrikeOut(_) => Shape::StrikeOut(lines),
                        _ => Shape::Highlight(lines),
                    };
                    self.apply(Op::EditMarkup { page, annot: m.annot, markup: Markup { shape, ..k }, date: annots::stamp().1 })?;
                }
                None => {
                    let rect = lines.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, l| [a[0].min(l[0]), a[1].min(l[1]), a[2].max(l[2]), a[3].max(l[3])]);
                    let spec = links::spec_of(self.editor()?, page, m.annot)?;
                    self.apply(Op::EditLink { page, annot: m.annot, spec: links::LinkSpec { rect, ..spec } })?;
                }
            }
        }
        Ok(())
    }
}
