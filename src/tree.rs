//! Conversion JSON / YAML / XML vers un arbre générique repliable.

use quick_xml::events::Event;
use quick_xml::Reader;

pub struct Node {
    pub label: String,
    pub value: Option<String>,
    pub children: Vec<Node>,
}

impl Node {
    fn leaf(label: impl Into<String>, value: impl Into<String>) -> Self {
        Node { label: label.into(), value: Some(value.into()), children: Vec::new() }
    }
    fn branch(label: impl Into<String>, children: Vec<Node>) -> Self {
        Node { label: label.into(), value: None, children }
    }
}

pub fn is_tree_ext(ext: &str) -> bool {
    matches!(
        ext,
        "json" | "jsonc" | "geojson" | "yaml" | "yml" | "xml" | "csproj" | "xaml" | "html_" | "plist"
    )
}

pub fn parse(ext: &str, text: &str) -> Result<Node, String> {
    match ext {
        "json" | "jsonc" | "geojson" => {
            let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
            Ok(from_json("root", &v))
        }
        "yaml" | "yml" => {
            let v: serde_yaml::Value = serde_yaml::from_str(text).map_err(|e| e.to_string())?;
            Ok(from_yaml("root", &v))
        }
        _ => from_xml(text),
    }
}

fn from_json(label: &str, v: &serde_json::Value) -> Node {
    use serde_json::Value::*;
    match v {
        Object(m) => Node::branch(
            format!("{label}  {{{}}}", m.len()),
            m.iter().map(|(k, v)| from_json(k, v)).collect(),
        ),
        Array(a) => Node::branch(
            format!("{label}  [{}]", a.len()),
            a.iter().enumerate().map(|(i, v)| from_json(&i.to_string(), v)).collect(),
        ),
        String(s) => Node::leaf(label, format!("\"{s}\"")),
        other => Node::leaf(label, other.to_string()),
    }
}

fn yaml_key(k: &serde_yaml::Value) -> String {
    match k {
        serde_yaml::Value::String(s) => s.clone(),
        other => serde_yaml::to_string(other).unwrap_or_default().trim().to_string(),
    }
}

fn from_yaml(label: &str, v: &serde_yaml::Value) -> Node {
    use serde_yaml::Value::*;
    match v {
        Mapping(m) => Node::branch(
            format!("{label}  {{{}}}", m.len()),
            m.iter().map(|(k, v)| from_yaml(&yaml_key(k), v)).collect(),
        ),
        Sequence(a) => Node::branch(
            format!("{label}  [{}]", a.len()),
            a.iter().enumerate().map(|(i, v)| from_yaml(&i.to_string(), v)).collect(),
        ),
        String(s) => Node::leaf(label, format!("\"{s}\"")),
        Null => Node::leaf(label, "null"),
        Bool(b) => Node::leaf(label, b.to_string()),
        Number(n) => Node::leaf(label, n.to_string()),
        Tagged(t) => from_yaml(label, &t.value),
    }
}

fn from_xml(text: &str) -> Result<Node, String> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<Node> = vec![Node::branch("document", Vec::new())];

    fn open(e: &quick_xml::events::BytesStart) -> Node {
        let name = e.name().as_ref().to_string();
        let mut n = Node::branch(name, Vec::new());
        for a in e.attributes().flatten() {
            n.children.push(Node::leaf(
                format!("@{}", a.key.as_ref()),
                format!("\"{}\"", a.value),
            ));
        }
        n
    }

    loop {
        match reader.read_event().map_err(|e| format!("XML invalide : {e}"))? {
            Event::Start(e) => stack.push(open(&e)),
            Event::Empty(e) => {
                let n = open(&e);
                stack.last_mut().unwrap().children.push(n);
            }
            Event::End(_) => {
                if stack.len() > 1 {
                    let n = stack.pop().unwrap();
                    stack.last_mut().unwrap().children.push(n);
                }
            }
            Event::Text(t) => {
                let s = t.xml10_content().into_owned();
                if !s.is_empty() {
                    stack.last_mut().unwrap().children.push(Node::leaf("#text", s));
                }
            }
            Event::CData(t) => {
                let s = t.into_inner().into_owned();
                stack.last_mut().unwrap().children.push(Node::leaf("#cdata", s));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    while stack.len() > 1 {
        let n = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(n);
    }
    Ok(stack.pop().unwrap())
}
