//! The document tabs, and the side panels: pages, bookmarks, search results, comments, layers
//! and attachments.

use crate::app::{Main, bytes_text};
use crate::commands::{Cmd, Panel, Run};
use crate::theme::{Colors, icon};
use axpdf_document::core::layers::FlatLayerKind;
use axpdf_document::core::OutlineItem;
use axpdf_document::ops::inspect::Inspector;
use gpui::{prelude::*, *};

const WIDTH: f32 = 236.;

fn stripe(selected: bool, c: Colors) -> Div {
    div().px_2().py_1().rounded_md().when(selected, |d| d.bg(c.brand_soft))
}

impl Main {
    pub fn tab_bar(&self, c: Colors, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = self.tabs.iter().enumerate().map(|(i, t)| {
            let on = i == self.at;
            let changed = t.snap.as_ref().is_some_and(|s| s.modified);
            div().id(("tab", t.id as usize)).h_full().max_w(px(240.)).min_w(px(90.)).pl_3().pr_1().flex().items_center().gap_2().cursor_pointer().rounded_t_md()
                .bg(if on { c.surface } else { c.title }).when(!on, |d| d.hover(|s| s.bg(c.hover)))
                .child(div().flex_1().min_w_0().truncate().child(t.name.clone()))
                .when(changed, |d| d.child(div().size(px(7.)).flex_none().rounded_full().bg(c.brand)))
                .child(div().id(("tab-close", t.id as usize)).p_1().rounded_sm().hover(|s| s.bg(c.press)).child(icon("dismiss_16", 12., c.muted))
                    .on_click(cx.listener(move |m, _, w, cx| { cx.stop_propagation(); m.close_tab(i, w, cx) })))
                .on_click(cx.listener(move |m, _, w, cx| m.select_tab(i, w, cx)))
                .drag_over::<crate::organise::PagesDrag>(move |s, _, _, _| s.bg(c.brand_soft))
                .on_drop(cx.listener({ let to = t.id; move |m, d: &crate::organise::PagesDrag, w, cx| m.pages_to_tab(d.0, d.1.clone(), to, w, cx) }))
                .on_mouse_down(MouseButton::Middle, cx.listener(move |m, _, w, cx| m.close_tab(i, w, cx)))
        }).collect::<Vec<_>>();
        div().h(px(32.)).flex_none().flex().items_end().gap_1().px_2().pt_1().bg(c.title).children(tabs)
            .child(div().id("tab-new").h_full().px_2().flex().items_center().cursor_pointer().child(icon("add_16", 14., c.muted)).on_click(cx.listener(|m, _, w, cx| m.run(Cmd::Open, w, cx))))
    }

    pub fn side_view(&mut self, c: Colors, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.tab()?.snap.as_ref()?;
        let has_layers = self.doc().is_some_and(|d| d.has_layers());
        let finding = self.tab().is_some_and(|t| t.find.open);
        let compared = self.comparing().is_some();
        let kinds = [(Panel::Pages, "document_one_page_32", "Pages"), (Panel::Bookmarks, "book_open_32", "Bookmarks"), (Panel::Comments, "comment_multiple_32", "Comments"), (Panel::Layers, "layer_24", "Layers"), (Panel::Attachments, "link_32", "Attachments"), (Panel::Differences, "ax_compare", "Differences")];
        let rail = div().w(px(44.)).flex_none().h_full().flex().flex_col().items_center().gap_1().py_2().bg(c.surface).border_r_1().border_color(c.line)
            .children(kinds.iter().filter(|k| k.0 != Panel::Layers || has_layers).filter(|k| k.0 != Panel::Differences || compared).map(|(p, i, name)| {
                let on = self.settings.sidebar && self.panel == *p && !finding;
                let p = *p;
                div().id(*name).p_2().rounded_md().cursor_pointer().bg(if on { c.brand_soft } else { c.surface }).hover(|s| s.bg(c.hover)).child(icon(i, 20., if on { c.brand } else { c.text }))
                    .tooltip(crate::ribbon::tip((*name).into(), None))
                    .on_click(cx.listener(move |m, _, w, cx| if m.settings.sidebar && m.panel == p { m.run(Cmd::Sidebar, w, cx) } else { m.run(Cmd::Show(p), w, cx) }))
            }));
        let body = if !self.settings.sidebar && !finding {
            None
        } else {
            let (title, inner) = if finding {
                ("Results", self.results(c, cx))
            } else {
                match self.panel {
                    Panel::Pages => ("Pages", self.pages_panel(c, cx)),
                    Panel::Bookmarks => ("Bookmarks", self.bookmarks(c, cx)),
                    Panel::Comments => ("Comments", self.comments(c, cx)),
                    Panel::Layers => ("Layers", self.layers(c, cx)),
                    Panel::Attachments => ("Attachments", self.attachments(c, cx)),
                    Panel::Differences => ("Differences", self.differences(c, cx)),
                }
            };
            Some(div().w(px(WIDTH)).flex_none().h_full().flex().flex_col().bg(c.surface).border_r_1().border_color(c.line)
                .child(div().px_3().py_2().font_weight(FontWeight::SEMIBOLD).child(title)).when(title == "Comments", |d| d.child(self.comment_tools(c, cx))).when(title == "Bookmarks", |d| d.child(self.bookmark_tools(c))).child(div().flex_1().min_h_0().child(inner)))
        };
        let _ = window;
        Some(div().h_full().flex().flex_none().child(rail).children(body).into_any_element())
    }

