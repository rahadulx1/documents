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
    let (tx, asked) = async_channel::unbounded::<Vec<String>>();
    let app = gpui_platform::application().with_assets(theme::Assets);
    app.on_open_urls(move |urls| {
        let _ = tx.try_send(urls);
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
            let Ok(window) = window.await else { return };
            while let Ok(urls) = asked.recv().await {
                let files = urls.iter().map(|u| file_of(u)).collect();
                let _ = window.update(cx, |m: &mut app::Main, w, cx| m.open_files(files, w, cx));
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
