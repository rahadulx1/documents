//! Measuring on the page: distances, lengths of paths and areas, at the drawing's scale.

use crate::app::Main;
use crate::commands::{Cmd, Tool};
use crate::dialog::{Dialog, Said};
use documents_core::Changed;
use documents_core::core::measure::{MeasureData, MeasureKind, PRESETS, Scale, Unit};
use documents_core::core::{Error, ErrorKind};
use documents_core::ops::edit::annots::{LineEnding, Shape, stamp};
use documents_core::ops::edit::{Op, measure};
use gpui::*;

const UNITS: [(&str, Unit); 6] = [("mm", Unit::Mm), ("cm", Unit::Cm), ("m", Unit::M), ("inches", Unit::In), ("feet", Unit::Ft), ("feet and inches", Unit::FtIn)];

fn plain() -> Scale {
    Scale::uncalibrated(Unit::Mm)
}

impl Tool {
    pub fn measures(self) -> Option<MeasureKind> {
        match self {
            Tool::Distance => Some(MeasureKind::Length),
            Tool::Path => Some(MeasureKind::Perimeter),
            Tool::Area => Some(MeasureKind::Area),
            _ => None,
        }
    }
    /// Whether its shape is made by clicking point after point.
    pub fn by_points(self) -> bool {
        matches!(self, Tool::Path | Tool::Area)
    }
}

/// The shape through these points, if it's one that can be measured.
pub fn shape_of(tool: Tool, points: &[[f64; 2]]) -> Option<Shape> {
    let mut p: Vec<[f64; 2]> = vec![];
    for q in points {
        if p.last().is_none_or(|l| (l[0] - q[0]).hypot(l[1] - q[1]) > 1.0) { p.push(*q) }
    }
    match tool {
        Tool::Distance | Tool::Calibrate if p.len() > 1 => Some(Shape::Line { from: p[0], to: *p.last()?, start_end: LineEnding::OpenArrow, end_end: LineEnding::OpenArrow }),
        Tool::Path if p.len() > 1 => Some(Shape::PolyLine(p)),
        Tool::Area if p.len() > 2 => Some(Shape::Polygon(p)),
        _ => None,
    }
}

fn data(kind: MeasureKind, scale: Scale) -> MeasureData {
    MeasureData { kind, unit: scale.unit, scale: Some(scale), depth: None, label: None, count_index: None }
}

impl Main {
    pub fn measure_command(&mut self, c: Cmd, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match c {
            Cmd::SetScale => self.ask_scale(window, cx),
            Cmd::FinishShape => self.finish_points(cx),
            Cmd::SaveMeasures => self.ask_where(format!("{} measurements.csv", self.tab().map_or("", |t| t.name.trim_end_matches(".pdf"))), window, cx, |m, to, _, cx| m.work("Listing measurements", move |s| {
                let rows = measure::extract_takeoff(s.editor()?)?;
                if rows.is_empty() { return Err(Error::new(ErrorKind::InvalidArgument, "nothing has been measured in this document")) }
                documents_core::ops::pdf::durable::write(&to, measure::write_takeoff_csv(&rows).as_bytes()).map_err(|e| Error::new(ErrorKind::Io, e.to_string()))?;
                Ok(format!("Saved a list of {} measurements", rows.len()))
            }, cx)),
            _ => return false,
        }
        true
    }

    /// Ask the document for a page's scale, for showing sizes while drawing.
    pub fn read_scale(&mut self, page: usize) {
        let post = self.post.clone();
        let Some(t) = self.tab_mut().filter(|t| !t.scales.contains_key(&page)) else { return };
        let id = t.id;
        t.handle.send(move |s| {
            let scale = crate::app::guarded(|| Ok(measure::page_scale(s.editor()?, page))).ok().flatten().unwrap_or_else(plain);
            let _ = post.try_send(Box::new(move |m, _, cx| if let Some(t) = m.by_id(id) {
                t.scales.insert(page, scale);
                cx.notify();
            }));
        });
    }

    /// What the shape being drawn measures so far, or how to go on.
    pub fn measuring(&self) -> Option<String> {
        let d = self.draft.as_ref()?;
        let kind = d.tool.measures()?;
        let scale = self.tab()?.scales.get(&d.page)?;
        let now = shape_of(d.tool, &d.points).map_or(String::new(), |s| measure::label_lines(&s, &data(kind, scale.clone()), None, false).join(", "));
        Some(if d.tool.by_points() { format!("{now}   Click for the next point; double-click or press Enter to finish") } else { now })
    }

    /// A click with a tool that goes from point to point.
    pub fn add_point(&mut self, page: usize, p: [f64; 2], last: bool, window: &mut Window, cx: &mut Context<Self>) {
        match self.draft.as_mut().filter(|d| d.page == page) {
            Some(d) => if let Some(l) = d.points.last_mut() {
                *l = p;
                d.points.push(p);
            },
            None => {
                self.start_draft(page, documents_core::core::Point::new(p[0] as f32, p[1] as f32), window, cx);
                if let Some(d) = &mut self.draft { d.points.push(p) }
            }
        }
        if last { self.finish_points(cx) }
    }

