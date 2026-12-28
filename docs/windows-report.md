# Windows report

Documents version (or commit): 0.6.1, the released setup file (checksum matches); guide at `50a0c3a`
Windows version: Windows 11 Pro, 10.0.26300
Processor, memory: Intel Core i3-1315U (6 cores, 8 threads), 16 GB
Screen size and scale: 1920 x 1080, 125%

Done by Claude Code on 2026-12-28 with the installed app and real key presses.

## Problems

### 1. A document with a sideways page opens with its first page partly off the screen
- Step number: 19 (opening a saved document again)
- What I did: turned page 3 of `docs/sample.pdf`, saved, ended the app, opened the file again.
- What I expected: page 1 fitted to the width, as before the turn.
- What happened: "Fit width" is on at 123%, but page 1 starts far to the right, with an empty strip on its left and its right side cut off.
- Every time, or now and then: seen once, not repeated.
- The document: 3 pages, 2 KB, two upright and one sideways.
- Likely cause, from reading the code only: a tab opens with `x: 0.0` (`crates/documents/src/app.rs:282`), while the layout is as wide as the widest page (`layout.rs`, `widest`).

### 2. Uses more than the target while idle, if the target is per core
- Step number: Part 2, step 4
- What I did: left `docs/sample.pdf` open without touching it.
- What I expected: under 0.5%.
- What happened: 1.39% of one core over 45 s with one copy open; 1.0-1.7% each with three copies open (three slices of 14 s). That is about 0.2% of the whole processor, which meets the target if it is meant that way. The guide's command prints the share of one core and `ARCHITECTURE.md` says only "0.5% CPU".
- Every time, or now and then: every time.

### 3. Esc did not close the replace panel after Replace all
- Step number: 17
- What I did: Ctrl+Shift+F, reached *Replace all* with Tab, Enter, then Esc once.
- What I expected: the panel closes.
- What happened: it stayed open, also after going on to other pages and saving.
- Every time, or now and then: seen once, not repeated. A second Esc was not tried.

Known already (`limitations.md`): replacing a word in the sample ran its three short lines together into one paragraph.

## What worked
- The installer, without an administrator.
- `try-windows.ps1`: all 12 steps, no crash. All pictures looked at: text sharp, nothing overlapping.
- Find, replace in the document, turn a page, undo, select all, Properties, the Print window.
- Save: the new word and the turned page are in the file, read back outside the app.
- Closing a changed document asks whether to save.
- After ending the app by force, the next start offers the unsaved change. *Recover* itself was not pressed.
- A made-up book of 5,000 pages, 18 MB, text only: opens, goes to the last page, and finds a word that is only there.

`try-windows.ps1` takes no account of the screen scale: at 125% its pictures miss the right and bottom of the screen.

## Automated tests
Not run: they need the C++ build tools, which this PC doesn't have.

## Speed
Commands that held the window for more than 50 ms: not measured, needs a build.
Processor and memory while idle: see problem 2; 101 MB.
Start: a window after 0.1 s. When it could first be used was not measured.
Memory with the 5,000-page book: 139 MB opened, 187 MB after searching (target: under 400 MB).
Search of all 5,000 pages: done within the 5 s waited; not timed closer.

## Compared with Foxit
Not done: Foxit isn't installed.

## Not tried, and why
- Real documents, large scans, drawings, Bangla: there was no folder of test documents.
- Comments, editing text by typing, pictures, forms, redaction, passwords, signatures, recognising text, export, compare, measuring: not covered in this run.
- Printing and scanning: not without asking.
- Copying text: it would have replaced what was on the clipboard.
- Narrator, light mode, other screen scales, uninstalling.
