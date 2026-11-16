//! Fenêtre d'aperçu : lancée à la demande, une seule vue à la fois.
//! Cadre commun : en-tête (nom + action), barre d'outils propre au contenu, vue, barre d'état.

use crate::archview::ArcView;
use crate::theme::{self, BAR_BG, BG, DIM, HEADER_BG, LINE};
use crate::treeview::TreeView;
use crate::logview::{self, LogView};
use crate::{archive, docx, gl3d, highlight, md, mesh, pdf, shell, svg, table, tree};
use eframe::egui::{self, text::LayoutJob, Color32, FontId, Frame, Key, Layout, Margin, RichText, Stroke, TextStyle};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

enum Content {
    Text { jobs: Vec<LayoutJob> },
    Tree { view: TreeView, text: String, raw: Option<Vec<LayoutJob>>, show_raw: bool, ext: String },
    Mesh { gl: gl3d::GlMesh },
    Markdown { blocks: Vec<md::Block>, text: String, raw: Option<Vec<LayoutJob>>, show_raw: bool, ext: String },
    Doc { blocks: Vec<md::Block> },
    Log(LogView),
    Svg { tex: egui::TextureHandle, jobs: Vec<LayoutJob> },
    Image { tex: egui::TextureHandle },
    Archive(ArcView),
    Table { sheets: Vec<table::Sheet>, sel: usize },
    Pdf(pdf::PdfView),
    Message(String),
}

pub struct Viewer {
    path: PathBuf,
    name: String,
    /// Libellé du type, affiché à droite de la barre d'outils et au début de la barre d'état.
    kind: String,
    size: u64,
    hint: String,
    open_label: String,
    content: Content,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: egui::Vec2,
}

impl Viewer {
    pub fn new(cc: &eframe::CreationContext<'_>, path: PathBuf) -> Self {
        theme::setup(&cc.egui_ctx);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let open_label = match shell::app_name_for(&ext) {
            Some(app) => format!("Ouvrir avec {app}"),
            None => "Ouvrir avec…".to_string(),
        };
        let (content, kind, hint) = load(cc, &path);
        Viewer { path, name, kind, size, hint, open_label, content, yaw: 0.6, pitch: 0.4, zoom: 1.0, pan: egui::Vec2::ZERO }
    }
}

