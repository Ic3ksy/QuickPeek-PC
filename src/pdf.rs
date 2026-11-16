//! Aperçu PDF via le moteur intégré à Windows (Windows.Data.Pdf) : aucune bibliothèque embarquée.
//! Le rendu se fait dans un thread dédié, page par page, uniquement pour les pages visibles.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::core::HSTRING;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::{StorageFile, Streams::{DataReader, InMemoryRandomAccessStream}};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

const RENDER_W: u32 = 1100;
const MAX_PAGES: u32 = 3000;

enum Msg {
    Opened(Vec<[f32; 2]>),
    Failed(String),
    Page(usize, ColorImage),
}

pub struct PdfView {
    tx: Sender<usize>,
    rx: Receiver<Msg>,
    sizes: Option<Vec<[f32; 2]>>,
    error: Option<String>,
    textures: HashMap<usize, TextureHandle>,
    requested: HashSet<usize>,
    zoom: f32,
}

impl PdfView {
    pub fn open(ctx: &egui::Context, path: PathBuf) -> Self {
        let (tx_req, rx_req) = channel();
        let (tx_res, rx_res) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || worker(path, rx_req, tx_res, ctx));
        PdfView {
            tx: tx_req,
            rx: rx_res,
            sizes: None,
            error: None,
            textures: HashMap::new(),
            requested: HashSet::new(),
            zoom: 1.0,
        }
    }

    pub fn page_count(&self) -> Option<usize> {
        self.sizes.as_ref().map(|s| s.len())
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Opened(s) => self.sizes = Some(s),
                Msg::Failed(e) => self.error = Some(e),
                Msg::Page(i, img) => {
                    let t = ui.ctx().load_texture(format!("pdf{i}"), img, TextureOptions::LINEAR);
                    self.textures.insert(i, t);
                }
            }
        }
        if let Some(e) = &self.error {
            ui.centered_and_justified(|ui| ui.label(format!("Impossible d'ouvrir le PDF : {e}")));
            return;
        }
        let Some(sizes) = &self.sizes else {
            ui.centered_and_justified(|ui| ui.label("Chargement…"));
            return;
        };

        if ui.input(|i| i.modifiers.ctrl) {
            let z = ui.input(|i| i.zoom_delta());
            self.zoom = (self.zoom * z).clamp(0.3, 4.0);
        }
        let page_w = ((ui.available_width() - 24.0) * self.zoom).max(100.0);

        let mut visible: Vec<usize> = Vec::new();
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            for (i, s) in sizes.iter().enumerate() {
                let h = page_w * s[1] / s[0].max(1.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(page_w, h), egui::Sense::hover());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                visible.push(i);
                match self.textures.get(&i) {
                    Some(t) => {
                        ui.painter().image(
                            t.id(),
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                    None => {
                        ui.painter().rect_filled(rect, 0.0, egui::Color32::from_gray(60));
                    }
                }
            }
        });

        // Demande les pages visibles et leurs voisines, libère les pages lointaines.
        let (lo, hi) = (
            visible.first().copied().unwrap_or(0).saturating_sub(1),
            visible.last().copied().unwrap_or(0) + 1,
        );
        for i in lo..=hi.min(sizes.len().saturating_sub(1)) {
            if self.requested.insert(i) {
                let _ = self.tx.send(i);
            }
        }
        let keep = lo.saturating_sub(2)..=hi + 2;
        self.textures.retain(|i, _| keep.contains(i));
        self.requested.retain(|i| keep.contains(i));
    }
}

fn worker(path: PathBuf, rx: Receiver<usize>, tx: Sender<Msg>, ctx: egui::Context) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let doc = match open(&path) {
        Ok(d) => d,
        Err(e) => {
            let _ = tx.send(Msg::Failed(format!("{} ({:#010x})", e.message(), e.code().0)));
            ctx.request_repaint();
            return;
        }
    };
    let count = doc.PageCount().unwrap_or(0).min(MAX_PAGES);
    let mut sizes = Vec::with_capacity(count as usize);
    for i in 0..count {
        let s = doc.GetPage(i).and_then(|p| p.Size()).map(|s| [s.Width, s.Height]);
        sizes.push(s.unwrap_or([595.0, 842.0]));
    }
    let _ = tx.send(Msg::Opened(sizes));
    ctx.request_repaint();

    while let Ok(i) = rx.recv() {
        if let Ok(img) = render(&doc, i as u32) {
            let _ = tx.send(Msg::Page(i, img));
            ctx.request_repaint();
        }
    }
}

fn open(path: &std::path::Path) -> windows::core::Result<PdfDocument> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_string_lossy().as_ref()))?.join()?;
    PdfDocument::LoadFromFileAsync(&file)?.join()
}

fn render(doc: &PdfDocument, index: u32) -> windows::core::Result<ColorImage> {
    let page = doc.GetPage(index)?;
    let opts = PdfPageRenderOptions::new()?;
    opts.SetDestinationWidth(RENDER_W)?;
    let stream = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&stream, &opts)?.join()?;

    let size = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf)?;

    let img = image::load_from_memory(&buf)
        .map_err(|_| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?
        .to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    Ok(ColorImage::from_rgba_unmultiplied([w, h], img.as_raw()))
}
