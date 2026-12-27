//! Every command, its shortcut and the menus. The same keys on both systems: "secondary" is
//! Command on a Mac and Ctrl on Windows.

use crate::layout::Spread;
use crate::theme::Mode;
use documents_core::convert::FileKind;
use gpui::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Pages,
    Bookmarks,
    Comments,
    Layers,
    Attachments,
    Differences,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Hand,
    Highlight,
    Underline,
    Strike,
    Squiggly,
    Note,
    TextBox,
    Ink,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Stamp,
    Eraser,
    Crop,
    /// Copy a part of a page as a picture.
    Snapshot,
    /// Choose and change what is on the page.
    Edit,
    AddText,
    Link,
    CropPicture,
    /// Choose and change form fields.
    Form,
    NewField(crate::forms::NewField),
    Redact,
    Sign,
    SignBox,
    Distance,
    Path,
    Area,
    /// Draw along a known length to set the scale.
    Calibrate,
}

impl Tool {
    /// Whether it adds or changes comments.
    pub fn comments(self) -> bool {
        matches!(self, Tool::Highlight | Tool::Underline | Tool::Strike | Tool::Squiggly | Tool::Note | Tool::TextBox | Tool::Ink | Tool::Line | Tool::Arrow | Tool::Rect | Tool::Ellipse | Tool::Stamp | Tool::Eraser | Tool::Sign | Tool::Distance | Tool::Path | Tool::Area)
    }
}

