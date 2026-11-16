//! Rastérisation SVG via resvg (polices : quelques polices système chargées à la demande).

use eframe::egui::ColorImage;
use resvg::{tiny_skia, usvg};
use std::sync::Arc;

const MAX_SIDE: f32 = 1024.0;

pub fn render(data: &[u8]) -> Result<ColorImage, String> {
    let mut db = usvg::fontdb::Database::new();
    for f in ["segoeui", "segoeuib", "arial", "arialbd", "times", "consola"] {
        if let Ok(data) = std::fs::read(format!("C:\\Windows\\Fonts\\{f}.ttf")) {
            db.load_font_data(data);
        }
    }
    db.set_sans_serif_family("Segoe UI");
    db.set_serif_family("Times New Roman");
    db.set_monospace_family("Consolas");
    db.set_cursive_family("Segoe UI");
    db.set_fantasy_family("Segoe UI");

    let opt = usvg::Options { fontdb: Arc::new(db), font_family: "Segoe UI".into(), ..Default::default() };
    let tree = usvg::Tree::from_data(data, &opt).map_err(|e| e.to_string())?;
    let size = tree.size();
    let (w, h) = (size.width().max(1.0), size.height().max(1.0));
    let scale = MAX_SIDE / w.max(h);
    let (pw, ph) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    let mut pixmap = tiny_skia::Pixmap::new(pw, ph).ok_or("dimensions invalides")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Ok(ColorImage::from_rgba_premultiplied([pw as usize, ph as usize], pixmap.data()))
}
