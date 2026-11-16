#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archive;
mod archview;
mod daemon;
mod docx;
mod explorer;
mod gl3d;
mod highlight;
mod logview;
mod md;
mod mesh;
mod pdf;
mod shell;
mod svg;
mod table;
mod theme;
mod tray;
mod tree;
mod treeview;
mod viewer;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result {
    // Pas de console en release : on garde la trace d'un plantage dans un fichier.
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write(std::env::temp_dir().join("quickpeek-crash.log"), info.to_string());
    }));
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--probe") => {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let fg = args.next().and_then(|a| a.parse::<isize>().ok()).unwrap_or(0);
            explorer::probe(windows::Win32::Foundation::HWND(fg as *mut _));
            Ok(())
        }
        Some("--view") => {
            let Some(path) = args.next().map(PathBuf::from) else { return Ok(()) };
            let title = path.file_name().map_or_else(|| "QuickPeek".to_string(), |n| n.to_string_lossy().into_owned());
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
                    .with_inner_size([960.0, 700.0])
                    .with_min_inner_size([480.0, 300.0])
                    .with_title(title)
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
