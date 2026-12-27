# Documents: implementation plan

How [ARCHITECTURE.md](ARCHITECTURE.md) is built. The phases are kept as they were planned; this is where they stand.

| Phase | State |
|---|---|
| 0 to 6 | Done. 0.5.0 is the first published preview |
| 7 | In progress. Done: speed of every command on the large files (Mac), keyboard and screen reader, every ribbon button, guides, installers |
| | Bangla editing done, but its scans can't be recognised: macOS doesn't read Bangla yet, and Windows is still to be tried. Still to do: 24 hours of damaged files, a comparison with Foxit, use on a real Windows PC |

**Done differently than planned:** pushes are tested on Windows only and releases on both systems, because a Mac at GitHub uses up a private repository's minutes ten times as fast; drawing was compared with Apple's engine and Poppler instead of PDFium; the three OCR engines weren't compared.

**How it works:** eight phases. Each ends in something you can run and a list of checks that must pass on **both Windows and Mac**. From Phase 2 on, each phase ends with a preview release, so you can test on your Windows PC and send back a report, as with Axcel. There are no dates here, because the engine hasn't been tried yet; Phase 0 gives a basis for them.

| Phase | Result | Preview |
|---|---|---|
| 0 | Proof that the engine and interface work together, fast enough | none |
| 1 | Project, engine, test set, window with the ribbon | none |
| 2 | A complete, fast **reader** | 0.1 |
| 3 | Comments, page organising, safe saving | 0.2 |
| 4 | Editing text, images and objects | 0.3 |
| 5 | Forms, signatures, passwords, redaction | 0.4 |
| 6 | OCR, convert, compare, compress, measure, print extras | 0.5 |
| 7 | Speed, polish and full testing | **1.0** |

## Rules for every phase

**A feature is finished when:**
1. It works on Windows and Mac, by mouse and by keyboard.
2. It works in light and dark mode, and at 100%, 150% and 200% screen scaling.
3. It can be undone, and survives save, close and reopen.
4. The saved file opens without complaint in PDFium and passes `qpdf --check`.
5. It holds the window for no more than 50 ms on the large test files.
6. It has automated tests, and one for every bug found.

Otherwise it stays out of the ribbon.

**Every push** runs formatting, lint, tests on Windows and Mac, licence checks, drawing comparison on a small set, and the performance limits. A result over 10% slower is measured again on a real machine before it is accepted, because GitHub's machines vary.

**Repository habits carried over from Axcel:**
- Commits use your GitHub no-reply address and have no co-author lines, so you stay the only contributor.
- Automatic dependency branches are off; updates are done by hand each month.
- Old build files are deleted with each new build.
- Test files that belong to you are never uploaded or named in public.

---

## Phase 0: prove the risky parts

Throwaway code in a `spike/` folder. **Nothing else starts until this passes.**

| # | Task | Passes when |
|---|---|---|
| 0.1 | Collect test files: the four in the architecture plan, plus your real ones | Files are listed with size and page count. Generated ones can be recreated by a script |
| 0.2 | Fix a Darkline commit; build `core`, `ops`, `sign`, `ocr`, `export` without its interface | Builds and its tests pass on Mac and Windows |
| 0.3 | Check licences of everything it brings in, including the OCR models | Every item allows free redistribution, or has a replacement |
| 0.4 | **Show engine tiles in a GPUI window and scroll** | 99% of frames on time on both machines with Book, Scan and Drawing; memory stays level after 10 minutes |
| 0.5 | Measure open, search, save and memory from the command line | Within twice each target in the architecture plan |
| 0.6 | Draw 1,000 varied pages with the engine and with PDFium, and compare | No crashes. Every visible difference sorted into "ours is wrong", "PDFium is wrong" or "harmless" |
| 0.7 | Edit 50 paragraphs from 20 real files | At least 45 look right; the rest are refused with a reason, none damaged |
| 0.8 | Redact 30 samples and search the raw saved files | Nothing found, in any of them |
| 0.9 | Separate Axcel's ribbon, one dialog and the theme from its workbook window | They run in an empty window, and the remaining work is listed |
| 0.10 | Try the three OCR engines on 20 scans in your languages | A default chosen, with error rates written down |

