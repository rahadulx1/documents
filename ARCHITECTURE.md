# Documents: architecture

A desktop PDF reader and editor in the style of Foxit PDF Editor (once called PhantomPDF), for **Windows and macOS**.
Called AxPDF until 0.5.5. Written as a plan before anything was built, and corrected to match what is there now. What was measured is in [docs/phase0-results.md](docs/phase0-results.md); numbers marked "target" are goals.

The order of work is in [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md).

## 1. What matters most

Taken from what you asked for in Axcel. Correct anything that is wrong.

1. **Fast with very large files.** Thousands of pages, big scans and heavy drawings must open quickly and scroll smoothly.
2. **The window never freezes.** Anything that can take over 50 ms runs in the background, with progress and Cancel.
3. **Everything shown works.** No dead buttons and no "coming soon". An unfinished feature stays out of the ribbon.
4. **Windows and Mac behave the same.** Same features and same shortcuts (Ctrl on Windows, Cmd on Mac).
5. **Never damage a document.** If something can't be kept, the app says so before saving.
6. **Familiar and modern.** A Foxit-like ribbon, light and dark mode for the app *and* the pages, restrained animation.
7. **Private.** No account and no telemetry; documents are never uploaded.

## 2. The main decision: what to build on

Writing a PDF engine from nothing would take most of the effort and still be the weakest part. Four routes were considered.

| Route | For | Against |
|---|---|---|
| **A. Darkline's engine + our own interface** (chosen) | Pure Rust, MIT/Apache-2.0. Covers most of the list in section 3. Its rules forbid the engine crates from depending on its interface, so the two can be separated | First published this month, and one person wrote nearly all of it. Its rules keep automated tests to a minimum, so we must add our own |
| B. Fork all of Darkline | Quickest first release | Its interface is not a ribbon, and it is built on a different toolkit from Axcel. We would rewrite the interface anyway |
| C. Fork PdfCraft | MIT/Apache-2.0. Separate crates for XFA, redaction, signing and page-standard checks | 4,880 open issues, 617 of them labelled as bugs. Uses another toolkit (egui). ArtCraft branding must be removed |
| D. PDFium + our own editing | The engine in Chrome; very widely tested | C++, not thread-safe, so parallel pages need several processes. It can replace the text of one piece, but has no paragraph reflow. We would write signing, redaction, OCR and forms design ourselves |

**Choice: A.** Use Darkline's engine crates, and reuse Axcel's ribbon, dialogs, themes, shortcuts and packaging for the interface.

- **PDFium was meant as a second opinion on drawing.** Apple's engine and Poppler were used for that instead.
- **PdfCraft is the fallback source** for single features, XFA forms above all.
- **This choice is tested before it is final.** Phase 0 has pass/fail checks. If Darkline's engine fails on real files, C is tried next, then D. The interface talks to the engine through one narrow layer (section 5), so a swap doesn't discard the interface work.

**How it turned out:** the engine passed Phase 0 and route A was kept. Its faults found since then are fixed in our copy and listed in `engine/UPSTREAM.md`.

## 3. Features against Foxit

"Engine" means the work underneath is Darkline's; it is held to our own tests. Everything marked 1.0 is in the app.

| Area | Feature | Starting point | Version |
|---|---|---|---|
| **Read** | Tabs, split view, continuous/single/two-page, zoom, full screen, thumbnails, bookmarks, layers, attachments, search, dark pages | Engine + new interface | 1.0 |
| **Edit** | Change text in place with paragraph reflow; move, resize and replace images and shapes; add text and images; links | Engine | 1.0 |
| **Organise** | Merge, split, insert, delete, extract, replace, rotate, crop, reorder by dragging, also between files | Engine | 1.0 |
| **Page marks** | Headers and footers, page numbers, Bates numbers, watermarks, backgrounds | Partly in engine | 1.0 |
| **Comment** | Highlight, underline, strikeout, notes, text boxes, shapes, drawing, stamps, replies, comment list | Engine | 1.0 |
| **Forms** | Fill, design, detect fields, calculate, import and export data, flatten | Engine; field detection to verify | 1.0 |
| **Protect** | Passwords, permissions, true redaction, search and redact, remove hidden data | Engine | 1.0 |
| **Sign** | Drawn or typed signature; certificate signatures and checking | Engine | 1.0 |
| **OCR** | Searchable scans, offline | Engine | 1.0 |
| **Convert** | To Word, Excel, text, Markdown, images; from images and scanner | Engine | 1.0 |
| **Compare** | Two versions side by side with changes marked | Engine | 1.0 |
| **Print** | Page range, scaling, booklet, several pages per sheet, comments on or off | Engine + Axcel's print work | 1.0 |
| **Measure** | Distance, perimeter, area, with scale | Code for it is in the engine; to verify | 1.0 |
| **Reduce size** | Compress images, remove unused parts | Engine | 1.0 |
| **OCR editing** | Turn a scan into editable paragraphs | New work | 1.1 |
| **Batch** | Run a saved list of steps on many files | New interface over the engine | 1.1 |
| **Standards** | Check and create PDF/A; accessibility tags and checks | Code for PDF/A is in the engine; to verify against veraPDF | 1.1 |
| **Convert more** | To PowerPoint, HTML, RTF; from Word and Excel where Office or LibreOffice is installed | New | 1.1 |
| **Portfolios** | Open and create | New | 1.2 |
| **XFA forms** | Fill dynamic XFA forms | Evaluate PdfCraft's crate | 1.2 |
| **PDF/X, PDF/E, 3D** | Specialist print and engineering uses | 3D viewing in engine | On request |

