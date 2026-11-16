//! Vue arbre (JSON / YAML / XML) : lignes virtualisées, guides d'indentation, niveaux, recherche,
//! copie du chemin (clic sur une clé) ou de la valeur (double-clic).

use crate::theme::{self, DIM, KEY, KEYWORD, NUM, STR, TEXT};
use crate::tree::{Kind, Tree, NONE};
use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Color32, CornerRadius, FontId, Key, Rect, Sense, Shape, Stroke, TextFormat, Ui,
};
use std::collections::HashSet;
use std::time::{Duration, Instant};

const ROW_H: f32 = 24.0;
const INDENT: f32 = 17.0;
const ELEMENT: Color32 = Color32::from_rgb(240, 180, 110);

#[derive(Default)]
struct Actions {
    toggle: Vec<usize>,
    copy: Option<String>,
    select: Option<usize>,
}

pub struct TreeView {
    tree: Tree,
    visible: Vec<usize>,
    dirty: bool,
    query: String,
    matches: Vec<usize>,
    match_set: HashSet<usize>,
    cur: Option<usize>,
    selected: Option<usize>,
    toast: Option<(String, Instant)>,
    scroll_to_row: Option<usize>,
}

impl TreeView {
    pub fn new(tree: Tree) -> Self {
        let mut v = TreeView {
            tree,
            visible: Vec::new(),
            dirty: true,
            query: String::new(),
            matches: Vec::new(),
            match_set: HashSet::new(),
            cur: None,
            selected: None,
            toast: None,
            scroll_to_row: None,
        };
        if v.tree.nodes.len() <= 3000 {
            v.set_all(true);
        } else {
            v.set_level(3);
        }
        v
    }

    pub fn toast(&self) -> Option<&str> {
        self.toast.as_ref().filter(|(_, t)| t.elapsed() < Duration::from_millis(2500)).map(|(s, _)| s.as_str())
    }

    fn set_all(&mut self, open: bool) {
        for n in &mut self.tree.nodes {
            n.open = open;
        }
        if !open {
            if let Some(r) = self.tree.nodes.first_mut() {
                r.open = true;
            }
        }
        self.dirty = true;
    }

    fn set_level(&mut self, level: usize) {
        for n in &mut self.tree.nodes {
            n.open = (n.depth as usize + 1) < level;
        }
        self.dirty = true;
    }

    fn rebuild(&mut self) {
        self.visible.clear();
        if self.tree.nodes.is_empty() {
            return;
        }
        let mut stack = vec![0usize];
        while let Some(id) = stack.pop() {
            self.visible.push(id);
            let n = &self.tree.nodes[id];
            if n.open {
                stack.extend(n.children.iter().rev());
            }
        }
        self.dirty = false;
    }

    fn update_matches(&mut self) {
        self.matches.clear();
        self.match_set.clear();
        self.cur = None;
        let q = self.query.to_lowercase();
        if q.is_empty() {
            return;
        }
        for (i, n) in self.tree.nodes.iter().enumerate() {
            if n.key.to_lowercase().contains(&q) || n.value.to_lowercase().contains(&q) {
                self.matches.push(i);
                self.match_set.insert(i);
            }
        }
    }

    fn go_next(&mut self) {
        if self.matches.is_empty() {
            return;
        }
        let next = self.cur.map_or(0, |c| (c + 1) % self.matches.len());
        self.cur = Some(next);
        let id = self.matches[next];
        let mut p = self.tree.nodes[id].parent;
        while p != NONE {
            self.tree.nodes[p].open = true;
            p = self.tree.nodes[p].parent;
        }
        self.rebuild();
        self.scroll_to_row = self.visible.iter().position(|&x| x == id);
    }

