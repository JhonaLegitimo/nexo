//! Tipos del formato abierto JSON Canvas 1.0 (<https://jsoncanvas.org>).
//!
//! La lectura es tolerante (valores raros no rompen el archivo) y se
//! conservan los campos que Nexo no conoce, para no estropear archivos
//! creados o editados con otras apps (por ejemplo Obsidian).

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::geometry::Rect;

/// Lado de una tarjeta donde se ancla una flecha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum, Serialize, Deserialize)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Right => "right",
            Side::Bottom => "bottom",
            Side::Left => "left",
        }
    }

    pub fn parse(s: &str) -> Option<Side> {
        match s {
            "top" => Some(Side::Top),
            "right" => Some(Side::Right),
            "bottom" => Some(Side::Bottom),
            "left" => Some(Side::Left),
            _ => None,
        }
    }
}

/// Forma del extremo de una flecha: sin punta o con punta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum, Serialize, Deserialize)]
pub enum EndKind {
    Plain,
    Arrow,
}

impl EndKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EndKind::Plain => "none",
            EndKind::Arrow => "arrow",
        }
    }

    pub fn parse(s: &str) -> Option<EndKind> {
        match s {
            "none" => Some(EndKind::Plain),
            "arrow" => Some(EndKind::Arrow),
            _ => None,
        }
    }
}

/// Un archivo `.canvas` completo.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CanvasDoc {
    #[serde(default, deserialize_with = "de_vec")]
    pub nodes: Vec<Node>,
    #[serde(default, deserialize_with = "de_vec")]
    pub edges: Vec<Edge>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Un nodo: tarjeta de texto, archivo, enlace o grupo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    #[serde(default, deserialize_with = "de_string")]
    pub id: String,
    #[serde(rename = "type", default = "kind_text", deserialize_with = "de_string")]
    pub kind: String,
    #[serde(default, deserialize_with = "de_num", serialize_with = "ser_int")]
    pub x: f64,
    #[serde(default, deserialize_with = "de_num", serialize_with = "ser_int")]
    pub y: f64,
    #[serde(default, deserialize_with = "de_num", serialize_with = "ser_int")]
    pub width: f64,
    #[serde(default, deserialize_with = "de_num", serialize_with = "ser_int")]
    pub height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "de_opt_string")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "de_opt_string")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "de_opt_string")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "de_opt_string")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "de_opt_string")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Una flecha entre dos nodos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    #[serde(default, deserialize_with = "de_string")]
    pub id: String,
    #[serde(rename = "fromNode", default, deserialize_with = "de_string")]
    pub from_node: String,
    #[serde(
        rename = "fromSide",
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_side",
        serialize_with = "ser_side"
    )]
    pub from_side: Option<Side>,
    #[serde(
        rename = "fromEnd",
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_end",
        serialize_with = "ser_end"
    )]
    pub from_end: Option<EndKind>,
    #[serde(rename = "toNode", default, deserialize_with = "de_string")]
    pub to_node: String,
    #[serde(
        rename = "toSide",
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_side",
        serialize_with = "ser_side"
    )]
    pub to_side: Option<Side>,
    #[serde(
        rename = "toEnd",
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_end",
        serialize_with = "ser_end"
    )]
    pub to_end: Option<EndKind>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "de_opt_string")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "de_opt_string")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Id aleatorio de 16 caracteres hexadecimales, como los de Obsidian.
pub fn new_id() -> String {
    format!("{:016x}", fastrand::u64(..))
}

impl CanvasDoc {
    /// Lee un `.canvas`. Un archivo vacío es un tablero vacío.
    pub fn parse(src: &str) -> Result<CanvasDoc, serde_json::Error> {
        let trimmed = src.trim_start_matches('\u{feff}').trim();
        if trimmed.is_empty() {
            return Ok(CanvasDoc::default());
        }
        let mut doc: CanvasDoc = serde_json::from_str(trimmed)?;
        doc.fix_up();
        Ok(doc)
    }

    /// JSON indentado con tabs, como lo escribe Obsidian.
    pub fn to_json(&self) -> String {
        let mut buf = Vec::with_capacity(4096);
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"\t");
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
        self.serialize(&mut ser)
            .expect("un CanvasDoc siempre se puede serializar");
        String::from_utf8(buf).expect("serde_json produce UTF-8")
    }

    /// Repara lo mínimo para poder trabajar: ids únicos y tamaños válidos.
    fn fix_up(&mut self) {
        let mut seen: HashSet<String> = HashSet::new();
        // Two reads of the same malformed import must yield the same repaired
        // identities, otherwise an unchanged file looks like a fresh edit.
        let mut fallback = fastrand::Rng::with_seed(0x4e65_786f);
        let mut repaired = |seen: &mut HashSet<String>| loop {
            let id = format!("{:016x}", fallback.u64(..));
            if seen.insert(id.clone()) { break id; }
        };
        for n in &mut self.nodes {
            if n.id.is_empty() || !seen.insert(n.id.clone()) {
                n.id = repaired(&mut seen);
            }
            if !n.x.is_finite() {
                n.x = 0.0;
            }
            if !n.y.is_finite() {
                n.y = 0.0;
            }
            if !(n.width.is_finite() && n.width > 0.0) {
                n.width = 250.0;
            }
            if !(n.height.is_finite() && n.height > 0.0) {
                n.height = 60.0;
            }
        }
        for e in &mut self.edges {
            if e.id.is_empty() || !seen.insert(e.id.clone()) {
                e.id = repaired(&mut seen);
            }
        }
    }
}

