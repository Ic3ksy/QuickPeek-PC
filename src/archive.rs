//! Liste le contenu d'une archive (zip et dérivés, tar, tar.gz) sous forme d'arbre. Rien n'est extrait.

use crate::tree::Node;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

const MAX_ENTRIES: usize = 300_000;

pub fn kind(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        return Some("tgz");
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
    match ext.as_str() {
        "zip" | "jar" | "war" | "apk" | "nupkg" | "vsix" | "docx" | "pptx" | "odt" | "odp" | "epub" => Some("zip"),
        "tar" => Some("tar"),
        _ => None,
    }
}

#[derive(Default)]
struct Dir {
    dirs: BTreeMap<String, Dir>,
    files: Vec<(String, u64)>,
}

impl Dir {
    fn insert(&mut self, path: &str, size: u64, is_dir: bool) {
        let mut cur = self;
        let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
        let Some((last, dirs)) = parts.split_last() else { return };
        for d in dirs {
            cur = cur.dirs.entry(d.to_string()).or_default();
        }
        if is_dir {
            cur.dirs.entry(last.to_string()).or_default();
        } else {
            cur.files.push((last.to_string(), size));
        }
    }

    fn count(&self) -> usize {
        self.files.len() + self.dirs.values().map(Dir::count).sum::<usize>()
    }

    fn into_nodes(self) -> Vec<Node> {
        let mut out: Vec<Node> = self
            .dirs
            .into_iter()
            .map(|(name, d)| {
                let n = d.count();
                Node { label: format!("{name}/  ({n})"), value: None, children: d.into_nodes() }
            })
            .collect();
        let mut files = self.files;
        files.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        out.extend(files.into_iter().map(|(n, s)| Node { label: n, value: Some(human(s)), children: Vec::new() }));
        out
    }
}

fn human(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} o"),
        1024..=1_048_575 => format!("{:.1} Ko", n as f64 / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.1} Mo", n as f64 / 1_048_576.0),
        _ => format!("{:.2} Go", n as f64 / 1_073_741_824.0),
    }
}

/// Renvoie (racine, nombre de fichiers, taille décompressée totale).
pub fn load(path: &Path, kind: &str) -> Result<(Node, usize, u64), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut root = Dir::default();
    let mut total = 0u64;
    let mut files = 0usize;

    match kind {
        "zip" => {
            let mut z = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
            for i in 0..z.len().min(MAX_ENTRIES) {
                let Ok(f) = z.by_index_raw(i) else { continue };
                if !f.is_dir() {
                    total += f.size();
                    files += 1;
                }
                let name = f.name().map(|n| n.into_owned()).unwrap_or_default();
                root.insert(&name, f.size(), f.is_dir());
            }
        }
        _ => {
            let reader: Box<dyn std::io::Read> = if kind == "tgz" {
                Box::new(flate2::read::GzDecoder::new(BufReader::new(file)))
            } else {
                Box::new(BufReader::new(file))
            };
            let mut ar = tar::Archive::new(reader);
            for e in ar.entries().map_err(|e| e.to_string())?.take(MAX_ENTRIES) {
                let Ok(e) = e else { break };
                let is_dir = e.header().entry_type().is_dir();
                let size = e.header().size().unwrap_or(0);
                if let Ok(p) = e.path() {
                    if !is_dir {
                        total += size;
                        files += 1;
                    }
                    root.insert(&p.to_string_lossy(), size, is_dir);
                }
            }
        }
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok((Node { label: name, value: None, children: root.into_nodes() }, files, total))
}