fn load(cc: &eframe::CreationContext<'_>, path: &Path) -> (Content, String, String) {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let font = FontId::monospace(14.5);
    let fail = |what: &str, e: String| (Content::Message(format!("{what} : {e}")), "Erreur".to_string(), String::new());

    if mesh::is_mesh_ext(&ext) {
        let res = mesh::load(path).and_then(|m| {
            let gl = cc.gl.as_ref().ok_or("OpenGL indisponible")?;
            gl3d::create(gl, &m).map(|g| (g, m.triangles))
        });
        return match res {
            Ok((gl, triangles)) => (
                Content::Mesh { gl },
                format!("Modèle 3D {}", ext.to_uppercase()),
                format!("{triangles} triangles · glisser : tourner · molette : zoom"),
            ),
            Err(e) => fail("Impossible d'ouvrir le modèle", e),
        };
    }

    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "jfif" | "gif" | "bmp" | "webp" | "ico") {
        return match load_image(path) {
            Ok(img) => {
                let hint = format!("{}×{} · molette : zoom · glisser : déplacer · double-clic : ajuster", img.size[0], img.size[1]);
                let tex = cc.egui_ctx.load_texture("image", img, egui::TextureOptions::LINEAR);
                (Content::Image { tex }, ext.to_uppercase(), hint)
            }
            Err(e) => fail("Impossible d'ouvrir l'image", e),
        };
    }

    if logview::is_log(path) {
        return match LogView::open(path) {
            Ok(v) => (Content::Log(v), "LOG".into(), String::new()),
            Err(e) => fail("Impossible d'ouvrir le log", e),
        };
    }

    if docx::is_docx_ext(&ext) {
        return match docx::load(path) {
            Ok(blocks) => (Content::Doc { blocks }, "DOCX".into(), "texte et mise en forme · images non affichées".into()),
            Err(e) => fail("Impossible d'ouvrir le document", e),
        };
    }

    if let Some(k) = archive::kind(path) {
        return match archive::load(path, k) {
            Ok(t) => {
                let view = ArcView::new(t, k, path.to_path_buf());
                let label = view.kind_label().to_string();
                (Content::Archive(view), label, String::new())
            }
            Err(e) => fail("Impossible d'ouvrir l'archive", e),
        };
    }

    if ext == "pdf" {
        return (Content::Pdf(pdf::PdfView::open(&cc.egui_ctx, path.to_path_buf())), "PDF".into(), String::new());
    }

    if table::is_table_ext(&ext) {
        return match table::load(path, &ext) {
            Ok(sheets) => {
                let hint = if sheets.len() > 1 { format!("{} feuilles", sheets.len()) } else { String::new() };
                (Content::Table { sheets, sel: 0 }, ext.to_uppercase(), hint)
            }
            Err(e) => fail("Impossible d'ouvrir le tableau", e),
        };
    }

    let mut buf = Vec::new();
    let truncated = match std::fs::File::open(path).and_then(|f| {
        use std::io::Read;
        f.take(MAX_TEXT_BYTES as u64 + 1).read_to_end(&mut buf)
    }) {
        Ok(_) => buf.len() > MAX_TEXT_BYTES,
        Err(e) => return fail("Lecture impossible", e.to_string()),
    };
    buf.truncate(MAX_TEXT_BYTES);

    if buf[..buf.len().min(8192)].contains(&0) {
        return (Content::Message("Fichier binaire : pas d'aperçu disponible.".into()), "Binaire".into(), String::new());
    }
    let text = String::from_utf8_lossy(&buf).trim_start_matches('\u{feff}').to_string();
    let suffix = if truncated { "tronqué à 2 Mo".to_string() } else { String::new() };

    if tree::is_tree_ext(&ext) && !truncated {
        if let Ok(t) = tree::parse(&ext, &text) {
            let label = match ext.as_str() {
                "yml" | "yaml" => "YAML",
                "json" | "jsonc" | "geojson" => "JSON",
                _ => "XML",
            };
            return (
                Content::Tree { view: TreeView::new(t), text, raw: None, show_raw: false, ext: ext.clone() },
                label.to_string(),
                "clic sur une clé = copier le chemin · double-clic sur une valeur = copier".into(),
            );
        }
    }
    if md::is_md_ext(&ext) {
        let blocks = md::parse(&text);
        let hint = if truncated { format!("{suffix} · images distantes bloquées") } else { "images distantes bloquées".into() };
        return (Content::Markdown { blocks, text, raw: None, show_raw: false, ext }, "Markdown".into(), hint);
    }
    if ext == "svg" {
        let jobs = highlight::highlight("xml", &text, font);
        return match svg::render(&buf) {
            Ok(img) => {
                let tex = cc.egui_ctx.load_texture("svg", img, egui::TextureOptions::LINEAR);
                (Content::Svg { tex, jobs }, "SVG".into(), String::new())
            }
            Err(e) => (Content::Text { jobs }, "SVG".into(), format!("rendu impossible ({e})")),
        };
    }
    let jobs = highlight::highlight(&ext, &text, font);
    let kind = if ext.is_empty() { "Texte".to_string() } else { ext.to_uppercase() };
    (Content::Text { jobs }, kind, suffix)
}

/// Décode l'image (orientation EXIF appliquée), réduite à 4096 px max pour tenir en texture GPU.
fn load_image(path: &Path) -> Result<egui::ColorImage, String> {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let orientation = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    img.apply_orientation(orientation);
    if img.width().max(img.height()) > 4096 {
        img = img.thumbnail(4096, 4096);
    }
    let rgba = img.to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

fn show_image(ui: &mut egui::Ui, tex: &egui::TextureHandle, zoom: &mut f32, pan: &mut egui::Vec2) {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    let center = rect.center();
    if resp.double_clicked() {
        *zoom = 1.0;
        *pan = egui::Vec2::ZERO;
    }
    if resp.dragged() {
        *pan += resp.drag_delta();
    }
    if let (true, Some(cursor)) = (resp.hovered(), resp.hover_pos()) {
        let s = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        if s != 0.0 {
            let nz = (*zoom * (1.0 + s * 0.002)).clamp(0.05, 40.0);
            let c = cursor - center;
            *pan = c - (c - *pan) * (nz / *zoom); // le point sous le curseur reste fixe
            *zoom = nz;
        }
    }
    let sz = tex.size_vec2();
    let fit = ((rect.width() - 16.0) / sz.x).min((rect.height() - 16.0) / sz.y).min(1.0).max(0.01);
    let r = egui::Rect::from_center_size(center + *pan, sz * fit * *zoom);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, BG);
    painter.image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
}

