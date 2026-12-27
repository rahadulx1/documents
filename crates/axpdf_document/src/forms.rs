//! Forms: filling them in, with the calculations and checks they carry; their data in and out;
//! and finding where fields belong on a form that is only drawn.

use crate::Session;
use reader_core::{Error, ErrorKind, Result};
use reader_ops::edit::certificate;
use reader_ops::edit::form_author::{ChoiceOption, FieldKindSpec, FieldSpec, WidgetLook};
use reader_ops::edit::forms::{self, FormField, Kind, Value};
use reader_ops::edit::{Op, page_shapes};
use std::fmt::Write;

fn no(why: impl Into<String>) -> Error {
    Error::new(ErrorKind::Unsupported, why.into())
}

/// What filling a field did.
#[derive(Default)]
pub struct Filled {
    /// Fields a calculation changed as well.
    pub also: Vec<String>,
    /// What the person should know, if anything.
    pub note: Option<String>,
}

/// A value as text, as data files hold it.
pub fn text_of(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        Value::On(s) => s.clone().unwrap_or_else(|| "Off".into()),
        Value::Choice(v) => v.join(","),
    }
}

/// `text` as a value field `f` takes; `None` if it doesn't take that.
pub fn value_for(f: &FormField, text: &str) -> Option<Value> {
    Some(match &f.kind {
        Kind::Text { .. } => Value::Text(text.to_string()),
        Kind::Check | Kind::Radio => {
            let states: Vec<&String> = f.widgets.iter().filter_map(|w| w.on.as_ref()).collect();
            if text.is_empty() || text.eq_ignore_ascii_case("off") {
                Value::On(None)
            } else if let Some(s) = states.iter().find(|s| **s == text) {
                Value::On(Some(s.to_string()))
            } else if f.kind == Kind::Check && matches!(text.to_lowercase().as_str(), "yes" | "on" | "true" | "1" | "x") {
                Value::On(states.first().map(|s| s.to_string()))
            } else {
                return None;
            }
        }
        Kind::Combo { editable } => match f.options.iter().find(|o| o.0 == text || o.1 == text) {
            Some(o) => Value::Choice(vec![o.0.clone()]),
            None if text.is_empty() => Value::Choice(vec![]),
            None if *editable => Value::Text(text.to_string()),
            None => return None,
        },
        Kind::List { multi } => {
            if let Some(o) = f.options.iter().find(|o| o.0 == text || o.1 == text) {
                return Some(Value::Choice(vec![o.0.clone()]));
            }
            let picked: Option<Vec<String>> = text.split(',').filter(|s| !s.is_empty()).map(|s| f.options.iter().find(|o| o.0 == s || o.1 == s).map(|o| o.0.clone())).collect();
            Value::Choice(picked.filter(|p| *multi || p.len() < 2)?)
        }
        _ => return None,
    })
}

impl Session {
    pub fn fields(&mut self) -> Result<Vec<FormField>> {
        let ed = self.editor()?;
        let mut fields = certificate::fields_with_signatures(ed);
        // Those of deleted pages stay in the document until it is saved, for undo. They are no
        // longer part of the form.
        if !ed.picks().iter().enumerate().all(|(i, p)| (p.source, p.page) == (0, i)) || ed.picks().len() != ed.source(0).page_refs().len() {
            fields.retain(|f| f.widgets.iter().any(|w| w.page.is_some()));
        }
        Ok(fields)
    }

