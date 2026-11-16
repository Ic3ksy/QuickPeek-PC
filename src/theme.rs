//! Habillage commun : polices Windows, couleurs, boutons arrondis, champ de recherche.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Response, RichText, Stroke,
    TextEdit, Ui,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(30, 30, 32);
pub const HEADER_BG: Color32 = Color32::from_rgb(47, 47, 49);
pub const BAR_BG: Color32 = Color32::from_rgb(40, 40, 42);
pub const FIELD_BG: Color32 = Color32::from_rgb(34, 34, 36);
pub const LINE: Color32 = Color32::from_rgb(62, 62, 66);
pub const TEXT: Color32 = Color32::from_rgb(235, 235, 240);
pub const DIM: Color32 = Color32::from_rgb(140, 140, 148);
pub const ACCENT: Color32 = Color32::from_rgb(86, 140, 255);

// Couleurs de la vue arbre / code.
pub const KEY: Color32 = Color32::from_rgb(182, 160, 255);
pub const STR: Color32 = Color32::from_rgb(134, 204, 134);
pub const NUM: Color32 = Color32::from_rgb(240, 170, 100);
pub const KEYWORD: Color32 = Color32::from_rgb(240, 120, 170);

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn load_font(fonts: &mut FontDefinitions, name: &str, file: &str, families: &[FontFamily]) {
    if let Ok(bytes) = std::fs::read(format!("C:\\Windows\\Fonts\\{file}")) {
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
        for f in families {
            fonts.families.entry(f.clone()).or_default().insert(0, name.to_owned());
        }
    }
}

pub fn setup(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    // Segoe UI (interface), Consolas (code) : lus à la volée depuis Windows, rien d'embarqué.
    let base = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.entry(bold()).or_default().extend(base);
    load_font(&mut fonts, "segoeui", "segoeui.ttf", &[FontFamily::Proportional]);
    load_font(&mut fonts, "segoeui-bold", "segoeuib.ttf", &[bold()]);
    load_font(&mut fonts, "consolas", "consola.ttf", &[FontFamily::Monospace]);
    ctx.set_fonts(fonts);

    ctx.set_visuals(egui::Visuals::dark());
    ctx.global_style_mut(|s| {
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = BG;
        v.extreme_bg_color = FIELD_BG;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = Color32::from_rgb(52, 84, 150);
        let r = CornerRadius::same(8);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = r;
        }
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(46, 46, 49);
        v.widgets.inactive.bg_fill = Color32::from_rgb(46, 46, 49);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(58, 58, 62);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(84, 84, 90));
        v.widgets.active.weak_bg_fill = Color32::from_rgb(70, 70, 76);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(15.5));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(14.5));
        s.spacing.button_padding = egui::vec2(14.0, 5.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
    });
}

/// Bouton de barre d'outils ; `selected` dessine le contour bleu (état actif).
pub fn button(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let mut b = egui::Button::new(RichText::new(text).size(15.0)).corner_radius(8);
    if selected {
        b = b.stroke(Stroke::new(1.5, ACCENT));
    }
    ui.add(b)
}

/// Bouton en pilule du bandeau d'en-tête (« Ouvrir avec … », « Décompresser »).
pub fn pill(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(15.5))
            .corner_radius(16)
            .fill(Color32::from_rgb(68, 68, 72))
            .stroke(Stroke::NONE)
            .min_size(egui::vec2(0.0, 32.0)),
    )
}

pub fn search_box(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    ui.add(
        TextEdit::singleline(text)
            .hint_text(RichText::new(hint).color(DIM))
            .font(FontId::proportional(15.0))
            .desired_width(width)
            .margin(Margin::symmetric(10, 6)),
    )
}

pub fn human(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} o"),
        1024..=1_048_575 => format!("{:.1} Ko", n as f64 / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.1} Mo", n as f64 / 1_048_576.0),
        _ => format!("{:.2} Go", n as f64 / 1_073_741_824.0),
    }
}

pub fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(DIM)
}
