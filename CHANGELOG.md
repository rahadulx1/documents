# Changes

## [0.6.2] - 2026-12-28

From trying Documents on a Windows PC:

- On Windows, a document opened from Explorer becomes a tab in the window that is already open, as on a Mac. Each got a window and a process of its own before.
- With one page on its side among upright ones, the upright pages started partly off the screen, with an empty strip beside them.
- Esc closes the search panel from its buttons too, not only from its fields. After *Replace all* it took a second Esc.
- On Windows, Documents no longer wakes at every refresh of the screen while nothing happens.

Also fixed: a document opened from the desktop was lost when the first window had been closed and another was still open, and a damaged font that starts at letter two billion took gigabytes of memory.

## [0.6.1] - 2026-12-28

Found by eight more hours of opening damaged documents:

- Choosing text to edit closed Documents in a document with a damaged gap between letters.
- Letters or lines of a damaged size, and fax pictures of a damaged height, took gigabytes of memory.
- Damaged pictures inside a page's text kept Documents busy for minutes, and damaged colour meshes went on being drawn after their page was left.

Also fixed: a new form field could be given the name of a field on another page.

## [0.6.0] - 2026-12-28

Bangla, as English:

- Bangla in a document is edited where it stands, whether Documents, a browser or macOS wrote it: words, looks, width and place. A paragraph that grows moves the text below it.
- Bangla typed into a document reads back, is found and is copied as it was typed. Some of its letters came back in another order before, or as others.
- Bangla in documents that store its letters in the order they're drawn (`আিম` for `আমি`) is read as it is spelled. This holds for the other scripts of India too.
- Find tells `গান` from `গন`: vowel signs are letters, not accents. A letter with a dot below is found however the document stores it, and Replace and redaction know it too.
- Backspace takes off one sign, not the whole joined letter. Bangla fonts are in the list of fonts, and Bangla words aren't called misspelled where the system has no dictionary for them.
- Text after a sign set higher or lower than its letter, as in `বন্ধু`, in Arabic and in Thai, was lost when it was typed into a document.
- A dashed line of a damaged width and length could take all memory.

## [0.5.5] - 2026-12-28

- The app is called **Documents** now; it was AxPDF. Settings and unsaved changes come along, and on Windows it takes the place of the earlier one. On a Mac, delete the old AxPDF from Applications.

Found by redacting a word in each of the first pages of more than a thousand real documents, and by hours of opening damaged ones.

- Redacting a word took out its whole line in documents whose fonts have character tables of their own or give no widths. Now only the word goes.
- Text set downwards, text in a font set through a graphics state, and text with slips in how its gaps are written couldn't be redacted (Documents said so and changed nothing).
- A drawing that draws itself, in a damaged document, kept Documents busy for ever; a fax picture with a damaged width took 3 GB. Both show at once now.
- Text whose font isn't in the document could show in another font each time Documents started. Now it's the same one every time.
- A page the system's text recognition refuses, as it can when the computer is very busy, is tried once more.

## [0.5.3] - 2026-12-28

- The view can be turned without changing the document: *Turn the view* on the View tab, or Ctrl+Shift+L and Ctrl+Shift+R (⌘⇧L and ⌘⇧R).
- *Snapshot* on the Home tab copies any part of a page as a picture, at 200 dots to the inch.
- Closing a document gives its memory back to the system. On a Mac it stayed with Documents until the system ran short.
- A page whose size is damaged was shown but printed blank.
- *Join* says so when there is no paragraph above to join to.
- Each item of a list is a paragraph of its own: it's set over its lines again as you type, and the items below move down with their bullets or numbers.
- A highlight that says one colour and shows another changed to the first when the words under it were edited.
- A word after quotes, dashes or bullets in some documents couldn't be redacted (Documents said so and changed nothing).

## [0.5.2] - 2026-12-28

Found by comparing more than a thousand real documents before and after everything that writes them anew, and by thousands of random runs of edits, undo, saves and crashes.

### Forms

