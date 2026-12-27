//! Comments in a file of their own (XFDF, ISO 19444-1), to pass between copies of a document.

use crate::Session;
use reader_core::measure::AnnotStatus;
use reader_core::{Error, ErrorKind, Result};
use reader_ops::edit::annots::{self, LineEnding, Markup, PageAnnot, Shape};
use reader_ops::edit::{Op, PageGeom};
use std::fmt::Write;

type Pt = [f64; 2];

/// A reply's flags: it shows in the comment list, not as an icon over what it answers.
pub const REPLY: u32 = 2 | 4 | 8 | 16;

struct Map([f64; 6]);
impl Map {
    fn p(&self, q: Pt) -> Pt {
        let m = self.0;
        [m[0] * q[0] + m[2] * q[1] + m[4], m[1] * q[0] + m[3] * q[1] + m[5]]
    }
    fn r(&self, r: [f64; 4]) -> [f64; 4] {
        let (a, b) = (self.p([r[0], r[1]]), self.p([r[2], r[3]]));
        [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
    }
}

pub(crate) fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            // Not allowed in XML at all.
            c if c.is_control() && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}
fn nums(v: impl IntoIterator<Item = f64>, sep: &str) -> String {
    v.into_iter().map(|n| format!("{}", (n * 1000.0).round() / 1000.0)).collect::<Vec<_>>().join(sep)
}
fn points(v: &[Pt], m: &Map) -> String {
    v.iter().map(|p| nums(m.p(*p), ",")).collect::<Vec<_>>().join(";")
}
fn hex(c: [f64; 3]) -> String {
    let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}
fn unhex(s: &str) -> Option<[f64; 3]> {
    let v = u32::from_str_radix(s.strip_prefix('#')?, 16).ok()?;
    Some([v >> 16 & 255, v >> 8 & 255, v & 255].map(|c| c as f64 / 255.0))
}

fn element(page: usize, a: &PageAnnot, m: &Markup, id: &str, reply: Option<&str>, to: &Map) -> Option<String> {
    let (mut attrs, mut inner) = (String::new(), String::new());
    let quads = |r: &[[f64; 4]]| {
        let q = r.iter().flat_map(|r| [[r[0], r[1]], [r[2], r[1]], [r[0], r[3]], [r[2], r[3]]]).flat_map(|p| to.p(p));
        format!(" coords=\"{}\"", nums(q, ","))
    };
    let name = match &m.shape {
        Shape::Highlight(r) => (attrs += &quads(r), "highlight").1,
        Shape::Underline(r) => (attrs += &quads(r), "underline").1,
        Shape::StrikeOut(r) => (attrs += &quads(r), "strikeout").1,
        Shape::Squiggly(r) => (attrs += &quads(r), "squiggly").1,
        Shape::Note(_) => "text",
        Shape::Square(_) => "square",
        Shape::Circle(_) => "circle",
        Shape::Caret(_) => "caret",
        Shape::Arrow(s, e) | Shape::Line { from: s, to: e, .. } => {
            let (head, tail) = match &m.shape {
                Shape::Line { start_end, end_end, .. } => (*start_end, *end_end),
                _ => (LineEnding::None, LineEnding::OpenArrow),
            };
            let _ = write!(attrs, " start=\"{}\" end=\"{}\" head=\"{head:?}\" tail=\"{tail:?}\"", nums(to.p(*s), ","), nums(to.p(*e), ","));
            "line"
        }
        Shape::Polygon(p) => (inner = format!("<vertices>{}</vertices>", points(p, to)), "polygon").1,
        Shape::PolyLine(p) => (inner = format!("<vertices>{}</vertices>", points(p, to)), "polyline").1,
        Shape::Ink(s) => {
            inner = format!("<inklist>{}</inklist>", s.iter().map(|g| format!("<gesture>{}</gesture>", points(g, to))).collect::<String>());
            "ink"
        }
        Shape::PressureInk(s) => {
            let flat: Vec<Vec<Pt>> = s.iter().map(|g| g.iter().map(|p| [p[0], p[1]]).collect()).collect();
            inner = format!("<inklist>{}</inklist>", flat.iter().map(|g| format!("<gesture>{}</gesture>", points(g, to))).collect::<String>());
            "ink"
        }
        Shape::FreeText { size, align, .. } => {
            let [r, g, b] = m.color;
            let _ = write!(attrs, " justification=\"{}\"", ["left", "centered", "right"][align.unwrap_or(0).min(2) as usize]);
            inner = format!("<defaultappearance>{} rg /Helv {size} Tf</defaultappearance>", nums([r, g, b], " "));
            "freetext"
        }
    };
    // The shape's own rectangle: the annotation's also takes in half its line's width.
    let rect = match &m.shape {
        Shape::Square(r) | Shape::Circle(r) | Shape::Caret(r) | Shape::FreeText { rect: r, .. } => *r,
        _ => a.rect,
    };
    let mut out = format!("<{name} page=\"{page}\" rect=\"{}\" name=\"{id}\" color=\"{}\"{attrs}", nums(to.r(rect), ","), hex(m.color));
    let _ = write!(out, " width=\"{}\" opacity=\"{}\"", m.width, m.opacity);
    if let Some(c) = m.fill_color {
        let _ = write!(out, " interior-color=\"{}\"", hex(c));
    }
    if !m.dash.is_empty() {
        let _ = write!(out, " style=\"dash\" dashes=\"{}\"", nums(m.dash.iter().copied(), ","));
    }
    for (k, v) in [("title", &m.author), ("subject", &m.subject)] {
        if let Some(v) = v {
            let _ = write!(out, " {k}=\"{}\"", escape(v));
        }
    }
    if m.status != AnnotStatus::None {
        let _ = write!(out, " state=\"{}\" statemodel=\"Review\"", m.status.as_pdf_str());
    }
    if let Some(r) = reply {
        let _ = write!(out, " inreplyto=\"{r}\"");
    }
    let words = m.contents.as_ref().map_or(String::new(), |c| format!("<contents>{}</contents>", escape(c)));
    let _ = write!(out, ">{words}{inner}</{name}>");
    Some(out)
}

