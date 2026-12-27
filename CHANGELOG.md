# Changes

## [0.3.0] - 2026-12-27

Editing what is on the page. 0.2.0's Windows installer failed to build, so 0.2.0 was never published; this is the first published preview and has everything listed under it too.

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
- Some text can't be changed safely, for instance where fonts are damaged. AxPDF then says so and leaves the page alone.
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