impl Cmd {
    /// Whether it changes what the document holds, comments and pages aside.
    pub fn changes(self) -> bool {
        use Cmd::*;
        matches!(self, Use(Tool::Edit | Tool::AddText | Tool::Link | Tool::Crop | Tool::Form | Tool::NewField(_) | Tool::Redact)
            | Uncrop | PaperSize | HeaderFooter | PageNumbers | Watermark | ImageMark | RemoveMarks | AddPicture | Paste | Replace | Spelling
            | FlattenForm | FieldSetup | DuplicateField | TabOrder | FindFields | RedactFind | RedactPages | RedactApply | HiddenData | Password | RemovePassword | Recognise | Straighten | MakeSmaller | SetScale | Use(Tool::Calibrate))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Open,
    Save,
    SaveAs,
    Print,
    Close,
    Quit,
    Undo,
    Redo,
    Copy,
    SelectAll,
    Delete,
    Find,
    FindNext,
    FindPrevious,
    GoTo,
    First,
    Last,
    Next,
    Previous,
    Back,
    Forward,
    ZoomIn,
    ZoomOut,
    ActualSize,
    FitWidth,
    FitPage,
    Spread(Spread),
    Show(Panel),
    Sidebar,
    Theme(Mode),
    DarkPages,
    Use(Tool),
    NextTab,
    PreviousTab,
    Properties,
    Organise,
    RotateLeft,
    RotateRight,
    DeletePages,
    InsertBlank,
    InsertFile,
    Extract,
    Split,
    Merge,
    Uncrop,
    PaperSize,
    HeaderFooter,
    PageNumbers,
    Watermark,
    ImageMark,
    RemoveMarks,
    ChooseStamp,
    ReplacePages,
    SplitView,
    /// Show the pages turned; the document stays as it is.
    ViewLeft,
    ViewRight,
    FullScreen,
    NewWindow,
    Shortcuts,
    Updates,
    About,
    ExportComments,
    ImportComments,
    CommentSummary,
    AddBookmark,
    RenameBookmark,
    DeleteBookmark,
    IndentBookmark,
    OutdentBookmark,
    Bold,
    Italic,
    Bigger,
    Smaller,
    AlignLeft,
    AlignCenter,
    AlignRight,
    TextLook,
    SplitText,
    JoinText,
    AddPicture,
    TurnPicture,
    CropPicture,
    ReplacePicture,
    SavePicture,
    ToFront,
    ToBack,
    LineUp,
    Replace,
    Spelling,
    Cut,
    Paste,
    Escape,
    NextField,
    PreviousField,
    NextArea,
    PreviousArea,
    UseField,
    HighlightFields,
    ClearForm,
    FlattenForm,
    ExportForm,
    ImportForm,
    FieldSetup,
    DuplicateField,
    TabOrder,
    FindFields,
    RedactFind,
    RedactPages,
    RedactClear,
    RedactApply,
    HiddenData,
    Password,
    RemovePassword,
    MySignature,
    PlaceSignature,
    Certificate,
    CheckSignatures,
    NewBlank,
    NewFromPictures,
    NewFromClipboard,
    Scan,
    Recognise,
    Straighten,
    Export(documents_core::convert::FileKind),
    ExportPictures,
    MakeSmaller,
    Compare,
    NextDifference,
    PreviousDifference,
    SaveDifferences,
    EndCompare,
    SetScale,
    SaveMeasures,
    FinishShape,
}

/// The one action every menu item and shortcut sends.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = documents, no_json)]
pub struct Run(pub Cmd);

/// `(keys, command)`. The first listed for a command is the one shown.
pub const KEYS: &[(&str, Cmd)] = &[
    ("secondary-o", Cmd::Open),
    ("secondary-s", Cmd::Save),
    ("secondary-shift-s", Cmd::SaveAs),
    ("secondary-p", Cmd::Print),
    ("secondary-w", Cmd::Close),
    ("secondary-q", Cmd::Quit),
    ("secondary-z", Cmd::Undo),
    ("secondary-shift-z", Cmd::Redo),
    ("secondary-y", Cmd::Redo),
    ("secondary-c", Cmd::Copy),
    ("secondary-x", Cmd::Cut),
    ("secondary-v", Cmd::Paste),
    ("secondary-a", Cmd::SelectAll),
    ("delete", Cmd::Delete),
    ("backspace", Cmd::Delete),
    ("secondary-f", Cmd::Find),
    ("f3", Cmd::FindNext),
    ("secondary-g", Cmd::FindNext),
    ("shift-f3", Cmd::FindPrevious),
    ("secondary-shift-g", Cmd::FindPrevious),
    ("secondary-shift-f", Cmd::Replace),
    ("f7", Cmd::Spelling),
    ("secondary-e", Cmd::Use(Tool::Edit)),
    ("secondary-shift-b", Cmd::Bold),
    ("secondary-shift-i", Cmd::Italic),
    ("secondary-shift-.", Cmd::Bigger),
    ("secondary-shift-,", Cmd::Smaller),
    ("secondary-shift-n", Cmd::GoTo),
    ("home", Cmd::First),
    ("end", Cmd::Last),
    ("right", Cmd::Next),
    ("secondary-pagedown", Cmd::Next),
    ("left", Cmd::Previous),
    ("secondary-pageup", Cmd::Previous),
    ("alt-left", Cmd::Back),
    ("alt-right", Cmd::Forward),
    ("secondary-=", Cmd::ZoomIn),
    ("secondary-+", Cmd::ZoomIn),
    ("secondary--", Cmd::ZoomOut),
    ("secondary-1", Cmd::ActualSize),
    ("secondary-0", Cmd::FitPage),
    ("secondary-2", Cmd::FitWidth),
    ("f4", Cmd::Sidebar),
    ("ctrl-tab", Cmd::NextTab),
    ("ctrl-shift-tab", Cmd::PreviousTab),
    ("secondary-d", Cmd::Properties),
    ("secondary-b", Cmd::AddBookmark),
    ("secondary-shift-l", Cmd::ViewLeft),
    ("secondary-shift-r", Cmd::ViewRight),
    ("secondary-shift-left", Cmd::RotateLeft),
    ("secondary-shift-right", Cmd::RotateRight),
    ("secondary-n", Cmd::NewWindow),
    ("f11", Cmd::FullScreen),
    ("f1", Cmd::Shortcuts),
    ("escape", Cmd::Escape),
    ("tab", Cmd::NextField),
    ("shift-tab", Cmd::PreviousField),
    ("f6", Cmd::NextArea),
    ("shift-f6", Cmd::PreviousArea),
    ("space", Cmd::UseField),
    ("enter", Cmd::FinishShape),
    ("f8", Cmd::NextDifference),
    ("shift-f8", Cmd::PreviousDifference),
];

pub fn bind(cx: &mut App) {
    // Keys that also mean something in a text field or a list of choices are theirs while they
    // have the focus.
    let keys = KEYS.iter().map(|(k, c)| {
        let plain = !k.contains("secondary-") && !k.contains("ctrl-") && !k.starts_with('f') && !matches!(c, Cmd::Escape | Cmd::NextField | Cmd::PreviousField);
        let shared = matches!(c, Cmd::Undo | Cmd::Redo | Cmd::Copy | Cmd::Cut | Cmd::Paste | Cmd::SelectAll | Cmd::RotateLeft | Cmd::RotateRight);
        // Those that press a control, or move in a list, are the control's or the list's.
        let context = match *k {
            "space" | "enter" => "Main && !Field && !Options && !Rows && !Control",
            "home" | "end" | "left" | "right" => "Main && !Field && !Options && !Rows",
            _ if plain || shared => "Main && !Field && !Options",
            _ => "Main",
        };
        key(k, Run(*c), context, cx)
    }).collect::<Vec<_>>();
    cx.bind_keys(keys);
}

/// A shortcut, "secondary" being this system's main modifier.
pub fn key(keys: &str, action: impl Action, context: &str, cx: &App) -> KeyBinding {
    let context = KeyBindingContextPredicate::parse(context).expect("a context").into();
    KeyBinding::load(keys, Box::new(action), Some(context), false, None, cx).expect("a key")
}

/// A command's keys as this system writes them.
pub fn keys_of(c: Cmd) -> Option<String> {
    KEYS.iter().find(|k| k.1 == c).map(|(k, _)| written(k, cfg!(target_os = "macos")))
}

/// Keys as a Mac writes them, or Windows.
fn written(k: &str, mac: bool) -> String {
    let mut out = String::new();
    // "secondary--" ends in the minus key itself.
    let (mods, key) = match k.strip_suffix("--") {
        Some(m) => (m, "-"),
        None => k.rsplit_once('-').unwrap_or(("", k)),
    };
    for m in mods.split('-').filter(|m| !m.is_empty()) {
        out.push_str(match (m, mac) {
            ("secondary", true) => "⌘",
            ("secondary" | "ctrl", false) => "Ctrl+",
            ("ctrl", true) => "⌃",
            ("shift", true) => "⇧",
            ("shift", false) => "Shift+",
            ("alt", true) => "⌥",
            _ => "Alt+",
        });
    }
    out.push_str(&match key {
        "left" => "←".into(),
        "right" => "→".into(),
        "pagedown" => "Page Down".into(),
        "pageup" => "Page Up".into(),
        "escape" => "Esc".into(),
        k if k.len() == 1 || k.starts_with('f') => k.to_uppercase(),
        k => k[..1].to_uppercase() + &k[1..],
    });
    out
}

/// docs/shortcuts.md says what the keys do. `DOCUMENTS_WRITE=1` brings it up to date.
#[core::prelude::v1::test]
fn the_list_of_shortcuts_is_up_to_date() {
    let mut seen: Vec<(Cmd, Vec<&str>)> = vec![];
    for (k, c) in KEYS {
        match seen.iter_mut().find(|s| s.0 == *c) {
            Some(s) => s.1.push(k),
            None => seen.push((*c, vec![k])),
        }
    }
    let mut text = String::from("# Keyboard shortcuts\n\nThe same on both systems, with ⌘ on a Mac where Windows has Ctrl. F1 shows this list in\nDocuments. On most Mac keyboards the F keys need fn held down too.\n\n| | Windows | Mac |\n|---|---|---|\n");
    for (c, keys) in &seen {
        assert!(!name_of(*c).is_empty(), "{keys:?} does something without a name");
        let on = |mac| keys.iter().map(|k| written(k, mac)).collect::<Vec<_>>().join(" or ");
        text += &format!("| {} | {} | {} |\n", name_of(*c), on(false), on(true));
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/shortcuts.md");
    if std::env::var_os("DOCUMENTS_WRITE").is_some() { std::fs::write(path, &text).unwrap() }
    assert!(std::fs::read_to_string(path).unwrap_or_default().replace("\r\n", "\n") == text, "run this test with DOCUMENTS_WRITE=1");
}

/// What a command is called in the list of shortcuts.
pub fn name_of(c: Cmd) -> &'static str {
    match c {
        Cmd::Open => "Open", Cmd::Save => "Save", Cmd::SaveAs => "Save as", Cmd::Print => "Print", Cmd::Close => "Close document", Cmd::Quit => "Quit",
        Cmd::Undo => "Undo", Cmd::Redo => "Redo", Cmd::Copy => "Copy", Cmd::SelectAll => "Select all text", Cmd::Delete => "Delete what is chosen", Cmd::Cut => "Cut", Cmd::Paste => "Paste onto the page",
        Cmd::Replace => "Find and replace", Cmd::Spelling => "Check spelling", Cmd::Use(Tool::Edit) => "Edit content", Cmd::Bold => "Bold", Cmd::Italic => "Italic", Cmd::Bigger => "Larger text", Cmd::Smaller => "Smaller text",
        Cmd::Find => "Find", Cmd::FindNext => "Next match", Cmd::FindPrevious => "Previous match", Cmd::GoTo => "Go to page",
        Cmd::First => "First page", Cmd::Last => "Last page", Cmd::Next => "Next page", Cmd::Previous => "Previous page", Cmd::Back => "Back", Cmd::Forward => "Forward",
        Cmd::ZoomIn => "Zoom in", Cmd::ZoomOut => "Zoom out", Cmd::ActualSize => "Actual size", Cmd::FitPage => "Fit page", Cmd::FitWidth => "Fit width",
        Cmd::Sidebar => "Sidebar", Cmd::NextTab => "Next document", Cmd::PreviousTab => "Previous document", Cmd::Properties => "Document properties",
        Cmd::AddBookmark => "Add bookmark", Cmd::ViewLeft => "Turn the view left", Cmd::ViewRight => "Turn the view right", Cmd::RotateLeft => "Turn page left", Cmd::RotateRight => "Turn page right",
        Cmd::NewWindow => "New window", Cmd::FullScreen => "Full screen", Cmd::Shortcuts => "Keyboard shortcuts", Cmd::Escape => "Cancel", Cmd::NextField => "Next form field or control", Cmd::PreviousField => "Previous form field or control", Cmd::NextArea => "To the ribbon, the side panel, the status bar, and back to the page", Cmd::PreviousArea => "The same, the other way round", Cmd::UseField => "Tick or open the form field, or next page",
        Cmd::FinishShape => "Finish the shape being measured", Cmd::NextDifference => "Next difference", Cmd::PreviousDifference => "Previous difference",
        _ => "",
    }
}

pub fn menus() -> Vec<Menu> {
    let i = |name: &'static str, c| MenuItem::action(name, Run(c));
    let line = MenuItem::separator;
    let menu = |name: &'static str, items| Menu { name: name.into(), items, disabled: false };
    vec![
        menu("Documents", vec![i("About Documents", Cmd::About), i("Check for Updates…", Cmd::Updates), line(), i("Quit Documents", Cmd::Quit)]),
        menu("File", vec![i("New Document…", Cmd::NewBlank), i("New from Pictures…", Cmd::NewFromPictures), i("New from Clipboard", Cmd::NewFromClipboard), i("Scan…", Cmd::Scan), line(), i("Open…", Cmd::Open), i("New Window", Cmd::NewWindow), line(), i("Save", Cmd::Save), i("Save As…", Cmd::SaveAs), line(), i("Print…", Cmd::Print), i("Properties…", Cmd::Properties), line(), i("Close", Cmd::Close)]),
        menu("Edit", vec![i("Undo", Cmd::Undo), i("Redo", Cmd::Redo), line(), i("Cut", Cmd::Cut), i("Copy", Cmd::Copy), i("Paste", Cmd::Paste), i("Select All", Cmd::SelectAll), line(), i("Find…", Cmd::Find), i("Find Next", Cmd::FindNext), i("Find Previous", Cmd::FindPrevious), i("Find and Replace…", Cmd::Replace), line(), i("Edit Content", Cmd::Use(Tool::Edit)), i("Check Spelling…", Cmd::Spelling)]),
        menu("View", vec![i("Zoom In", Cmd::ZoomIn), i("Zoom Out", Cmd::ZoomOut), i("Actual Size", Cmd::ActualSize), i("Fit Width", Cmd::FitWidth), i("Fit Page", Cmd::FitPage), line(), i("Turn View Left", Cmd::ViewLeft), i("Turn View Right", Cmd::ViewRight), line(), i("Sidebar", Cmd::Sidebar), i("Dark Pages", Cmd::DarkPages), i("Split View", Cmd::SplitView), i("Full Screen", Cmd::FullScreen)]),
        menu("Convert", vec![i("Recognise Text…", Cmd::Recognise), i("Straighten Scans…", Cmd::Straighten), line(), i("Export to Word…", Cmd::Export(FileKind::Word)), i("Export to Excel…", Cmd::Export(FileKind::Excel)), i("Export to Text…", Cmd::Export(FileKind::Text)), i("Export to Markdown…", Cmd::Export(FileKind::Markdown)), i("Export as Pictures…", Cmd::ExportPictures), line(), i("Make a Smaller Copy…", Cmd::MakeSmaller), i("Compare Documents…", Cmd::Compare)]),
        menu("Protect", vec![i("Mark for Redaction", Cmd::Use(Tool::Redact)), i("Find and Mark…", Cmd::RedactFind), i("Apply Redaction…", Cmd::RedactApply), i("Hidden Data…", Cmd::HiddenData), line(), i("Password…", Cmd::Password), i("Remove Password", Cmd::RemovePassword), line(), i("Place My Signature", Cmd::PlaceSignature), i("Sign with Certificate…", Cmd::Certificate), i("Check Signatures…", Cmd::CheckSignatures)]),
        menu("Go", vec![i("Next Page", Cmd::Next), i("Previous Page", Cmd::Previous), i("First Page", Cmd::First), i("Last Page", Cmd::Last), i("Go to Page…", Cmd::GoTo), line(), i("Back", Cmd::Back), i("Forward", Cmd::Forward)]),
        menu("Help", vec![i("Keyboard Shortcuts", Cmd::Shortcuts)]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn every_key_is_named() {
        assert!(KEYS.iter().all(|k| !name_of(k.1).is_empty()));
    }

    #[test]
    fn no_key_does_two_things() {
        let mut k: Vec<_> = KEYS.iter().map(|k| k.0).collect();
        k.sort();
        assert!(k.windows(2).all(|w| w[0] != w[1]));
    }

    #[test]
    fn keys_read_as_the_system_writes_them() {
        let (minus, save) = if cfg!(target_os = "macos") { ("⌘-", "⌘⇧S") } else { ("Ctrl+-", "Ctrl+Shift+S") };
        assert_eq!(keys_of(Cmd::ZoomOut).as_deref(), Some(minus));
        assert_eq!(keys_of(Cmd::SaveAs).as_deref(), Some(save));
        assert_eq!(keys_of(Cmd::Sidebar).as_deref(), Some("F4"));
    }
}