**Decision at the end:**
- **All pass:** continue with route A.
- **0.4 fails:** try larger tiles, then drawing directly on the graphics card, before going on.
- **0.2, 0.5, 0.6 or 0.8 fails badly:** run the same checks on PdfCraft's engine, then PDFium.
- **0.7 fails:** the reader goes ahead, and Phase 4 is planned again with what was learned.

Results go into `docs/phase0-results.md`, and both plans are corrected to match.

## Phase 1: foundation

1. Create the repository: workspace, licences, `NOTICE`, README with credits, no-reply commit address. Private until you say otherwise.
2. Bring in the engine as one commit under `engine/`, with `UPSTREAM.md` recording the commit and every change we make.
3. Write `engine_api`: open, page sizes, draw tile, text, search, apply change, save. Implement it in `engine_darkline`.
4. Build `document`: commands, snapshots, cancellable jobs, undo.
5. Bring over `shell` from Axcel: window, title bar, ribbon, dialogs, menus, themes, shortcuts, settings.
6. Set up the test set, drawing comparison, performance limits, and Windows and Mac builds.
7. Add damaged and hostile files to the tests: cut short, looping, enormous when unpacked.

**Done when:** the app opens a PDF in a window with the ribbon on both systems, all checks run on every push, and no damaged file crashes it.

## Phase 2: the reader (0.1)

1. Page view: continuous, single, two-page; fit width and page; rotate view; smooth zoom; rough-then-sharp tiles.
2. Tabs, split view, full screen, several windows, recent files, reopening at the last page.
3. Panels: thumbnails, bookmarks, layers, attachments.
4. Select and copy text and images, including columns and tables.
5. Search with a result list, whole word, match case; search in all open files.
6. Links, go to page, back and forward.
7. Password-protected files.
8. Dark pages.
9. Printing: range, copies, scaling, both sides, several per sheet, booklet.
10. Installers, "Open with" registration on both systems, and a check for updates.

**Done when:** reading targets are met on both machines, and you can use it for daily reading.

## Phase 3: comments, pages and saving (0.2)

Saving comes before editing, because everything after depends on it.

1. Saving as in section 9 of the architecture plan: add-to-end, full rewrite, check before replace.
2. Recovery after a crash, tested by killing the app during edits and during saves.
3. Comments: highlight, underline, strikeout, note, text box, shapes, arrows, pen, eraser, stamps.
4. Comment list with replies, status, filter and sort; import and export (FDF/XFDF); summary.
5. Page organiser: drag to reorder, also between files; insert, delete, extract, replace, split, rotate, crop.
6. Merge many files, with a preview and bookmarks for each.
7. Headers, footers, page numbers, Bates numbers, watermarks, backgrounds.
8. Bookmark editing.

**Done when:** 1,000 random sequences of edit, undo, save and reopen give the expected document, and no killed save loses the original.

## Phase 4: editing content (0.3)

1. Find paragraphs and show their outlines; join and split them by hand.
2. Type, delete, select, copy and paste in page text, with reflow.
3. Font, size, colour, bold, italic, alignment, spacing.
4. Missing letters: the font on the computer, else the closest, with a message.
5. Add text; check spelling with the system's dictionary.
6. Images: add, move, resize, rotate, crop, replace, save out.
7. Shapes and other objects: select, move, colour, order, align, delete.
8. Links: add and edit.
9. Find and replace.
10. Scripts beyond left-to-right, if you need them (question 2).

**Done when:** a set of 200 edits on real files looks right. For each one, everything outside the edited paragraph is identical before and after.

## Phase 5: forms and protection (0.4)

