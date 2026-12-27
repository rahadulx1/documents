//! The print dialog.

use crate::app::Main;
use crate::dialog::{Dialog, Said};
use documents_core::ops::print::Subset;
use documents_core::printing::{Arrange, Job, Scale, list_printers};
use gpui::*;

const PAPERS: [&str; 6] = ["Printer's own", "A4", "A3", "A5", "Letter", "Legal"];
const ARRANGE: [(&str, Arrange); 7] = [("1", Arrange::One), ("2", Arrange::PerSheet(2)), ("4", Arrange::PerSheet(4)), ("6", Arrange::PerSheet(6)), ("9", Arrange::PerSheet(9)), ("16", Arrange::PerSheet(16)), ("Booklet", Arrange::Booklet)];

impl Main {
    pub fn ask_print(&mut self, cx: &mut Context<Self>) {
        let post = self.post.clone();
        // Asking the system for its printers can take seconds when one is on a network.
        cx.background_executor()
            .spawn(async move {
                let found = list_printers();
                let _ = post.try_send(Box::new(move |m, w, cx| match found {
                    Ok(p) if p.is_empty() => m.say("No printer is set up on this computer.", true, cx),
                    Ok(p) => m.print_dialog(p, w, cx),
                    Err(e) => m.say(format!("The printers couldn't be listed: {}", e.message), true, cx),
                }));
            })
            .detach();
    }

    fn print_dialog(&mut self, printers: Vec<documents_core::ops::print::spool::PrinterInfo>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((title, page)) = self.tab().map(|t| (t.name.to_string(), t.page())) else { return };
        let names: Vec<String> = printers.iter().map(|p| p.name.replace('_', " ")).collect();
        let first = printers.iter().position(|p| p.is_default).unwrap_or(0);
        let d = Dialog::new("Print", &["Print", "Cancel"], move |m, b, v, _, cx| {
            if b != 0 {
                return Said::Close;
            }
            let Some(copies) = v[1].text().trim().parse::<u16>().ok().filter(|c| (1..=999).contains(c)) else { return Said::Wrong("Copies must be a number from 1 to 999.".into()) };
            let count = m.tab().map_or(0, |t| t.layout.pages());
            let pages = match v[2].pick() {
                1 => (page + 1).to_string(),
                4 => v[3].text().trim().to_string(),
                _ => String::new(),
            };
            if v[2].pick() == 4 && pages.is_empty() {
                return Said::Wrong("Type the pages to print, such as 1-3, 5.".into());
            }
            if let Err(e) = documents_core::core::parse_page_range(&pages, count) {
                return Said::Wrong(e.message);
            }
            let job = Job {
                printer: printers[v[0].pick()].clone(),
                title: title.clone(),
                pages,
                subset: [Subset::All, Subset::All, Subset::Odd, Subset::Even, Subset::All][v[2].pick()],
                reverse: v[9].yes(),
                copies,
                scale: [Scale::Shrink, Scale::Fit, Scale::Actual][v[5].pick()],
                paper: Some(v[4].pick()).filter(|p| *p > 0).map(|p| PAPERS[p].to_lowercase()),
                duplex: v[7].yes(),
                grey: v[8].yes(),
                comments: v[10].yes(),
                arrange: ARRANGE[v[6].pick()].1,
            };
            m.print(job, cx);
            Said::Close
        }, cx)
        .choice("Printer", &names, first)
        .text("Copies", "1", cx)
        .choice("Pages", &["All", "This page", "Odd", "Even", "Some"], 0)
        .text("Some pages, such as 1-3, 5", "", cx)
        .choice("Paper", &PAPERS, 0)
        .choice("Size", &["Shrink if too large", "Fit to paper", "Actual size"], 0)
        .choice("Pages on each side", &ARRANGE.map(|a| a.0), 0)
        .check("Print on both sides", false)
        .check("Black and white", false)
        .check("Last page first", false)
        .check("Include comments", true);
        self.show(d, window, cx);
    }

    fn print(&mut self, job: Job, cx: &mut Context<Self>) {
        let post = self.post.clone();
        let Some(t) = self.tab_mut() else { return };
        let id = t.id;
        t.busy = Some("Printing");
        t.handle.send(move |s| {
            let r = s.print(&job);
            let _ = post.try_send(Box::new(move |m, _, cx| {
                if let Some(t) = m.by_id(id) {
                    t.busy = None;
                }
                match r {
                    Ok(_) => m.say("Sent to the printer", false, cx),
                    Err(e) => m.say(format!("Not printed: {}", e.message), true, cx),
                }
            }));
        });
        cx.notify();
    }
}
