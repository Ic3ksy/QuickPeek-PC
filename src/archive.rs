//! Archives (zip et dérivés, tar, tar.gz) : catalogue sous forme d'arène (tailles, dates, dossiers
//! agrégés) et extraction vers un dossier voisin. La liste ne décompresse rien.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 300_000;
pub const NONE: usize = usize::MAX;

pub struct ANode {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub csize: Option<u64>,
    pub mtime: Option<String>,
    /// Nombre de fichiers contenus (dossiers).
    pub files: usize,
    pub children: Vec<usize>,
    pub parent: usize,
    pub depth: u16,
    pub open: bool,
}

pub struct ArcTree {
    /// Le nœud 0 est une racine virtuelle, jamais affichée.
    pub nodes: Vec<ANode>,
    pub files: usize,
    pub size: u64,
    pub csize: Option<u64>,
}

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

pub fn label(kind: &str) -> &'static str {
    match kind {
        "tgz" => "TAR.GZ",
        "tar" => "TAR",
        _ => "ZIP",
    }
}

struct Entry {
    size: u64,
    csize: Option<u64>,
    mtime: Option<String>,
}

#[derive(Default)]
struct Dir {
    dirs: BTreeMap<String, Dir>,
    files: Vec<(String, Entry)>,
}

impl Dir {
    fn insert(&mut self, path: &str, entry: Option<Entry>) {
        let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
        let Some((last, dirs)) = parts.split_last() else { return };
        let mut cur = self;
        for d in dirs {
            cur = cur.dirs.entry(d.to_string()).or_default();
        }
        match entry {
            Some(e) => cur.files.push((last.to_string(), e)),
            None => {
                cur.dirs.entry(last.to_string()).or_default();
            }
        }
    }
}

fn emit(nodes: &mut Vec<ANode>, dir: Dir, name: String, parent: usize, depth: u16, open: bool) -> usize {
    let id = nodes.len();
    nodes.push(ANode {
        name,
        is_dir: true,
        size: 0,
        csize: None,
        mtime: None,
        files: 0,
        children: Vec::new(),
        parent,
        depth,
        open,
    });
    let mut dirs: Vec<(String, Dir)> = dir.dirs.into_iter().collect();
    dirs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    let (mut size, mut files) = (0u64, 0usize);
    for (n, d) in dirs {
        let c = emit(nodes, d, n, id, depth + 1, true);
        size += nodes[c].size;
        files += nodes[c].files;
        nodes[id].children.push(c);
    }
    let mut fl = dir.files;
    fl.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    for (n, e) in fl {
        let c = nodes.len();
        nodes.push(ANode {
            name: n,
            is_dir: false,
            size: e.size,
            csize: e.csize,
            mtime: e.mtime,
            files: 0,
            children: Vec::new(),
            parent: id,
            depth: depth + 1,
            open: false,
        });
        size += e.size;
        files += 1;
        nodes[id].children.push(c);
    }
    nodes[id].size = size;
    nodes[id].files = files;
    id
}

/// Date locale « jj/mm/aaaa hh:mm » à partir d'un horodatage Unix (UTC).
fn fmt_epoch_local(secs: u64) -> Option<String> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let t = (secs + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut loc) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).ok()?;
    }
    Some(format!("{:02}/{:02}/{} {:02}:{:02}", loc.wDay, loc.wMonth, loc.wYear, loc.wHour, loc.wMinute))
}

pub fn load(path: &Path, kind: &str) -> Result<ArcTree, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut root = Dir::default();
    let (mut total_c, mut all_c) = (0u64, true);

    match kind {
        "zip" => {
            let mut z = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
            for i in 0..z.len().min(MAX_ENTRIES) {
                let Ok(f) = z.by_index_raw(i) else { continue };
                let name = f.name().map(|n| n.into_owned()).unwrap_or_default();
                if f.is_dir() {
                    root.insert(&name, None);
                } else {
                    let mtime = f.last_modified().map(|d| {
                        format!("{:02}/{:02}/{} {:02}:{:02}", d.day(), d.month(), d.year(), d.hour(), d.minute())
                    });
                    total_c += f.compressed_size();
                    root.insert(&name, Some(Entry { size: f.size(), csize: Some(f.compressed_size()), mtime }));
                }
            }
        }
        _ => {
            all_c = false; // tar : pas de taille compressée par entrée
            let reader: Box<dyn std::io::Read> = if kind == "tgz" {
                Box::new(flate2::read::GzDecoder::new(BufReader::new(file)))
            } else {
                Box::new(BufReader::new(file))
            };
            let mut ar = tar::Archive::new(reader);
            for e in ar.entries().map_err(|e| e.to_string())?.take(MAX_ENTRIES) {
                let Ok(e) = e else { break };
                let Ok(p) = e.path() else { continue };
                let p = p.to_string_lossy().into_owned();
                if e.header().entry_type().is_dir() {
                    root.insert(&p, None);
                } else {
                    let mtime = e.header().mtime().ok().and_then(fmt_epoch_local);
                    root.insert(&p, Some(Entry { size: e.header().size().unwrap_or(0), csize: None, mtime }));
                }
            }
        }
    }
    let mut nodes = Vec::new();
    emit(&mut nodes, root, String::new(), NONE, 0, true);
    let (files, size) = (nodes[0].files, nodes[0].size);
    Ok(ArcTree { nodes, files, size, csize: (all_c && files > 0).then_some(total_c) })
}

/// Dossier de destination : `<nom sans extension>` à côté de l'archive, suffixé « 2 », « 3 »… s'il existe.
fn unique_dest(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into());
    let lower = name.to_ascii_lowercase();
    let stem = if lower.ends_with(".tar.gz") {
        &name[..name.len() - 7]
    } else {
        name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s)
    };
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut dest = parent.join(stem);
    let mut n = 2;
    while dest.exists() {
        dest = parent.join(format!("{stem} {n}"));
        n += 1;
    }
    dest
}

pub fn extract(path: &Path, kind: &str) -> Result<PathBuf, String> {
    let dest = unique_dest(path);
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let file = File::open(path).map_err(|e| e.to_string())?;
    let res = if kind == "zip" {
        zip::ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?.extract(&dest).map_err(|e| e.to_string())
    } else {
        let reader: Box<dyn std::io::Read> = if kind == "tgz" {
            Box::new(flate2::read::GzDecoder::new(BufReader::new(file)))
        } else {
            Box::new(BufReader::new(file))
        };
        tar::Archive::new(reader).unpack(&dest).map_err(|e| e.to_string())
    };
    res.map(|_| dest)
}