**Not planned:** Foxit's cloud, AI assistant, eSign service, admin console, SharePoint/iManage and Microsoft AIP links. These are paid online services, not features of the editor.

**Known gaps in the engine**, by its authors' own list. Paragraph editing does not support:
- right-to-left or top-to-bottom text
- Arabic and Indic scripts (Bangla and Hindi included)
- text inside reusable page parts (Form XObjects)
- paragraphs on turned pages, which are edited a line at a time

The app must refuse such an edit with a clear reason, never produce broken text. If you need one of these scripts, it becomes a 1.0 task (question 2 in the implementation plan).

## 4. Performance targets

Two reference machines: this Mac (M2, 8 GB) and your Windows PC. **An 8 GB machine is the baseline on purpose.**

| Test file | Contents |
|---|---|
| Book | 5,000 pages of text and pictures |
| Scan | 1,000 pages at 300 dpi, about 1 GB |
| Drawing | One large page with 500,000+ lines |
| Form | 200 pages, 5,000 fields |

| Action | Target |
|---|---|
| App start to usable window | under 1 s |
| Book or Scan: first page readable | under 0.5 s |
| Drawing: first complete picture | under 2 s, rough picture under 0.5 s |
| Scrolling | 99% of frames on time at 60 Hz, and at 120 Hz where the screen has it |
| Jump to any page | rough page next frame, sharp under 150 ms |
| Zoom | moves at once, sharp under 200 ms |
| Typing in page text | under 30 ms to screen |
| Search 5,000 pages, first time | first results under 0.5 s, all under 5 s |
| Search again | under 100 ms |
| Save a small change to the 1 GB scan | under 1 s |
| Merge 100 files, 5,000 pages in total | under 10 s |
| Memory, Book open | under 400 MB |
| Memory, Scan open | under 700 MB, whatever its length |
| Idle | under 0.5% of one core |
| Longest time the window may be held | 50 ms, for any command |

The comparison with Foxit is still to be made: it needs a Windows PC that has it. A target that proves wrong is changed in this file with the reason, not dropped silently.

## 5. Structure

```text
 Window (GPUI)               Document service              Worker threads
 ribbon, pages, panels        one per open file             draw, search, OCR,
      |                             |                        export, compress
      |-- Command ----------------->|-- job + cancel ------------->|
      |<- Snapshot (read-only) -----|<- result + revision ---------|
      |                             |
      |<- finished tiles ----------------------------------------- |
                                    |-- save, recovery file --> disk
```

- The window sends commands and draws from a read-only snapshot. It never waits for a lock, a file or the engine.
- Only the document service changes a document, so two changes can't collide.
- Every job carries a revision and a cancel mark. Late results for an old revision are discarded.
- A crash in one page or one job is caught: that page shows an error and the rest keeps working.

### Workspace

```text
crates/
  documents/             the program: window, ribbon, pages, panels, dialogs, shortcuts
  documents_core/    one open file: commands, undo, saving, recovery, printing, conversion
engine/
  crates/            Darkline's engine: core, export, js, ocr, ops, pdf3d, scan, sign
  vendor/            libraries under it that needed changes, each with its patch
  UPSTREAM.md        the commit it was taken from and every change we made
docs/                limits, shortcuts, guides for testing
tools/               installers and releases
```