- Flattening a form lost the values of fields whose program had left drawing them to the reader, and showed the values of hidden fields.
- A button's caption could be cut off when printed or flattened.
- Fields on a page you deleted are no longer in the form's exported data before you save.

### Editing and saving

- Text, stamps and pictures added to a page weren't seen when the page's own drawing left something open.
- In a document with a page that can't be read, a change could go to the page next to the one meant. Such a document is now only read.
- Some damaged documents couldn't be saved. They are now written anew.
- Taking comments out under *Hidden data* also took links away, and form fields off the page.
- You are told when a copy of a signed document is without its signature.

## [0.5.1] - 2026-12-27

**If you redacted a document with 0.5.0, do it again from the original with this version.** 0.5.0 took the words off the page, but could leave copies of them elsewhere in the file.

### Redaction

- A redacted word is now also taken out of links, scripts, names of places, page labels, articles, and the choices, tips and names of form fields. A comment's picture of the word goes too.
- You are told when a marked word is too short to be looked for outside the pages.

### Without a mouse

- F6 goes from the page to the ribbon, the side panel and the status bar, Tab through their controls, the arrow keys through long lists, and Escape back to the page.
- Screen readers are told the name and state of every control, and the words of the pages shown.

### Fixed

- Unsaved changes to a document with a password are kept against a crash too, encrypted so that only its password opens them.
- Checking spelling, and marking a selection for redaction in a very long document, no longer hold the window up.
- Stopping text recognition works at once, also the first time, while macOS is still preparing it.
- The window opens inside small screens. Its title and the page controls could be cut off.
- Three kinds of damaged document no longer keep Documents busy for ever or fill the memory.

### Installing

- Windows: a .zip to use without installing.

## [0.5.0] - 2026-12-27

Text recognition, converting, comparing and measuring. 0.4.0 was held back by failed tests on Windows, so it was never published; this is the first published preview and has everything listed under 0.4.0, 0.3.0 and 0.2.0 too.

### Scans
- Recognise text on scanned pages, so they can be searched, selected and copied. It happens on your computer, goes on while you read, and can be stopped and gone on with later: pages already done are not read again.
- Straighten crooked scans.
- Scan straight into a new document.

### New documents and export
- Make a document from blank pages, pictures, or what was copied.
- Export to Word, Excel, plain text or Markdown, or save pages as pictures.
- Make a smaller copy, and see how small it gets before saving it.

### Compare
- Two versions side by side, with a list of what was added, removed or changed: words and comments, or how the pages look. F8 goes to the next difference; the list can be saved.

### Measure
- Distances, paths and areas, at a scale you set or take from a known length. Measurements are kept in the document as comments, and can be saved as a list.

### Fixed
- On Windows, saving over the open document failed.
- Choosing from a form's drop-down list with the arrow keys could turn the page instead.

### Known limits
- The languages that can be recognised are those the system can read; on Windows they are added in its language settings.
- On Windows only network scanners are found, not those on a cable.
- Pictures can be JPEG or PNG.
- Exported Word files are set to be edited: pages break at other places than in the PDF.
- A diagram drawn with boxes can be taken for a table when exporting.
- Recognising text needs about 450 MB of memory on a Mac while it runs, however long the document is.

## [0.4.0] - 2026-12-27

Forms, redaction, passwords and signatures. 0.3.0 was held back by a failed test on Windows, so it was never published. Neither was this one: see 0.5.0.

### Forms
- Fill in text, tick boxes, radio buttons, drop-downs and lists on the page, with the mouse or with Tab, Space and the arrows.
- Make forms: add, move, resize, copy, line up, name and delete fields, set their tab order, or have Documents find the places to fill in on a page.
- Read data from and write it to XFDF and CSV; clear a form; flatten it into the page.
- Sums and checks that a form makes with the usual built-in functions work.

