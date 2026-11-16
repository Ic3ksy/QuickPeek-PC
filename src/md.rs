//! Markdown : analyse (pulldown-cmark) en blocs, puis rendu egui.

use crate::highlight;
use crate::theme::{self, ACCENT, DIM, LINE};
use eframe::egui::{
    self, text::LayoutJob, Color32, FontId, Margin, Pos2, Sense, Shape, Stroke, TextFormat, Vec2,
};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::iter::Peekable;

#[derive(Clone, Default)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
}

pub enum Block {
    Heading(u8, Vec<Span>),
    Para(Vec<Span>),
    /// Lignes déjà colorées.
    Code(Vec<LayoutJob>),
    Quote(Vec<Block>),
    List(Option<u64>, Vec<Vec<Block>>),
    /// Case à cocher d'une liste de tâches (premier bloc de l'élément).
    Task(bool),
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
        if let Event::TaskListMarker(done) = ev {
            out.push(Block::Task(done));
            continue;
        }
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
                let lang = match &kind {
                    CodeBlockKind::Fenced(l) => l.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                let code = code.trim_end_matches('\n');
                out.push(Block::Code(highlight::highlight_lines(&lang, code, FontId::monospace(14.5), false)));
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
        let bold = s.bold || force_bold;
        let mut f = TextFormat {
            font_id: if s.code {
                FontId::monospace(size * 0.93)
            } else if bold {
                FontId::new(size, theme::bold())
            } else {
                FontId::proportional(size)
            },
            color: if s.link {
                Color32::from_rgb(110, 170, 255)
            } else if s.code {
                Color32::from_rgb(240, 160, 120)
            } else {
                base
            },
            italics: s.italic,
            ..Default::default()
        };
        if s.strike {
            f.strikethrough = Stroke::new(1.0, base);
        }
        if s.link {
            f.underline = Stroke::new(1.0, f.color);
        }
        if s.code {
            f.background = Color32::from_rgb(48, 48, 52);
        }
        j.append(&s.text, 0.0, f);
    }
    j
}

pub fn show(ui: &mut egui::Ui, blocks: &[Block]) {
    show_blocks(ui, blocks, false);
}

/// `tight` : contenu d'un élément de liste (pas d'espace après les paragraphes).
fn show_blocks(ui: &mut egui::Ui, blocks: &[Block], tight: bool) {
    for (i, b) in blocks.iter().enumerate() {
        ui.push_id(i, |ui| show_block(ui, b, tight));
    }
}

fn checkbox(ui: &mut egui::Ui, done: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
    ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(62, 62, 66));
    if done {
        let o = rect.min;
        let pts: Vec<Pos2> = [(4.0, 9.5), (7.5, 13.0), (14.0, 5.5)].iter().map(|&(x, y)| o + Vec2::new(x, y)).collect();
        ui.painter().add(Shape::line(pts, Stroke::new(1.8, ACCENT)));
    }
}

fn show_block(ui: &mut egui::Ui, b: &Block, tight: bool) {
    match b {
        Block::Heading(l, spans) => {
            let size = [30.0, 24.0, 20.0, 18.0, 16.0, 15.0][(*l as usize).clamp(1, 6) - 1];
            ui.add_space(if *l == 1 { 14.0 } else { 10.0 });
            ui.label(job(ui, spans, size, true));
            if *l <= 2 {
                ui.add_space(4.0);
                ui.separator();
            }
            ui.add_space(6.0);
        }
        Block::Para(spans) => {
            ui.label(job(ui, spans, 15.5, false));
            if !tight {
                ui.add_space(8.0);
            }
        }
        Block::Task(_) => {}
        Block::Code(lines) => {
            egui::Frame::new().fill(Color32::from_rgb(40, 40, 43)).corner_radius(10.0).inner_margin(Margin::symmetric(14, 12)).show(
                ui,
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for l in lines {
                        ui.add(egui::Label::new(l.clone()).wrap_mode(egui::TextWrapMode::Extend));
                    }
                },
            );
            ui.add_space(10.0);
        }
        Block::Quote(inner) => {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(3.0, 0.0), Sense::hover());
                let top = r.min;
                ui.vertical(|ui| show_blocks(ui, inner, false));
                let bottom = ui.min_rect().max.y;
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(top, egui::pos2(top.x + 3.0, bottom)),
                    1.5,
                    Color32::from_gray(90),
                );
            });
        }
        Block::List(start, items) => {
            for (n, item) in items.iter().enumerate() {
                let marker = match start {
                    Some(s) => format!("{}.", s + n as u64),
                    None => "•".to_string(),
                };
                if let Some(Block::Task(done)) = item.first() {
                    // Élément de tâche : puce, case et texte alignés sur la même ligne.
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.label(egui::RichText::new(marker).size(15.5));
                        checkbox(ui, *done);
                        show_blocks(ui, &item[1..], true);
                    });
                } else {
                    ui.horizontal_top(|ui| {
                        ui.add_space(14.0);
                        ui.label(egui::RichText::new(marker).size(15.5));
                        ui.vertical(|ui| show_blocks(ui, item, true));
                    });
                }
            }
            ui.add_space(6.0);
        }
        Block::Rule => {
            ui.separator();
        }
        Block::Table(head, rows) => {
            let ncols = head.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(0));
            let width_of = |c: &Vec<Span>| c.iter().map(|s| s.text.chars().count()).sum::<usize>();
            let mut widths = vec![30.0f32; ncols];
            for (i, c) in head.iter().enumerate() {
                widths[i] = widths[i].max(width_of(c) as f32 * 8.5);
            }
            for r in rows {
                for (i, c) in r.iter().enumerate() {
                    widths[i] = widths[i].max(width_of(c) as f32 * 8.0);
                }
            }
            let cell = |ui: &mut egui::Ui, spans: &[Span], w: f32, header: bool| {
                egui::Frame::new().stroke(Stroke::new(1.0, LINE)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_min_width(w);
                    ui.label(job(ui, spans, 15.5, header));
                });
            };
            egui::Grid::new("tbl").spacing([0.0, 0.0]).show(ui, |ui| {
                for (i, c) in head.iter().enumerate() {
                    cell(ui, c, widths[i], true);
                }
                ui.end_row();
                for r in rows {
                    for (i, c) in r.iter().enumerate() {
                        cell(ui, c, widths[i], false);
                    }
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
        }
    }
    let _ = DIM;
}
