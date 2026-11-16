//! Markdown : analyse (pulldown-cmark) en blocs, puis rendu egui.

use eframe::egui::{self, text::LayoutJob, Color32, FontId, RichText, TextFormat};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::iter::Peekable;

#[derive(Clone, Default)]
pub struct Span {
    text: String,
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: bool,
}

pub enum Block {
    Heading(u8, Vec<Span>),
    Para(Vec<Span>),
    Code(String),
    Quote(Vec<Block>),
    List(Option<u64>, Vec<Vec<Block>>),
    Rule,
    Table(Vec<Vec<Span>>, Vec<Vec<Vec<Span>>>),
}

pub fn is_md_ext(ext: &str) -> bool {
    matches!(ext, "md" | "markdown" | "mdown")
}

pub fn parse(text: &str) -> Vec<Block> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut it = Parser::new_ext(text, opts).peekable();
    blocks(&mut it, None)
}

type It<'a> = Peekable<Parser<'a>>;

/// Gère un évènement « en ligne » ; renvoie `false` s'il n'en est pas un.
fn inline_event(ev: &Event, cur: &mut Vec<Span>, st: &mut Span) -> bool {
    let mut push = |text: String, st: &Span| cur.push(Span { text, ..st.clone() });
    match ev {
        Event::Text(t) => push(t.to_string(), st),
        Event::Code(t) => push(t.to_string(), &Span { code: true, ..st.clone() }),
        Event::SoftBreak => push(" ".into(), st),
        Event::HardBreak => push("\n".into(), st),
        Event::TaskListMarker(done) => push(if *done { "[x] " } else { "[ ] " }.into(), st),
        Event::Start(Tag::Emphasis) => st.italic = true,
        Event::End(TagEnd::Emphasis) => st.italic = false,
        Event::Start(Tag::Strong) => st.bold = true,
        Event::End(TagEnd::Strong) => st.bold = false,
        Event::Start(Tag::Strikethrough) => st.strike = true,
        Event::End(TagEnd::Strikethrough) => st.strike = false,
        Event::Start(Tag::Link { .. }) => st.link = true,
        Event::End(TagEnd::Link) => st.link = false,
        Event::Start(Tag::Image { .. }) => push("[image] ".into(), st),
        Event::End(TagEnd::Image) => {}
        _ => return false,
    }
    true
}

fn inlines(it: &mut It, end: TagEnd) -> Vec<Span> {
    let mut out = Vec::new();
    let mut st = Span::default();
    while let Some(ev) = it.next() {
        if let Event::End(t) = &ev {
            if *t == end {
                break;
            }
        }
        inline_event(&ev, &mut out, &mut st);
    }
    out
}