### Redaction and hidden data
- Mark words, areas or whole pages, or find and mark words, email addresses, phone, card and bank account numbers, dates and web addresses.
- Applying takes the content out, not just out of sight: letters, unseen text over scans, parts of pictures and drawings, comments, and the same words in properties and bookmarks. Saving then writes the whole file new, without its earlier versions, and reads it back to check.
- Hidden data lists what a document holds besides its pages, and removes what you choose.

### Passwords
- Protect a document with AES-256, with a password to open it and another to limit printing, copying, changing and commenting; remove protection.
- A document's own limits are respected, and lifted with its permissions password.

### Signatures
- Draw or type your signature, or use a picture of it, and place it on a page.
- Sign with a certificate from a file or from this computer, or make one yourself; visibly or not; with the time confirmed by a time service if you want.
- Signatures are checked when a document opens, and a document changed after signing is always reported.

### Fixed
- On Windows, a save cut off at the wrong moment could leave no file under its name. The file is now replaced in one step.
- Redacting a detailed drawing could take many minutes.

### Known limits
- Buttons and custom scripts in forms don't run.
- Marks for redaction aren't kept in the file: apply them before you close it.
- Hidden layers are listed but can't be removed.
- Files attached to a document aren't searched when redacting; you are told they are there.
- A signed document can't be saved over with changes its signature doesn't allow. Save a copy instead.
- When a document opened without its permissions password has to be written new, that password is lost.
- A certificate you made yourself is shown as not confirmed, because nobody else vouches for it.

## [0.3.0] - 2026-12-27

Editing what is on the page. 0.2.0's Windows installer failed to build, so 0.2.0 was never published. Neither was this one: see 0.5.0.

### Editing
- Click any paragraph or line and type in it. Lines break again as you type, what is below makes room, and the rest of the page stays as it is.
- Font, size, bold, italic, colour, alignment, line and letter spacing.
- Move and resize text, pictures, shapes and links; line several up; split a paragraph or join two.
- Add text and pictures; crop, turn, replace and save pictures; recolour shapes and bring them forward or back.
- Add, change and remove links to web pages, email addresses and pages.
- Find and replace, one at a time or all; spelling checked by the system's own checker.
- Highlights, underlines and links stay on their words while the words change or move.
- Undo goes back past a save.

### Known limits
- Font, size and colour apply to a whole paragraph or line, not to some words of it.
- Newly set text can't be stretched to both edges; existing justified paragraphs stay justified when typed in.
- Text that grows makes room among other text, but a drawn frame around it doesn't grow.
- Only shapes can be brought forward or back. Shapes inside a repeated part of the page can't be changed.
- Links to other files can't be made.
- Some text can't be changed safely, for instance where fonts are damaged. Documents then says so and leaves the page alone.
- Once you undo back past a save that changed text, a crash before your next save loses what you changed since that save.

## [0.2.0] - 2026-12-27

The first preview: a reader, comments and page tools.

### Reading
- Opens large files at once and draws only what is on screen.
- One page, two pages or book; fit width or page; dark pages; full screen; split view; several windows.
- Page pictures, bookmarks, layers and attached files in the sidebar.
- Search with a list of results, in this document or all open ones.
- Printing with ranges, several pages on a sheet, both sides and booklets.

### Comments
- Highlight, underline, strike out, squiggly line, note, text box, pencil, line, arrow, rectangle, ellipse, stamps and eraser.
- Replies and a status for each comment; the list can be sorted and filtered.
- Comments can be saved to a file and read into another copy, or saved as a summary.

### Pages
- Drag to reorder, or onto another document's tab to copy; turn, delete, insert, replace, extract, split, join, crop and resize.
- Headers, footers, page and Bates numbers, watermarks and pictures; found watermarks can be removed.
- Bookmarks can be added, renamed, moved and deleted.

### Safety
- A save is written beside the file, checked, and only then takes its place.
- Unsaved changes are offered again after a crash.

### Not there yet
- Editing text and pictures, forms, signatures, passwords, redaction, OCR and conversion come in later previews.
- Unsaved changes to password-protected and never-saved documents are not kept after a crash.
- The installers are not signed, so Windows and macOS warn before the first start.
