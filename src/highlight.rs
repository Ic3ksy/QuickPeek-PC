//! Coloration syntaxique via syntect, produite en LayoutJob egui (une ligne = un job).

use eframe::egui::{text::LayoutJob, Color32, FontId, TextFormat};
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;

pub fn highlight(ext: &str, text: &str, font: FontId) -> Vec<LayoutJob> {
    let ss = SyntaxSet::load_defaults_newlines();
    let ts = ThemeSet::load_defaults();
    let theme = &ts.themes["base16-ocean.dark"];

    // Extensions absentes du jeu par défaut de syntect -> syntaxe voisine.
    let ext = match ext {
        "ts" | "tsx" | "jsx" | "mjs" | "cjs" => "js",
        "toml" | "cfg" | "conf" | "env" => "ini",
        "ps1" | "psm1" => "sh",
        "cs" | "kt" | "swift" | "h" | "hpp" => "java",
        "vue" | "svelte" => "html",
        other => other,
    };
    let syntax = ss
        .find_syntax_by_extension(ext)
        .unwrap_or_else(|| ss.find_syntax_plain_text());
    let mut hl = HighlightLines::new(syntax, theme);

    let gutter_w = text.lines().count().to_string().len().max(3);
    let gutter = TextFormat::simple(font.clone(), Color32::from_gray(110));

    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let mut job = LayoutJob::default();
        job.append(&format!("{:>w$}  ", i + 1, w = gutter_w), 0.0, gutter.clone());
        let with_nl = format!("{line}\n");
        match hl.highlight_line(&with_nl, &ss) {
            Ok(ranges) => {
                for (style, piece) in ranges {
                    let piece = piece.trim_end_matches(['\n', '\r']);
                    if piece.is_empty() {
                        continue;
                    }
                    let c = style.foreground;
                    job.append(
                        piece,
                        0.0,
                        TextFormat::simple(font.clone(), Color32::from_rgb(c.r, c.g, c.b)),
                    );
                }
            }
            Err(_) => job.append(line, 0.0, TextFormat::simple(font.clone(), Color32::LIGHT_GRAY)),
        }
        out.push(job);
    }
    out
}
