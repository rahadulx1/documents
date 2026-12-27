# Testing with the keyboard and a screen reader

The tests `the_keyboard_reaches_everything` and `the_mouse_leaves_the_keyboard_on_the_page` run with
all the others.

## What a screen reader is told

The interface library makes this only while a screen reader runs, so the test
`a_screen_reader_gets_names_and_the_pages_words` looks at nothing in an ordinary run. To run it for
real, copy the `gpui-pre` folder of the version in `Cargo.lock` from `~/.cargo/registry/src` to
`/tmp/gpui`, make `sync_active_flag` in its `src/window/a11y.rs` set `self.active_this_frame = true`,
and run:

    DOCUMENTS_TREES=/tmp cargo test -p documents --target-dir target/forced \
      --config 'patch.crates-io.gpui-pre.path="/tmp/gpui"' screen_reader

It writes what is told for the page, each ribbon tab, a search and a dialog to `/tmp/*.json`. Undo the
change this makes to `Cargo.lock`, and delete `target/forced`, afterwards.

## By hand

Turn on Narrator (Ctrl+Windows+Enter) or VoiceOver (Cmd+F5) and open `docs/sample.pdf`.

1. The document's name and page are read out, and its lines can be gone through.
2. F6 reads out a ribbon tab, then the side panel, then the status bar, then the page again.
3. Tab reads out each button with its name, and whether it is on.
4. Search for a word, press F6 twice, Tab to the matches: the arrow keys read them out.
5. In Document properties, Tab stays in the dialog and reads out each field's name.
6. In a form, Tab reads out each field's name and value.