    /// Fill fields in, running the form's own calculations and checks where it has any. A value a
    /// check refuses changes nothing.
    pub fn fill(&mut self, values: &[(String, Value)]) -> Result<Filled> {
        let ed = self.editor()?;
        let mut note = None;
        if reader_js::has_scripts(ed) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            let before = ed.history().len();
            match reader_js::fill(ed, values, &reader_js::FillOptions { now_ms: now, seed: now as u64 }) {
                Ok(r) => {
                    let made = self.editor()?.history().len().saturating_sub(before);
                    self.shown_or_undone(made)?;
                    return Ok(Filled { also: r.calculated.into_iter().map(|f| f.field).collect(), note: None });
                }
                Err(e) if e.code == "validation_failed" => return Err(no(e.message)),
                Err(e) if e.code == "invalid_argument" => return Err(no(e.message)),
                // Better filled without them than not at all.
                Err(_) => note = Some("This form's own calculations and checks couldn't run, so check its totals yourself.".to_string()),
            }
        }
        let all = forms::fields(self.editor()?);
        let mut to = vec![];
        for (name, v) in values {
            let f = all.iter().find(|f| f.name == *name).ok_or_else(|| no(format!("there is no field called {name}")))?;
            if f.read_only {
                return Err(no(format!("{name} can't be filled in")));
            }
            to.push((f.field, v.clone()));
        }
        self.apply(Op::SetFields { values: to })?;
        Ok(Filled { also: vec![], note })
    }

    /// Every field back to what it started as.
    pub fn reset_form(&mut self) -> Result<()> {
        let values = self.fields()?.into_iter().filter(|f| f.kind.is_fillable() && !f.read_only).map(|f| {
            let empty = match f.kind {
                Kind::Check | Kind::Radio => Value::On(None),
                Kind::Combo { .. } | Kind::List { .. } => Value::Choice(vec![]),
                _ => Value::Text(String::new()),
            };
            (f.field, f.default.unwrap_or(empty))
        }).collect::<Vec<_>>();
        if values.is_empty() {
            return Err(no("this document has no fields to clear"));
        }
        self.apply(Op::SetFields { values }).map(drop)
    }

    /// The form's data as a spreadsheet's CSV: a row of names, a row of values. Passwords are left
    /// out.
    pub fn form_csv(&mut self) -> Result<String> {
        let f = self.data_fields()?;
        let row = |v: Vec<String>| v.iter().map(|s| cell(s)).collect::<Vec<_>>().join(",");
        Ok(format!("{}\r\n{}\r\n", row(f.iter().map(|f| f.name.clone()).collect()), row(f.iter().map(|f| text_of(&f.value)).collect())))
    }

    /// The form's data as XFDF, which other PDF programs read.
    pub fn form_xfdf(&mut self) -> Result<String> {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n<fields>\n");
        for f in self.data_fields()? {
            let _ = write!(out, "<field name=\"{}\">", crate::xfdf::escape(&f.name));
            let values = match &f.value {
                Value::Choice(v) => v.clone(),
                v => vec![text_of(v)],
            };
            for v in values {
                let _ = write!(out, "<value>{}</value>", crate::xfdf::escape(&v));
            }
            out.push_str("</field>\n");
        }
        out.push_str("</fields>\n</xfdf>\n");
        Ok(out)
    }

    fn data_fields(&mut self) -> Result<Vec<FormField>> {
        let f: Vec<FormField> = self.fields()?.into_iter().filter(|f| f.kind.is_fillable() && !matches!(f.kind, Kind::Text { password: true, .. })).collect();
        if f.is_empty() { Err(no("this document has no fields")) } else { Ok(f) }
    }

    /// Fill the form from a CSV or XFDF file's text: how many fields were, and the names of those
    /// that couldn't be.
    pub fn read_form_data(&mut self, data: &str) -> Result<(usize, Vec<String>)> {
        let data = data.trim_start_matches('\u{FEFF}');
        let pairs = if data.trim_start().starts_with('<') { from_xfdf(data)? } else { from_csv(data)? };
        let all = self.fields()?;
        let (mut values, mut missed) = (vec![], vec![]);
        for (name, text) in pairs {
            match all.iter().find(|f| f.name == name).filter(|f| !f.read_only).and_then(|f| value_for(f, &text)) {
                Some(v) => values.push((name, v)),
                None => missed.push(name),
            }
        }
        if values.is_empty() {
            return Err(no("none of its fields are in this document"));
        }
        if self.fill(&values).is_ok() {
            return Ok((values.len(), missed));
        }
        // One is refused: the rest still go in.
        let mut n = 0;
        self.as_one(|s| {
            for v in values {
                let name = v.0.clone();
                if s.fill(&[v]).is_ok() { n += 1 } else { missed.push(name) }
            }
            Ok(())
        })?;
        if n == 0 { Err(no("the form refused every value")) } else { Ok((n, missed)) }
    }

    /// Where a form that is only drawn has room to write: boxes, lines and rows of underscores as
    /// text fields, small squares as check boxes, each named by the words beside it.
    pub fn find_fields(&mut self, page: usize) -> Result<Vec<FieldSpec>> {
        let size = self.document().page_size(page)?;
        let shapes = page_shapes::list(self.editor()?, page)?;
        let text = self.document().text_page(page)?;
        let chars: Vec<(char, [f64; 4])> = text.chars.iter().map(|c| { let b = c.quad.bbox(); (c.c, [b.x0, b.y0, b.x1, b.y1].map(f64::from)) }).collect();
        let fields = self.fields()?;
        let mut names: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
        let taken: Vec<[f64; 4]> = fields.iter().flat_map(|f| &f.widgets).filter(|w| w.page == Some(page)).map(|w| w.rect).collect();
        let ink: Vec<&(char, [f64; 4])> = chars.iter().filter(|c| !c.0.is_whitespace() && c.0 != '_').collect();
        let words_in = |r: &[f64; 4]| ink.iter().any(|c| overlap(&c.1, r) > 0.3);

        let mut boxes: Vec<([f64; 4], bool)> = vec![];
        for s in &shapes {
            let r = s.rect;
            let (w, h) = (r[2] - r[0], r[3] - r[1]);
            // A filled dark box is decoration; a line may be a thin filled box.
            let hollow = s.stroke.is_some() || s.fill.is_some_and(|f| f.is_some_and(|c| c.iter().all(|v| *v > 0.85)));
            if (5.0..=18.0).contains(&w) && (w - h).abs() < 2.0 && hollow {
                if !words_in(&r) {
                    boxes.push((r, true));
                }
            } else if h < 2.5 && w > 36.0 && w < size.w as f64 * 0.9 {
                // Room to write above the line, as high as is free up to a usual line's height.
                let mut top = r[1] - 18.0;
                for c in ink.iter().filter(|c| c.1[0] < r[2] && c.1[2] > r[0] && c.1[1] < r[1] - 2.0) {
                    top = top.max(c.1[3] + 1.0);
                }
                if r[1] - top >= 9.0 {
                    boxes.push(([r[0], top.max(0.0), r[2], r[1]], false));
                }
            } else if (9.0..=200.0).contains(&h) && w > 30.0 && w < size.w as f64 * 0.95 && hollow && !words_in(&r) {
                boxes.push(([r[0] + 1.0, r[1] + 1.0, r[2] - 1.0, r[3] - 1.0], false));
            }
        }
        // Rows of underscores.
        let mut run: Option<([f64; 4], usize)> = None;
        for c in chars.iter().chain([&(' ', [0.0; 4])]) {
            match &mut run {
                Some((r, n)) if c.0 == '_' && c.1[0] - r[2] < 3.0 && c.1[0] > r[0] && (c.1[3] - r[3]).abs() < 2.0 => {
                    r[2] = c.1[2];
                    *n += 1;
                }
                _ => {
                    if let Some((r, n)) = run.take() && n >= 4 {
                        boxes.push(([r[0], r[3] - 15.0, r[2], r[3]], false));
                    }
                    run = (c.0 == '_').then_some((c.1, 1));
                }
            }
        }
        // Of two in the same place, the smaller; none where there's a field.
        boxes.sort_by(|a, b| area(&a.0).total_cmp(&area(&b.0)));
        let mut kept: Vec<([f64; 4], bool)> = vec![];
        for b in boxes {
            if !kept.iter().any(|k| overlap(&k.0, &b.0) > 0.3) && !taken.iter().any(|t| overlap(t, &b.0) > 0.3 || overlap(&b.0, t) > 0.3) {
                kept.push(b);
            }
        }
        kept.sort_by(|a, b| (a.0[3] / 6.0).round().total_cmp(&(b.0[3] / 6.0).round()).then(a.0[0].total_cmp(&b.0[0])));

        let mut out = vec![];
        for (r, check) in kept {
            let label = label_of(&chars, &r, check);
            let base = label.clone().unwrap_or_else(|| if check { "Check box".into() } else { "Text".into() }).replace('.', " ");
            let name = free_name(&base, &names);
            names.push(name.clone());
            let kind = if check {
                FieldKindSpec::Check { on_state: "Yes".into(), checked: false, style: Default::default() }
            } else {
                FieldKindSpec::Text { multiline: r[3] - r[1] > 36.0, password: false, comb: false, max_len: None, default: None }
            };
            let look = WidgetLook { border_color: None, background: None, border_width: 0.0, font_size: if check { 0.0 } else { (r[3] - r[1] - 4.0).clamp(7.0, 11.0) }, ..Default::default() };
            out.push(FieldSpec { name, label, page, rect: r, kind, read_only: false, required: false, hidden: false, no_export: false, look });
        }
        Ok(out)
    }
}

