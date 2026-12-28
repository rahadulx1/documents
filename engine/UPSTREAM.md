# Where this engine comes from

[Darkline](https://github.com/anomalyco/darkline), commit
`6ae2f616f738efb615de1249ef1c7eb4cd5a2ab9`, MIT OR Apache-2.0. Brought in as
plain files, without its history. Only the parts that work on PDFs are here:
`crates/{core,ops,sign,ocr,js,export,scan,pdf3d}`, the vendored crates they
use, the OCR model list, and the sample files their tests read.

## Our changes

| File | Change | Why |
|---|---|---|
| `crates/ops/src/pdf/durable.rs`, `doc.rs` | On macOS, files over 64 MB are cloned, not copied, for an added update | A note in a 1.19 GB scan took 4.5 s to save |
- `crates/ops/src/pdf/source.rs`: `Source::engine_pdf`, for showing a recovered document.
- `crates/ops/src/edit/page_shapes.rs` (new) and `Op::ChangeShape`: picking and changing drawn shapes.
- `crates/ops/src/edit/text/block.rs`: a justified paragraph's last line isn't stretched when it becomes short, and drawings (pen lines, shapes, stamps) taller than two and a half lines don't move with a word under them. Moving text takes the highlights, underlines and links on it along.
- `crates/core/tests/it/limits.rs`: four times the time allowed on build machines.
- `crates/sign/src/local.rs`: a certificate made here can be locked with a password.
- `crates/ops/src/inspect/forms.rs`: `signed`, a quick look for signatures.

- `crates/ops/src/edit/redact_paths.rs`: cutting a drawing no longer multiplies its pieces with every marked box, and a faulty path without a start no longer stops the redaction.
- `crates/ops/src/pdf/durable.rs`, `crates/ops/Cargo.toml`: on Windows a save replaces the file in one rename instead of `ReplaceFileW`, which could be cut short with no file left.
- `crates/ops/src/edit/scan.rs`, `crates/ops/src/edit/ops.rs`: `ReplaceScans` puts a cleaned scan in place of a page's image.
- `crates/core/src/document.rs`: `forget_ocr`, so recognised words show only once they are in the document.
- `crates/export/src/docx.rs`: a running head without a height no longer keeps the export going for ever.
- `vendor/hayro-interpret/src/context.rs`, `vendor/hayro-interpret/src/x_object/form.rs`: a form being drawn isn't drawn again inside itself, and deeply nested ones are counted (not in `hayro-interpret.patch`). `crates/core/src/hayro/render/mod.rs`: clips count as work.
- `crates/core/src/hayro/system_fonts.rs`: where any font of the system will do, they're tried by name, so a document looks the same each time (`all_by_name`).
- `vendor/hayro-syntax/src/filter/ccitt.rs`: a fax picture said to be more than a million dots wide takes the picture's own width, or isn't shown when that is as wide (not in `hayro-syntax.patch`).
- `vendor/hayro-font/src/program/mod.rs`: a damaged font whose GSUB names too much to go through is drawn unhinted (not in `hayro-font.patch`).
- `vendor/hayro-jbig2/src/decode/symbol.rs`: the symbols of one dictionary have a largest size together, so damaged ones don't fill the memory (not in `hayro-jbig2.patch`).
- `crates/ops/src/edit/redact_sweep.rs` (new), `crates/ops/src/edit/redact.rs`: after the usual places, a redaction goes through everything the document reaches for the same words; metadata in two-byte text is read too, and a comment whose words went loses a look that shows them.
- `crates/ops/src/edit/forms.rs`: a button's caption is centred, and smaller when it would be cut off.
- `crates/ops/src/edit/text.rs`, `crates/ops/src/edit/text/block.rs`: an item of a list is a paragraph though its mark stands apart from its words (`list_mark`), and set anew it keeps that distance.
- `crates/ops/src/edit/redact.rs`, `crates/ops/src/edit/text.rs`: letters' widths a font leaves out are taken from the renderer (`drawn_widths`), not guessed.
- `crates/ops/src/edit/annots.rs`: a highlight, underline or strike-through is read in the colour and opacity it's drawn with (`shown_paint`).
- `crates/ops/src/edit/redact.rs`: text in fonts with character maps of their own, and set downwards, is read by the renderer (`read_codes`); a graphics state's font is followed; each content has its own fonts by name.
- `crates/ops/src/pdf/parse.rs`: page content with odd numbers and operators inside arrays is read as the renderer reads it (`content`, `odd_number`).
- `crates/ops/src/edit/stamp.rs`: letters outside ASCII have their fonts' own widths. `add_content` closes what a page's own content leaves open, and drops its `Q`s that close nothing.
- `crates/ops/src/edit/form_author.rs`: an appearance without its type is given it; `flatten` draws the values no program has drawn yet, and leaves hidden fields unseen.
- `crates/ops/src/edit/journal.rs`: `keep`, which keeps an encrypted document's unsaved changes sealed on the desktop as well.
- `crates/ops/src/edit/mod.rs`, `crates/ops/src/print/mod.rs`: a page box without a size counts as none, as it does on screen; such a page printed blank.
- `crates/core/src/ocr.rs`: cancelling recognition doesn't wait for the system's recogniser.
- `crates/core/src/hayro/text.rs`: letters of the scripts of India stored as they're drawn are read as they're spelled (`as_spelled`, `joiner_last`); a glyph for joined letters with one stand-in letter has the text its content gives it (`stand_ins`).
- `crates/ops/src/edit/scripts.rs`: each glyph of shaped text has its own letters, and clusters they don't spell are marked with their text (`own_text`, `spelled`); a string before a raised mark is closed.
- `crates/core/src/hayro/render/path.rs`: a dashed line with too many dashes even in view is drawn whole (`visible_dashes`).
- `crates/core/src/hayro/render/canvas.rs`, `render/mod.rs`: paths over a billion pixels across are cut into lines (`cut_down`). `render/paint.rs`: every kind of mesh stops when cancelled.
- `vendor/hayro-syntax/src/content/mod.rs`: looking ahead from an inline image goes two deep (`AHEAD`). `vendor/hayro-syntax/src/filter/ccitt.rs`: a fax picture far higher than its data can fill is made small (not in `hayro-syntax.patch`).
- `vendor/hayro-font/src/true_type.rs`: widths that start past the last one-byte letter are none (`read_widths`; not in `hayro-font.patch`).
- `crates/export/src/doc.rs`: a line of code is indented 200 spaces at most.
- `crates/core/src/search.rs`: vowel signs of the scripts of South and Southeast Asia count as letters (`spells`).
- `crates/ops/src/edit/redact.rs`: text elsewhere is compared with its marks taken apart and without joiners (`norm`).
- `crates/ops/src/edit/text.rs`: a run says where its baseline is.

Lines we change carry a comment starting `AxPDF:`.

## Taking a newer version

Copy the same folders from the new commit, apply the changes above again, run
`cargo test --workspace`, and update the commit named here.
