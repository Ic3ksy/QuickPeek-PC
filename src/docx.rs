//! Documents Word (.docx) : lecture du XML (`word/document.xml`) et conversion en blocs de rendu
//! (titres, paragraphes, listes, tableaux, gras/italique/barré, liens). Les images ne sont pas affichées.

use crate::md::{Block, Span};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

const MAX_XML_BYTES: u64 = 40 * 1024 * 1024;
const MAX_BLOCKS: usize = 4000;

pub fn is_docx_ext(ext: &str) -> bool {
    ext == "docx"
}

fn read_entry(z: &mut zip::ZipArchive<BufReader<File>>, name: &str) -> Option<String> {
    let f = z.by_name(name).ok()?;
    let mut s = String::new();
    f.take(MAX_XML_BYTES).read_to_string(&mut s).ok()?;
    Some(s)
}

fn attr(e: &BytesStart, key: &str) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.as_ref() == key).map(|a| a.value.to_string())
}

/// Les propriétés booléennes Word (`<w:b/>`) sont actives sauf `w:val="0"`/`"false"`.
fn on(e: &BytesStart) -> bool {
    !matches!(attr(e, "w:val").as_deref(), Some("0") | Some("false") | Some("off"))
}

/// styleId -> niveau de titre (d'après le nom canonique « heading N » / « Title »).
fn heading_styles(xml: &str) -> HashMap<String, u8> {
    let mut map = HashMap::new();
    let mut r = Reader::from_str(xml);
    let (mut id, mut name) = (String::new(), String::new());
    while let Ok(ev) = r.read_event() {
        match ev {
            Event::Start(e) | Event::Empty(e) => match e.name().as_ref() {
                "w:style" => {
                    id = attr(&e, "w:styleId").unwrap_or_default();
                    name.clear();
                }
                "w:name" => name = attr(&e, "w:val").unwrap_or_default().to_lowercase(),
                _ => {}
            },
            Event::End(e) if e.name().as_ref() == "w:style" => {
                let level = if let Some(n) = name.strip_prefix("heading ") {
                    n.trim().parse::<u8>().ok()
                } else if name == "title" {
                    Some(1)
                } else if name == "subtitle" {
                    Some(2)
                } else {
                    None
                };
                if let Some(l) = level {
                    map.insert(id.clone(), l.clamp(1, 6));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    map
}

/// (numId, niveau) -> liste ordonnée ? (faux pour les puces).
fn numbering(xml: &str) -> impl Fn(&str, usize) -> bool + use<> {
    let mut fmt: HashMap<(String, usize), String> = HashMap::new();
    let mut num_abs: HashMap<String, String> = HashMap::new();
    let (mut abs, mut lvl, mut num) = (String::new(), 0usize, String::new());
    let mut r = Reader::from_str(xml);
    while let Ok(ev) = r.read_event() {
        match ev {
            Event::Start(e) | Event::Empty(e) => match e.name().as_ref() {
                "w:abstractNum" => abs = attr(&e, "w:abstractNumId").unwrap_or_default(),
                "w:lvl" => lvl = attr(&e, "w:ilvl").and_then(|v| v.parse().ok()).unwrap_or(0),
                "w:numFmt" => {
                    fmt.insert((abs.clone(), lvl), attr(&e, "w:val").unwrap_or_default());
                }
                "w:num" => num = attr(&e, "w:numId").unwrap_or_default(),
                "w:abstractNumId" => {
                    num_abs.insert(num.clone(), attr(&e, "w:val").unwrap_or_default());
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    move |num_id: &str, ilvl: usize| {
        let abs = num_abs.get(num_id).cloned().unwrap_or_default();
        let f = fmt.get(&(abs, ilvl)).map(String::as_str).unwrap_or("bullet");
        !matches!(f, "bullet" | "none")
    }
}

#[derive(Default)]
struct Doc {
    out: Vec<Block>,
    // Paragraphe courant.
    spans: Vec<Span>,
    style: Option<String>,
    num: Option<(String, usize)>,
    in_t: bool,
    in_rpr: bool,
    run: Span,
    link: bool,
    // Liste en cours : (ordonnée, éléments).
    list: Option<(bool, Vec<Vec<Block>>)>,
    // Tableau (un seul niveau) : lignes de cellules, cellule courante.
    in_tbl: bool,
    rows: Vec<Vec<Vec<Span>>>,
    row: Vec<Vec<Span>>,
    cell: Vec<Span>,
}

impl Doc {
    fn flush_list(&mut self) {
        if let Some((ordered, items)) = self.list.take() {
            self.out.push(Block::List(ordered.then_some(1), items));
        }
    }

    fn end_paragraph(&mut self, heads: &HashMap<String, u8>, ordered: &dyn Fn(&str, usize) -> bool) {
        let mut spans = std::mem::take(&mut self.spans);
        let num = self.num.take();
        let style = self.style.take();
        if self.in_tbl {
            if !spans.is_empty() {
                if !self.cell.is_empty() {
                    spans.insert(0, Span { text: " ".into(), ..Default::default() });
                }
                self.cell.extend(spans);
            }
            return;
        }
        if spans.iter().all(|s| s.text.trim().is_empty()) {
            return; // paragraphe vide
        }
        if let Some((id, ilvl)) = num {
            let ord = ordered(&id, ilvl);
            if ilvl > 0 {
                spans.insert(0, Span { text: "\u{2003}".repeat(ilvl * 2), ..Default::default() });
            }
            let item = vec![Block::Para(spans)];
            match &mut self.list {
                Some((o, items)) if *o == ord => items.push(item),
                _ => {
                    self.flush_list();
                    self.list = Some((ord, vec![item]));
                }
            }
            return;
        }
        self.flush_list();
        match style.as_deref().and_then(|s| heads.get(s)) {
            Some(&level) => self.out.push(Block::Heading(level, spans)),
            None => self.out.push(Block::Para(spans)),
        }
    }

    fn push_text(&mut self, text: String) {
        let mut s = self.run.clone();
        s.text = text;
        s.link = self.link;
        self.spans.push(s);
    }
}

pub fn load(path: &Path) -> Result<Vec<Block>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let body = read_entry(&mut z, "word/document.xml").ok_or("word/document.xml introuvable")?;
    let heads = read_entry(&mut z, "word/styles.xml").map(|x| heading_styles(&x)).unwrap_or_default();
    let ordered = numbering(&read_entry(&mut z, "word/numbering.xml").unwrap_or_default());

    let mut d = Doc::default();
    let mut r = Reader::from_str(&body);
    // Les espaces à l'intérieur de <w:t> sont significatifs.
    r.config_mut().trim_text(false);
    loop {
        let ev = r.read_event().map_err(|e| format!("XML invalide : {e}"))?;
        let (start, empty) = match &ev {
            Event::Start(e) => (Some(e.clone()), false),
            Event::Empty(e) => (Some(e.clone()), true),
            _ => (None, false),
        };
        if let Some(e) = start {
            let name = e.name().as_ref().to_string();
            match name.as_str() {
                "w:p" => {
                    d.spans.clear();
                    d.style = None;
                    d.num = None;
                }
                "w:pStyle" => d.style = attr(&e, "w:val"),
                "w:numId" if !d.in_rpr => {
                    let id = attr(&e, "w:val").unwrap_or_default();
                    if id != "0" {
                        let lvl = d.num.as_ref().map_or(0, |n| n.1);
                        d.num = Some((id, lvl));
                    }
                }
                "w:ilvl" => {
                    let lvl = attr(&e, "w:val").and_then(|v| v.parse().ok()).unwrap_or(0);
                    let id = d.num.as_ref().map(|n| n.0.clone()).unwrap_or_default();
                    d.num = Some((id, lvl));
                }
                "w:r" => d.run = Span::default(),
                "w:rPr" => d.in_rpr = true,
                "w:b" if d.in_rpr => d.run.bold = on(&e),
                "w:i" if d.in_rpr => d.run.italic = on(&e),
                "w:strike" if d.in_rpr => d.run.strike = on(&e),
                "w:hyperlink" => d.link = true,
                "w:t" => d.in_t = true,
                "w:tab" if !d.in_rpr => d.push_text("    ".into()),
                "w:br" => d.push_text("\n".into()),
                "w:drawing" | "w:pict" => d.push_text("[image] ".into()),
                "w:tbl" => {
                    d.flush_list();
                    d.in_tbl = true;
                    d.rows.clear();
                }
                "w:tr" => d.row.clear(),
                "w:tc" => d.cell.clear(),
                _ => {}
            }
            if empty {
                // Un élément vide est aussi sa propre fin.
                end(&name, &mut d, &heads, &ordered);
            }
        } else if let Event::End(e) = &ev {
            end(e.name().as_ref(), &mut d, &heads, &ordered);
        } else if let Event::Text(t) = &ev {
            if d.in_t {
                d.push_text(t.xml10_content().into_owned());
            }
        } else if let Event::Eof = ev {
            break;
        }
        if d.out.len() >= MAX_BLOCKS {
            break;
        }
    }
    d.flush_list();
    if d.out.is_empty() {
        return Err("document vide".into());
    }
    Ok(d.out)
}

fn end(name: &str, d: &mut Doc, heads: &HashMap<String, u8>, ordered: &dyn Fn(&str, usize) -> bool) {
    match name {
        "w:p" => d.end_paragraph(heads, ordered),
        "w:t" => d.in_t = false,
        "w:rPr" => d.in_rpr = false,
        "w:hyperlink" => d.link = false,
        "w:tc" => {
            let c = std::mem::take(&mut d.cell);
            d.row.push(c);
        }
        "w:tr" => {
            let r = std::mem::take(&mut d.row);
            d.rows.push(r);
        }
        "w:tbl" => {
            d.in_tbl = false;
            let mut rows = std::mem::take(&mut d.rows);
            if !rows.is_empty() {
                let head = rows.remove(0);
                d.out.push(Block::Table(head, rows));
            }
        }
        _ => {}
    }
}
