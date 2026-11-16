//! Coloration syntaxique via syntect, produite en LayoutJob egui (une ligne = un job).
//! Les jeux de syntaxes/thèmes sont chargés une seule fois, à la première utilisation.

use eframe::egui::{text::LayoutJob, Color32, FontId, TextFormat};
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::{SyntaxReference, SyntaxSet};

static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
static THEMES: OnceLock<ThemeSet> = OnceLock::new();

fn syntaxes() -> &'static SyntaxSet {
    SYNTAXES.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn themes() -> &'static ThemeSet {
    THEMES.get_or_init(ThemeSet::load_defaults)
}

/// Extensions / noms absents du jeu par défaut de syntect -> syntaxe voisine.
fn alias(ext: &str) -> &str {
    match ext {
        "ts" | "tsx" | "jsx" | "mjs" | "cjs" | "javascript" | "typescript" => "js",
        "toml" | "cfg" | "conf" | "env" => "ini",
        "ps1" | "psm1" | "powershell" | "bash" | "shell" | "zsh" => "sh",
        "cs" | "kt" | "swift" | "h" | "hpp" | "csharp" | "kotlin" => "java",
        "vue" | "svelte" => "html",
        "rust" => "rs",
        "python" => "py",
        other => other,
    }
}

fn find_syntax(ext: &str) -> &'static SyntaxReference {
    let ss = syntaxes();
    ss.find_syntax_by_extension(alias(ext))
        .or_else(|| ss.find_syntax_by_token(ext))
        .unwrap_or_else(|| ss.find_syntax_plain_text())
}

/// Une `LayoutJob` par ligne ; `numbered` ajoute la gouttière de numéros de ligne.
pub fn highlight_lines(ext: &str, text: &str, font: FontId, numbered: bool) -> Vec<LayoutJob> {
    let ss = syntaxes();
    let theme = &themes().themes["base16-eighties.dark"];
    let mut hl = HighlightLines::new(find_syntax(ext), theme);

    let gutter_w = text.lines().count().to_string().len().max(3);
    let gutter = TextFormat::simple(font.clone(), Color32::from_gray(110));

    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let mut job = LayoutJob::default();
        if numbered {
            job.append(&format!("{:>w$}  ", i + 1, w = gutter_w), 0.0, gutter.clone());
        }
        let with_nl = format!("{line}\n");
        match hl.highlight_line(&with_nl, ss) {
            Ok(ranges) => {
                for (style, piece) in ranges {
                    let piece = piece.trim_end_matches(['\n', '\r']);
                    if piece.is_empty() {
                        continue;
                    }
                    let c = style.foreground;
                    job.append(piece, 0.0, TextFormat::simple(font.clone(), Color32::from_rgb(c.r, c.g, c.b)));
                }
            }
            Err(_) => job.append(line, 0.0, TextFormat::simple(font.clone(), Color32::LIGHT_GRAY)),
        }
        out.push(job);
    }
    out
}

pub fn highlight(ext: &str, text: &str, font: FontId) -> Vec<LayoutJob> {
    highlight_lines(ext, text, font, true)
}
