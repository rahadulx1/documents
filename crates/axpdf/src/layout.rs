//! Where pages are. Pages sit in rows (one page, or two side by side); page sizes are in points
//! and grow with the zoom, the gaps between them are pixels and don't.

use axpdf_document::core::Size;

pub const GAP: f64 = 14.0;
pub const MIN_ZOOM: f64 = 0.05;
pub const MAX_ZOOM: f64 = 64.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Spread {
    #[default]
    One,
    Two,
    /// Two, with the first page alone as a book's cover is.
    Book,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Fit {
    #[default]
    Width,
    Page,
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

struct Row {
    first: usize,
    count: usize,
    /// Points above it.
    top: f64,
    h: f64,
    w: f64,
}

#[derive(Default)]
pub struct Layout {
    sizes: Vec<Size>,
    rows: Vec<Row>,
    spread: Spread,
    widest: f64,
}

impl Layout {
    pub fn new(sizes: Vec<Size>, spread: Spread) -> Layout {
        let n = sizes.len();
        let (mut rows, mut at, mut top, mut widest) = (Vec::with_capacity(n), 0, 0.0, 0.0f64);
        while at < n {
            let count = match spread {
                Spread::One => 1,
                Spread::Book if at == 0 => 1,
                _ => 2.min(n - at),
            };
            let row = &sizes[at..at + count];
            let h = row.iter().map(|s| s.h as f64).fold(0.0, f64::max);
            let w = row.iter().map(|s| s.w as f64).sum::<f64>();
            rows.push(Row { first: at, count, top, h, w });
            widest = widest.max(w);
            top += h;
            at += count;
        }
        Layout { sizes, rows, spread, widest }
    }

    pub fn pages(&self) -> usize {
        self.sizes.len()
    }
    pub fn sizes(&self) -> &[Size] {
        &self.sizes
    }
    pub fn spread(&self) -> Spread {
        self.spread
    }
    pub fn rows(&self) -> usize {
        self.rows.len()
    }
    pub fn row_of(&self, page: usize) -> usize {
        self.rows.partition_point(|r| r.first <= page).saturating_sub(1)
    }
    pub fn first_of(&self, row: usize) -> usize {
        self.rows.get(row).map_or(0, |r| r.first)
    }
    pub fn pages_of(&self, row: usize) -> std::ops::Range<usize> {
        self.rows.get(row).map_or(0..0, |r| r.first..r.first + r.count)
    }

    pub fn row_top(&self, row: usize, zoom: f64) -> f64 {
        self.rows.get(row).map_or(0.0, |r| r.top * zoom + GAP * (row + 1) as f64)
    }
    pub fn row_height(&self, row: usize, zoom: f64) -> f64 {
        self.rows.get(row).map_or(0.0, |r| r.h * zoom)
    }
    pub fn height(&self, zoom: f64) -> f64 {
        match self.rows.len() {
            0 => 0.0,
            n => self.row_top(n - 1, zoom) + self.row_height(n - 1, zoom) + GAP,
        }
    }
    pub fn width(&self, zoom: f64) -> f64 {
        self.widest * zoom + GAP * 2.0 + if self.spread == Spread::One { 0.0 } else { GAP }
    }

    /// The row at `y` pixels down the document (the one above, in a gap).
    pub fn row_at(&self, y: f64, zoom: f64) -> usize {
        let (mut a, mut b) = (0, self.rows.len());
        while b - a > 1 {
            let m = (a + b) / 2;
            if self.row_top(m, zoom) <= y { a = m } else { b = m }
        }
        a
    }

    /// Where `page` is, in a document drawn `wide` pixels across.
    pub fn place(&self, page: usize, zoom: f64, wide: f64) -> Place {
        let i = self.row_of(page);
        let (Some(row), Some(size)) = (self.rows.get(i), self.sizes.get(page)) else {
            return Place { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        };
        let gaps = GAP * (row.count - 1) as f64;
        let mut x = (wide - row.w * zoom - gaps) / 2.0;
        for p in row.first..page {
            x += self.sizes[p].w as f64 * zoom + GAP;
        }
        let (w, h) = (size.w as f64 * zoom, size.h as f64 * zoom);
        Place { x: x.round(), y: self.row_top(i, zoom) + (row.h * zoom - h) / 2.0, w, h }
    }

    /// The zoom that fits `page`'s row in a view of this size.
    pub fn fit(&self, fit: Fit, page: usize, view: (f64, f64)) -> Option<f64> {
        let row = self.rows.get(self.row_of(page))?;
        let gaps = GAP * (row.count + 1) as f64;
        let w = (view.0 - gaps) / row.w.max(1.0);
        Some(match fit {
            Fit::Width => w,
            Fit::Page => w.min((view.1 - GAP * 2.0) / row.h.max(1.0)),
            Fit::Free => return None,
        }.clamp(MIN_ZOOM, MAX_ZOOM))
    }
}

const STEPS: &[f64] = &[0.05, 0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0];

pub fn step_zoom(z: f64, up: bool) -> f64 {
    if up {
        STEPS.iter().copied().find(|s| *s > z * 1.005).unwrap_or(MAX_ZOOM)
    } else {
        STEPS.iter().rev().copied().find(|s| *s < z * 0.995).unwrap_or(MIN_ZOOM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes(n: usize) -> Vec<Size> {
        (0..n).map(|i| if i % 3 == 2 { Size::new(842.0, 595.0) } else { Size::new(595.0, 842.0) }).collect()
    }

    #[test]
    fn every_page_is_in_the_row_found_at_its_middle() {
        for spread in [Spread::One, Spread::Two, Spread::Book] {
            let l = Layout::new(sizes(101), spread);
            for zoom in [0.1, 1.0, 7.3] {
                for p in 0..101 {
                    let r = l.place(p, zoom, 1000.0);
                    assert!(l.pages_of(l.row_at(r.y + r.h / 2.0, zoom)).contains(&p), "{spread:?} {p}");
                }
            }
        }
    }

    #[test]
    fn a_book_opens_with_its_cover_alone() {
        let l = Layout::new(sizes(6), Spread::Book);
        assert_eq!((l.pages_of(0), l.pages_of(1), l.pages_of(3)), (0..1, 1..3, 5..6));
    }

    #[test]
    fn fitting_leaves_nothing_outside_the_view() {
        let l = Layout::new(sizes(9), Spread::Two);
        let z = l.fit(Fit::Page, 4, (900.0, 700.0)).unwrap();
        for p in l.pages_of(l.row_of(4)) {
            let r = l.place(p, z, 900.0);
            assert!(r.x >= 0.0 && r.x + r.w <= 900.5 && r.h <= 700.0);
        }
    }

    #[test]
    fn an_empty_document_has_no_height() {
        let l = Layout::new(vec![], Spread::One);
        assert_eq!((l.height(1.0), l.row_at(50.0, 1.0), l.pages_of(0)), (0.0, 0, 0..0));
    }

    #[test]
    fn zoom_steps_go_both_ways() {
        assert_eq!((step_zoom(1.0, true), step_zoom(1.0, false)), (1.1, 0.9));
        assert_eq!((step_zoom(64.0, true), step_zoom(0.05, false)), (64.0, 0.05));
    }
}
