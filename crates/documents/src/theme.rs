//! Colours for light and dark, and the icon files.

use gpui::{App, AssetSource, Global, Hsla, Result, SharedString, Svg, Window, WindowAppearance, prelude::*, px, rgb, svg};
use std::borrow::Cow;

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(FILES.binary_search_by(|(n, _)| (*n).cmp(path)).ok().map(|i| Cow::Borrowed(FILES[i].1)))
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(FILES.iter().map(|(n, _)| (*n).into()).collect())
    }
}

/// An icon by its file's name (`"save_16"`), `size` pixels, in `color`.
pub fn icon(name: &'static str, size: f32, color: Hsla) -> Svg {
    svg().path(name).size(px(size)).flex_none().text_color(color)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

/// Every colour the window uses.
#[derive(Clone, Copy)]
pub struct Colors {
    #[cfg(test)]
    pub dark: bool,
    pub title: Hsla,
    pub surface: Hsla,
    pub canvas: Hsla,
    pub field: Hsla,
    pub line: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub hover: Hsla,
    pub press: Hsla,
    pub brand: Hsla,
    pub on_brand: Hsla,
    pub brand_soft: Hsla,
    pub danger: Hsla,
    pub shade: Hsla,
}

fn c(v: u32) -> Hsla {
    rgb(v).into()
}

impl Colors {
    pub fn light() -> Self {
        Self {
            #[cfg(test)]
            dark: false,
            title: c(0xEBEDF2),
            surface: c(0xFAFAFA),
            canvas: c(0xDFE1E6),
            field: c(0xFFFFFF),
            line: c(0xD1D1D1),
            text: c(0x242424),
            muted: c(0x5C5C5C),
            faint: c(0xA0A0A0),
            hover: c(0xEBEBEB),
            press: c(0xDDDDDD),
            brand: c(0x0F5FB8),
            on_brand: c(0xFFFFFF),
            brand_soft: c(0xD6E6F8),
            danger: c(0xB3261E),
            shade: c(0x000000).opacity(0.28),
        }
    }
    pub fn dark() -> Self {
        Self {
            #[cfg(test)]
            dark: true,
            title: c(0x1B1C1F),
            surface: c(0x292929),
            canvas: c(0x141414),
            field: c(0x1F1F1F),
            line: c(0x424242),
            text: c(0xF0F0F0),
            muted: c(0xADADAD),
            faint: c(0x757575),
            hover: c(0x383838),
            press: c(0x474747),
            brand: c(0x62A8F0),
            on_brand: c(0x0A1522),
            brand_soft: c(0x1D3A58),
            danger: c(0xF2867E),
            shade: c(0x000000).opacity(0.5),
        }
    }
    pub fn of(mode: Mode, window: &Window) -> Self {
        let dark = match mode {
            Mode::Light => false,
            Mode::Dark => true,
            Mode::System => matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
        };
        if dark { Self::dark() } else { Self::light() }
    }
}

/// The colours in use, for views that aren't the main window (text fields).
pub struct Current(pub Colors);
impl Global for Current {}

pub fn colors(cx: &App) -> Colors {
    cx.try_global::<Current>().map_or_else(Colors::light, |c| c.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(v: f32) -> f32 {
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }
    fn luminance(c: Hsla) -> f32 {
        let c = c.to_rgb();
        0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
    }
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_in_both_themes() {
        for t in [Colors::light(), Colors::dark()] {
            for back in [t.title, t.surface, t.field, t.hover] {
                assert!(contrast(t.text, back) >= 7.0);
                assert!(contrast(t.muted, back) >= 4.5, "muted, dark {}", t.dark);
            }
            assert!(contrast(t.on_brand, t.brand) >= 4.5);
            assert!(contrast(t.brand, t.surface) >= 4.5);
            assert!(contrast(t.danger, t.surface) >= 4.5);
        }
    }

    #[test]
    fn icons_are_sorted_for_the_lookup() {
        assert!(FILES.is_sorted_by_key(|f| f.0));
        assert!(Assets.load("save_16").unwrap().is_some());
    }
}
