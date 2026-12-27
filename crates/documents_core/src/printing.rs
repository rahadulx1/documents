//! Printing: arranging pages on sheets and handing the job to the system.

use crate::Session;
use reader_core::{Error, ErrorKind, Result, parse_page_range, private};
use reader_ops::edit::Op;
use reader_ops::edit::impose::{ImposeLayout, ImposeSpec, NUpOrder};
use reader_ops::print::spool::{self, ColorMode, Duplex, PrinterInfo, PrinterTarget, SpoolOptions};
use reader_ops::print::{PageSet, PrintOptions, Subset, print_document, select};
use std::path::{Path, PathBuf};

pub use reader_ops::print::Scale;
pub use reader_ops::print::spool::list_printers;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrange {
    #[default]
    One,
    /// 2, 4, 6, 9 or 16 pages on each side of a sheet.
    PerSheet(u8),
    /// Two pages a side, ordered so that folding the stack makes a booklet.
    Booklet,
}

#[derive(Clone, Debug)]
pub struct Job {
    pub printer: PrinterInfo,
    pub title: String,
    /// As typed: `1-3, 5`; nothing for every page.
    pub pages: String,
    pub subset: Subset,
    pub reverse: bool,
    pub copies: u16,
    pub scale: Scale,
    pub paper: Option<String>,
    pub duplex: bool,
    pub grey: bool,
    pub comments: bool,
    pub arrange: Arrange,
}

/// Deletes the job's own file, which holds the document's pages, however printing ends.
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Session {
    fn print_options(&mut self, job: &Job) -> Result<PrintOptions> {
        let count = self.document().page_count();
        let pages = parse_page_range(&job.pages, count)?;
        let pages = select(count, &PageSet { pages: Some(pages), current: None, subset: job.subset, reverse: job.reverse });
        if pages.is_empty() {
            return Err(Error::new(ErrorKind::InvalidArgument, "there are no pages to print"));
        }
        Ok(PrintOptions { pages, markups: job.comments, sheet: None, as_image: None, drawn_by_us: cfg!(windows) })
    }

    /// The pages of `job` arranged on sheets, as a document of its own. This one isn't touched.
    fn arranged(&mut self, job: &Job, layout: ImposeLayout, at: &Path) -> Result<Session> {
        let o = PrintOptions { drawn_by_us: false, ..self.print_options(job)? };
        print_document(self.editor()?, &o, at)?;
        let mut sheets = Session::open(at, None).map_err(|e| Error::new(ErrorKind::Unsupported, format!("the pages couldn't be arranged: {e:?}")))?;
        let size = job
            .paper
            .as_deref()
            .and_then(spool::parse_paper_points)
            .or_else(|| job.printer.papers.iter().find(|p| p.is_default).and_then(|p| Some((p.width_pt?, p.height_pt?))))
            .unwrap_or((595.0, 842.0));
        // Two or six pages sit best on a sheet lying on its side.
        let wide = matches!(layout, ImposeLayout::Booklet { .. } | ImposeLayout::NUp { per_sheet: 2 | 6, .. });
        let sheet = if wide { [size.0.max(size.1), size.0.min(size.1)] } else { [size.0.min(size.1), size.0.max(size.1)] };
        sheets.apply(Op::Impose { spec: ImposeSpec { pages: None, layout, sheet, gutter: 12.0, margin: 18.0 } })?;
        Ok(sheets)
    }

    /// Print. The system's own name for the job comes back.
    pub fn print(&mut self, job: &Job) -> Result<String> {
        let so = SpoolOptions {
            printer: PrinterTarget::Named(job.printer.name.clone()),
            title: spool::sanitize_title(&job.title),
            copies: job.copies,
            // A booklet turns on its short edge.
            duplex: Some(match (job.duplex, job.arrange) {
                (false, _) => Duplex::Simplex,
                (true, Arrange::One | Arrange::PerSheet(4 | 9 | 16)) => Duplex::Long,
                (true, _) => Duplex::Short,
            }),
            color: job.grey.then_some(ColorMode::Monochrome),
            paper: job.paper.clone(),
            scale: job.scale,
            ..SpoolOptions::default()
        };
        let layout = match job.arrange {
            Arrange::One => {
                let o = self.print_options(job)?;
                return Ok(spool::submit_document(self.editor()?, &o, &so)?.0.job_id);
            }
            Arrange::PerSheet(per_sheet) => ImposeLayout::NUp { per_sheet, order: NUpOrder::RowLtr, auto_rotate: true },
            Arrange::Booklet => ImposeLayout::Booklet { rtl_binding: false },
        };
        let (at, file) = private::create_in(&std::env::temp_dir(), "documents-print-", ".pdf").map_err(|e| Error::new(ErrorKind::Io, e.to_string()))?;
        drop(file);
        let temp = Temp(at);
        let mut sheets = self.arranged(job, layout, &temp.0)?;
        let mut o = PrintOptions::all(sheets.document().page_count());
        o.drawn_by_us = cfg!(windows);
        let id = spool::submit_document(sheets.editor()?, &o, &so)?.0.job_id;
        drop(sheets);
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(pages: &str, arrange: Arrange) -> Job {
        let printer = PrinterInfo { name: "none".into(), is_default: true, status: None, duplex: None, color: None, papers: vec![], trays: vec![] };
        Job { printer, title: "t".into(), pages: pages.into(), subset: Subset::All, reverse: false, copies: 1, scale: Scale::Shrink, paper: None, duplex: false, grey: false, comments: true, arrange }
    }
    fn doc(pages: usize) -> Session {
        let mut s = Session::from_bytes(reader_ops::edit::blank_pdf(595.0, 842.0)).unwrap();
        s.apply(Op::InsertBlank { at: 1, count: pages - 1, size: [300.0, 400.0] }).unwrap();
        s
    }

    #[test]
    fn pages_are_chosen_as_typed() {
        let mut s = doc(6);
        assert_eq!(s.print_options(&job("2-3, 6", Arrange::One)).unwrap().pages, [1, 2, 5]);
        assert_eq!(s.print_options(&Job { reverse: true, subset: Subset::Odd, ..job("", Arrange::One) }).unwrap().pages, [4, 2, 0]);
        assert!(s.print_options(&job("9", Arrange::One)).is_err());
    }

    #[test]
    fn sheets_hold_several_pages_and_the_document_is_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = doc(6);
        let revision = s.snapshot(crate::Changed::Nothing).revision;
        let four = s.arranged(&job("", Arrange::PerSheet(4)), ImposeLayout::NUp { per_sheet: 4, order: NUpOrder::RowLtr, auto_rotate: true }, &dir.path().join("a.pdf")).unwrap();
        assert_eq!(four.document().page_count(), 2);
        let book = s.arranged(&job("", Arrange::Booklet), ImposeLayout::Booklet { rtl_binding: false }, &dir.path().join("b.pdf")).unwrap();
        // Six pages need two sheets of four, printed on both sides.
        assert_eq!(book.document().page_count(), 4);
        let size = book.document().page_size(0).unwrap();
        assert!(size.w > size.h);
        assert_eq!(s.snapshot(crate::Changed::Nothing).revision, revision);
    }
}