pub(crate) fn unique_id(seen: &mut HashSet<String>) -> String {
    loop {
        let id = new_id();
        if seen.insert(id.clone()) {
            return id;
        }
    }
}

impl Node {
    pub fn text(id: String, x: f64, y: f64, width: f64, height: f64, text: String) -> Node {
        Node {
            id,
            kind: kind_text(),
            x,
            y,
            width,
            height,
            color: None,
            text: Some(text),
            file: None,
            url: None,
            label: None,
            extra: Map::new(),
        }
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }

    pub fn is_group(&self) -> bool {
        self.kind == "group"
    }

    /// El texto que se muestra (y se busca) para cada tipo de nodo.
    pub fn display_text(&self) -> &str {
        match self.kind.as_str() {
            "text" => self.text.as_deref(),
            "file" => self.file.as_deref(),
            "link" => self.url.as_deref(),
            "group" => self.label.as_deref(),
            _ => self.text.as_deref().or(self.label.as_deref()),
        }
        .unwrap_or_default()
    }
}

impl Edge {
    pub fn new(id: String, from: String, from_side: Side, to: String, to_side: Side) -> Edge {
        Edge {
            id,
            from_node: from,
            from_side: Some(from_side),
            from_end: None,
            to_node: to,
            to_side: Some(to_side),
            to_end: None,
            color: None,
            label: None,
            extra: Map::new(),
        }
    }
}

fn kind_text() -> String {
    "text".to_string()
}

fn de_vec<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

fn de_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

fn de_opt_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(other) => Some(other.to_string()),
    })
}

fn de_num<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    })
}

fn ser_int<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    let n = if v.is_finite() { v.round() as i64 } else { 0 };
    s.serialize_i64(n)
}

fn de_side<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Side>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    Ok(v.as_ref().and_then(Value::as_str).and_then(Side::parse))
}

fn ser_side<S: Serializer>(v: &Option<Side>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(side) => s.serialize_str(side.as_str()),
        None => s.serialize_none(),
    }
}

fn de_end<'de, D: Deserializer<'de>>(d: D) -> Result<Option<EndKind>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    Ok(v.as_ref().and_then(Value::as_str).and_then(EndKind::parse))
}

fn ser_end<S: Serializer>(v: &Option<EndKind>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(end) => s.serialize_str(end.as_str()),
        None => s.serialize_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OBSIDIAN: &str = r##"{
	"nodes":[
		{"id":"a1","type":"text","text":"Idea **principal**","x":-120,"y":40,"width":250,"height":60,"color":"4"},
		{"id":"g1","type":"group","x":-200,"y":-20,"width":600,"height":300,"label":"Grupo","background":"img.png","backgroundStyle":"cover"},
		{"id":"f1","type":"file","file":"Notas/Plan.md","subpath":"#Fase 1","x":300,"y":40,"width":400,"height":400},
		{"id":"l1","type":"link","url":"https://jsoncanvas.org","x":300,"y":500,"width":250,"height":100}
	],
	"edges":[
		{"id":"e1","fromNode":"a1","fromSide":"right","toNode":"f1","toSide":"left","toEnd":"arrow","label":"usa","color":"#ff8800"},
		{"id":"e2","fromNode":"a1","toNode":"l1","fromSide":"diagonal","futureField":true}
	],
	"metadata":{"version":"1.0"}
}"##;

    #[test]
    fn round_trip_keeps_unknown_fields() {
        let doc = CanvasDoc::parse(OBSIDIAN).unwrap();
        assert_eq!(doc.nodes.len(), 4);
        assert_eq!(doc.edges.len(), 2);
        assert_eq!(doc.nodes[0].display_text(), "Idea **principal**");
        assert_eq!(doc.nodes[1].extra["backgroundStyle"], "cover");
        assert_eq!(doc.nodes[2].extra["subpath"], "#Fase 1");
        assert_eq!(doc.edges[0].from_side, Some(Side::Right));
        assert_eq!(doc.edges[0].to_end, Some(EndKind::Arrow));
        // Un lado desconocido no rompe el archivo.
        assert_eq!(doc.edges[1].from_side, None);
        assert_eq!(doc.edges[1].extra["futureField"], true);

        let json = doc.to_json();
        assert!(json.contains("\t"));
        let again = CanvasDoc::parse(&json).unwrap();
        assert_eq!(doc, again);
        let raw: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(raw["metadata"]["version"], "1.0");
        assert_eq!(raw["nodes"][0]["x"], -120);
    }

    #[test]
    fn empty_and_sloppy_files_load() {
        assert!(CanvasDoc::parse("").unwrap().nodes.is_empty());
        assert!(CanvasDoc::parse("{}").unwrap().edges.is_empty());
        let doc = CanvasDoc::parse(
            r#"{"nodes":[{"id":7,"type":"text","x":"10","y":2.6},{"type":"text","text":null}],"edges":null}"#,
        )
        .unwrap();
        assert_eq!(doc.nodes[0].id, "7");
        assert_eq!(doc.nodes[0].x, 10.0);
        assert!(doc.nodes[0].width > 0.0);
        assert!(!doc.nodes[1].id.is_empty());
        assert_eq!(doc.nodes[1].display_text(), "");
    }

    #[test]
    fn coordinates_are_written_as_integers() {
        let mut doc = CanvasDoc::default();
        doc.nodes.push(Node::text("n".into(), 10.6, -3.2, 250.0, 60.4, "hola".into()));
        let raw: Value = serde_json::from_str(&doc.to_json()).unwrap();
        assert_eq!(raw["nodes"][0]["x"], 11);
        assert_eq!(raw["nodes"][0]["y"], -3);
        assert_eq!(raw["nodes"][0]["height"], 60);
    }
}
