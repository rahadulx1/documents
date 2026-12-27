//! The ribbon: tabs of groups of buttons, all plain data. A button is only listed when what it
//! does works.

use crate::access::Control as _;
use crate::app::Main;
use crate::commands::{Cmd, Panel, Run, Tool, keys_of};
use crate::edit::Part;
use documents_core::convert::FileKind;
use crate::forms::NewField;
use crate::layout::{Fit, Spread};
use crate::theme::{Colors, Mode, icon};
use gpui::{prelude::*, *};

struct Item(&'static str, &'static str, Cmd);
struct Group(&'static str, &'static [Item]);

const TABS: &[(&str, &[Group])] = &[
    ("Home", &[
        Group("File", &[Item("Open", "document_add_24", Cmd::Open), Item("Save", "save_16", Cmd::Save), Item("Save As", "arrow_export_24", Cmd::SaveAs), Item("Print", "ax_print", Cmd::Print), Item("Properties", "document_settings_20", Cmd::Properties)]),
        Group("Edit", &[Item("Undo", "arrow_undo_16", Cmd::Undo), Item("Redo", "arrow_redo_16", Cmd::Redo), Item("Copy", "copy_16", Cmd::Copy)]),
        Group("Tools", &[Item("Select", "text_font_24", Cmd::Use(Tool::Select)), Item("Hand", "arrow_move_24", Cmd::Use(Tool::Hand)), Item("Snapshot", "ax_snapshot", Cmd::Use(Tool::Snapshot)), Item("Find", "search_32", Cmd::Find)]),
        Group("Zoom", &[Item("Actual size", "number_symbol_32", Cmd::ActualSize), Item("Fit width", "zoom_fit_24", Cmd::FitWidth), Item("Fit page", "page_fit_24", Cmd::FitPage)]),
    ]),
    ("Edit", &[
        Group("Content", &[Item("Edit content", "ax_edit_text", Cmd::Use(Tool::Edit)), Item("Add text", "ax_add_text", Cmd::Use(Tool::AddText)), Item("Add picture", "image_32", Cmd::AddPicture), Item("Link", "link_32", Cmd::Use(Tool::Link))]),
        Group("Text", &[Item("Font", "text_font_24", Cmd::TextLook), Item("Bold", "ax_bold", Cmd::Bold), Item("Italic", "ax_italic", Cmd::Italic), Item("Larger", "ax_bigger", Cmd::Bigger), Item("Smaller", "ax_smaller", Cmd::Smaller)]),
        Group("Paragraph", &[Item("Left", "ax_align_left", Cmd::AlignLeft), Item("Centre", "ax_align_center", Cmd::AlignCenter), Item("Right", "ax_align_right", Cmd::AlignRight), Item("Split", "ax_break", Cmd::SplitText), Item("Join", "ax_join", Cmd::JoinText)]),
        Group("Picture", &[Item("Turn", "ax_rotate_right", Cmd::TurnPicture), Item("Crop", "crop_32", Cmd::CropPicture), Item("Replace", "arrow_sync_24", Cmd::ReplacePicture), Item("Save picture", "arrow_export_24", Cmd::SavePicture)]),
        Group("Shape", &[Item("To front", "ax_front", Cmd::ToFront), Item("To back", "ax_back", Cmd::ToBack)]),
        Group("Arrange", &[Item("Line up", "ax_line_up", Cmd::LineUp)]),
        Group("Words", &[Item("Replace", "ax_replace", Cmd::Replace), Item("Spelling", "text_grammar_checkmark_24", Cmd::Spelling)]),
    ]),
    ("Comment", &[
        Group("Mark text", &[Item("Highlight", "text_effects_24", Cmd::Use(Tool::Highlight)), Item("Underline", "text_underline_16", Cmd::Use(Tool::Underline)), Item("Strike out", "subtract_12", Cmd::Use(Tool::Strike)), Item("Squiggly", "text_grammar_checkmark_24", Cmd::Use(Tool::Squiggly))]),
        Group("Write", &[Item("Note", "note_28", Cmd::Use(Tool::Note)), Item("Text box", "textbox_32", Cmd::Use(Tool::TextBox)), Item("Stamp", "ax_stamp", Cmd::ChooseStamp)]),
        Group("Draw", &[Item("Pencil", "paint_brush_32", Cmd::Use(Tool::Ink)), Item("Line", "color_line_16", Cmd::Use(Tool::Line)), Item("Arrow", "arrow_up_16", Cmd::Use(Tool::Arrow)), Item("Rectangle", "crop_32", Cmd::Use(Tool::Rect)), Item("Ellipse", "shapes_32", Cmd::Use(Tool::Ellipse)), Item("Eraser", "eraser_24", Cmd::Use(Tool::Eraser))]),
        Group("List", &[Item("All comments", "comment_multiple_32", Cmd::Show(Panel::Comments)), Item("Summary", "list_24", Cmd::CommentSummary), Item("Export", "arrow_export_24", Cmd::ExportComments), Item("Import", "comment_add_32", Cmd::ImportComments)]),
    ]),
    ("Organise", &[
        Group("Pages", &[Item("All pages", "layout_column_two_32", Cmd::Organise), Item("Turn left", "ax_rotate_left", Cmd::RotateLeft), Item("Turn right", "ax_rotate_right", Cmd::RotateRight), Item("Delete", "ax_page_remove", Cmd::DeletePages)]),
        Group("Add", &[Item("Blank page", "ax_page_add", Cmd::InsertBlank), Item("From file", "ax_page_import", Cmd::InsertFile), Item("Replace", "arrow_sync_24", Cmd::ReplacePages)]),
        Group("Files", &[Item("Extract", "ax_page_extract", Cmd::Extract), Item("Split", "ax_split", Cmd::Split), Item("Join files", "ax_merge", Cmd::Merge)]),
        Group("Size", &[Item("Crop", "crop_32", Cmd::Use(Tool::Crop)), Item("Undo crop", "arrow_reset_32", Cmd::Uncrop), Item("Page size", "page_fit_24", Cmd::PaperSize)]),
        Group("Mark pages", &[Item("Header, footer", "document_header_footer_32", Cmd::HeaderFooter), Item("Numbers", "number_symbol_32", Cmd::PageNumbers), Item("Watermark", "ax_watermark", Cmd::Watermark), Item("Picture", "image_32", Cmd::ImageMark), Item("Remove marks", "eraser_24", Cmd::RemoveMarks)]),
    ]),
    ("Forms", &[
        Group("Fill in", &[Item("Highlight", "text_effects_24", Cmd::HighlightFields), Item("Next field", "ax_next_field", Cmd::NextField), Item("Clear", "arrow_reset_32", Cmd::ClearForm)]),
        Group("Data", &[Item("Import", "ax_page_import", Cmd::ImportForm), Item("Export", "arrow_export_24", Cmd::ExportForm), Item("Flatten", "ax_flatten", Cmd::FlattenForm)]),
        Group("Design", &[Item("Edit fields", "ax_field_edit", Cmd::Use(Tool::Form)), Item("Find fields", "ax_field_find", Cmd::FindFields)]),
        Group("Add", &[Item("Text", "textbox_32", Cmd::Use(Tool::NewField(NewField::Text))), Item("Check box", "checkbox_checked_24", Cmd::Use(Tool::NewField(NewField::Check))), Item("Radio", "ax_radio", Cmd::Use(Tool::NewField(NewField::Radio))), Item("Drop-down", "ax_dropdown", Cmd::Use(Tool::NewField(NewField::Combo))), Item("List", "list_24", Cmd::Use(Tool::NewField(NewField::List))), Item("Signature", "signature_32", Cmd::Use(Tool::NewField(NewField::Signature)))]),
        Group("Set up", &[Item("Settings", "document_settings_20", Cmd::FieldSetup), Item("Duplicate", "copy_16", Cmd::DuplicateField), Item("Line up", "ax_line_up", Cmd::LineUp), Item("Tab order", "number_symbol_32", Cmd::TabOrder)]),
    ]),
    ("Protect", &[
        Group("Redact", &[Item("Mark", "ax_redact", Cmd::Use(Tool::Redact)), Item("Find, mark", "search_32", Cmd::RedactFind), Item("Whole page", "document_one_page_32", Cmd::RedactPages), Item("Clear marks", "eraser_24", Cmd::RedactClear), Item("Apply", "checkmark_16", Cmd::RedactApply)]),
        Group("Private", &[Item("Hidden data", "eye_off_16", Cmd::HiddenData)]),
        Group("Password", &[Item("Protect", "lock_closed_32", Cmd::Password), Item("Remove", "ax_unlock", Cmd::RemovePassword)]),
        Group("Sign", &[Item("Place mine", "signature_32", Cmd::PlaceSignature), Item("New", "ax_pencil", Cmd::MySignature), Item("Certificate", "ax_certificate", Cmd::Certificate), Item("Check", "ax_verify", Cmd::CheckSignatures)]),
    ]),
    ("Convert", &[
        Group("New document", &[Item("Blank", "ax_page_add", Cmd::NewBlank), Item("Pictures", "image_32", Cmd::NewFromPictures), Item("Clipboard", "clipboard_paste_16", Cmd::NewFromClipboard), Item("Scan", "ax_scanner", Cmd::Scan)]),
        Group("Scanned pages", &[Item("Recognise", "ax_recognise", Cmd::Recognise), Item("Straighten", "ax_straighten", Cmd::Straighten)]),
        Group("Export", &[Item("Word", "ax_word", Cmd::Export(FileKind::Word)), Item("Excel", "table_32", Cmd::Export(FileKind::Excel)), Item("Text", "document_text_32", Cmd::Export(FileKind::Text)), Item("Markdown", "ax_markdown", Cmd::Export(FileKind::Markdown)), Item("As pictures", "ax_pictures_out", Cmd::ExportPictures)]),
        Group("Size", &[Item("Smaller", "ax_compress", Cmd::MakeSmaller)]),
        Group("Compare", &[Item("Compare", "ax_compare", Cmd::Compare)]),
    ]),
    ("Measure", &[
        Group("Measure", &[Item("Distance", "ax_distance", Cmd::Use(Tool::Distance)), Item("Path", "ax_path", Cmd::Use(Tool::Path)), Item("Area", "ax_area", Cmd::Use(Tool::Area))]),
        Group("Scale", &[Item("Set scale", "ax_scale", Cmd::SetScale), Item("Known\nlength", "ax_known", Cmd::Use(Tool::Calibrate))]),
        Group("List", &[Item("Save list", "arrow_export_24", Cmd::SaveMeasures)]),
    ]),
    ("View", &[
        Group("Pages", &[Item("One", "document_one_page_32", Cmd::Spread(Spread::One)), Item("Two", "layout_column_two_32", Cmd::Spread(Spread::Two)), Item("Book", "book_open_32", Cmd::Spread(Spread::Book))]),
        Group("Turn the view", &[Item("Left", "ax_rotate_left", Cmd::ViewLeft), Item("Right", "ax_rotate_right", Cmd::ViewRight)]),
        Group("Go", &[Item("Back", "arrow_undo_16", Cmd::Back), Item("Forward", "arrow_redo_16", Cmd::Forward), Item("First", "arrow_up_16", Cmd::First), Item("Last", "arrow_down_16", Cmd::Last)]),
        Group("Window", &[Item("Sidebar", "panel_left_32", Cmd::Sidebar), Item("Dark pages", "glasses_32", Cmd::DarkPages), Item("Split view", "split_vertical_32", Cmd::SplitView), Item("Full screen", "zoom_fit_24", Cmd::FullScreen), Item("New window", "window_new_32", Cmd::NewWindow)]),
        Group("Theme", &[Item("System", "settings_16", Cmd::Theme(Mode::System)), Item("Light", "eye_32", Cmd::Theme(Mode::Light)), Item("Dark", "color_32", Cmd::Theme(Mode::Dark))]),
    ]),
    ("Help", &[
        Group("Documents", &[Item("Shortcuts", "text_font_24", Cmd::Shortcuts), Item("Updates", "arrow_sync_24", Cmd::Updates), Item("About", "book_open_16", Cmd::About)]),
    ]),
];

