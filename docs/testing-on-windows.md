# Testing Documents on Windows

A check by hand of a release on a real Windows PC. The automated tests run on
Windows for every release; what they can't judge is how the app looks and feels.
You need 64-bit Windows 10 or 11. Work on copies of your documents.

## 1. Download and check

Take `documents-…-setup.exe` and `SHA256SUMS` from the Releases page. In PowerShell,
in the download folder:

    Get-FileHash .\documents-*-setup.exe -Algorithm SHA256
    Get-Content .\SHA256SUMS

Both must show the same code for the setup file.

## 2. Install and start

| Do | Expect |
|---|---|
| Run the setup file | "Windows protected your PC": choose *More info*, then *Run anyway* |
| Start Documents | Sharp text and icons, also on a screen with another scaling |
| Double-click a PDF, if you made Documents the app for them | It opens in the window that is already there |

## 3. Try

Tick each one; note any that behaves otherwise.

**Reading**
- [ ] Open your largest document. The first page shows at once, and scrolling fast never freezes the window.
- [ ] Ctrl+F finds a word; F3 goes to the next match.
- [ ] Ctrl with the wheel zooms around the mouse. F11 is full screen, Esc leaves it.
- [ ] View, Dark: the app and the pages change.
- [ ] Print a page.

**Changing**
- [ ] Highlight a line, add a note, save, and open the file in another reader: both are there.
- [ ] Ctrl+E, click a paragraph and type in it. Ctrl+Z takes it back.
- [ ] Move, turn and delete pages in Organise.
- [ ] Save over the document while it is open, several times.

**Forms and protection**
- [ ] Fill in a form with Tab, Space and the arrows only.
- [ ] Mark a word for redaction, apply, save, and search the saved file for it: it is gone.
- [ ] Protect a copy with a password and open it.

**Convert and measure**
- [ ] Recognise text on a scan, then search for a word in it. Cancel halfway and start again.
- [ ] Export to Word and Excel and open the files there.
- [ ] Compare two versions of a document. F8 goes to the next difference.
- [ ] Set a scale and measure a distance.
- [ ] Scan, if there is a scanner on your network.

**Keys**
- [ ] Every shortcut in [shortcuts.md](shortcuts.md).
- [ ] F6 goes round the page, ribbon, side panel and status bar; Tab and Enter press the controls there.
- [ ] With Narrator on, the steps "By hand" in [testing-accessibility.md](testing-accessibility.md).

## 4. Tell us

For anything that went wrong: what you did, what you expected, what happened, the
version from Help, and the document if you may share it. For slowness, also the
size of the document and its number of pages.