    /// Partie gauche de la barre d'outils.
    pub fn toolbar(&mut self, ui: &mut Ui) {
        if theme::button(ui, "Tout déplier", false).clicked() {
            self.set_all(true);
        }
        if theme::button(ui, "Tout replier", false).clicked() {
            self.set_all(false);
        }
        for n in 2..=4 {
            if theme::button(ui, &format!("Niv. {n}"), false).clicked() {
                self.set_level(n);
            }
        }
        let r = theme::search_box(ui, &mut self.query, "Rechercher (Entrée : suivant)", 240.0);
        if r.changed() {
            self.update_matches();
            self.go_next();
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.go_next();
            r.request_focus();
        }
        if !self.query.is_empty() {
            let label = match self.cur {
                Some(c) => format!("{}/{}", c + 1, self.matches.len()),
                None => "0 résultat".to_string(),
            };
            ui.label(theme::dim(label));
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if self.dirty {
            self.rebuild();
        }
        let mut act = Actions::default();
        let mut area = egui::ScrollArea::both().auto_shrink(false);
        if let Some(row) = self.scroll_to_row.take() {
            area = area.vertical_scroll_offset((row as f32 * ROW_H - 120.0).max(0.0));
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let n = self.visible.len();
        area.show_rows(ui, ROW_H, n, |ui, range| {
            for row in range {
                self.draw_row(ui, self.visible[row], &mut act);
            }
        });

        for id in act.toggle {
            let o = self.tree.nodes[id].open;
            self.tree.nodes[id].open = !o;
            self.dirty = true;
        }
        if let Some(s) = act.select {
            self.selected = Some(s);
        }
        if let Some(text) = act.copy {
            let shown: String = text.chars().take(80).collect();
            ui.ctx().copy_text(text);
            self.toast = Some((format!("Copié : {shown}"), Instant::now()));
            ui.ctx().request_repaint_after(Duration::from_millis(2600));
        }
    }

    fn draw_row(&self, ui: &mut Ui, id: usize, act: &mut Actions) {
        let n = &self.tree.nodes[id];
        let container = self.tree.is_container(id);
        let mono = FontId::monospace(15.0);
        let fmt = |c: Color32| TextFormat::simple(mono.clone(), c);

        // Clé.
        let mut kj = LayoutJob::default();
        let has_key = !n.key.is_empty();
        if has_key {
            if n.index {
                kj.append(&n.key, 0.0, fmt(DIM));
            } else {
                kj.append(&n.key, 0.0, fmt(if n.kind == Kind::Element { ELEMENT } else { KEY }));
            }
            if n.kind != Kind::Element {
                kj.append(": ", 0.0, fmt(DIM));
            } else {
                kj.append(" ", 0.0, fmt(DIM));
            }
        }
        // Valeur / accolades.
        let mut vj = LayoutJob::default();
        let count = n.children.len();
        match n.kind {
            Kind::Object => {
                let s = if n.open { "{".to_string() } else { format!("{{ … }}  {count}") };
                vj.append(&s, 0.0, fmt(DIM));
            }
            Kind::Array => {
                let s = if n.open { "[".to_string() } else { format!("[ … ]  {count}") };
                vj.append(&s, 0.0, fmt(DIM));
            }
            Kind::Element => {
                if !n.open {
                    vj.append(&format!("({count})"), 0.0, fmt(DIM));
                }
            }
            Kind::Str | Kind::Attr => vj.append(&clip(&n.value), 0.0, fmt(STR)),
            Kind::Num => vj.append(&n.value, 0.0, fmt(NUM)),
            Kind::Bool => vj.append(&n.value, 0.0, fmt(KEYWORD)),
            Kind::Null => vj.append(&n.value, 0.0, fmt(DIM)),
            Kind::Text => vj.append(&clip(&n.value), 0.0, fmt(TEXT)),
        }
        let painter = ui.painter().clone();
        let kg = painter.layout_job(kj);
        let vg = painter.layout_job(vj);

        let x0 = INDENT * n.depth as f32 + 10.0;
        let text_x = x0 + 18.0;
        let total = text_x + kg.size().x + vg.size().x + 24.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(total), ROW_H), Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let left = rect.left();
        let selected = self.selected == Some(id);
        let is_cur = self.cur.is_some_and(|c| self.matches[c] == id);
        let row_rect = Rect::from_min_max(pos2(left + 4.0, rect.top() + 1.0), pos2(rect.right() - 4.0, rect.bottom() - 1.0));
        if is_cur {
            painter.rect_filled(row_rect, CornerRadius::same(5), Color32::from_rgba_unmultiplied(190, 150, 20, 120));
        } else if self.match_set.contains(&id) {
            painter.rect_filled(row_rect, CornerRadius::same(5), Color32::from_rgba_unmultiplied(190, 150, 20, 55));
        } else if selected || resp.hovered() {
            painter.rect_filled(row_rect, CornerRadius::same(5), Color32::from_rgb(46, 46, 50));
        }
        // Guides d'indentation.
        for d in 0..n.depth {
            let x = left + 10.0 + INDENT * d as f32 + 5.0;
            painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0, Color32::from_rgb(58, 58, 62)));
        }
        // Triangle de dépliage.
        if container {
            let c = pos2(left + x0 + 5.0, rect.center().y);
            let pts = if n.open {
                vec![pos2(c.x - 4.0, c.y - 2.0), pos2(c.x + 4.0, c.y - 2.0), pos2(c.x, c.y + 3.0)]
            } else {
                vec![pos2(c.x - 2.0, c.y - 4.0), pos2(c.x - 2.0, c.y + 4.0), pos2(c.x + 3.0, c.y)]
            };
            painter.add(Shape::convex_polygon(pts, DIM, Stroke::NONE));
        }
        let ty = rect.center().y;
        let kw = kg.size().x;
        painter.galley(pos2(left + text_x, ty - kg.size().y / 2.0), kg, TEXT);
        painter.galley(pos2(left + text_x + kw, ty - vg.size().y / 2.0), vg, TEXT);

        // Interactions.
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let px = p.x - left;
                if container && px < text_x {
                    act.toggle.push(id);
                } else if has_key && px >= text_x && px <= text_x + kw {
                    act.copy = Some(self.tree.path_of(id));
                } else if container {
                    act.toggle.push(id);
                }
            }
            act.select = Some(id);
        }
        if resp.double_clicked() && !container {
            act.copy = Some(self.tree.raw_value(id));
        }
    }
}

fn clip(s: &str) -> String {
    const MAX: usize = 400;
    if s.chars().count() > MAX {
        let head: String = s.chars().take(MAX).collect();
        format!("{head}…")
    } else {
        s.to_string()
    }
}
