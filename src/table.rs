//! Chargement de données tabulaires : CSV/TSV (encodage et séparateur détectés) et classeurs Excel/ODS.

use calamine::{open_workbook_auto, Data, Reader};
use std::path::Path;

const MAX_ROWS: usize = 200_000;
const MAX_COLS: usize = 200;
const MAX_CSV_BYTES: u64 = 50 * 1024 * 1024;

pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub ncols: usize,
    pub widths: Vec<f32>,
}

pub fn is_table_ext(ext: &str) -> bool {
    matches!(ext, "csv" | "tsv" | "xlsx" | "xlsm" | "xlsb" | "xls" | "ods")
}

pub fn load(path: &Path, ext: &str) -> Result<Vec<Sheet>, String> {
    match ext {
        "csv" | "tsv" => load_csv(path, ext == "tsv"),
        _ => load_excel(path),
    }
}

fn build(name: String, rows: Vec<Vec<String>>) -> Sheet {
    let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut widths = vec![40.0f32; ncols];
    for r in rows.iter().take(200) {
        for (i, c) in r.iter().enumerate() {
            widths[i] = widths[i].max(c.chars().count().min(60) as f32 * 7.5 + 16.0);
        }
    }
    Sheet { name, rows, ncols, widths }
}

fn load_csv(path: &Path, tsv: bool) -> Result<Vec<Sheet>, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_CSV_BYTES {
        return Err("fichier CSV trop volumineux (> 50 Mo)".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    // UTF-8 sinon Windows-1252 (approché par Latin-1), fréquent pour les CSV Excel français.
    let text: String = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    };

    let delim = if tsv {
        b'\t'
    } else {
        let first = text.lines().next().unwrap_or("");
        [b';', b',', b'\t', b'|']
            .into_iter()
            .max_by_key(|d| first.bytes().filter(|b| b == d).count())
            .unwrap_or(b',')
    };

    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delim)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for rec in rdr.records().take(MAX_ROWS) {
        let rec = rec.map_err(|e| e.to_string())?;
        rows.push(rec.iter().take(MAX_COLS).map(str::to_string).collect());
    }
    Ok(vec![build("CSV".into(), rows)])
}

fn load_excel(path: &Path) -> Result<Vec<Sheet>, String> {
    let mut wb = open_workbook_auto(path).map_err(|e| e.to_string())?;
    let mut sheets = Vec::new();
    for name in wb.sheet_names() {
        let Ok(range) = wb.worksheet_range(&name) else { continue };
        let rows = range
            .rows()
            .take(MAX_ROWS)
            .map(|r| {
                r.iter()
                    .take(MAX_COLS)
                    .map(|c| if matches!(c, Data::Empty) { String::new() } else { c.to_string() })
                    .collect()
            })
            .collect();
        sheets.push(build(name, rows));
    }
    if sheets.is_empty() {
        return Err("classeur vide".into());
    }
    Ok(sheets)
}
