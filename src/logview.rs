//! Vue des fichiers de log : lecture de la FIN du fichier (même énorme), couleurs par niveau,
//! filtre par niveau et par texte avec surlignage, suivi en direct (comme `tail -f`).

use crate::theme::{self, human, ACCENT, DIM, TEXT};
use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, TextFormat,
    TextStyle, Ui,
};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TAIL_BYTES: u64 = 8 * 1024 * 1024;
const MAX_LINES: usize = 300_000;
const MAX_LINE_CHARS: usize = 2000;
const POLL: Duration = Duration::from_millis(700);

const ERR: Color32 = Color32::from_rgb(255, 120, 120);
const WARN: Color32 = Color32::from_rgb(238, 190, 84);
const STAMP: Color32 = Color32::from_rgb(120, 120, 130);

/// 0 = erreur, 1 = avertissement, 2 = info, 3 = debug.
type Level = usize;

struct Line {
    text: String,
    level: Level,
    /// Octets occupés par l'horodatage en début de ligne.
    ts: usize,
}

pub fn is_log(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    name.ends_with(".log") || name.contains(".log.")
}

pub struct LogView {
    path: PathBuf,
    lines: Vec<Line>,
    offset: u64,
    partial: Vec<u8>,
    total_size: u64,
    head_cut: bool,
    last_level: Level,
    counts: [usize; 4],
    levels: [bool; 4],
    query: String,
    qchars: Vec<char>,
    visible: Vec<u32>,
    dirty: bool,
    follow: bool,
    first: bool,
    /// Demande de défilement vers la fin au prochain affichage (nouvelles lignes en mode suivi).
    want_bottom: bool,
    last_poll: Instant,
    toast: Option<(String, Instant)>,
}

