#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archive;
mod daemon;
mod explorer;
mod gl3d;
mod highlight;
mod md;
mod mesh;
mod pdf;
mod svg;
mod table;
mod tray;
mod tree;
mod viewer;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--view") => {
            let Some(path) = args.next().map(PathBuf::from) else { return Ok(()) };
            let mut viewport = egui::ViewportBuilder::default();
            if let Ok(img) = image::load_from_memory(include_bytes!("../assets/icon.ico")) {
                let rgba = img.to_rgba8();
                viewport = viewport.with_icon(egui::IconData {
                    width: rgba.width(),
                    height: rgba.height(),
                    rgba: rgba.into_raw(),
                });
            }
            let options = eframe::NativeOptions {
                viewport: viewport
                    .with_inner_size([900.0, 650.0])
                    .with_min_inner_size([320.0, 200.0])
                    .with_title("QuickPeek")
                    .with_always_on_top(),
                depth_buffer: 24,
                ..Default::default()
            };
            eframe::run_native("QuickPeek", options, Box::new(|cc| Ok(Box::new(viewer::Viewer::new(cc, path)))))
        }
        _ => {
            daemon::run();
            Ok(())
        }
    }
}
