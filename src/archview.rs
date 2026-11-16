//! Vue archive : arbre en tableau (Nom / Taille / Compressé / Modifié), filtre par nom, extraction.

use crate::archive::{self, ArcTree};
use crate::shell;
use crate::theme::{self, human, DIM, LINE, TEXT};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Sense, Shape, Stroke, Ui};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const ROW_H: f32 = 26.0;
const INDENT: f32 = 18.0;
const W_MTIME: f32 = 128.0;
const W_CSIZE: f32 = 96.0;

pub struct ArcView {
    tree: ArcTree,
    visible: Vec<usize>,
    dirty: bool,
    query: String,
    selected: Option<usize>,
    kind: &'static str,
    path: PathBuf,
    state: Arc<Mutex<String>>,
}

impl ArcView {
    pub fn new(tree: ArcTree, kind: &'static str, path: PathBuf) -> Self {
        ArcView {
            tree,
            visible: Vec::new(),
            dirty: true,
            query: String::new(),
            selected: None,
            kind,
            path,
            state: Arc::new(Mutex::new(String::new())),
        }
    }

    pub fn kind_label(&self) -> &'static str {
        archive::label(self.kind)
    }

    /// Texte de la barre d'état (après le type).
    pub fn status(&self) -> String {
        let t = &self.tree;
        let mut s = format!("{} {}   {} décompressé", t.files, if t.files > 1 { "fichiers" } else { "fichier" }, human(t.size));
        if let Some(c) = t.csize {
            s.push_str(&format!("   {} compressé", human(c)));
        }
        let st = self.state.lock().map(|g| g.clone()).unwrap_or_default();
        if !st.is_empty() {
            s.push_str(&format!("   ·   {st}"));
        }
        s
    }

    /// Lance l'extraction dans un thread, puis ouvre le dossier créé.
    pub fn extract(&self, ctx: &egui::Context) {
        if self.state.lock().map(|s| s.starts_with("Décompression")).unwrap_or(false) {
            return;
        }
        if let Ok(mut s) = self.state.lock() {
            *s = "Décompression…".into();
        }
        let (state, path, kind, ctx) = (self.state.clone(), self.path.clone(), self.kind, ctx.clone());
        std::thread::spawn(move || {
            let msg = match archive::extract(&path, kind) {
                Ok(dest) => {
                    shell::open(&dest);
                    format!("Décompressé dans {}", dest.display())
                }
                Err(e) => format!("Échec de la décompression : {e}"),
            };
            if let Ok(mut s) = state.lock() {
                *s = msg;
            }
            ctx.request_repaint();
        });
    }

    fn set_all(&mut self, open: bool) {
        for n in self.tree.nodes.iter_mut().skip(1) {
            if n.is_dir {
                n.open = open;
            }
        }
        self.dirty = true;
    }

    fn rebuild(&mut self) {
        self.visible.clear();
        let nodes = &self.tree.nodes;
        let q = self.query.to_lowercase();
        let filtering = !q.is_empty();
        // En filtrage : un nœud est gardé s'il correspond ou si un descendant correspond.
        let mut keep: Vec<bool> = nodes.iter().map(|n| filtering && n.name.to_lowercase().contains(&q)).collect();
        if filtering {
            for i in (1..nodes.len()).rev() {
                if keep[i] && nodes[i].parent != archive::NONE {
                    keep[nodes[i].parent] = true;
                }
            }
        }
        let mut stack: Vec<usize> = nodes[0].children.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            if filtering && !keep[id] {
                continue;
            }
            self.visible.push(id);
            let n = &nodes[id];
            if n.is_dir && (n.open || filtering) {
                stack.extend(n.children.iter().rev());
            }
        }
        self.dirty = false;
    }

    pub fn toolbar(&mut self, ui: &mut Ui) {
        if theme::button(ui, "Tout déplier", false).clicked() {
            self.set_all(true);
        }
        if theme::button(ui, "Tout replier", false).clicked() {
            self.set_all(false);
        }
        if theme::search_box(ui, &mut self.query, "Filtrer par nom…", 240.0).changed() {
            self.dirty = true;
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if self.dirty {
            self.rebuild();
        }
        let width = ui.available_width();
        let right = width - 18.0;
        let (x_mtime, x_csize, x_size) = (right, right - W_MTIME, right - W_MTIME - W_CSIZE);

        // En-tête de colonnes.
        let (hr, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        let p = ui.painter();
        let head = |s: &str| egui::RichText::new(s).family(theme::bold()).size(15.0).color(DIM);
        let hfont = FontId::new(15.0, theme::bold());
        p.text(pos2(hr.left() + 22.0, hr.center().y), Align2::LEFT_CENTER, "Nom", hfont.clone(), TEXT);
        for (x, s) in [(x_size, "Taille"), (x_csize, "Compressé"), (x_mtime, "Modifié")] {
            p.text(pos2(hr.left() + x, hr.center().y), Align2::RIGHT_CENTER, s, hfont.clone(), DIM);
        }
        let _ = head;
        p.line_segment([hr.left_bottom(), hr.right_bottom()], Stroke::new(1.0, LINE));

        let mut toggle = Vec::new();
        let mut select = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let n = self.visible.len();
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW_H, n, |ui, range| {
            for row in range {
                let id = self.visible[row];
                let node = &self.tree.nodes[id];
                let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
                let painter = ui.painter();
                let left = rect.left();
                if self.selected == Some(id) || resp.hovered() {
                    let r = Rect::from_min_max(pos2(left + 4.0, rect.top() + 1.0), pos2(rect.right() - 4.0, rect.bottom() - 1.0));
                    painter.rect_filled(r, CornerRadius::same(5), Color32::from_rgb(46, 46, 50));
                }
                let d = node.depth.saturating_sub(1) as f32;
                let tx = left + 10.0 + d * INDENT;
                let cy = rect.center().y;
                if node.is_dir {
                    let c = pos2(tx + 4.0, cy);
                    let pts = if node.open || !self.query.is_empty() {
                        vec![pos2(c.x - 3.5, c.y - 2.0), pos2(c.x + 3.5, c.y - 2.0), pos2(c.x, c.y + 2.5)]
                    } else {
                        vec![pos2(c.x - 2.0, c.y - 3.5), pos2(c.x - 2.0, c.y + 3.5), pos2(c.x + 2.5, c.y)]
                    };
                    painter.add(Shape::convex_polygon(pts, DIM, Stroke::NONE));
                    draw_folder(painter, pos2(tx + 23.0, cy));
                } else {
                    draw_file(painter, pos2(tx + 23.0, cy));
                }
                let name_font = FontId::new(15.5, FontFamily::Proportional);
                let name_x = tx + 40.0;
                let g = painter.layout_no_wrap(node.name.clone(), name_font.clone(), TEXT);
                let name_w = g.size().x;
                painter.galley(pos2(name_x, cy - g.size().y / 2.0), g, TEXT);
                if node.is_dir {
                    let c = format!("{} {}", node.files, if node.files > 1 { "fichiers" } else { "fichier" });
                    painter.text(pos2(name_x + name_w + 8.0, cy), Align2::LEFT_CENTER, c, FontId::proportional(14.5), DIM);
                }
                let f = FontId::proportional(15.0);
                painter.text(pos2(left + x_size, cy), Align2::RIGHT_CENTER, human(node.size), f.clone(), TEXT);
                if let Some(c) = node.csize {
                    painter.text(pos2(left + x_csize, cy), Align2::RIGHT_CENTER, human(c), f.clone(), TEXT);
                }
                if let Some(m) = &node.mtime {
                    painter.text(pos2(left + x_mtime, cy), Align2::RIGHT_CENTER, m, f, TEXT);
                }
                if resp.clicked() {
                    select = Some(id);
                    if node.is_dir {
                        toggle.push(id);
                    }
                }
            }
        });
        if let Some(s) = select {
            self.selected = Some(s);
        }
        for id in toggle {
            let o = self.tree.nodes[id].open;
            self.tree.nodes[id].open = !o;
            self.dirty = true;
        }
    }
}

fn draw_folder(p: &egui::Painter, c: egui::Pos2) {
    let body = Rect::from_min_size(pos2(c.x - 8.5, c.y - 5.0), vec2(17.0, 12.0));
    let tab = Rect::from_min_size(pos2(c.x - 8.5, c.y - 7.5), vec2(7.0, 4.0));
    p.rect_filled(tab, CornerRadius::same(1), Color32::from_rgb(150, 155, 166));
    p.rect_filled(body, CornerRadius::same(2), Color32::from_rgb(176, 181, 192));
}

fn draw_file(p: &egui::Painter, c: egui::Pos2) {
    let (l, t, w, h, fold) = (c.x - 6.0, c.y - 8.0, 12.0, 16.0, 4.5);
    let page = vec![pos2(l, t), pos2(l + w - fold, t), pos2(l + w, t + fold), pos2(l + w, t + h), pos2(l, t + h)];
    p.add(Shape::convex_polygon(page, Color32::from_rgb(214, 214, 220), Stroke::NONE));
    let tri = vec![pos2(l + w - fold, t), pos2(l + w, t + fold), pos2(l + w - fold, t + fold)];
    p.add(Shape::convex_polygon(tri, Color32::from_rgb(160, 160, 170), Stroke::NONE));
}
