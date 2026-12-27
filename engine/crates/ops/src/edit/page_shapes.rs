//! AxPDF: the shapes (painted paths) a page draws: finding, moving, resizing, recolouring,
//! reordering and removing them. Only the page's own content is read; a shape inside a form
//! XObject, or one whose path also clips what follows, is left alone.

use super::content::{Operation, encode, parse_complete};
use super::redact_paths::PathBuild;
use super::{EditDoc, PageGeom};
use crate::pdf::Obj;
use crate::util::invalid;
use kurbo::Affine;
use reader_core::Result;
use std::ops::RangeInclusive;

/// The most shapes listed: a map can draw a million, and no one picks among those.
const MOST: usize = 20_000;

#[derive(Clone, Debug, PartialEq)]
pub struct PageShape {
    /// Its place among the page's painted paths, in drawing order.
    pub index: usize,
    /// Page space, its line's width not counted.
    pub rect: [f64; 4],
    /// Whether it's filled and stroked, with the colours where they're plain ones.
    pub fill: Option<Option<[f64; 3]>>,
    pub stroke: Option<Option<[f64; 3]>>,
    /// Why it can't be changed, if it can't.
    pub fixed: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ShapeChange {
    /// Move or resize it to fill this page-space box.
    To([f64; 4]),
    /// Another colour for its inside and its line, where it has them.
    Color { fill: Option<[f64; 3]>, stroke: Option<[f64; 3]> },
    /// Drawn after everything else on the page, or before it.
    Front,
    Back,
    Remove,
}

#[derive(Clone)]
struct State {
    ctm: Affine,
    /// The operators that set the colours, line and graphics state in force.
    set: Vec<Operation>,
    /// Bounding box of the clips in force (page space).
    clip: Option<[f64; 4]>,
    fill: Option<[f64; 3]>,
    stroke: Option<[f64; 3]>,
}

struct Found {
    info: PageShape,
    span: RangeInclusive<usize>,
    state: State,
}

struct Walk {
    ops: Vec<Operation>,
    found: Vec<Found>,
    /// `q`s never closed.
    open: usize,
    to_page: Affine,
}

/// What an operator sets: a later one of the same kind takes its place.
fn kind(op: &str) -> Option<u8> {
    Some(match op {
        "g" | "rg" | "k" | "cs" => 1,
        "sc" | "scn" => 2,
        "G" | "RG" | "K" | "CS" => 3,
        "SC" | "SCN" => 4,
        "w" => 5,
        "J" => 6,
        "j" => 7,
        "M" => 8,
        "d" => 9,
        "ri" => 10,
        "i" => 11,
        "gs" => 12,
        _ => return None,
    })
}

fn rgb(o: &Operation) -> Option<[f64; 3]> {
    let v: Vec<f64> = o.operands.iter().filter_map(|x| x.as_f64()).collect();
    match (o.operator.as_str(), v.as_slice()) {
        ("g" | "G", [g]) => Some([*g; 3]),
        ("rg" | "RG", [r, g, b]) => Some([*r, *g, *b]),
        ("k" | "K", [c, m, y, k]) => Some([c, m, y].map(|v| (1.0 - v) * (1.0 - k))),
        _ => None,
    }
}

fn within(outer: [f64; 4], r: [f64; 4]) -> bool {
    r[0] >= outer[0] - 0.5 && r[1] >= outer[1] - 0.5 && r[2] <= outer[2] + 0.5 && r[3] <= outer[3] + 0.5
}

fn walk(d: &EditDoc, page: usize) -> Result<Walk> {
    let pid = d.page(page)?;
    let g = PageGeom::of(d, pid);
    let pd = d.get_dict(pid).ok_or_else(|| invalid("page object missing"))?;
    let parts: Vec<Obj> = match pd.get(b"Contents").map(|c| d.resolve(c)) {
        Some(Obj::Array(a)) => a,
        Some(s @ Obj::Stream(_)) => vec![s],
        _ => vec![],
    };
    let mut content = Vec::new();
    for part in parts {
        if let Obj::Stream(s) = d.resolve(&part) {
            content.extend(d.stream_decoded(&s).ok_or_else(|| invalid("a content stream of the page doesn't decode"))?);
            content.push(b'\n');
        }
    }
    let (ops, complete) = parse_complete(&content);
    let to_page = g.to_page();
    let mut s = State { ctm: Affine::IDENTITY, set: vec![], clip: None, fill: Some([0.0; 3]), stroke: Some([0.0; 3]) };
    let (mut stack, mut path, mut start) = (vec![], PathBuild::default(), 0);
    let mut found = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        let name = op.operator.as_str();
        match name {
            "q" => stack.push(s.clone()),
            "Q" => s = stack.pop().unwrap_or(s),
            "cm" => {
                let v: Vec<f64> = op.operands.iter().filter_map(|x| x.as_f64()).collect();
                if let [a, b, c, d, e, f] = v[..] {
                    s.ctm *= Affine::new([a, b, c, d, e, f]);
                }
            }
            "m" | "l" | "c" | "v" | "y" | "h" | "re" | "W" | "W*" => {
                if path.is_empty() {
                    start = i;
                }
                path.push(op.clone());
            }
            "f" | "F" | "f*" | "S" | "s" | "B" | "B*" | "b" | "b*" | "n" => {
                let bounds = path.bbox(to_page * s.ctm).map(|r| [r.x0, r.y0, r.x1, r.y1]);
                let clips = path.clips();
                if name != "n"
                    && found.len() < MOST
                    && let Some(rect) = bounds.filter(|r| r.iter().all(|v| v.is_finite()))
                {
                    let fixed = if !complete {
                        Some("Its page's content doesn't read cleanly, so it can't be changed.")
                    } else if clips {
                        Some("It also cuts out what's drawn after it, so it can't be changed.")
                    } else {
                        None
                    };
                    let filled = !matches!(name, "S" | "s");
                    let lined = matches!(name, "S" | "s" | "B" | "B*" | "b" | "b*");
                    let info = PageShape { index: found.len(), rect, fill: filled.then_some(s.fill), stroke: lined.then_some(s.stroke), fixed: fixed.map(str::to_string) };
                    found.push(Found { info, span: start..=i, state: s.clone() });
                }
                if clips && let Some(b) = bounds {
                    s.clip = Some(s.clip.map_or(b, |c| [c[0].max(b[0]), c[1].max(b[1]), c[2].min(b[2]), c[3].min(b[3])]));
                }
                path = PathBuild::default();
            }
            _ => if let Some(k) = kind(name) {
                match k {
                    1 | 2 => s.fill = rgb(op),
                    3 | 4 => s.stroke = rgb(op),
                    _ => {}
                }
                // A colour space undoes the colour set in the one before.
                s.set.retain(|o| {
                    let had = kind(&o.operator);
                    !(had == Some(k) && (k != 12 || o == op) || had == Some(k + 1) && matches!(k, 1 | 3))
                });
                s.set.push(op.clone());
            },
        }
    }
    Ok(Walk { ops, found, open: stack.len(), to_page })
}

