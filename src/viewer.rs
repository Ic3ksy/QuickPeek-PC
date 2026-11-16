//! Fenêtre d'aperçu : lancée à la demande, une seule vue à la fois.

use crate::{archive, gl3d, highlight, md, mesh, pdf, svg, table, tree};
use eframe::egui::{self, text::LayoutJob, Color32, FontId, Key, RichText, TextStyle};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_CHILDREN: usize = 500;

enum Content {
    Text { jobs: Vec<LayoutJob> },
    Tree { root: tree::Node, text: String, raw: Option<Vec<LayoutJob>>, show_raw: bool, ext: String },
    Mesh { gl: gl3d::GlMesh, triangles: usize },
    Markdown { blocks: Vec<md::Block>, text: String, raw: Option<Vec<LayoutJob>>, show_raw: bool, ext: String },
    Svg { tex: egui::TextureHandle, jobs: Vec<LayoutJob> },
    Image { tex: egui::TextureHandle },
    Archive { root: tree::Node },
    Table { sheets: Vec<table::Sheet>, sel: usize },
    Pdf(pdf::PdfView),
    Message(String),
}

pub struct Viewer {
    name: String,
    info: String,
    content: Content,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: egui::Vec2,
}

fn human(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} o"),
        1024..=1_048_575 => format!("{:.1} Ko", n as f64 / 1024.0),
        _ => format!("{:.1} Mo", n as f64 / 1_048_576.0),
    }
}

impl Viewer {
    pub fn new(cc: &eframe::CreationContext<'_>, path: PathBuf) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let (content, kind) = load(cc, &path);
        Viewer { name, info: format!("{kind} · {}", human(size)), content, yaw: 0.6, pitch: 0.4, zoom: 1.0, pan: egui::Vec2::ZERO }
    }
}