fn blocks(it: &mut It, end: Option<TagEnd>) -> Vec<Block> {
    let mut out = Vec::new();
    let mut cur: Vec<Span> = Vec::new(); // texte implicite (listes serrées)
    let mut st = Span::default();
    while let Some(ev) = it.next() {
        if inline_event(&ev, &mut cur, &mut st) {
            continue;
        }
        let flush = |cur: &mut Vec<Span>, out: &mut Vec<Block>| {
            if !cur.is_empty() {
                out.push(Block::Para(std::mem::take(cur)));
            }
        };
        match ev {
            Event::End(t) => {
                flush(&mut cur, &mut out);
                if Some(t) == end || end.is_none() {
                    break;
                }
            }
            Event::Start(Tag::Paragraph) => {
                flush(&mut cur, &mut out);
                out.push(Block::Para(inlines(it, TagEnd::Paragraph)));
            }
            Event::Start(Tag::Heading { level, .. }) => {
                flush(&mut cur, &mut out);
                out.push(Block::Heading(level as u8, inlines(it, TagEnd::Heading(level))));
            }
            Event::Start(Tag::BlockQuote(k)) => {
                flush(&mut cur, &mut out);
                let _ = k;
                out.push(Block::Quote(blocks(it, Some(TagEnd::BlockQuote(k)))));
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut cur, &mut out);
                let mut code = String::new();
                for ev in it.by_ref() {
                    match ev {
                        Event::Text(t) => code.push_str(&t),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                let _ = matches!(kind, CodeBlockKind::Fenced(_));
                out.push(Block::Code(code.trim_end_matches('\n').to_string()));
            }
            Event::Start(Tag::List(start)) => {
                flush(&mut cur, &mut out);
                let mut items = Vec::new();
                while let Some(ev) = it.next() {
                    match ev {
                        Event::Start(Tag::Item) => items.push(blocks(it, Some(TagEnd::Item))),
                        Event::End(TagEnd::List(_)) => break,
                        _ => {}
                    }
                }
                out.push(Block::List(start, items));
            }
            Event::Start(Tag::Table(_)) => {
                flush(&mut cur, &mut out);
                let (mut head, mut rows) = (Vec::new(), Vec::<Vec<Vec<Span>>>::new());
                let mut in_head = false;
                while let Some(ev) = it.next() {
                    match ev {
                        Event::Start(Tag::TableHead) => in_head = true,
                        Event::End(TagEnd::TableHead) => in_head = false,
                        Event::Start(Tag::TableRow) => rows.push(Vec::new()),
                        Event::Start(Tag::TableCell) => {
                            let cell = inlines(it, TagEnd::TableCell);
                            if in_head {
                                head.push(cell);
                            } else if let Some(r) = rows.last_mut() {
                                r.push(cell);
                            }
                        }
                        Event::End(TagEnd::Table) => break,
                        _ => {}
                    }
                }
                out.push(Block::Table(head, rows));
            }
            Event::Rule => {
                flush(&mut cur, &mut out);
                out.push(Block::Rule);
            }
            _ => {}
        }
    }
    if !cur.is_empty() {
        out.push(Block::Para(cur));
    }
    out
}

fn job(ui: &egui::Ui, spans: &[Span], size: f32, force_bold: bool) -> LayoutJob {
    let base = ui.visuals().text_color();
    let mut j = LayoutJob::default();
    j.wrap.max_width = ui.available_width();
    for s in spans {
        let mut f = TextFormat {
            font_id: if s.code { FontId::monospace(size * 0.92) } else { FontId::proportional(size) },
            color: if s.link {
                Color32::from_rgb(110, 170, 255)
            } else if s.code {
                Color32::from_rgb(230, 190, 130)
            } else if s.bold || force_bold {
                Color32::WHITE
            } else {
                base
            },
            italics: s.italic,
            ..Default::default()
        };
        if s.strike {
            f.strikethrough = egui::Stroke::new(1.0, base);
        }
        if s.link {
            f.underline = egui::Stroke::new(1.0, f.color);
        }
        if s.code {
            f.background = Color32::from_gray(45);
        }
        j.append(&s.text, 0.0, f);
    }
    j
}

pub fn show(ui: &mut egui::Ui, blocks: &[Block]) {
    for (i, b) in blocks.iter().enumerate() {
        ui.push_id(i, |ui| show_block(ui, b));
    }
}

fn show_block(ui: &mut egui::Ui, b: &Block) {
    match b {
        Block::Heading(l, spans) => {
            let size = [28.0, 23.0, 19.0, 17.0, 15.5, 14.5][(*l as usize).clamp(1, 6) - 1];
            ui.add_space(6.0);
            ui.label(job(ui, spans, size, true));
            if *l <= 2 {
                ui.separator();
            }
            ui.add_space(2.0);
        }
        Block::Para(spans) => {
            ui.label(job(ui, spans, 14.5, false));
            ui.add_space(6.0);
        }
        Block::Code(code) => {
            egui::Frame::new().fill(Color32::from_gray(28)).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(code).monospace().color(Color32::from_gray(210))));
            });
            ui.add_space(6.0);
        }
        Block::Quote(inner) => {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(3.0, 0.0), egui::Sense::hover());
                let top = r.min;
                ui.vertical(|ui| show(ui, inner));
                let bottom = ui.min_rect().max.y;
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(top, egui::pos2(top.x + 3.0, bottom)),
                    1.0,
                    Color32::from_gray(90),
                );
            });
        }
        Block::List(start, items) => {
            for (n, item) in items.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    let marker = match start {
                        Some(s) => format!("{}.", s + n as u64),
                        None => "•".to_string(),
                    };
                    ui.label(marker);
                    ui.vertical(|ui| show(ui, item));
                });
            }
        }
        Block::Rule => {
            ui.separator();
        }
        Block::Table(head, rows) => {
            egui::Grid::new("tbl").striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                for c in head {
                    ui.label(job(ui, c, 14.0, true));
                }
                ui.end_row();
                for r in rows {
                    for c in r {
                        ui.label(job(ui, c, 14.0, false));
                    }
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
        }
    }
}