/// `base`, with a number after it if a field has that name.
pub fn free_name(base: &str, names: &[String]) -> String {
    let free = |n: &str| !names.iter().any(|m| m == n);
    if free(base) { base.to_string() } else { (2..).map(|i| format!("{base} {i}")).find(|n| free(n)).expect("numbers don't end") }
}

/// Choices from a list a person typed, one on each line; `shown = value` gives them apart.
pub fn choices(text: &str) -> Vec<ChoiceOption> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| match l.split_once(" = ") {
        Some((shown, value)) => ChoiceOption { export: value.trim().into(), display: Some(shown.trim().into()) },
        None => ChoiceOption { export: l.into(), display: None },
    }).collect()
}

fn area(r: &[f64; 4]) -> f64 {
    (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0)
}
/// How much of `a` is in `b`.
fn overlap(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    area(&[a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]) / area(a).max(1e-6)
}

/// The words that say what box `r` is for: before it on its line (after it, for a check box),
/// else just above.
fn label_of(chars: &[(char, [f64; 4])], r: &[f64; 4], check: bool) -> Option<String> {
    let mid = |c: &[f64; 4]| (c[1] + c[3]) / 2.0;
    let near = |c: &&(char, [f64; 4])| mid(&c.1) > r[1] - 2.0 && mid(&c.1) < r[3] + 3.0;
    let tidy = |s: String| {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        let s = s.trim_matches(|c: char| !c.is_alphanumeric() && c != ')' && c != '(').to_string();
        (!s.is_empty()).then(|| s.chars().take(60).collect::<String>().trim().to_string())
    };
    let before = || {
        let mut out: Vec<char> = vec![];
        let mut edge = r[0];
        let mut line: Vec<_> = chars.iter().filter(near).filter(|c| c.1[2] <= r[0] + 2.0).collect();
        line.sort_by(|a, b| b.1[0].total_cmp(&a.1[0]));
        for c in line {
            if edge - c.1[2] > 14.0 || c.0 == '_' {
                break;
            }
            if edge - c.1[2] > 1.5 && !out.is_empty() {
                out.push(' ');
            }
            out.push(c.0);
            edge = c.1[0];
        }
        tidy(out.into_iter().rev().collect())
    };
    let after = || {
        let mut out = String::new();
        let mut edge = r[2];
        let mut line: Vec<_> = chars.iter().filter(near).filter(|c| c.1[0] >= r[2] - 2.0).collect();
        line.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        for c in line {
            if c.1[0] - edge > 14.0 {
                break;
            }
            if c.1[0] - edge > 1.5 {
                out.push(' ');
            }
            out.push(c.0);
            edge = c.1[2];
        }
        tidy(out)
    };
    let above = || {
        let mut line: Vec<_> = chars.iter().filter(|c| c.1[3] <= r[1] + 2.0 && r[1] - c.1[3] < 10.0 && c.1[0] >= r[0] - 4.0 && c.1[2] <= r[2] + 4.0).collect();
        line.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        tidy(line.iter().map(|c| c.0).collect())
    };
    if check { after().or_else(before) } else { before().or_else(above) }
}