fn load(cc: &eframe::CreationContext<'_>, path: &Path) -> (Content, String) {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let font = FontId::monospace(13.0);

    if mesh::is_mesh_ext(&ext) {
        let res = mesh::load(path).and_then(|m| {
            let gl = cc.gl.as_ref().ok_or("OpenGL indisponible")?;
            gl3d::create(gl, &m).map(|g| (g, m.triangles))
        });
        return match res {
            Ok((gl, triangles)) => (Content::Mesh { gl, triangles }, format!("Modèle 3D {}", ext.to_uppercase())),
            Err(e) => (Content::Message(format!("Impossible d'ouvrir le modèle : {e}")), "Erreur".into()),
        };
    }

    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "jfif" | "gif" | "bmp" | "webp" | "ico") {
        return match load_image(path) {
            Ok(img) => {
                let kind = format!("{} · {}×{}", ext.to_uppercase(), img.size[0], img.size[1]);
                let tex = cc.egui_ctx.load_texture("image", img, egui::TextureOptions::LINEAR);
                (Content::Image { tex }, kind)
            }
            Err(e) => (Content::Message(format!("Impossible d'ouvrir l'image : {e}")), "Erreur".into()),
        };
    }

    if let Some(k) = archive::kind(path) {
        return match archive::load(path, k) {
            Ok((root, files, total)) => (
                Content::Archive { root },
                format!("{} · {files} fichiers · {} décompressés", k.to_uppercase().replace("TGZ", "TAR.GZ"), human(total)),
            ),
            Err(e) => (Content::Message(format!("Impossible d'ouvrir l'archive : {e}")), "Erreur".into()),
        };
    }

    if ext == "pdf" {
        return (Content::Pdf(pdf::PdfView::open(&cc.egui_ctx, path.to_path_buf())), "PDF".into());
    }

    if table::is_table_ext(&ext) {
        return match table::load(path, &ext) {
            Ok(sheets) => {
                let kind = if sheets.len() > 1 { format!("{} · {} feuilles", ext.to_uppercase(), sheets.len()) } else { ext.to_uppercase() };
                (Content::Table { sheets, sel: 0 }, kind)
            }
            Err(e) => (Content::Message(format!("Impossible d'ouvrir le tableau : {e}")), "Erreur".into()),
        };
    }

    let mut buf = Vec::new();
    let truncated = match std::fs::File::open(path).and_then(|f| {
        use std::io::Read;
        f.take(MAX_TEXT_BYTES as u64 + 1).read_to_end(&mut buf)
    }) {
        Ok(_) => buf.len() > MAX_TEXT_BYTES,
        Err(e) => return (Content::Message(format!("Lecture impossible : {e}")), "Erreur".into()),
    };
    buf.truncate(MAX_TEXT_BYTES);

    if buf[..buf.len().min(8192)].contains(&0) {
        return (Content::Message("Fichier binaire : pas d'aperçu disponible.".into()), "Binaire".into());
    }
    let text = String::from_utf8_lossy(&buf).trim_start_matches('\u{feff}').to_string();
    let suffix = if truncated { " (tronqué à 2 Mo)" } else { "" };

    if tree::is_tree_ext(&ext) && !truncated {
        if let Ok(root) = tree::parse(&ext, &text) {
            return (
                Content::Tree { root, text, raw: None, show_raw: false, ext: ext.clone() },
                format!("{} · Tab : vue brute", ext.to_uppercase()),
            );
        }
    }
    if md::is_md_ext(&ext) {
        let blocks = md::parse(&text);
        return (
            Content::Markdown { blocks, text, raw: None, show_raw: false, ext },
            format!("Markdown{suffix} · Tab : source"),
        );
    }
    if ext == "svg" {
        let jobs = highlight::highlight("xml", &text, font);
        return match svg::render(&buf) {
            Ok(img) => {
                let tex = cc.egui_ctx.load_texture("svg", img, egui::TextureOptions::LINEAR);
                (Content::Svg { tex, jobs }, "SVG".into())
            }
            Err(e) => (Content::Text { jobs }, format!("SVG · rendu impossible ({e})")),
        };
    }
    let jobs = highlight::highlight(&ext, &text, font);
    let kind = if ext.is_empty() { "Texte".to_string() } else { ext.to_uppercase() };
    (Content::Text { jobs }, format!("{kind}{suffix}"))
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
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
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
    painter.rect_filled(rect, 0.0, Color32::from_gray(30));
    painter.image(
        tex.id(),
        r,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    painter.text(
        rect.left_bottom() + egui::vec2(8.0, -8.0),
        egui::Align2::LEFT_BOTTOM,
        format!("{:.0} % · glisser : déplacer · molette : zoom · double-clic : ajuster", fit * *zoom * 100.0),
        FontId::proportional(12.0),
        Color32::from_gray(140),
    );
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
    {
        egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
            use egui_extras::{Column, TableBuilder};
            let mut t = TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .max_scroll_height(f32::INFINITY)
                .column(Column::exact(52.0));
            for w in &sheet.widths {
                t = t.column(Column::initial(*w).at_least(30.0).clip(true));
            }
            t.header(24.0, |mut h| {
                h.col(|ui| {
                    ui.weak("#");
                });
                for c in 0..sheet.ncols {
                    h.col(|ui| {
                        let name = sheet.rows[0].get(c).map(String::as_str).unwrap_or("");
                        ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
                    });
                }
            })
            .body(|body| {
                body.rows(20.0, sheet.rows.len() - 1, |mut row| {
                    let r = row.index() + 1;
                    row.col(|ui| {
                        ui.weak(r.to_string());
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
}

fn show_node(ui: &mut egui::Ui, node: &tree::Node, depth: usize) {
    if node.children.is_empty() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&node.label).color(Color32::from_rgb(130, 170, 255)).monospace());
            if let Some(v) = &node.value {
                ui.label(RichText::new(v).color(Color32::from_rgb(190, 200, 150)).monospace());
            }
        });
        return;
    }
    egui::CollapsingHeader::new(RichText::new(&node.label).color(Color32::from_rgb(240, 180, 110)).monospace())
        .default_open(depth == 0)
        .show(ui, |ui| {
            for (i, c) in node.children.iter().take(MAX_CHILDREN).enumerate() {
                ui.push_id(i, |ui| show_node(ui, c, depth + 1));
            }
            if node.children.len() > MAX_CHILDREN {
                ui.weak(format!("… {} éléments de plus", node.children.len() - MAX_CHILDREN));
            }
        });
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Space)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctx.input(|i| i.key_pressed(Key::Tab)) {
            if let Content::Tree { text, raw, show_raw, ext, .. }
            | Content::Markdown { text, raw, show_raw, ext, .. } = &mut self.content
            {
                *show_raw = !*show_raw;
                if *show_raw && raw.is_none() {
                    *raw = Some(highlight::highlight(ext, text, FontId::monospace(13.0)));
                }
            }
        }

        egui::Panel::top("header").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.name).strong());
                ui.weak(&self.info);
                if let Content::Pdf(p) = &self.content {
                    if let Some(n) = p.page_count() {
                        ui.weak(format!("· {n} pages · Ctrl+molette : zoom"));
                    }
                }
            });
        });

        if let Content::Table { sheets, sel } = &mut self.content {
            if sheets.len() > 1 {
                egui::Panel::bottom("sheets").show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (i, s) in sheets.iter().enumerate() {
                            ui.selectable_value(sel, i, &s.name);
                        }
                    });
                });
            }
        }

        egui::CentralPanel::default().show(ui, |ui| match &mut self.content {
            Content::Text { jobs } => show_lines(ui, jobs),
            Content::Tree { root, raw, show_raw, .. } => {
                if *show_raw {
                    show_lines(ui, raw.as_deref().unwrap_or(&[]));
                } else {
                    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| show_node(ui, root, 0));
                }
            }
            Content::Markdown { blocks, raw, show_raw, .. } => {
                if *show_raw {
                    show_lines(ui, raw.as_deref().unwrap_or(&[]));
                } else {
                    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                        ui.set_max_width(820.0f32.min(ui.available_width()));
                        md::show(ui, blocks);
                    });
                }
            }
            Content::Archive { root } => {
                egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| show_node(ui, root, 0));
            }
            Content::Image { tex } => show_image(ui, tex, &mut self.zoom, &mut self.pan),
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
            Content::Mesh { gl, triangles } => {
                let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::drag());
                if resp.dragged() {
                    let d = resp.drag_delta();
                    self.yaw += d.x * 0.01;
                    self.pitch = (self.pitch + d.y * 0.01).clamp(-1.5, 1.5);
                }
                if resp.hovered() {
                    let s = ctx.input(|i| i.smooth_scroll_delta.y);
                    self.zoom = (self.zoom * (1.0 + s * 0.002)).clamp(0.2, 8.0);
                }
                ui.painter().rect_filled(rect, 0.0, Color32::from_gray(24));
                let (g, yaw, pitch, zoom) = (*gl, self.yaw, self.pitch, self.zoom);
                let aspect = rect.width() / rect.height().max(1.0);
                ui.painter().add(egui::PaintCallback {
                    rect,
                    callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |_info, painter| {
                        gl3d::draw(painter.gl(), &g, yaw, pitch, zoom, aspect);
                    })),
                });
                ui.painter().text(
                    rect.left_bottom() + egui::vec2(8.0, -8.0),
                    egui::Align2::LEFT_BOTTOM,
                    format!("{triangles} triangles · glisser : tourner · molette : zoom"),
                    FontId::proportional(12.0),
                    Color32::from_gray(140),
                );
            }
        });
    }
}

