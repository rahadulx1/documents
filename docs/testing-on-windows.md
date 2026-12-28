# Testing Documents on Windows

There are two parts. **Part 1** is done by a person, with the installed app and no
programming tools. **Part 2** is for Claude Code on the same PC: it runs the
automated tests and the measurements. Do either one, or both. Both end in the same
[report](#report).

You need 64-bit Windows 10 or 11. Always work on **copies** of your documents.

# Part 1: by hand

## 1. Get your test documents ready

Put copies in one folder, for example `C:\pdf-test`. The more of these, the better:

- a very large one: many pages, or hundreds of megabytes
- a Bangla one made in Microsoft Word (*Save as*, PDF)
- a scan
- a form to fill in
- a drawing or plan with a scale
- two versions of the same document

`docs/sample.pdf` in this repository does for the simple steps.

## 2. Install

1. Download `documents-…-windows-x86_64-setup.exe` and `SHA256SUMS` from the
   [Releases page](https://github.com/rahadulx1/documents/releases).
2. In PowerShell, in the download folder:

   ```powershell
   Get-FileHash .\documents-*-setup.exe -Algorithm SHA256
   Get-Content .\SHA256SUMS
   ```

   The setup file's code must be the same in both. Capital and small letters don't matter.
3. Run the setup file. Windows says it protected your PC, because the app isn't
   signed yet: choose *More info*, then *Run anyway*.
4. Start Documents. *Help*, *About* shows the version: write it down.

## 3. Try everything

Tick what works. For anything else, note its number and go on with the next.

### Start and open

- [ ] **1.** The window shows within about a second. Text and icons are sharp, also when Windows' display scale is 125% or 150%.
- [ ] **2.** In Explorer, right-click a PDF, *Open with*, Documents: it opens. Do the same with a second PDF: it becomes a tab in the window that is there, and the window comes to the front, also when it was minimised.
- [ ] **3.** Open three documents with Ctrl+O. Ctrl+Tab and Ctrl+Shift+Tab go between them.

### Read

- [ ] **4.** Open your largest document. The first page shows at once.
- [ ] **5.** Scroll through it as fast as you can, then drag the scroll bar to the end. The window never freezes or turns white with "Not responding".
- [ ] **6.** Ctrl with the mouse wheel zooms around the mouse. The page is sharp again soon after.
- [ ] **7.** Ctrl+F finds a word, F3 goes to the next match, Shift+F3 to the one before.
- [ ] **8.** *View*: two pages, split view, full screen (F11, then Esc).
- [ ] **9.** *View*, *Dark*, then *Dark pages*. Everything stays readable. *Light* changes it back.
- [ ] **10.** Select text, copy it, and paste it into Notepad: it is the same.
- [ ] **11.** Print one page (Ctrl+P). The paper looks like the screen.

### Comment

- [ ] **12.** Highlight a line, add a note, a text box, an arrow and a stamp.
- [ ] **13.** Save, and open the file in another PDF reader: all of them are there.

### Edit

- [ ] **14.** Ctrl+E, click a paragraph and type in the middle of it. The lines break again and the font stays the same.
- [ ] **15.** Change its size and colour, and make it bold.
- [ ] **16.** Move and resize a picture. Add one of your own.
- [ ] **17.** Ctrl+Shift+F replaces a word in the whole document.
- [ ] **18.** Ctrl+Z takes back each step, Ctrl+Y brings it back.
- [ ] **19.** Save over the document several times while it is open. Close it and open it again: everything is there.

### Bangla

Use the document from Word, with your usual Bangla keyboard.

- [ ] **20.** It looks the same as in Word or in another reader.
- [ ] **21.** Ctrl+F finds a Bangla word, also one with joined letters such as ক্ষ, ন্ত্র or র্ক.
- [ ] **22.** Ctrl+E, type Bangla into a paragraph. Letters join as they should, and Backspace takes away one sign at a time.
- [ ] **23.** Add a new Bangla text with *Add text*. Save, open again, and search for it.
- [ ] **24.** Copy Bangla text from the page into Word: it is the same.
- [ ] **25.** Replace a Bangla word with another in the whole document.
- [ ] **26.** Recognise a scan of a Bangla page (*Convert*, *Recognise*). Add Bangla first in Windows' Settings, *Time & language*, *Language*. This has never been tried on Windows: write down whether Bangla is offered at all, and how good the result is.

### Pages

- [ ] **27.** *Organise*, *All pages*: move, turn and delete pages. Undo it.
- [ ] **28.** Join two files, take some pages out as a new file, and split a file.
- [ ] **29.** Add page numbers and a watermark, then remove them.

### Forms

- [ ] **30.** Fill in a form with only Tab, Space, the arrows and Enter.
- [ ] **31.** *Forms*, *Add*: draw a new text field and a drop-down list. A name already used by another field is refused.
- [ ] **32.** Save, and open it in another reader: what you filled in is there.

### Protect

- [ ] **33.** Mark a word with *Find, mark*, apply, and save as a new file. Search the new file for the word in another reader: it is gone.
- [ ] **34.** Protect a copy with a password. It asks for it when opened, here and in another reader.
- [ ] **35.** Make a signature and place it on a page.
- [ ] **36.** Make a certificate, sign a copy with it, and choose *Check*. It says that the certificate isn't confirmed; that is right for one you made yourself.

### Convert and compare

- [ ] **37.** Recognise the text of an English scan, cancel halfway, start again, and then search for a word in it.
- [ ] **38.** Export to Word and to Excel, and open both files there.
- [ ] **39.** *Smaller* makes a copy that is smaller and still looks right.
- [ ] **40.** Compare two versions. F8 goes to the next difference.
- [ ] **41.** Scan a page, if there is a scanner on your network. Scanners on a cable aren't found yet.

### Measure

- [ ] **42.** Set the scale of a drawing from a known length, then measure a distance and an area.

### Keys

- [ ] **43.** Go through [shortcuts.md](shortcuts.md). They should do the same as on the Mac.
- [ ] **44.** Without the mouse: F6 goes round the page, ribbon, side panel and status bar; Tab and Enter work the controls.
- [ ] **45.** With Narrator on, the steps "By hand" in [testing-accessibility.md](testing-accessibility.md).

### When things go wrong

- [ ] **46.** Change a document that has been saved before, wait a minute, and end Documents in Task Manager. Start it again: it offers to recover the changes.
- [ ] **47.** Close a changed document: it asks whether to save.
- [ ] **48.** Uninstall and install again. Your settings are still there.

Before you report something, look in [limitations.md](limitations.md): it may be
known already.

## 4. Compare with Foxit

Only if you have Foxit PDF Editor. Use the same documents, and restart the PC before
each program so that neither has the files in memory already. Do each step three times
with a stopwatch and write down the middle time.

| | Documents | Foxit |
|---|---|---|
| Start the app, until it can be used | | |
| Open the largest document, until the first page is readable | | |
| Go to the last page, until it is sharp | | |
| Search for a word that isn't in it, until it says so | | |
| Save after adding one highlight | | |
| Memory in Task Manager with that document open | | |

Then, for your most difficult documents: does any page look different? Which edit is
easier in Foxit, or only possible there?

# Part 2: for Claude Code

Make a clone on the PC:

```sh
git clone https://github.com/rahadulx1/documents.git
```

Open Claude Code in that folder and say:

> Follow Part 2 of docs/testing-on-windows.md. My test documents are in C:\pdf-test.

---

Your job is to find out whether Documents works on this PC and how fast it is, and to
write that down. Most of the work on it was done on a Mac, so expect Windows to
differ, and trust what you see here over what this page says.

## Rules

- This repository is **public**. Never put the user's documents, their names, paths, text
  or pictures of them into the repository, a commit, an issue or the report. Call them
  "large scan, 1,200 pages, 800 MB".
- Work on copies. Leave the folder the user named as it is.
- Ask before you install anything, change a Windows setting, push, or publish.
- Never print or scan without asking.
- Don't weaken, skip or delete a test to make it pass.
- Close only programs you started, by process id.
- Report failures with their output. Say what you skipped, and why.

## 1. Set up

| Need | Check | Get it |
|---|---|---|
| Git for Windows, with Git Bash | `git --version` | <https://git-scm.com> |
| Rust | `rustc --version` | <https://rustup.rs> (the right version is chosen by itself) |
| C++ build tools and a Windows SDK | the first build links | Visual Studio Build Tools, *Desktop development with C++* |

Allow about 30 GB of free space for the build. If a build stops on a path that is too
long, clone nearer to the drive's root.

Run the commands of steps 2 and 3 in **Git Bash**: one test needs its `unzip`, which
PowerShell doesn't have. Git Bash writes `C:\pdf-test` as `/c/pdf-test`; the variables
below take `C:/pdf-test`.

Write down the Windows version, processor, memory, screen scale, and
`git rev-parse --short HEAD`.

## 2. The automated tests

```sh
cargo test --workspace --locked --no-fail-fast --features reader-core/ocr,reader-core/system-fonts,reader-ops/signing,reader-export/edit,reader-export/docx,reader-export/xlsx,reader-export/images,reader-export/files,reader-scan/pdf
```

These are the tests GitHub runs for every release, so all should pass. Run a failing test three
times by itself before you call it a failure, and say how often it failed: one that
fails now and then is a finding too.

`hostile.rs` and `long_scan.rs` do nothing here unless asked. Leave them: they
measure memory with a tool Windows doesn't have.

## 3. The user's documents

Skip this step if there are none. Copy them first, so nothing can touch the originals:

```sh
cp -r "C:/pdf-test" "$TEMP/documents-real"
export DOCUMENTS_REAL="$TEMP/documents-real"
```

| What it does | Command |
|---|---|
| Edits text, and writes each file anew; compares the pages before and after | `cargo test --release -p documents_core --test real_files -- --nocapture` |
| Takes a word out of the first pages and looks for it afterwards | `cargo test --release -p documents_core --test real_redact -- --nocapture` |
| Fills in and redacts forms | `cargo test --release -p documents_core --test real_forms -- --nocapture` |

These print what went wrong and may still end in `ok`: **read the lines with `bad` in them**.
"Refused" is no fault: Documents leaves alone what it can't change safely.

Then every command, on the largest document, looking for anything that holds the window:

```sh
DOCUMENTS_HOLD="$TEMP/documents-real/<largest>.pdf" cargo test --release -p documents nothing_holds_the_window -- --nocapture
```

It fails when a command holds the window for more than 50 ms. Repeat those by name with
`DOCUMENTS_ONLY="<name>"`; report the ones that stay slow, with their times.

## 4. The app itself

Tell the user first: this takes the keyboard and the screen for about a minute, and
nothing else may be used meanwhile. It uses settings of its own.

In PowerShell, with the installed app:

```powershell
$exe = "$env:LOCALAPPDATA\Programs\Documents\documents.exe"
Test-Path $exe   # False: ask the user where it was installed
powershell -ExecutionPolicy Bypass -File tools\release\try-windows.ps1 -Exe $exe -Sample docs\sample.pdf -Out target\pictures
```

It opens a document, searches, turns a page, undoes it, and opens Properties and Print
without printing. **Look at each picture** in `target\pictures`: sharp text, no
cut-off words, nothing overlapping. If a `crash.log` is there, it goes into the report.

Then what it uses while nothing happens (target: under 0.5% of one core). Close Documents
first: started a second time, it hands its document to the window that is open and ends.

```powershell
$app = Start-Process $exe -ArgumentList (Resolve-Path docs\sample.pdf) -PassThru
Start-Sleep 30; $app.Refresh(); $before = $app.CPU
Start-Sleep 60; $app.Refresh()
"{0:N2}% of one core, {1:N0} MB" -f (($app.CPU - $before) / 60 * 100), ($app.WorkingSet64 / 1MB)
Stop-Process -Id $app.Id
```

The other targets are in [ARCHITECTURE.md](../ARCHITECTURE.md), under "Performance
targets". Part 1 checks them by eye.

## 5. Finish

Delete `$TEMP/documents-real`. Fill in the report below as `docs/windows-report.md`, show
it to the user, and ask whether to push it. Don't fix anything unless the user asks.

# Report

Copy this and fill it in. If anything crashed, add the end of
`%APPDATA%\Documents\crash.log`. That file stays on your computer; read it before you
share it, as it may hold a document's name.

```markdown
# Windows report

Documents version (or commit):
Windows version:
Processor, memory:
Screen size and scale:

## Problems

### 1. <what is wrong, in one line>
- Step number:
- What I did:
- What I expected:
- What happened:
- Every time, or now and then:
- The document: pages, size, made with which program

## Automated tests
Passed, failed, and the output of each failure:

## Speed
Commands that held the window for more than 50 ms:
Processor and memory while idle:

## Compared with Foxit
The table, and what looked or worked better there:

## Not tried, and why
```

This repository is public, so leave out names and contents of private documents.