1. Fill every field type; calculations and checks; highlight required fields; tab order.
2. Form designer: add, align, copy, name and set up fields; detect fields on a flat form.
3. Import and export form data; flatten.
4. Passwords and permissions (AES-256).
5. Signatures: drawn, typed or picture; certificate signing, visible or not, with timestamp.
6. Signature checking that says clearly **who signed, whether it changed since, and whether the certificate is trusted**.
7. Redaction: mark, search and mark, patterns such as emails and phone numbers, apply, verify.
8. Remove hidden data, with a list of what was found.

**Done when:**
- redaction tests find nothing in the raw files, including OCR text, metadata and earlier versions
- signed files check as valid in at least one other PDF program
- altered signed files are always reported

## Phase 6: OCR and conversion (0.5)

1. OCR for a page, a range or many files, with progress, Cancel and resume; straighten and clean scans.
2. Export to Word, Excel, text, Markdown and images.
3. Create from images, a scanner, the clipboard or a blank page.
4. Compare two versions, side by side and as a list; text and appearance separately.
5. Reduce file size, with the size before and after.
6. Measure distance, perimeter and area, with a scale.

**Done when:** a 1,000-page OCR can be cancelled and resumed, memory stays level throughout, and exported Word and Excel files open cleanly in Office.

## Phase 7: 1.0

1. Performance pass over every command on the largest files, on both machines, fixing anything over its limit.
2. Compare with Foxit on your Windows PC, if you have it, and publish the numbers, including where we are slower.
3. Full keyboard and screen-reader pass.
4. Hostile-file testing for at least 24 hours in total, with every crash fixed.
5. Check every ribbon button on both systems.
6. `docs/limitations.md`, a shortcut list, and a Windows testing guide.
7. Installers for Windows (`.exe` and `.zip`) and a universal Mac app (`.dmg` and `.zip`), with checksums.
8. Bangla, on both systems: text typed in it reads back, is found, copied and edited again as typed; lines and paragraphs in it from Word, browsers and macOS are edited; redaction, replacing and comments work in it; it's recognised in scans where the system can.

**1.0 ships only when** there is no known crash, no known loss of data and no known redaction or signature fault. Everything else known is listed in `docs/limitations.md`.

## After 1.0

- **1.1:** turn scans into editable paragraphs, batch steps, PDF/A and accessibility tags, PowerPoint/HTML/RTF export, PDF from Office files
- **1.2:** portfolios, dynamic XFA forms

## Testing

| Kind | What it catches |
|---|---|
| Engine tests without a window | Wrong results in editing, saving, search |
| Drawing comparison with PDFium | Pages that look wrong |
| Random sequences of edits | Faults in undo and saving |
| Damaged and hostile files | Crashes, runaway memory |
| Raw-file search after redaction | Leaks |
| Window tests, light and dark | Broken buttons, layout and shortcuts |
| Timing and memory limits | Slowdowns and freezes |
| Your report from the Windows PC | What only real use shows |

Slow suites are split and run side by side, so checks stay quick without skipping any.

## Questions for you

Work can start without the answers. The assumption is used until you say otherwise.

| # | Question | Assumption | What it changes |
|---|---|---|---|
| 1 | What are your largest or most difficult PDFs: scans, drawings, long books, forms? Can you put a few in one folder? | All four kinds | What gets tuned first |
| 2 | Which languages must be **edited and recognised**, for example Bangla or Arabic? | **Answered: English and Bangla for editing; every language for reading** | Bangla editing is part of Phase 7, below |
| 3 | Public and free like Axcel? | Yes, public from preview 0.1 | Licence and releases |
| 4 | Is there a feature you can't work without that is listed for 1.1 or later? | No | Order of phases |
| 5 | Is "Documents" fine as a name? | **Answered: Documents** (was AxPDF) | Several other apps have this name too |
| 6 | Do you have, or want, paid signing certificates from Apple and Microsoft-trusted sellers? | **Answered: none yet** | Without them, both systems warn people the first time they open the app |

## First steps once you say go

1. Tasks 0.1 to 0.3: test files, building the engine, licences.
2. Task 0.4: tiles in a GPUI window. It has the most power to change this plan, so it comes before any other code.
3. Tasks 0.5 to 0.10 side by side, then the decision.