fn show_lines(ui: &mut egui::Ui, jobs: &[LayoutJob]) {
    let row_h = ui.text_style_height(&TextStyle::Monospace);
    egui::ScrollArea::both().auto_shrink(false).show_rows(ui, row_h, jobs.len(), |ui, range| {
        for job in &jobs[range] {
            ui.add(egui::Label::new(job.clone()).wrap_mode(egui::TextWrapMode::Extend));
        }
    });
}

fn show_table(ui: &mut egui::Ui, sheet: &table::Sheet) {
    if sheet.rows.is_empty() {
        ui.centered_and_justified(|ui| ui.label("Feuille vide"));
        return;
    }
    egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
        use egui_extras::{Column, TableBuilder};
        let mut t =
            TableBuilder::new(ui).striped(true).resizable(true).max_scroll_height(f32::INFINITY).column(Column::exact(52.0));
        for w in &sheet.widths {
            t = t.column(Column::initial(*w).at_least(30.0).clip(true));
        }
        t.header(26.0, |mut h| {
            h.col(|ui| {
                ui.label(theme::dim("#"));
            });
            for c in 0..sheet.ncols {
                h.col(|ui| {
                    let name = sheet.rows[0].get(c).map(String::as_str).unwrap_or("");
                    ui.add(egui::Label::new(RichText::new(name).family(theme::bold())).truncate());
                });
            }
        })
        .body(|body| {
            body.rows(22.0, sheet.rows.len() - 1, |mut row| {
                let r = row.index() + 1;
                row.col(|ui| {
                    ui.label(theme::dim(r.to_string()));
                });
                for c in 0..sheet.ncols {
                    row.col(|ui| {
                        let v = sheet.rows[r].get(c).map(String::as_str).unwrap_or("");
                        ui.add(egui::Label::new(v).truncate());
                    });
                }
            });
        });
    });
}

enum Act {
    None,
    Extract,
    Open,
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let Viewer { path, name, kind, size, hint, open_label, content, yaw, pitch, zoom, pan } = self;