    fn empty(c: Colors, what: &'static str) -> AnyElement {
        div().px_3().py_2().text_color(c.muted).child(what).into_any_element()
    }

    fn pages_panel(&mut self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(t) = self.tab() else { return div().into_any_element() };
        let n = t.layout.pages();
        uniform_list("thumbs", n, cx.processor(move |m, range: std::ops::Range<usize>, _, cx| {
            let n = m.tab().map_or(0, |t| t.layout.pages());
            range.filter(|p| *p < n).map(|p| div().w_full().flex().justify_center().child(m.thumb_cell(p, c, cx))).collect()
        })).size_full().track_scroll(&self.list).into_any_element()
    }

    fn bookmarks(&mut self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(o) = self.tab().and_then(|t| t.outline.clone()) else { return Self::empty(c, "Reading…") };
        if o.is_empty() {
            return Self::empty(c, "This document has no bookmarks.");
        }
        // Rows whose branches are all open, with each row's place in the whole tree.
        fn rows<'a>(items: &'a [OutlineItem], depth: usize, n: &mut usize, shown: bool, closed: &std::collections::HashSet<usize>, out: &mut Vec<(usize, usize, &'a OutlineItem)>) {
            for i in items {
                let me = *n;
                *n += 1;
                if shown {
                    out.push((me, depth, i));
                }
                rows(&i.children, depth + 1, n, shown && !closed.contains(&me), closed, out);
            }
        }
        let closed = self.tab().map(|t| t.closed.clone()).unwrap_or_default();
        let mut list = vec![];
        rows(&o, 0, &mut 0, true, &closed, &mut list);
        let list: Vec<_> = list.into_iter().map(|(n, d, i)| (n, d, SharedString::from(i.title.clone()), !i.children.is_empty(), i.page, i.top, i.action.clone())).collect();
        uniform_list("outline", list.len(), cx.processor(move |m, range: std::ops::Range<usize>, _, cx| {
            range.map(|r| {
                let (n, depth, title, kids, page, top, action) = list[r].clone();
                let shut = closed.contains(&n);
                div().id(("mark", n)).h(px(26.)).flex().items_center().gap_1().pl(px(8. + depth.min(12) as f32 * 14.)).pr_2().cursor_pointer().hover(|s| s.bg(c.hover))
                    .child(div().id(("twist", n)).size(px(16.)).flex_none().flex().items_center().justify_center()
                        .when(kids, |d| d.child(icon(if shut { "chevron_right_12" } else { "chevron_down_12" }, 12., c.muted)).on_click(cx.listener(move |m, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(t) = m.tab_mut() && !t.closed.remove(&n) { t.closed.insert(n); }
                            cx.notify();
                        }))))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .when(m.tab().is_some_and(|t| t.mark == Some(n)), |d| d.bg(c.brand_soft))
                    .on_click(cx.listener(move |m, _, w, cx| {
                        if let Some(t) = m.tab_mut() { t.mark = Some(n) }
                        cx.notify();
                        match (page, &action) {
                            (Some(p), _) => m.go_to(p, top.map(f64::from), true, cx),
                            (_, Some(a)) => m.follow(a, w, cx),
                            _ => {}
                        }
                    }))
            }).collect::<Vec<_>>()
        })).size_full().into_any_element()
    }

    fn results(&mut self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(f) = self.tab().map(|t| &t.find) else { return div().into_any_element() };
        let n = f.kept();
        // Other open documents with matches, when all of them are searched.
        let others: Vec<_> = self.tabs.iter().enumerate().filter(|(i, t)| self.settings.find_all && *i != self.at && t.find.open).map(|(i, t)| (i, t.name.clone(), t.find.count, t.find.running)).collect();
        if !others.is_empty() {
            let rows = others.into_iter().map(|(i, name, n, run)| {
                div().id(("other", i)).h(px(26.)).px_3().flex().items_center().gap_2().cursor_pointer().hover(|s| s.bg(c.hover)).child(div().flex_1().truncate().child(name)).child(div().text_color(c.muted).child(format!("{n}{}", if run { "…" } else { "" })))
                    .on_click(cx.listener(move |m, _, w, cx| m.select_tab(i, w, cx)))
            }).collect::<Vec<_>>();
            let here = self.hits(c, cx);
            return div().size_full().flex().flex_col().child(div().id("others").max_h(px(160.)).overflow_y_scroll().border_b_1().border_color(c.line).children(rows)).child(div().flex_1().min_h_0().child(here)).into_any_element();
        }
        let _ = n;
        self.hits(c, cx)
    }

    fn hits(&mut self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(f) = self.tab().map(|t| &t.find) else { return div().into_any_element() };
        let n = f.kept();
        if n == 0 {
            return Self::empty(c, if f.running { "Searching…" } else { "Matches are listed here." });
        }
        uniform_list("hits", n, cx.processor(move |m, range: std::ops::Range<usize>, _, cx| {
            let Some(f) = m.tab().map(|t| &t.find) else { return vec![] };
            range.filter_map(|i| {
                let (page, at, h) = f.nth(i)?;
                let on = f.now == Some((page, at));
                Some(div().id(("hit", i)).h(px(44.)).px_2().py_1().cursor_pointer().bg(if on { c.brand_soft } else { c.surface }).hover(|s| s.bg(c.hover))
                    .child(div().truncate().child(StyledText::new(format!("{}{}{}", h.before, h.word, h.after)).with_highlights([(h.before.len()..h.before.len() + h.word.len(), HighlightStyle { font_weight: Some(FontWeight::BOLD), color: Some(c.brand), ..Default::default() })])))
                    .child(div().text_color(c.muted).text_size(px(11.)).child(format!("Page {}", page + 1)))
                    .on_click(cx.listener(move |m, _, _, cx| { if let Some(t) = m.tab_mut() { t.find.now = Some((page, at)) } m.show_hit(cx) })))
            }).collect()
        })).size_full().into_any_element()
    }

    fn comment_tools(&self, c: Colors, cx: &mut Context<Self>) -> Div {
        let (by, show) = (self.settings.comments_by, self.settings.comments_show);
        let row = |of: [&'static str; 3], at: usize, show_row: bool, cx: &mut Context<Self>| {
            div().flex().gap_1().children(of.into_iter().enumerate().map(|(i, name)| {
                div().id(name).px_2().rounded_md().cursor_pointer().text_size(px(11.)).bg(if i == at { c.brand_soft } else { c.surface }).hover(|s| s.bg(c.hover)).child(name)
                    .on_click(cx.listener(move |m, _, _, cx| if show_row { m.arrange_comments(by, i, cx) } else { m.arrange_comments(i, show, cx) }))
            }).collect::<Vec<_>>())
        };
        div().px_2().pb_1().flex().flex_col().gap_1().child(row(crate::tools::SHOW, show, true, cx)).child(row(crate::tools::SORT, by, false, cx))
    }

    fn comments(&mut self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        self.gather(cx);
        let Some(list) = self.tab().and_then(|t| t.comments.clone()) else { return Self::empty(c, "Reading…") };
        if list.is_empty() {
            return Self::empty(c, if self.settings.comments_show == 0 { "No comments yet. Use the Comment tab to add some." } else { "No comments of this kind." });
        }
        uniform_list("comments", list.len(), cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
            range.map(|i| {
                let (page, a, reply, status) = (list[i].page, list[i].annot.clone(), list[i].reply, list[i].status.clone());
                let kind = match a.subtype.as_str() { "Text" => "Note", "FreeText" => "Text box", "StrikeOut" => "Strikethrough", "Square" => "Rectangle", "Circle" => "Ellipse", "Ink" => "Drawing", s => s }.to_string();
                let kind = if reply { "Reply".into() } else { kind };
                let words = a.contents.clone().filter(|w| !w.trim().is_empty()).unwrap_or_else(|| kind.clone()).replace('\n', " ");
                let color = a.color.map_or(c.muted, |k| crate::view::rgb3(k.map(f64::from)));
                div().id(("comment", i)).h(px(48.)).pr_3().pl(px(if reply { 30. } else { 12. })).py_1().flex().items_center().gap_2().cursor_pointer().hover(|s| s.bg(c.hover))
                    .child(div().size(px(10.)).flex_none().rounded_full().bg(color))
                    .child(div().flex_1().min_w_0().child(div().truncate().child(words)).child(div().truncate().text_color(c.muted).text_size(px(11.)).child(format!("Page {} · {}{}", page + 1, kind, a.author.as_ref().map_or(String::new(), |w| format!(" · {w}"))))))
                    .children(status.map(|s| div().flex_none().px_1().rounded_sm().bg(c.brand_soft).text_size(px(10.)).child(s)))
                    .on_click(cx.listener(move |m, _, _, cx| {
                        m.reveal(page, a.rect.map(f64::from), cx);
                        if !reply {
                            m.pick_index(page, a.clone(), cx);
                        }
                    }))
            }).collect::<Vec<_>>()
        })).size_full().into_any_element()
    }

    fn layers(&mut self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(l) = self.doc().and_then(|d| d.layer_snapshot()) else { return Self::empty(c, "This document has no layers.") };
        let rows = l.flatten().into_iter().enumerate().map(|(i, r)| {
            let row = div().id(("layer", i)).flex().items_center().gap_2().h(px(26.)).pl(px(10. + r.depth as f32 * 14.)).pr_2();
            match r.kind {
                FlatLayerKind::Label(t) => row.text_color(c.muted).child(t).into_any_element(),
                FlatLayerKind::Group(id) => {
                    let g = l.catalog.group(id);
                    let (on, locked) = (l.is_visible(id), g.is_some_and(|g| g.locked));
                    row.child(icon(if on { "eye_32" } else { "eye_off_16" }, 16., if on { c.brand } else { c.faint }))
                        .child(div().flex_1().truncate().when(locked, |d| d.text_color(c.faint)).child(g.map_or(String::new(), |g| g.name.clone())))
                        .when(!locked, |d| d.cursor_pointer().hover(|s| s.bg(c.hover)).on_click(cx.listener(move |m, _, _, cx| {
                            if let Some(d) = m.doc() { d.set_layer_visible(id, !on); }
                            cx.notify();
                        })))
                        .into_any_element()
                }
            }
        }).collect::<Vec<_>>();
        div().id("layers").size_full().overflow_y_scroll().children(rows).into_any_element()
    }

    fn attachments(&mut self, c: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(list) = self.tab().and_then(|t| t.files.clone()) else { return Self::empty(c, "Reading…") };
        if list.is_empty() {
            return Self::empty(c, "No files are attached to this document.");
        }
        let rows = list.iter().cloned().map(|a| {
            let (index, name) = (a.index, a.filename.clone());
            stripe(false, c).id(("file", index)).cursor_pointer().hover(|s| s.bg(c.hover))
                .child(div().truncate().child(a.filename)).child(div().text_color(c.muted).text_size(px(11.)).child(format!("{} · click to save", a.size.map_or("Size not given".into(), bytes_text))))
                .on_click(cx.listener(move |m, _, w, cx| {
                    let Some(pdf) = m.doc().and_then(|d| d.engine_pdf()) else { return };
                    // Only its last part: a name in a document must not choose the folder.
                    let safe = name.rsplit(['/', '\\']).next().filter(|n| !n.is_empty() && *n != "." && *n != "..").unwrap_or("attachment").to_string();
                    m.ask_where(safe, w, cx, move |_, path, _, cx| {
                        let work = crate::task::aside(cx.background_executor(), async move { Inspector::from_engine(pdf).attachment_bytes(index).map_err(|e| e.message).and_then(|b: Vec<u8>| axpdf_document::ops::pdf::durable::write(&path, &b).map_err(|e| e.to_string())) });
                        cx.spawn(async move |this, cx| {
                            let r = work.await;
                            let _ = this.update(cx, |m, cx| match r { Ok(()) => m.say("Attachment saved", false, cx), Err(e) => m.say(format!("Not saved: {e}"), true, cx) });
                        }).detach();
                    });
                }))
        }).collect::<Vec<_>>();
        div().id("files").size_full().overflow_y_scroll().px_1().children(rows).into_any_element()
    }
}

const _: Option<Run> = None;