- Everything the window asks of a document goes through `documents_core`, on that document's own thread.
- `documents_core` and `engine/` never depend on GPUI, so everything can be tested without a window.
- There are two crates of ours, not the seven first planned: the window's parts share so much that separate crates only added walls. The engine's types are used directly for the same reason, so changing the engine would mean changing `documents_core`.

### What came from Axcel

Its look, its way of handling shortcuts, and its packaging were used as models. The code was written anew, because Axcel's is part of its workbook window.

## 6. Documents and undo

A document is **the original file, untouched, plus an ordered list of changes**.

- The original is read in place and only the needed parts are decoded, so a 1 GB file doesn't need 1 GB of memory.
- Each change is stored as the new version of the few objects it touched. A snapshot is cheap because unchanged parts are shared.
- Undo removes the last change; redo puts it back. Page moves, comments, text and form edits all share one history.
- Undo has a memory limit based on the computer's **total** memory. (Axcel first used free memory, which allowed too few undos on your PC.)

**Files that change underneath us:** a file on a network, USB or cloud-synced drive can vanish while it is being read. Those are first copied to a private local file. Local files are read in place, and released just before being replaced, because Windows doesn't allow replacing a file that is mapped.

## 7. Drawing pages

1. **Layout first.** Page sizes are read without drawing, so the scroll bar is right immediately and pages never jump.
2. **Rough, then sharp.** A small picture of the page appears first and sharp tiles replace it.
3. **Tiles.** A page is recorded once as a list of drawing steps and replayed for each tile. Only visible tiles and a small margin are drawn.
4. **Order of work:** visible tiles, then the scroll direction, then thumbnails. Work for pages scrolled past is cancelled.
5. **Limits.** Finished tiles are kept within a memory limit and the oldest are dropped, from graphics memory too.
6. **Dark pages.** Colours are changed when a page is drawn; photographs keep their colours.

This was the largest technical risk, because Darkline draws with its own toolkit. In GPUI at most 0.6% of frames came late, on any of the large files.

## 8. Editing text

PDF stores positioned letters, not paragraphs, so this is the hardest feature to get right.

1. Letters are grouped into lines and paragraphs. The outline is shown so a wrong guess is visible, and paragraphs can be joined or split by hand.
2. The edited paragraph is laid out again with its original font, size, spacing and alignment.
3. Many PDFs contain only the letters they use. If a typed letter is missing, the app looks for the same font on the computer. If it isn't there, it uses the closest match **and says so**.
4. The new text replaces the old text in the page itself. Nothing is covered with a white box.
5. An edit the engine can't do safely is refused, with the reason.

## 9. Saving

| Situation | How it is saved |
|---|---|
| Ordinary changes | Added to the end of the file; the original bytes stay. Fast at any size |
| Signed document | Added to the end only, with a warning first if the change would invalidate the signature |
| **Redaction, removing hidden data, changing a password** | **Whole file rewritten.** Otherwise the removed text would still be in the older part of the file |
| Reduce size, repair | Whole file rewritten |

Every save, in this order:
1. Write to a new file next to the original.
2. Open that file again and check it: page count, changed pages, signatures.
3. Replace the original in one step. If any step fails, the original is untouched.

Unsaved changes also go to a recovery file every few seconds and are offered after a crash. For a document with a password it is encrypted with the document's own key. A redaction of pictures not yet saved is not kept, since the file would hold what was taken out.

## 10. Redaction