    pub fn finish_points(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.draft.take_if(|d| d.tool.by_points()) else { return };
        // The last one only followed the pointer.
        let n = d.points.len().saturating_sub(1);
        match shape_of(d.tool, &d.points[..n]) {
            Some(s) => self.add_measure(d.tool, d.page, s, cx),
            None => self.say(if d.tool == Tool::Area { "An area needs three points" } else { "A path needs two points" }, true, cx),
        }
    }

    pub fn add_measure(&mut self, tool: Tool, page: usize, shape: Shape, cx: &mut Context<Self>) {
        let Some(kind) = tool.measures() else { return };
        let mut m = self.markup(shape);
        let (id, date) = stamp();
        self.edit(Changed::Pages(vec![page]), move |s| {
            let scale = measure::page_scale(s.editor()?, page).unwrap_or_else(plain);
            let md = data(kind, scale);
            m.contents = Some(measure::label_lines(&m.shape, &md, None, false).join("\n"));
            m.measure = Some(md);
            s.apply(Op::AddMarkup { page, markup: m, id, date }).map(drop)
        }, cx);
    }

    fn set_scale(&mut self, pages: Vec<usize>, scale: Scale, cx: &mut Context<Self>) {
        self.say(format!("The scale is {}. Measurements already on these pages were worked out again.", scale.display_label()), false, cx);
        let (_, date) = stamp();
        self.edit(Changed::Pages(pages.clone()), move |s| s.apply(Op::SetPageScale { pages, scale: Some(scale), date }).map(drop), cx);
    }

    fn ask_scale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut list = vec!["As printed", "Typed below"];
        list.extend(PRESETS.iter().map(|p| p.label));
        let units: Vec<&str> = UNITS.iter().map(|u| u.0).collect();
        let d = Dialog::new("Scale of the drawing", &["Set", "Cancel"], |m, b, v, _, cx| {
            if b != 0 { return Said::Close }
            let pages = match m.where_of(v[0].pick(), v[1].text()) { Ok(p) => p, Err(e) => return Said::Wrong(e) };
            let unit = UNITS[v[4].pick()].1;
            let scale = match v[2].pick() {
                0 => Scale::uncalibrated(unit),
                1 => match Scale::parse_ratio(v[3].text()) {
                    Some(s) => in_unit(s, unit),
                    None => return Said::Wrong("Type the scale as 1:100 or 1/4 in = 1 ft.".into()),
                },
                n => in_unit(Scale::from_preset(&PRESETS[n - 2]), unit),
            };
            m.set_scale(pages, scale, cx);
            Said::Close
        }, cx);
        let d = self.where_rows(d, cx).choice("Scale", &list, 0).text("Such as 1:100, or 1/4 in = 1 ft", "", cx).choice("Show sizes in", &units, 0);
        self.show(d, window, cx);
    }

    /// The scale from a line drawn along something whose size is known.
    pub fn ask_known(&mut self, page: usize, points: f64, window: &mut Window, cx: &mut Context<Self>) {
        let units: Vec<&str> = UNITS[..5].iter().map(|u| u.0).collect();
        let d = Dialog::new("Scale from a known length", &["Set", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 { return Said::Close }
            let real = v[1].text().trim().replace(',', ".").parse::<f64>().ok();
            let Some(scale) = real.and_then(|r| Scale::from_calibration(points, r, UNITS[v[2].pick()].1)) else { return Said::Wrong("Type the length as a number, such as 3.5.".into()) };
            let pages = if v[3].pick() == 0 { vec![page] } else { (0..m.tab().map_or(0, |t| t.layout.pages())).collect() };
            m.set_scale(pages, scale, cx);
            m.tool = Tool::Distance;
            Said::Close
        }, cx).note("How long is what you drew the line along?").text("Length", "", cx).choice("Unit", &units, 2).choice("On", &["This page", "All pages"], 0);
        self.show(d, window, cx);
    }
}

/// The same scale, its sizes given in `unit`.
fn in_unit(s: Scale, unit: Unit) -> Scale {
    Scale { units_per_pt: s.units_per_pt * s.unit.points_per_unit() / unit.points_per_unit(), unit, ..s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_scale_keeps_its_size_in_another_unit() {
        // One inch of paper at 1:100 is 2.54 m, whatever it's told in.
        for (unit, want) in [(Unit::M, 2.54), (Unit::Cm, 254.0), (Unit::Ft, 100.0 / 12.0)] {
            let s = in_unit(Scale::parse_ratio("1:100").unwrap(), unit);
            assert!((s.length(72.0) - want).abs() < 1e-9, "{unit:?}");
        }
    }
}