impl LogView {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut f = File::open(path).map_err(|e| e.to_string())?;
        let size = f.metadata().map_err(|e| e.to_string())?.len();
        let start = size.saturating_sub(TAIL_BYTES);
        f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
        let mut buf = Vec::with_capacity((size - start) as usize);
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        // On repart d'une ligne entière quand on a coupé le début.
        let head_cut = start > 0;
        if head_cut {
            if let Some(p) = buf.iter().position(|&b| b == b'\n') {
                buf.drain(..=p);
            }
        }
        let mut v = LogView {
            path: path.to_path_buf(),
            lines: Vec::new(),
            offset: start + (size - start),
            partial: Vec::new(),
            total_size: size,
            head_cut,
            last_level: 2,
            counts: [0; 4],
            levels: [true; 4],
            query: String::new(),
            qchars: Vec::new(),
            visible: Vec::new(),
            dirty: true,
            follow: false,
            first: true,
            want_bottom: false,
            last_poll: Instant::now(),
            toast: None,
        };
        v.feed(buf);
        Ok(v)
    }

    /// Ajoute des octets lus ; seules les lignes complètes sont consommées.
    fn feed(&mut self, mut bytes: Vec<u8>) {
        if !self.partial.is_empty() {
            let mut p = std::mem::take(&mut self.partial);
            p.append(&mut bytes);
            bytes = p;
        }
        let cut = match bytes.iter().rposition(|&b| b == b'\n') {
            Some(p) => p + 1,
            None => {
                self.partial = bytes;
                return;
            }
        };
        self.partial = bytes.split_off(cut);
        // UTF-8, sinon Windows-1252 (approché par Latin-1).
        let text = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
        };
        for raw in text.lines() {
            self.push_line(raw);
        }
        if self.lines.len() > MAX_LINES {
            let drop = self.lines.len() - MAX_LINES;
            self.lines.drain(..drop);
            self.recount();
            self.dirty = true;
        }
    }

    fn push_line(&mut self, raw: &str) {
        let mut text: String = raw.trim_end_matches('\r').chars().take(MAX_LINE_CHARS).collect();
        if text.chars().count() == MAX_LINE_CHARS {
            text.push('…');
        }
        let level = detect_level(&text).unwrap_or(self.last_level);
        self.last_level = level;
        let ts = timestamp_len(&text);
        self.counts[level] += 1;
        let idx = self.lines.len() as u32;
        let keep = self.levels[level] && (self.qchars.is_empty() || contains_fold(&text, &self.qchars));
        self.lines.push(Line { text, level, ts });
        if keep && !self.dirty {
            self.visible.push(idx);
        }
    }

    fn recount(&mut self) {
        self.counts = [0; 4];
        for l in &self.lines {
            self.counts[l.level] += 1;
        }
    }

    fn rebuild(&mut self) {
        self.visible.clear();
        for (i, l) in self.lines.iter().enumerate() {
            if self.levels[l.level] && (self.qchars.is_empty() || contains_fold(&l.text, &self.qchars)) {
                self.visible.push(i as u32);
            }
        }
        self.dirty = false;
    }

    /// Lit ce qui a été ajouté au fichier (mode suivi).
    fn poll(&mut self) {
        let Ok(mut f) = File::open(&self.path) else { return };
        let Ok(size) = f.metadata().map(|m| m.len()) else { return };
        if size < self.offset {
            // Fichier tronqué ou tourné : on repart de zéro.
            if let Ok(fresh) = LogView::open(&self.path) {
                let (levels, query, qchars, follow) = (self.levels, self.query.clone(), self.qchars.clone(), self.follow);
                *self = fresh;
                (self.levels, self.query, self.qchars, self.follow, self.first) = (levels, query, qchars, follow, false);
            }
            return;
        }
        if size > self.offset && f.seek(SeekFrom::Start(self.offset)).is_ok() {
            let mut buf = Vec::new();
            if f.take(size - self.offset).read_to_end(&mut buf).is_ok() {
                self.offset = size;
                self.total_size = size;
                self.feed(buf);
                self.want_bottom = true;
            }
        }
    }

    pub fn status(&self) -> String {
        let mut s = format!(
            "{}   {} lignes   {} erreurs   {} avertissements",
            human(self.total_size),
            self.lines.len(),
            self.counts[0],
            self.counts[1]
        );
        if self.head_cut {
            s.push_str(&format!("   fin du fichier ({} max)", human(TAIL_BYTES)));
        }
        if let Some((t, at)) = &self.toast {
            if at.elapsed() < Duration::from_millis(2500) {
                s = t.clone();
            }
        }
        s
    }

    /// Partie gauche de la barre d'outils : niveaux (avec compteurs) et filtre.
    pub fn toolbar(&mut self, ui: &mut Ui) {
        for (i, label, color) in [(0, "Erreurs", ERR), (1, "Avert.", WARN), (2, "Infos", TEXT), (3, "Debug", DIM)] {
            let on = self.levels[i];
            let text = RichText::new(format!("{label} {}", self.counts[i])).size(15.0).color(if on { color } else { DIM });
            let mut b = egui::Button::new(text).corner_radius(8);
            if on {
                b = b.stroke(Stroke::new(1.5, ACCENT));
            }
            if ui.add(b).clicked() {
                self.levels[i] = !on;
                self.dirty = true;
            }
        }
        if theme::search_box(ui, &mut self.query, "Filtrer les lignes…", 240.0).changed() {
            self.qchars = self.query.chars().map(fold).collect();
            self.dirty = true;
        }
        if !self.query.is_empty() {
            ui.label(theme::dim(format!("{} lignes", self.visible.len())));
        }
    }

    /// Partie droite : bascule du suivi en direct.
    pub fn follow_button(&mut self, ui: &mut Ui) {
        if theme::button(ui, "Suivre", self.follow).clicked() {
            self.follow = !self.follow;
            self.want_bottom = self.follow;
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if self.follow && self.last_poll.elapsed() >= POLL {
            self.poll();
            self.last_poll = Instant::now();
        }
        if self.follow {
            ui.ctx().request_repaint_after(POLL);
        }
        if self.dirty {
            self.rebuild();
        }
        let n = self.visible.len();
        let row_h = ui.text_style_height(&TextStyle::Monospace) + 3.0;
        let mut area = egui::ScrollArea::both().auto_shrink(false).stick_to_bottom(self.follow);
        if self.first || self.want_bottom {
            // À l'ouverture (et à chaque nouvelle ligne en mode suivi) on va à la fin du log,
            // là où se trouve l'information récente. egui borne le décalage au maximum possible.
            self.first = false;
            self.want_bottom = false;
            area = area.vertical_scroll_offset((n as f32 * row_h - ui.available_height() + row_h).max(0.0));
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let font = FontId::monospace(14.5);
        let mut copy: Option<String> = None;
        area.show_rows(ui, row_h, n, |ui, range| {
            for vi in range {
                let line = &self.lines[self.visible[vi] as usize];
                let job = self.build_job(line, &font);
                let painter = ui.painter().clone();
                let galley = painter.layout_job(job);
                let w = (galley.size().x + 28.0).max(ui.available_width());
                let (rect, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let tint = match line.level {
                    0 => Some(Color32::from_rgba_unmultiplied(255, 90, 90, 26)),
                    1 => Some(Color32::from_rgba_unmultiplied(238, 190, 84, 18)),
                    _ => None,
                };
                let r = Rect::from_min_max(pos2(rect.left(), rect.top()), pos2(rect.right(), rect.bottom()));
                if resp.hovered() {
                    painter.rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(40, 40, 44));
                } else if let Some(t) = tint {
                    painter.rect_filled(r, CornerRadius::ZERO, t);
                }
                painter.galley(pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
                if resp.double_clicked() {
                    copy = Some(line.text.clone());
                }
            }
        });
        if let Some(t) = copy {
            let shown: String = t.chars().take(80).collect();
            ui.ctx().copy_text(t);
            self.toast = Some((format!("Ligne copiée : {shown}"), Instant::now()));
            ui.ctx().request_repaint_after(Duration::from_millis(2600));
        }
    }

    fn build_job(&self, l: &Line, font: &FontId) -> LayoutJob {
        let base = match l.level {
            0 => ERR,
            1 => WARN,
            3 => DIM,
            _ => TEXT,
        };
        let text = l.text.as_str();
        let len = text.len();
        let matches = if self.qchars.is_empty() { Vec::new() } else { match_ranges(text, &self.qchars) };
        let mut cuts = vec![0, l.ts.min(len), len];
        for &(a, b) in &matches {
            cuts.push(a);
            cuts.push(b);
        }
        cuts.sort_unstable();
        cuts.dedup();
        let mut job = LayoutJob::default();
        for w in cuts.windows(2) {
            let seg = &text[w[0]..w[1]];
            if seg.is_empty() {
                continue;
            }
            let hit = matches.iter().any(|&(a, b)| w[0] >= a && w[1] <= b);
            let mut f = TextFormat::simple(font.clone(), if w[1] <= l.ts { STAMP } else { base });
            if hit {
                f.color = Color32::WHITE;
                f.background = Color32::from_rgb(112, 92, 0);
            }
            job.append(seg, 0.0, f);
        }
        job
    }
}

/// Minuscule sans accent, un caractère pour un caractère : « Échec » se trouve avec « echec ».
fn fold(c: char) -> char {
    let l = c.to_lowercase().next().unwrap_or(c);
    match l {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        _ => l,
    }
}

fn matches_at(rest: &str, q: &[char]) -> bool {
    let mut it = rest.chars();
    q.iter().all(|&qc| it.next().map(fold) == Some(qc))
}

fn contains_fold(text: &str, q: &[char]) -> bool {
    text.char_indices().any(|(i, _)| matches_at(&text[i..], q))
}

/// Plages d'octets (début, fin) des occurrences, sans chevauchement.
fn match_ranges(text: &str, q: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut skip_until = 0;
    for (i, _) in text.char_indices() {
        if i < skip_until || !matches_at(&text[i..], q) {
            continue;
        }
        let end = text[i..].chars().take(q.len()).map(char::len_utf8).sum::<usize>() + i;
        out.push((i, end));
        skip_until = end;
    }
    out
}

/// Niveau d'après les premiers mots de la ligne ; `None` pour une ligne de continuation (trace de pile…).
fn detect_level(text: &str) -> Option<Level> {
    let head: String = text.chars().take(120).collect();
    let mut found = None;
    for tok in head.split(|c: char| !c.is_alphanumeric()) {
        let level = match tok.to_ascii_uppercase().as_str() {
            "ERROR" | "ERR" | "FATAL" | "CRITICAL" | "SEVERE" | "ERREUR" | "CRIT" | "EMERG" | "ALERT" => 0,
            "WARN" | "WARNING" | "WRN" | "AVERT" | "AVERTISSEMENT" => 1,
            "INFO" | "INF" | "NOTICE" | "INFORMATION" => 2,
            "DEBUG" | "DBG" | "TRACE" | "VERBOSE" | "FINE" | "FINER" => 3,
            _ => continue,
        };
        found = Some(level);
        break;
    }
    found.or_else(|| {
        let up = head.to_ascii_uppercase();
        (up.starts_with("TRACEBACK") || up.contains("EXCEPTION")).then_some(0)
    })
}

/// Longueur (octets) de l'horodatage en tête de ligne (`2026-11-16 14:02:11,123`, `[14:02:11]`, ISO…).
fn timestamp_len(text: &str) -> usize {
    let (start, bracket) = if text.starts_with('[') { (1, true) } else { (0, false) };
    let rest = &text[start..];
    if !rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return 0;
    }
    let first_end = rest.find(' ').unwrap_or(rest.len());
    let first = &rest[..first_end];
    let mut end = first_end;
    if !first.contains(':') {
        // Date seule : l'heure suit dans le mot suivant.
        if !(first.contains('-') || first.contains('/')) {
            return 0;
        }
        let after = &rest[first_end..];
        let next = after.trim_start();
        let sp = after.len() - next.len();
        let word_end = next.find(' ').unwrap_or(next.len());
        if !next[..word_end].contains(':') || !next.starts_with(|c: char| c.is_ascii_digit()) {
            return 0;
        }
        end = first_end + sp + word_end;
    }
    let mut total = start + end;
    if bracket && text[total..].starts_with(']') {
        total += 1;
    }
    total
}