A black box over text is not redaction. Published research on 11 redaction tools found two that left the text in the file, and showed that exact letter spacing can give away removed words ([PoPETs 2023](https://petsymposium.org/popets/2023/popets-2023-0069.pdf)). So the app must:

- delete the text, line art and image pixels underneath
- remove the same words from everywhere else the document holds them: first the places known to repeat what pages say (the OCR layer, comments, bookmarks, form values, metadata, accessibility text), then everything the document reaches, whatever it is called
- say what it did not look into: attached files, and words under three letters
- not leave the exact width of the removed words behind in the letter spacing
- rewrite the whole file, reopen it, and check that its pages say no more than they should before reporting success

If the check on the open document fails, nothing is changed. If the check on the saved file fails, the app says not to share it. `crates/documents_core/tests/redaction.rs` hides one word in over 50 places and looks for it in the raw file afterwards.

## 11. Safety with untrusted files

PDFs often come from strangers.

- The engine is Rust. Limits on decoded size, nesting and drawing time stop files built to exhaust memory.
- Scripts in PDFs can only calculate and check form fields. They get no files, no network and no other programs.
- A PDF can't start a program. A web link shows its real address before opening.
- The app goes online only to have a certificate signature's time confirmed, when that is chosen. *Updates* opens the releases page in the browser.
- Certificate passwords are never saved, and private keys stay in the Windows or macOS key store where possible.

## 12. OCR

Offline: the recogniser built into macOS (Vision), and on Windows the one built into Windows. The results can differ a little between the two. Languages beyond Latin letters aren't tested.

## 13. Interface

```text
+--------------------------------------------------------------------------+
| [save undo redo]        Report.pdf - Documents        [search commands]  _ □ x|
| File | Home | Edit | Organize | Comment | Convert | Form | Protect | View |
| [Hand][Select] | [Edit text][Add text][Image] | [Highlight][Note] | [OCR] |
+----+---------------------------------------------------+-----------------+
| Pg |  Report.pdf   | Contract.pdf   | +                |  Format         |
| Bk |  +---------------------------------------+         |  Font, size,    |
| Cm |  |                                       |         |  colour of the  |
| Ly |  |               page                    |         |  selected item  |
| At |  |                                       |         |                 |
| Sg |  +---------------------------------------+         |                 |
+----+---------------------------------------------------+-----------------+
| < 12 / 5000 >        [single][continuous][two pages]        - 125% +     |
+--------------------------------------------------------------------------+
```

- Ribbon tabs follow Foxit's grouping, with our own icons and words. **No Foxit names, icons or artwork are copied.**
- The left strip opens Pages, Bookmarks, Comments, Layers, Attachments and Signatures. The right panel shows only what applies to the selected item.
- Theme for the app and theme for the pages are separate choices.
- Motion: panels and hover states only, short, and off when the system asks for reduced motion. Turning pages and typing are never animated.
- Every command can be reached from the keyboard and by a screen reader.

## 14. Licences and ownership

- Darkline and PdfCraft are "MIT or Apache-2.0": free to use, change and sell, **if their licence texts and credit stay**.
- Darkline's names and logos are not used. PdfCraft asks forks to remove the ArtCraft names and logos.
- The engine is brought in as **one plain commit without its history**, so its authors don't appear in your GitHub contributor list as happened with Axcel. They are credited in the README and `NOTICE`.
- MuPDF (AGPL) and `pdf_signer` (GPL) are not used: their terms would force this app's licence.
- Every push checks all dependency licences.

## 15. Main risks

| Risk | What we do |
|---|---|
| GPUI can't show tiles fast enough | Tested first in Phase 0. Fallbacks: larger tiles, or drawing pages directly on the graphics card |
| The engine is new and mostly one person's work | Fixed commit, our own large test set, and able to maintain it ourselves if the project stops |
| Pages drawn wrongly | Every test page is compared with PDFium's drawing |
| Text editing damages a layout | Refuse rather than guess; compare the rest of the page before and after |
| Redaction leaves something behind | Section 10's check, and tests that search the raw file |
| Too much for one release | Phases with previews; 1.1 and 1.2 are already separated |
| Building needs too much memory on the 8 GB Mac | GitHub's machines do release builds; old build files are deleted with each new build |

## Sources

[Darkline](https://github.com/anomalyco/darkline) ([agent rules](https://github.com/anomalyco/darkline/blob/HEAD/AGENTS.md), [plans](https://github.com/anomalyco/darkline/blob/HEAD/docs/plans.md)) · [PdfCraft](https://github.com/storytold/pdfcraft) · [hayro](https://github.com/LaurenzV/hayro) · [PDFium on threads](https://groups.google.com/g/pdfium/c/HeZSsM_KEUk) · [PDFium saving](https://pdfium.googlesource.com/pdfium/+/main/public/fpdf_save.h) and [editing](https://pdfium.googlesource.com/pdfium/+/main/public/fpdf_edit.h) · Foxit data sheets: [Editor](https://cdn01.foxitsoftware.com/pub/foxit/datasheet/phantom/en_us/Foxit-PDF-Editor.pdf), [Editor Pro](https://cdn01.foxitsoftware.com/pub/foxit/datasheet/phantom/en_us/Foxit-PDF-Editor-Pro.pdf) · [Redaction research](https://petsymposium.org/popets/2023/popets-2023-0069.pdf)