const PALETTE: &[[f64; 3]] = &[[0.86, 0.15, 0.15], [0.93, 0.45, 0.05], [1.0, 0.85, 0.2], [0.13, 0.59, 0.28], [0.1, 0.4, 0.85], [0.5, 0.2, 0.7], [0.1, 0.1, 0.1]];

const COLORS: [&str; 7] = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Black"];

/// Whether a command is on or off, rather than done once.
fn switches(c: Cmd) -> bool {
    matches!(c, Cmd::DarkPages | Cmd::Theme(_) | Cmd::Sidebar | Cmd::SplitView | Cmd::Organise | Cmd::HighlightFields | Cmd::Use(_) | Cmd::Show(_) | Cmd::Spread(_) | Cmd::FitWidth | Cmd::FitPage | Cmd::ChooseStamp | Cmd::PlaceSignature | Cmd::Bold | Cmd::Italic | Cmd::AlignLeft | Cmd::AlignCenter | Cmd::AlignRight)
}

struct Tip(SharedString, Option<String>);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = crate::theme::colors(cx);
        div().px_2().py_1().rounded_md().bg(c.surface).border_1().border_color(c.line).shadow_md().text_color(c.text).text_size(px(12.)).flex().gap_2()
            .child(self.0.clone()).children(self.1.clone().map(|k| div().text_color(c.muted).child(k)))
    }
}
pub fn tip(name: SharedString, keys: Option<String>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| cx.new(|_| Tip(name.clone(), keys.clone())).into()
}