        // Clavier : Espace / Échap ferment, sauf pendant une saisie (recherche, filtre).
        let typing = ctx.memory(|m| m.focused().is_some());
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if typing {
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if !typing && ctx.input(|i| i.key_pressed(Key::Space)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let toggle_raw = !typing && ctx.input(|i| i.key_pressed(Key::Tab));
        if toggle_raw {
            if let Content::Tree { text, raw, show_raw, ext, .. } | Content::Markdown { text, raw, show_raw, ext, .. } = content {
                *show_raw = !*show_raw;
                if *show_raw && raw.is_none() {
                    *raw = Some(highlight::highlight(ext, text, FontId::monospace(14.5)));
                }
            }
        }

        // En-tête : nom du fichier + action.
        let mut act = Act::None;
        egui::Panel::top("header")
            .frame(Frame::new().fill(HEADER_BG).inner_margin(Margin::symmetric(18, 10)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name.as_str()).family(theme::bold()).size(18.0));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Content::Archive(_) = content {
                            if theme::pill(ui, "Décompresser").clicked() {
                                act = Act::Extract;
                            }
                        } else if !matches!(content, Content::Message(_)) && theme::pill(ui, open_label).clicked() {
                            act = Act::Open;
                        }
                    });
                });
            });
        match act {
            Act::Extract => {
                if let Content::Archive(v) = content {
                    v.extract(&ctx);
                }
            }
            Act::Open => {
                if open_label.ends_with('…') {
                    shell::open_with_dialog(path);
                } else {
                    shell::open(path);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Act::None => {}
        }

        // Barre d'outils.
        egui::Panel::top("toolbar")
            .frame(Frame::new().fill(BAR_BG).inner_margin(Margin::symmetric(14, 8)).stroke(Stroke::new(1.0, LINE)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    match content {
                        Content::Tree { view, .. } => view.toolbar(ui),
                        Content::Archive(v) => v.toolbar(ui),
                        Content::Log(v) => v.toolbar(ui),
                        Content::Markdown { show_raw, text, raw, ext, .. } => {
                            if theme::button(ui, "Source", *show_raw).clicked() {
                                *show_raw = !*show_raw;
                                if *show_raw && raw.is_none() {
                                    *raw = Some(highlight::highlight(ext, text, FontId::monospace(14.5)));
                                }
                            }
                        }
                        _ => {}
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(theme::dim(kind.as_str()).size(15.5));
                        if let Content::Log(v) = content {
                            v.follow_button(ui);
                        }
                        if let Content::Tree { show_raw, text, raw, ext, .. } = content {
                            if theme::button(ui, "Brut", *show_raw).clicked() {
                                *show_raw = !*show_raw;
                                if *show_raw && raw.is_none() {
                                    *raw = Some(highlight::highlight(ext, text, FontId::monospace(14.5)));
                                }
                            }
                        }
                    });
                });
            });

        // Barre d'état.
        let status = match content {
            Content::Archive(v) => v.status(),
            Content::Log(v) => v.status(),
            Content::Pdf(p) => match p.page_count() {
                Some(n) => format!("{}   {n} pages   Ctrl+molette : zoom", human_size(*size)),
                None => human_size(*size),
            },
            Content::Tree { view, .. } => match view.toast() {
                Some(t) => t.to_string(),
                None => format!("{}   {}", human_size(*size), hint),
            },
            _ => format!("{}   {}", human_size(*size), hint),
        };
        egui::Panel::bottom("status")
            .frame(Frame::new().fill(BAR_BG).inner_margin(Margin::symmetric(18, 6)))
            .show_separator_line(false)
            .show(ui, |ui| {
                let label = format!("{kind}   {status}");
                ui.add(egui::Label::new(RichText::new(label.trim_end()).size(14.0).color(DIM)).truncate());
            });

        // Onglets des feuilles (tableurs).
        if let Content::Table { sheets, sel } = content {
            if sheets.len() > 1 {
                egui::Panel::bottom("sheets")
                    .frame(Frame::new().fill(BAR_BG).inner_margin(Margin::symmetric(14, 6)))
                    .show_separator_line(false)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (i, s) in sheets.iter().enumerate() {
                                ui.selectable_value(sel, i, &s.name);
                            }
                        });
                    });
            }
        }

        egui::CentralPanel::default().frame(Frame::new().fill(BG)).show(ui, |ui| match content {
            Content::Text { jobs } => show_lines(ui, jobs),
            Content::Tree { view, raw, show_raw, .. } => {
                if *show_raw {
                    show_lines(ui, raw.as_deref().unwrap_or(&[]));
                } else {
                    view.show(ui);
                }
            }
            Content::Markdown { blocks, raw, show_raw, .. } => {
                if *show_raw {
                    show_lines(ui, raw.as_deref().unwrap_or(&[]));
                } else {
                    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                        Frame::new().inner_margin(Margin::symmetric(36, 10)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            md::show(ui, blocks);
                        });
                    });
                }
            }
            Content::Doc { blocks } => {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    Frame::new().inner_margin(Margin::symmetric(36, 10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        md::show(ui, blocks);
                    });
                });
            }
            Content::Archive(v) => v.show(ui),
            Content::Log(v) => v.show(ui),
            Content::Image { tex } => show_image(ui, tex, zoom, pan),
            Content::Svg { tex, jobs } => {
                egui::Panel::right("svgcode").resizable(true).default_size(420.0).show(ui, |ui| show_lines(ui, jobs));
                egui::CentralPanel::default().show(ui, |ui| {
                    let avail = ui.available_rect_before_wrap();
                    ui.painter().rect_filled(avail, 0.0, Color32::from_gray(238));
                    let sz = tex.size_vec2();
                    let k = ((avail.width() - 24.0) / sz.x).min((avail.height() - 24.0) / sz.y).max(0.01);
                    let r = egui::Rect::from_center_size(avail.center(), sz * k);
                    ui.painter().image(
                        tex.id(),
                        r,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                });
            }
            Content::Table { sheets, sel } => show_table(ui, &sheets[(*sel).min(sheets.len() - 1)]),
            Content::Pdf(p) => p.ui(ui),
            Content::Message(m) => {
                ui.centered_and_justified(|ui| ui.label(m.as_str()));
            }
            Content::Mesh { gl } => {
                let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::drag());
                if resp.dragged() {
                    let d = resp.drag_delta();
                    *yaw += d.x * 0.01;
                    *pitch = (*pitch + d.y * 0.01).clamp(-1.5, 1.5);
                }
                if resp.hovered() {
                    let s = ctx.input(|i| i.smooth_scroll_delta.y);
                    *zoom = (*zoom * (1.0 + s * 0.002)).clamp(0.2, 8.0);
                }
                ui.painter().rect_filled(rect, 0.0, BG);
                let (g, yaw, pitch, zoom) = (*gl, *yaw, *pitch, *zoom);
                let aspect = rect.width() / rect.height().max(1.0);
                ui.painter().add(egui::PaintCallback {
                    rect,
                    callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |_info, painter| {
                        gl3d::draw(painter.gl(), &g, yaw, pitch, zoom, aspect);
                    })),
                });
            }
        });
    }
}

fn human_size(n: u64) -> String {
    theme::human(n)
}
