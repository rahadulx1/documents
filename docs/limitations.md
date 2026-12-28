# What Documents can't do yet

Everything known that is missing or works differently than you might expect.

## Editing

- Font, size and colour apply to a whole paragraph or line, not to some words of it.
- Newly set text can't be stretched to both edges. Existing justified paragraphs stay justified when you type in them.
- Text that grows makes room among other text, but a drawn frame around it doesn't grow.
- Short lines under one another without bullets or numbers may be taken for one paragraph. Split them with *Split*. An item of one line stays on one line however much you type; press Enter where it should break.
- Only shapes can be brought forward or back. Shapes inside a repeated part of the page can't be changed.
- Some text can't be changed safely, for instance where fonts are damaged. Documents then says so and leaves the page alone.
- Text is edited in English and other languages written with Latin letters, and in Bangla. Others are shown, searched and copied.
- A Bangla paragraph is set anew as a whole when it changes. Its font is taken from your computer: where the document's own isn't there, the closest that is. A paragraph with several colours or sizes gets the first of them. Documents says so each time.
- Old Bangla documents made with fonts such as SutonnyMJ hold Latin letters that only look like Bangla. They are shown right, but can't be searched, copied or edited as Bangla.
- Links to other files can't be made.

## Reading

- A document with a page that can't be read can be read, but not changed.
- *Turn the view* is for reading and marking text. Drawing, forms and editing put the page the right way up again.
- *Snapshot* copies a picture as it looks on the page. The picture itself, in its own size, is saved out with *Edit content*.

## Forms

- Buttons and custom scripts don't run. The usual sums and checks do.
- Forms made with Adobe LiveCycle (XFA) aren't supported.

## Redaction, passwords and signatures

- Marks for redaction aren't kept in the file: apply them before you close it.
- Copies outside the pages (in bookmarks, links, properties and so on) are found when they hold just what one mark covers. Mark a name by itself, not the whole line it is in. Words under three letters aren't looked for there.
- The same word elsewhere on the pages stays until you mark it there too: *Find and mark* marks them all.
- Files attached to a document aren't searched when redacting. You are told they are there.
- Hidden layers are listed but can't be removed.
- A document whose attachments alone are locked with a password can be redacted, but then not saved. Documents says so and leaves the file as it was.
- A signed document can't be saved over with changes its signature doesn't allow. Save a copy instead. The copy is without the signature, which holds only for the original.
- When a document opened without its permissions password has to be written new, that password is lost.
- A certificate you made yourself is shown as not confirmed, because nobody else vouches for it.

## Scans, converting and comparing

- The languages that can be recognised are those the system can read. On Windows they are added in Settings, under the language's options. macOS doesn't read Bangla yet.
- Spelling is checked in Bangla only where Windows has a dictionary for it. macOS has none.
- On Windows only network scanners are found, not those on a cable.
- New documents are made from JPEG and PNG pictures only.
- Exported Word files are set to be edited: pages break at other places than in the PDF.
- A diagram drawn with boxes can be taken for a table when exporting.
- PowerPoint, HTML and RTF files can't be exported, and Office files can't be opened.

## Saving

- A new document isn't kept against a crash until you have saved it once.
- After undoing back past a save that changed text, a crash before the next save loses what was changed since that save.

## Installing

- On Windows, a document opened from Explorer gets a window of its own, also when Documents is already open. On a Mac it becomes a tab in the open window.
- The apps aren't signed with a paid certificate, so Windows and macOS warn the first time. The README says how to go on.

## Without a mouse, and with a screen reader

- Choosing several pages in the page list, drawing, and dragging objects need a mouse. Dialogs that take page numbers do the same for pages.
- A screen reader is told the lines of the pages shown, not their headings, tables or links.