/// The shapes page `page` draws, in drawing order.
pub fn list(d: &EditDoc, page: usize) -> Result<Vec<PageShape>> {
    Ok(walk(d, page)?.found.into_iter().map(|f| f.info).collect())
}

fn cm(m: Affine) -> Operation {
    Operation::new("cm", m.as_coeffs().iter().map(|v| Obj::from((v * 1e6).round() / 1e6)).collect())
}
fn op(name: &str) -> Operation {
    Operation::new(name, vec![])
}
fn color(name: &str, c: [f64; 3]) -> Operation {
    Operation::new(name, c.iter().map(|v| Obj::from((v.clamp(0.0, 1.0) * 1e4).round() / 1e4)).collect())
}

/// Change shape `index` of [`list`] on page `page`.
pub fn change(d: &mut EditDoc, page: usize, index: usize, how: &ShapeChange) -> Result<()> {
    let Walk { mut ops, found, open, to_page } = walk(d, page)?;
    let f = found.into_iter().nth(index).ok_or_else(|| invalid("the shape is no longer there"))?;
    if let Some(why) = f.info.fixed {
        return Err(invalid(why));
    }
    let (a, b) = (*f.span.start(), *f.span.end());
    let hidden = |r: [f64; 4]| f.state.clip.is_some_and(|c| !within(c, r));
    let own: Vec<Operation> = ops[a..=b].to_vec();
    // Colours and the like set while the path was being built go on for what follows it.
    let after: Vec<Operation> = own.iter().filter(|o| kind(&o.operator).is_some()).cloned().collect();
    let close = |ops: &mut Vec<Operation>| drop(ops.splice(b + 1..b + 1, std::iter::once(op("Q")).chain(after.iter().cloned()).collect::<Vec<_>>()));
    match how {
        ShapeChange::Remove => drop(ops.splice(a..=b, after.iter().cloned().collect::<Vec<_>>())),
        ShapeChange::Color { fill, stroke } => {
            close(&mut ops);
            let set: Vec<_> = fill.map(|c| color("rg", c)).into_iter().chain(stroke.map(|c| color("RG", c))).collect();
            // After any colour set in the middle of the path, which would undo it.
            let at = if after.is_empty() { a } else { b };
            ops.splice(at..at, set);
            ops.insert(a, op("q"));
        }
        ShapeChange::To(r) => {
            let old = f.info.rect;
            if !r.iter().all(|v| v.is_finite()) || r[2] < r[0] || r[3] < r[1] {
                return Err(invalid("a shape needs some size"));
            }
            if hidden(*r) && !hidden(old) {
                return Err(invalid("something around the shape would cut it off there"));
            }
            // A straight line has no width, or no height, to scale.
            let scale = |new: f64, old: f64| if old < 1e-6 || new < 1e-6 { 1.0 } else { new / old };
            let by = Affine::translate((r[0], r[1])) * Affine::scale_non_uniform(scale(r[2] - r[0], old[2] - old[0]), scale(r[3] - r[1], old[3] - old[1])) * Affine::translate((-old[0], -old[1]));
            let base = to_page * f.state.ctm;
            if base.determinant().abs() < 1e-12 {
                return Err(invalid("the shape is drawn with no size"));
            }
            close(&mut ops);
            ops.splice(a..a, [op("q"), cm(base.inverse() * by * base)]);
        }
        ShapeChange::Front | ShapeChange::Back => {
            if hidden(f.info.rect) {
                return Err(invalid("part of the shape is cut off where it is, so its order can't be changed"));
            }
            let mut piece = vec![op("q"), cm(f.state.ctm)];
            piece.extend(f.state.set);
            piece.extend(own);
            piece.push(op("Q"));
            ops.splice(a..=b, after.iter().cloned().collect::<Vec<_>>());
            if matches!(how, ShapeChange::Back) {
                ops.splice(0..0, piece);
            } else {
                ops.insert(0, op("q"));
                ops.extend((0..=open).map(|_| op("Q")));
                ops.extend(piece);
            }
        }
    }
    let pid = d.page(page)?;
    let mut pd = d.get_dict(pid).ok_or_else(|| invalid("page object missing"))?;
    let cid = super::stamp::new_stream(d, &encode(&ops));
    pd.set("Contents", cid);
    d.set(pid, Obj::Dict(pd));
    Ok(())
}
