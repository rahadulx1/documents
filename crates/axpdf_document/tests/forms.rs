//! Filling forms in, their data, and finding where fields belong.

use axpdf_document::Session;
use axpdf_document::forms::text_of;
use axpdf_document::ops::edit::draw::{DrawItem, PaintStyle, ShapeCmd};
use axpdf_document::ops::edit::fonts::{FontSpec, StandardFont};
use axpdf_document::ops::edit::form_author::{ChoiceOption, FieldKindSpec, FieldSpec, RadioOption, WidgetLook};
use axpdf_document::ops::edit::forms::Value;
use axpdf_document::ops::edit::script_author::FieldScriptEvent;
use axpdf_document::ops::edit::{Op, TextBox};

fn field(name: &str, y: f64, kind: FieldKindSpec) -> FieldSpec {
    FieldSpec { name: name.into(), label: None, page: 0, rect: [100.0, y, 260.0, y + 20.0], kind, read_only: false, required: false, hidden: false, no_export: false, look: WidgetLook::default() }
}
fn words() -> FieldKindSpec {
    FieldKindSpec::Text { multiline: false, password: false, comb: false, max_len: None, default: None }
}
fn form() -> Session {
    let mut s = Session::from_bytes(axpdf_document::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    let o = |e: &str, d: &str| ChoiceOption { export: e.into(), display: Some(d.into()) };
    s.apply(Op::AddFields { specs: vec![
        field("name", 100.0, words()),
        field("agree", 140.0, FieldKindSpec::Check { on_state: "Yes".into(), checked: false, style: Default::default() }),
        field("land", 180.0, FieldKindSpec::Combo { options: vec![o("no", "Norway"), o("se", "Sweden")], editable: false, selected: None }),
        field("size", 220.0, FieldKindSpec::Radio { options: vec![RadioOption { page: 0, rect: [100.0, 220.0, 115.0, 235.0], value: "S".into() }, RadioOption { page: 0, rect: [130.0, 220.0, 145.0, 235.0], value: "L".into() }], selected: None }),
        field("a", 260.0, words()), field("b", 300.0, words()), field("sum", 340.0, words()),
    ] }).unwrap();
    s
}
fn value(s: &mut Session, name: &str) -> String {
    text_of(&s.fields().unwrap().iter().find(|f| f.name == name).unwrap().value)
}

#[test]
fn every_kind_of_field_is_filled_and_its_data_goes_out_and_in() {
    let mut s = form();
    let t = |t: &str| Value::Text(t.into());
    s.fill(&[("name".into(), t("Ann, \"A\" <&>\nÅse")), ("agree".into(), Value::On(Some("Yes".into()))), ("land".into(), Value::Choice(vec!["se".into()])), ("size".into(), Value::On(Some("L".into()))), ("a".into(), t("=1+1"))]).unwrap();
    let (csv, xfdf) = (s.form_csv().unwrap(), s.form_xfdf().unwrap());
    assert!(csv.contains("'=1+1"), "a spreadsheet won't run it: {csv}");
    for data in [csv, xfdf] {
        let mut new = form();
        let (n, missed) = new.read_form_data(&data).unwrap();
        assert!(n >= 5 && missed.is_empty(), "{n} {missed:?}");
        for (k, v) in [("name", "Ann, \"A\" <&>\nÅse"), ("agree", "Yes"), ("land", "se"), ("size", "L"), ("a", "=1+1")] {
            assert_eq!(value(&mut new, k), v, "{k} from {data}");
        }
    }
    assert!(s.fill(&[("nobody".into(), t("x"))]).is_err());
    s.reset_form().unwrap();
    assert_eq!((value(&mut s, "name").as_str(), value(&mut s, "agree").as_str()), ("", "Off"));
    s.undo().unwrap();
    assert_eq!(value(&mut s, "land"), "se");
}

#[test]
fn a_form_adds_up_and_checks() {
    let mut s = form();
    s.apply(Op::SetFieldScript { field: "sum".into(), event: FieldScriptEvent::Calculate, code: Some("AFSimple_Calculate('SUM', ['a', 'b']);".into()) }).unwrap();
    s.apply(Op::SetCalculationOrder { fields: vec!["sum".into()] }).unwrap();
    s.apply(Op::SetFieldScript { field: "b".into(), event: FieldScriptEvent::Validate, code: Some("AFRange_Validate(true, 0, true, 10);".into()) }).unwrap();
    let t = |t: &str| Value::Text(t.into());
    let did = s.fill(&[("a".into(), t("2.5")), ("b".into(), t("4"))]).unwrap();
    assert_eq!((did.also, did.note), (vec!["sum".to_string()], None));
    assert_eq!(value(&mut s, "sum"), "6.5");
    assert!(s.fill(&[("b".into(), t("11"))]).is_err(), "over its limit");
    assert_eq!(value(&mut s, "b"), "4");
    s.undo().unwrap();
    assert_eq!(value(&mut s, "a"), "");
}

#[test]
fn flattened_fields_stay_on_the_page_as_words() {
    let mut s = form();
    s.fill(&[("name".into(), Value::Text("Stays".into()))]).unwrap();
    s.apply(Op::FlattenForm { pages: None }).unwrap();
    assert!(s.fields().unwrap().is_empty());
    let t = s.document().text_page(0).unwrap();
    assert!(t.text_range(0..t.chars.len()).contains("Stays"));
}

#[test]
fn fields_are_found_on_a_drawn_form() {
    let mut s = Session::from_bytes(axpdf_document::ops::edit::blank_pdf(595.0, 842.0)).unwrap();
    let mut text = |x: f64, y: f64, w: &str| { s.apply(Op::AddText { page: 0, item: TextBox { text: w.into(), rect: [x, y, x + 300.0, y], font: FontSpec::Standard(StandardFont::Helvetica), size: 11.0, ..Default::default() } }).unwrap(); };
    text(72.0, 100.0, "Full name:");
    text(90.0, 150.0, "I agree");
    text(72.0, 200.0, "City: ______________");
    text(72.0, 250.0, "Remarks");
    text(320.0, 265.0, "Boxed words");
    let line = |r: [f64; 4]| DrawItem { shape: ShapeCmd::Rect { rect: r, radius: 0.0 }, style: PaintStyle { fill: None, stroke: Some([0.0; 3]), ..Default::default() }, rotate_deg: 0.0, clip_rect: None, under: false, ocg: None };
    s.apply(Op::Draw { page: 0, items: vec![line([135.0, 112.0, 300.0, 112.5]), line([72.0, 151.0, 83.0, 162.0]), line([72.0, 265.0, 300.0, 330.0]), line([310.0, 260.0, 420.0, 285.0])] }).unwrap();
    let found = s.find_fields(0).unwrap();
    let names: Vec<(&str, bool)> = found.iter().map(|f| (f.name.as_str(), matches!(f.kind, FieldKindSpec::Check { .. }))).collect();
    assert_eq!(names, [("Full name", false), ("I agree", true), ("City", false), ("Remarks", false)]);
    s.apply(Op::AddFields { specs: found }).unwrap();
    assert_eq!(s.fields().unwrap().len(), 4);
    assert!(s.find_fields(0).unwrap().is_empty(), "not twice");
}
