//! JSON / YAML / XML -> arbre à plat (arène) : numérotation en ordre du document,
//! état ouvert/fermé par nœud, types de valeurs pour la coloration.

use quick_xml::events::Event;
use quick_xml::Reader;

pub const NONE: usize = usize::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Object,
    Array,
    Element,
    Str,
    Num,
    Bool,
    Null,
    Text,
    Attr,
}

pub struct TNode {
    pub key: String,
    pub index: bool,
    pub kind: Kind,
    /// Valeur affichable (feuilles) ; chaînes entre guillemets.
    pub value: String,
    pub children: Vec<usize>,
    pub parent: usize,
    pub depth: u16,
    pub open: bool,
}

pub struct Tree {
    pub nodes: Vec<TNode>,
}

impl Tree {
    fn add(&mut self, parent: usize, key: &str, index: bool, kind: Kind, value: String) -> usize {
        let id = self.nodes.len();
        let depth = if parent == NONE { 0 } else { self.nodes[parent].depth + 1 };
        self.nodes.push(TNode { key: key.to_string(), index, kind, value, children: Vec::new(), parent, depth, open: true });
        if parent != NONE {
            self.nodes[parent].children.push(id);
        }
        id
    }

    pub fn is_container(&self, id: usize) -> bool {
        matches!(self.nodes[id].kind, Kind::Object | Kind::Array | Kind::Element)
    }

    /// Chemin de type `services.gitea.environment[0]`.
    pub fn path_of(&self, id: usize) -> String {
        let mut parts = Vec::new();
        let mut cur = id;
        while cur != NONE && self.nodes[cur].parent != NONE {
            parts.push(cur);
            cur = self.nodes[cur].parent;
        }
        let mut out = String::new();
        for &n in parts.iter().rev() {
            let node = &self.nodes[n];
            if node.index {
                out.push_str(&format!("[{}]", node.key));
            } else if node.key.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') && !node.key.is_empty() {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(&node.key);
            } else {
                out.push_str(&format!("[\"{}\"]", node.key));
            }
        }
        out
    }

    /// Valeur brute à copier (sans guillemets pour les chaînes).
    pub fn raw_value(&self, id: usize) -> String {
        let n = &self.nodes[id];
        match n.kind {
            Kind::Str | Kind::Attr => n.value.trim_matches('"').to_string(),
            _ => n.value.clone(),
        }
    }
}

pub fn is_tree_ext(ext: &str) -> bool {
    matches!(ext, "json" | "jsonc" | "geojson" | "yaml" | "yml" | "xml" | "csproj" | "xaml" | "plist")
}

pub fn parse(ext: &str, text: &str) -> Result<Tree, String> {
    let mut t = Tree { nodes: Vec::new() };
    match ext {
        "json" | "jsonc" | "geojson" => {
            let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
            add_json(&mut t, NONE, "", false, &v);
        }
        "yaml" | "yml" => {
            let v: serde_yaml::Value = serde_yaml::from_str(text).map_err(|e| e.to_string())?;
            add_yaml(&mut t, NONE, "", false, &v);
        }
        _ => add_xml(&mut t, text)?,
    }
    Ok(t)
}

fn add_json(t: &mut Tree, parent: usize, key: &str, index: bool, v: &serde_json::Value) {
    use serde_json::Value::*;
    match v {
        Object(m) => {
            let id = t.add(parent, key, index, Kind::Object, Default::default());
            for (k, v) in m {
                add_json(t, id, k, false, v);
            }
        }
        Array(a) => {
            let id = t.add(parent, key, index, Kind::Array, Default::default());
            for (i, v) in a.iter().enumerate() {
                add_json(t, id, &i.to_string(), true, v);
            }
        }
        String(s) => {
            t.add(parent, key, index, Kind::Str, format!("\"{s}\""));
        }
        Number(n) => {
            t.add(parent, key, index, Kind::Num, n.to_string());
        }
        Bool(b) => {
            t.add(parent, key, index, Kind::Bool, b.to_string());
        }
        Null => {
            t.add(parent, key, index, Kind::Null, "null".into());
        }
    }
}

fn yaml_key(k: &serde_yaml::Value) -> String {
    match k {
        serde_yaml::Value::String(s) => s.clone(),
        other => serde_yaml::to_string(other).unwrap_or_default().trim().to_string(),
    }
}

fn add_yaml(t: &mut Tree, parent: usize, key: &str, index: bool, v: &serde_yaml::Value) {
    use serde_yaml::Value::*;
    match v {
        Mapping(m) => {
            let id = t.add(parent, key, index, Kind::Object, Default::default());
            for (k, v) in m {
                add_yaml(t, id, &yaml_key(k), false, v);
            }
        }
        Sequence(a) => {
            let id = t.add(parent, key, index, Kind::Array, Default::default());
            for (i, v) in a.iter().enumerate() {
                add_yaml(t, id, &i.to_string(), true, v);
            }
        }
        String(s) => {
            t.add(parent, key, index, Kind::Str, format!("\"{s}\""));
        }
        Number(n) => {
            t.add(parent, key, index, Kind::Num, n.to_string());
        }
        Bool(b) => {
            t.add(parent, key, index, Kind::Bool, b.to_string());
        }
        Null => {
            t.add(parent, key, index, Kind::Null, "null".into());
        }
        Tagged(tg) => add_yaml(t, parent, key, index, &tg.value),
    }
}

fn add_xml(t: &mut Tree, text: &str) -> Result<(), String> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(true);
    let root = t.add(NONE, "document", false, Kind::Element, String::new());
    let mut stack = vec![root];

    fn open(t: &mut Tree, parent: usize, e: &quick_xml::events::BytesStart) -> usize {
        let id = t.add(parent, e.name().as_ref(), false, Kind::Element, String::new());
        for a in e.attributes().flatten() {
            t.add(id, &format!("@{}", a.key.as_ref()), false, Kind::Attr, format!("\"{}\"", a.value));
        }
        id
    }

    loop {
        match reader.read_event().map_err(|e| format!("XML invalide : {e}"))? {
            Event::Start(e) => {
                let id = open(t, *stack.last().unwrap(), &e);
                stack.push(id);
            }
            Event::Empty(e) => {
                open(t, *stack.last().unwrap(), &e);
            }
            Event::End(_) => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            Event::Text(x) => {
                let s = x.xml10_content().into_owned();
                if !s.is_empty() {
                    t.add(*stack.last().unwrap(), "#text", false, Kind::Text, s);
                }
            }
            Event::CData(x) => {
                t.add(*stack.last().unwrap(), "#cdata", false, Kind::Text, x.into_inner().into_owned());
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(())
}