impl Main {
    /// Whether a command can run now, and whether it is on.
    pub fn state(&self, c: Cmd) -> (bool, bool) {
        let t = self.tab();
        let s = t.and_then(|t| t.snap.as_ref());
        let open = s.is_some();
        match c {
            Cmd::Open | Cmd::NewWindow | Cmd::Shortcuts | Cmd::Updates | Cmd::About | Cmd::FullScreen | Cmd::NewBlank | Cmd::NewFromPictures | Cmd::NewFromClipboard | Cmd::Scan => (true, false),
            Cmd::SplitView => (open, self.split.is_some()),
            Cmd::Organise => (open, open && self.grid),
            Cmd::ChooseStamp => (open, self.tool == Tool::Stamp),
            Cmd::Theme(m) => (true, self.settings.mode == m),
            Cmd::DarkPages => (true, self.settings.dark_pages),
            Cmd::Sidebar => (open, self.settings.sidebar),
            Cmd::Save => (s.is_some_and(|s| s.modified), false),
            Cmd::Undo => (s.is_some_and(|s| s.can_undo), false),
            Cmd::Redo => (s.is_some_and(|s| s.can_redo), false),
            Cmd::Copy => (t.is_some_and(|t| t.sel.is_some() || t.content.held.is_some()), false),
            Cmd::Bold | Cmd::Italic | Cmd::AlignLeft | Cmd::AlignCenter | Cmd::AlignRight => (open && (self.typing.is_some() || t.is_some_and(|t| t.content.held.is_some())), self.look_is(c)),
            Cmd::Bigger | Cmd::Smaller | Cmd::SplitText | Cmd::JoinText | Cmd::LineUp => (open && (self.typing.is_some() || t.is_some_and(|t| t.content.held.is_some())), false),
            Cmd::HighlightFields => (open, self.settings.highlight_fields),
            Cmd::PlaceSignature => (open, self.tool == Tool::Sign),
            Cmd::RedactApply | Cmd::RedactClear => (t.is_some_and(|t| !t.marks.is_empty()), false),
            Cmd::RemovePassword => (s.is_some_and(|s| s.doc.is_encrypted()), false),
            Cmd::FieldSetup | Cmd::DuplicateField => (t.is_some_and(|t| t.content.held.is_some()) && self.tool == Tool::Form, false),
            Cmd::Use(k) => (open, open && self.tool == k),
            Cmd::Spread(p) => (open, t.is_some_and(|t| t.layout.spread() == p)),
            Cmd::FitWidth => (open, t.is_some_and(|t| t.fit == Fit::Width)),
            Cmd::FitPage => (open, t.is_some_and(|t| t.fit == Fit::Page)),
            Cmd::Show(p) => (open, open && self.settings.sidebar && self.panel == p),
            Cmd::Back => (t.is_some_and(|t| !t.back.is_empty()), false),
            Cmd::Forward => (t.is_some_and(|t| !t.ahead.is_empty()), false),
            _ => (open, false),
        }
    }