impl Session {
    fn map(&mut self, page: usize) -> Result<(Map, Map)> {
        let d = self.editor()?;
        let to = PageGeom::of(d, d.page(page)?).to_page();
        Ok((Map(to.as_coeffs()), Map(to.inverse().as_coeffs())))
    }

    /// Every comment as XFDF, and how many. Stamps and attached files aren't carried.
    pub fn comments_out(&mut self) -> Result<(String, usize)> {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n<annots>\n");
        let mut n = 0;
        for page in 0..self.document().page_count() {
            let list = annots::list(self.editor()?, page)?;
            if list.is_empty() {
                continue;
            }
            let (_, user) = self.map(page)?;
            let id = |i: usize| format!("p{page}-{i}");
            for (i, a) in list.iter().enumerate() {
                let Some(m) = &a.markup else { continue };
                let reply = m.in_reply_to.and_then(|r| list.iter().position(|b| b.annot == r)).map(id);
                if let Some(e) = element(page, a, m, &id(i), reply.as_deref(), &user) {
                    out.push_str(&e);
                    out.push('\n');
                    n += 1;
                }
            }
        }
        out.push_str("</annots>\n</xfdf>\n");
        Ok((out, n))
    }

    /// Add the comments of an XFDF file. Says how many went in, and how many had no page or were
    /// of a kind it doesn't know.
    pub fn comments_in(&mut self, xml: &str) -> Result<(usize, usize)> {
        let bad = |w: String| Error::new(ErrorKind::InvalidArgument, w);
        // Document type declarations are refused by the reader: no entities to expand.
        let doc = roxmltree::Document::parse(xml).map_err(|e| bad(format!("this isn't a comments file: {e}")))?;
        let annots_of = doc.descendants().find(|n| n.has_tag_name_local("annots")).ok_or_else(|| bad("this file holds no comments".into()))?;
        let pages = self.document().page_count();
        let (mut ops, mut skipped) = (vec![], 0);
        // Where each comment went, by its name in the file: its page, and its place among those
        // added there. A reply waits until what it answers has a place in the document.
        let mut names = std::collections::HashMap::new();
        let mut added = std::collections::HashMap::<usize, usize>::new();
        let mut replies: Vec<(usize, Markup, String, String)> = vec![];
        for n in annots_of.children().filter(|n| n.is_element()) {
            let page = n.attribute("page").and_then(|p| p.parse::<usize>().ok()).filter(|p| *p < pages);
            let markup = match page {
                Some(p) => read(&n, &self.map(p)?.0),
                None => None,
            };
            match (page, markup) {
                (Some(page), Some(markup)) => {
                    let name = n.attribute("name").unwrap_or("").to_string();
                    if let Some(to) = n.attribute("inreplyto") {
                        replies.push((page, markup, name, to.to_string()));
                        continue;
                    }
                    let at = added.entry(page).or_default();
                    names.insert(name, (page, *at));
                    *at += 1;
                    let (id, date) = annots::stamp();
                    ops.push(Op::AddMarkup { page, markup, id, date });
                }
                _ => skipped += 1,
            }
        }
        // A reply to a reply joins the same conversation.
        for _ in 0..replies.len() {
            let before = names.len();
            for (page, _, name, to) in &replies {
                if let Some(at) = names.get(to).copied().filter(|at: &(usize, usize)| at.0 == *page) {
                    names.entry(name.clone()).or_insert(at);
                }
            }
            if names.len() == before {
                break;
            }
        }
        if !replies.is_empty() && !ops.is_empty() {
            // Put in once to learn which objects they become, and again with their replies, so
            // that it is all one step to undo.
            let d = self.editor()?;
            d.apply_batch(ops.clone())?;
            let mut placed = std::collections::HashMap::new();
            for (page, k) in &added {
                let list = annots::list(d, *page)?;
                let new = &list[list.len().saturating_sub(*k)..];
                placed.extend(new.iter().enumerate().map(|(i, a)| ((*page, i), a.annot)));
            }
            d.undo_many(ops.len())?;
            d.forget_redo();
            for (page, mut markup, _, to) in replies {
                let Some(r) = names.get(&to).and_then(|at| placed.get(at)) else {
                    skipped += 1;
                    continue;
                };
                markup.in_reply_to = Some(*r);
                markup.flags = Some(REPLY);
                let (id, date) = annots::stamp();
                ops.push(Op::AddMarkup { page, markup, id, date });
            }
        } else {
            skipped += replies.len();
        }
        let n = ops.len();
        self.apply_all(ops)?;
        Ok((n, skipped))
    }
}

