//! Documents: a fast PDF reader and editor.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod access;
mod app;
mod commands;
mod compare;
mod convert;
mod measure;
mod task;
mod dialog;
mod edit;
mod field;
mod forms;
mod find;
mod layout;
mod organise;
mod panels;
mod printing;
mod protect;
mod rescue;
mod ribbon;
mod settings;
#[cfg(windows)]
mod single_instance;
mod spell;
mod split;
mod theme;
mod tiles;
mod tools;
mod view;
#[cfg(all(test, target_os = "macos"))]
mod pictures;
#[cfg(test)]
mod window_tests;

use gpui::*;
use std::path::PathBuf;

fn main() {
    settings::log_faults();
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // Files asked for later: by the Mac, or on Windows by a second launch, which ends at once.
    let (tx, asked) = async_channel::unbounded::<Vec<PathBuf>>();
    #[cfg(windows)]
    if matches!(single_instance::claim(&files, &tx), single_instance::Launch::HandedOff) {
        return;
    }
    let app = gpui_platform::application().with_assets(theme::Assets);
    app.on_open_urls(move |urls| {
        let _ = tx.try_send(urls.iter().map(|u| file_of(u)).collect());
    });
    app.run(move |cx: &mut App| {
        field::bind(cx);
        commands::bind(cx);
        cx.set_menus(commands::menus());
        let window = app::open_window(cx, files, true);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            if window.await.is_err() { return }
            while let Ok(files) = asked.recv().await {
                cx.update(|cx| app::open_asked(files, cx));
            }
        })
        .detach();
        cx.activate(true);
    });
}

/// The path in a `file://` address.
fn file_of(url: &str) -> PathBuf {
    let Some(rest) = url.strip_prefix("file://") else { return url.into() };
    let (b, mut out, mut i) = (rest.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        match (b[i], rest.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned().into()
}

#[cfg(test)]
mod tests {
    use super::file_of;
    use std::path::PathBuf;

#[test]
fn file_addresses_become_paths() {
    assert_eq!(file_of("file:///a%20b/%C3%A9.pdf"), PathBuf::from("/a b/é.pdf"));
    assert_eq!(file_of("/plain%20.pdf"), PathBuf::from("/plain%20.pdf"));
}
}