fn cell(s: &str) -> String {
    // A spreadsheet would run a value starting like a formula.
    let s = if s.starts_with(['=', '+', '@', '\t']) || s.starts_with('-') && s.parse::<f64>().is_err() { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

fn from_csv(data: &str) -> Result<Vec<(String, String)>> {
    let (mut rows, mut row, mut now, mut quoted) = (vec![], vec![], String::new(), false);
    let mut it = data.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                now.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if now.is_empty() => quoted = true,
            ',' if !quoted => row.push(std::mem::take(&mut now)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut now));
                rows.push(std::mem::take(&mut row));
            }
            c => now.push(c),
        }
    }
    if !now.is_empty() || !row.is_empty() {
        row.push(now);
        rows.push(row);
    }
    let mut rows = rows.into_iter();
    let (Some(names), Some(values)) = (rows.next(), rows.next()) else { return Err(no("the file needs a row of field names and a row of values")) };
    let plain = |v: String| match v.strip_prefix('\'') { Some(r) if r.starts_with(['=', '+', '@', '-', '\t']) => r.to_string(), _ => v };
    Ok(names.into_iter().zip(values).filter(|p| !p.0.is_empty()).map(|(n, v)| (plain(n), plain(v))).collect())
}

fn from_xfdf(data: &str) -> Result<Vec<(String, String)>> {
    let doc = roxmltree::Document::parse(data).map_err(|e| no(format!("the file can't be read: {e}")))?;
    let mut out = vec![];
    // Fields may be nested: a name is its parents' and its own, with dots between.
    fn walk(n: roxmltree::Node, prefix: &str, out: &mut Vec<(String, String)>, depth: usize) {
        for f in n.children().filter(|c| c.tag_name().name() == "field") {
            let own = f.attribute("name").unwrap_or_default();
            let name = if prefix.is_empty() { own.to_string() } else { format!("{prefix}.{own}") };
            let values: Vec<&str> = f.children().filter(|c| c.tag_name().name() == "value").map(|v| v.text().unwrap_or_default()).collect();
            if !values.is_empty() {
                out.push((name.clone(), values.join(",")));
            }
            if depth < 32 {
                walk(f, &name, out, depth + 1);
            }
        }
    }
    for n in doc.descendants().filter(|n| n.tag_name().name() == "fields") {
        walk(n, "", &mut out, 0);
    }
    if out.is_empty() { Err(no("the file has no form data")) } else { Ok(out) }
}