    pub fn ribbon_view(&self, c: Colors, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = TABS.iter().enumerate().map(|(i, (name, _))| {
            let on = i == self.ribbon;
            div().id(*name).control(Role::Tab, *name, c).aria_selected(on).px_3().py_1().cursor_pointer().border_b_2().border_color(if on { c.brand } else { c.surface }).when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).hover(|s| s.bg(c.hover)).child(*name)
                .on_click(cx.listener(move |m, _, _, cx| { m.ribbon = i; cx.notify() }))
        }).collect::<Vec<_>>();
        let (name, groups) = TABS[self.ribbon.min(TABS.len() - 1)];
        // Tools for pictures and shapes show in place of those for text while one is chosen.
        let held = self.held();
        let (picture, shape) = (crate::edit::only(&held, |h| matches!(h, Part::Image(_))), crate::edit::only(&held, |h| matches!(h, Part::Shape(_))));
        let shown = |g: &str| match g { "Text" | "Paragraph" => !picture && !shape, "Picture" => picture, "Shape" => shape, _ => true };
        let groups = groups.iter().filter(|g| name != "Edit" || shown(g.0)).map(|Group(title, items)| {
            let buttons = items.iter().map(|Item(label, pic, cmd)| {
                let (can, on) = self.state(*cmd);
                let cmd = *cmd;
                div().id(*label).role(Role::Button).aria_label(label.replace('\n', " ")).when(can, |d| d.button(label.replace('\n', " "), c)).when(!can, |d| d.aria_description("Not available now")).when(switches(cmd), |d| d.aria_toggled(on.into())).when_some(keys_of(cmd), |d, k| d.aria_keyshortcuts(k)).w(px(60.)).h(px(58.)).flex().flex_col().items_center().justify_center().gap_1().rounded_md().text_size(px(11.)).line_height(px(13.)).text_center()
                    .bg(if on { c.brand_soft } else { c.surface })
                    .text_color(if can { c.text } else { c.faint })
                    .child(icon(pic, 22., if !can { c.faint } else if on { c.brand } else { c.text })).child(*label)
                    .tooltip(tip(label.replace('\n', " ").into(), keys_of(cmd)))
                    .when(can, |d| d.cursor_pointer().hover(|s| s.bg(c.hover)).active(|s| s.bg(c.press)).on_click(cx.listener(move |m, _, w, cx| {
                        // Pressed with the keyboard, the page is where it goes on.
                        w.focus(&m.home(), cx);
                        w.dispatch_action(Box::new(Run(cmd)), cx);
                    })))
            }).collect::<Vec<_>>();
            Self::group(title, c).child(div().flex().children(buttons)).child(div().text_center().text_color(c.muted).text_size(px(10.5)).line_height(px(13.)).child(*title))
        }).collect::<Vec<_>>();
        div().id("ribbon").role(Role::Toolbar).aria_label("Ribbon").track_focus(&self.areas.ribbon).flex_none().bg(c.surface).border_b_1().border_color(c.line)
            .child(div().id("ribbon-tabs").role(Role::TabList).flex().px_2().children(tabs))
            .child(div().id("band").h(px(82.)).flex().px_1().py_1().overflow_x_scroll().children(groups).when(matches!(name, "Comment" | "Measure"), |d| d.child(self.palette(c, cx))).when(name == "Edit" && !picture, |d| d.child(self.palette(c, cx))))
    }

    fn group(_: &str, c: Colors) -> Div {
        div().flex_none().h_full().flex().flex_col().justify_between().px_1().border_r_1().border_color(c.line)
    }

    fn palette(&self, c: Colors, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.settings.color;
        let dots = PALETTE.iter().enumerate().map(|(i, k)| {
            let k = *k;
            div().id(("color", i)).one_of(COLORS[i], k == now, c).size(px(22.)).rounded_full().cursor_pointer().border_2().border_color(if k == now { c.text } else { c.surface }).bg(crate::view::rgb3(k))
                .on_click(cx.listener(move |m, _, _, cx| { m.settings.color = k; m.settings.save(); if m.typing.is_some() || !m.held().is_empty() { m.restyle(documents_core::content::Restyle { color: Some(k), ..Default::default() }, cx) } cx.notify() }))
        }).collect::<Vec<_>>();
        let widths = [("Thin", 1.0), ("Medium", 2.5), ("Thick", 5.0)].map(|(n, w)| {
            let on = self.settings.width == w;
            div().id(n).one_of(SharedString::from(format!("{n} lines")), on, c).px_2().rounded_md().cursor_pointer().bg(if on { c.brand_soft } else { c.surface }).hover(|s| s.bg(c.hover)).child(n)
                .on_click(cx.listener(move |m, _, _, cx| { m.settings.width = w; m.settings.save(); cx.notify() }))
        });
        Self::group("Style", c).px_2().child(div().flex().gap_1().pt_1().children(dots))
            .when(TABS[self.ribbon.min(TABS.len() - 1)].0 != "Edit", |d| d.child(div().flex().gap_1().children(widths)))
            .child(div().text_center().text_color(c.muted).text_size(px(10.5)).line_height(px(13.)).child(if TABS[self.ribbon.min(TABS.len() - 1)].0 == "Edit" { "Colour" } else { "Colour and width" }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn every_button_has_its_icon() {
        for (_, groups) in TABS {
            for Item(label, pic, _) in groups.iter().flat_map(|g| g.1) {
                assert!(crate::theme::FILES.iter().any(|f| f.0 == *pic), "{label}: no icon {pic}");
            }
        }
    }
}

#[cfg(test)]
pub fn place_of(tab: &str) -> usize {
    TABS.iter().position(|t| t.0 == tab).unwrap()
}

/// Every button there is, for the tests.
#[cfg(test)]
pub fn buttons() -> impl Iterator<Item = (&'static str, &'static str, Cmd)> {
    TABS.iter().flat_map(|t| t.1.iter().flat_map(move |g| g.1.iter().map(move |i| (t.0, i.0, i.2))))
}