trait Local {
    fn has_tag_name_local(&self, name: &str) -> bool;
    fn child(&self, name: &str) -> Option<Self>
    where
        Self: Sized;
}
impl Local for roxmltree::Node<'_, '_> {
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
    fn child(&self, name: &str) -> Option<Self> {
        self.children().find(|c| c.has_tag_name_local(name))
    }
}

fn read(n: &roxmltree::Node<'_, '_>, to: &Map) -> Option<Markup> {
    let all = |s: &str| s.split([',', ';', ' ']).filter(|p| !p.trim().is_empty()).map(|p| p.trim().parse::<f64>().ok().filter(|v| v.is_finite())).collect::<Option<Vec<f64>>>();
    let list = |s: &str| all(s).map(|v| v.chunks_exact(2).map(|p| to.p([p[0], p[1]])).collect::<Vec<Pt>>());
    let point = |k: &str| list(n.attribute(k)?)?.first().copied();
    let rect = all(n.attribute("rect")?).filter(|r| r.len() == 4).map(|r| to.r([r[0], r[1], r[2], r[3]]))?;
    let quads = || {
        let v = list(n.attribute("coords")?)?;
        let boxes: Vec<[f64; 4]> = v.chunks_exact(4).map(|q| q.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])).collect();
        Some(boxes).filter(|b| !b.is_empty())
    };
    let ending = |k: &str| n.attribute(k).and_then(LineEnding::parse).unwrap_or_default();
    let vertices = || list(n.child("vertices")?.text()?).filter(|v| v.len() > 1);
    let num = |k: &str| n.attribute(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
    let mut color = n.attribute("color").and_then(unhex).unwrap_or([0.0; 3]);
    let shape = match n.tag_name().name() {
        "highlight" => Shape::Highlight(quads()?),
        "underline" => Shape::Underline(quads()?),
        "strikeout" => Shape::StrikeOut(quads()?),
        "squiggly" => Shape::Squiggly(quads()?),
        "text" => Shape::Note([rect[0], rect[1]]),
        "square" => Shape::Square(rect),
        "circle" => Shape::Circle(rect),
        "caret" => Shape::Caret(rect),
        "line" => Shape::Line { from: point("start")?, to: point("end")?, start_end: ending("head"), end_end: ending("tail") },
        "polygon" => Shape::Polygon(vertices()?),
        "polyline" => Shape::PolyLine(vertices()?),
        "ink" => Shape::Ink(n.child("inklist")?.children().filter(|g| g.has_tag_name_local("gesture")).map(|g| list(g.text()?)).collect::<Option<Vec<_>>>()?),
        "freetext" => {
            let look = n.child("defaultappearance").and_then(|d| d.text()).unwrap_or("");
            let words: Vec<&str> = look.split_whitespace().collect();
            let before = |op: &str, back: usize| words.iter().position(|w| *w == op).and_then(|i| words.get(i.checked_sub(back)?)?.parse::<f64>().ok());
            if let (Some(r), Some(g), Some(b)) = (before("rg", 3), before("rg", 2), before("rg", 1)) {
                color = [r, g, b];
            }
            let align = n.attribute("justification").and_then(|j| ["left", "centered", "right"].iter().position(|k| *k == j)).map(|a| a as u8);
            Shape::FreeText { rect, size: before("Tf", 1).filter(|s| (1.0..=500.0).contains(s)).unwrap_or(12.0), align, border_color: None, fill_color: None, font: None, fit: false }
        }
        _ => return None,
    };
    let text = |k: &str| n.attribute(k).filter(|t| !t.is_empty()).map(str::to_owned);
    Some(Markup {
        shape,
        color,
        width: num("width").unwrap_or(1.0).clamp(0.0, 100.0),
        opacity: num("opacity").unwrap_or(1.0).clamp(0.0, 1.0),
        fill_color: n.attribute("interior-color").and_then(unhex),
        dash: n.attribute("dashes").and_then(all).unwrap_or_default(),
        author: text("title"),
        subject: text("subject"),
        status: n.attribute("state").and_then(AnnotStatus::parse).unwrap_or_default(),
        contents: n.child("contents").and_then(|c| c.text()).map(str::to_owned),
        ..Default::default()
    })
}
