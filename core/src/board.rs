//! Un tablero en memoria: operaciones, deshacer/rehacer y los cambios que
//! se mandan a la interfaz.
//!
//! Cada operación se guarda como un parche «antes/después» con solo lo que
//! cambió. Las operaciones con el mismo `group` (escribir en una tarjeta,
//! arrastrar) se funden en un único paso de deshacer.

use std::collections::{HashMap, HashSet};

use crate::canvas::{new_id, CanvasDoc, Edge, EndKind, Node, Side};
use crate::geometry::{best_sides, Rect};
use crate::{layout, paste, NexoError};

pub const DEFAULT_W: f64 = 260.0;
pub const MIN_W: f64 = 80.0;
pub const MIN_H: f64 = 40.0;
const GAP_X: f64 = layout::H_GAP;
const GAP_Y: f64 = layout::V_GAP;
const PASTE_ROW_GAP: f64 = 16.0;
const MAX_UNDO: usize = 300;

/// Una tarjeta tal como la dibuja la interfaz.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Card {
    pub id: String,
    /// "text", "file", "link" o "group".
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub color: Option<String>,
    pub text: String,
}

/// Una flecha con sus lados y extremos ya resueltos.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Arrow {
    pub id: String,
    pub from: String,
    pub from_side: Side,
    pub from_end: EndKind,
    pub to: String,
    pub to_side: Side,
    pub to_end: EndKind,
    pub color: Option<String>,
    pub label: Option<String>,
}

/// Lo que cambió tras una operación, para actualizar la interfaz.
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct BoardDelta {
    pub cards: Vec<Card>,
    pub removed_cards: Vec<String>,
    pub arrows: Vec<Arrow>,
    pub removed_arrows: Vec<String>,
    /// Orden completo (de abajo arriba) de las tarjetas, solo si cambió.
    pub order: Option<Vec<String>>,
    /// Tarjetas creadas por la operación.
    pub created: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct HeightFit {
    pub id: String,
    pub height: f64,
}

/// Todo lo que se puede hacer en un tablero.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Op {
    /// Nueva tarjeta. Ancho/alto ≤ 0 usan los valores por defecto.
    AddCard { x: f64, y: f64, width: f64, height: f64, text: String, color: Option<String> },
    /// Nueva tarjeta a la derecha de `from`, conectada con una flecha.
    AddConnected { from: String, text: String },
    /// Nueva tarjeta hermana de `of` (mismo padre) o debajo de ella.
    AddSibling { of: String, text: String },
    SetText { id: String, text: String },
    Move { ids: Vec<String>, dx: f64, dy: f64 },
    SetFrame { id: String, x: f64, y: f64, width: f64, height: f64 },
    /// Color de tarjetas y/o flechas ("1"–"6" o "#rrggbb"; `None` quita).
    SetColor { ids: Vec<String>, color: Option<String> },
    /// Borra tarjetas y/o flechas (y las flechas de las tarjetas borradas).
    Delete { ids: Vec<String> },
    Connect { from: String, to: String, label: Option<String> },
    SetLabel { id: String, label: Option<String> },
    SetEnds { id: String, from_end: EndKind, to_end: EndKind },
    Reverse { id: String },
    ToFront { ids: Vec<String> },
    Duplicate { ids: Vec<String>, dx: f64, dy: f64 },
    /// «Ordenar»: todas las tarjetas, o solo `ids` si no está vacío.
    Arrange { ids: Vec<String> },
    /// «Pegar lista»: una tarjeta por línea, la sangría se vuelve flecha.
    PasteList { text: String, x: f64, y: f64 },
}

type Change<T> = (String, Option<T>, Option<T>);
type Order = Option<(Vec<String>, Vec<String>)>;

#[derive(Debug, Clone, Default)]
struct Patch {
    nodes: Vec<Change<Node>>,
    node_order: Order,
    edges: Vec<Change<Edge>>,
    edge_order: Order,
}

impl Patch {
    fn is_empty(&self) -> bool {
        self.nodes.is_empty()
            && self.edges.is_empty()
            && self.node_order.is_none()
            && self.edge_order.is_none()
    }

    /// Quita lo que terminó igual que empezó (p. ej. crear y borrar).
    fn compact(&mut self) {
        self.nodes.retain(|(_, before, after)| before != after);
        self.edges.retain(|(_, before, after)| before != after);
        if matches!(&self.node_order, Some((b, a)) if b == a) {
            self.node_order = None;
        }
        if matches!(&self.edge_order, Some((b, a)) if b == a) {
            self.edge_order = None;
        }
    }
}

trait Keyed {
    fn key(&self) -> &str;
}

impl Keyed for Node {
    fn key(&self) -> &str {
        &self.id
    }
}

impl Keyed for Edge {
    fn key(&self) -> &str {
        &self.id
    }
}

fn diff<T: Keyed + Clone + PartialEq>(before: &[T], after: &[T]) -> (Vec<Change<T>>, Order) {
    let after_map: HashMap<&str, &T> = after.iter().map(|t| (t.key(), t)).collect();
    let before_keys: HashSet<&str> = before.iter().map(|t| t.key()).collect();
    let mut changes = Vec::new();
    for b in before {
        match after_map.get(b.key()) {
            Some(a) if *a == b => {}
            Some(a) => changes.push((b.key().to_string(), Some(b.clone()), Some((*a).clone()))),
            None => changes.push((b.key().to_string(), Some(b.clone()), None)),
        }
    }
    for a in after {
        if !before_keys.contains(a.key()) {
            changes.push((a.key().to_string(), None, Some(a.clone())));
        }
    }
    let before_ids: Vec<&str> = before.iter().map(|t| t.key()).collect();
    let after_ids: Vec<&str> = after.iter().map(|t| t.key()).collect();
    let order = (before_ids != after_ids).then(|| {
        (
            before_ids.iter().map(|s| s.to_string()).collect(),
            after_ids.iter().map(|s| s.to_string()).collect(),
        )
    });
    (changes, order)
}

fn restore_items<T: Keyed + Clone>(items: &mut Vec<T>, changes: &[Change<T>], order: &Order, backward: bool) {
    let current: Vec<String> = items.iter().map(|t| t.key().to_string()).collect();
    let mut map: HashMap<String, T> = items.drain(..).map(|t| (t.key().to_string(), t)).collect();
    for (id, before, after) in changes {
        match if backward { before } else { after } {
            Some(value) => {
                map.insert(id.clone(), value.clone());
            }
            None => {
                map.remove(id);
            }
        }
    }
    let wanted: &[String] = match order {
        Some((before, after)) => {
            if backward {
                before
            } else {
                after
            }
        }
        None => &current,
    };
    for id in wanted {
        if let Some(value) = map.remove(id) {
            items.push(value);
        }
    }
    let mut rest: Vec<T> = map.into_values().collect();
    rest.sort_by(|a, b| a.key().cmp(b.key()));
    items.extend(rest);
}

fn merge_changes<T>(prev: &mut Vec<Change<T>>, next: Vec<Change<T>>) {
    for (id, before, after) in next {
        if let Some(slot) = prev.iter_mut().find(|c| c.0 == id) {
            slot.2 = after;
        } else {
            prev.push((id, before, after));
        }
    }
}

fn merge_order(prev: &mut Order, next: Order) {
    if let Some(next) = next {
        match prev {
            Some(p) => p.1 = next.1,
            None => *prev = Some(next),
        }
    }
}

pub struct Board {
    pub doc: CanvasDoc,
    undo: Vec<Patch>,
    redo: Vec<Patch>,
    open_group: Option<String>,
    pub dirty: bool,
}

impl Board {
    pub fn new(doc: CanvasDoc) -> Board {
        Board { doc, undo: Vec::new(), redo: Vec::new(), open_group: None, dirty: false }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn cards(&self) -> Vec<Card> {
        self.doc.nodes.iter().map(card_of).collect()
    }

    pub fn arrows(&self) -> Vec<Arrow> {
        let rects = self.rects();
        self.doc.edges.iter().filter_map(|e| arrow_of(e, &rects)).collect()
    }

    fn rects(&self) -> HashMap<&str, Rect> {
        self.doc.nodes.iter().map(|n| (n.id.as_str(), n.rect())).collect()
    }

    pub fn apply(&mut self, op: Op, group: Option<String>) -> Result<BoardDelta, NexoError> {
        let before_nodes = self.doc.nodes.clone();
        let before_edges = self.doc.edges.clone();
        let created = match self.mutate(op) {
            Ok(created) => created,
            Err(e) => {
                self.doc.nodes = before_nodes;
                self.doc.edges = before_edges;
                return Err(e);
            }
        };
        let patch = self.patch_since(&before_nodes, &before_edges);
        let delta = self.delta(&patch, created);
        self.record(patch, group);
        Ok(delta)
    }

    /// Ajusta alturas al contenido sin crear un paso de deshacer.
    pub fn fit_heights(&mut self, fits: &[HeightFit]) -> BoardDelta {
        let before_nodes = self.doc.nodes.clone();
        let before_edges = self.doc.edges.clone();
        let mut touched = Vec::new();
        for fit in fits {
            if let Some(n) = self.doc.nodes.iter_mut().find(|n| n.id == fit.id) {
                let h = fit.height.max(MIN_H).round();
                if (n.height - h).abs() >= 1.0 {
                    n.height = h;
                    touched.push(fit.id.clone());
                }
            }
        }
        self.reflow(&touched);
        let patch = self.patch_since(&before_nodes, &before_edges);
        if !patch.is_empty() {
            self.dirty = true;
        }
        self.delta(&patch, Vec::new())
    }

    pub fn undo(&mut self) -> Option<BoardDelta> {
        let patch = self.undo.pop()?;
        restore_items(&mut self.doc.nodes, &patch.nodes, &patch.node_order, true);
        restore_items(&mut self.doc.edges, &patch.edges, &patch.edge_order, true);
        let delta = self.delta(&patch, Vec::new());
        self.redo.push(patch);
        self.open_group = None;
        self.dirty = true;
        Some(delta)
    }

    pub fn redo(&mut self) -> Option<BoardDelta> {
        let patch = self.redo.pop()?;
        restore_items(&mut self.doc.nodes, &patch.nodes, &patch.node_order, false);
        restore_items(&mut self.doc.edges, &patch.edges, &patch.edge_order, false);
        let delta = self.delta(&patch, Vec::new());
        self.undo.push(patch);
        self.open_group = None;
        self.dirty = true;
        Some(delta)
    }

    fn patch_since(&self, before_nodes: &[Node], before_edges: &[Edge]) -> Patch {
        let (nodes, node_order) = diff(before_nodes, &self.doc.nodes);
        let (edges, edge_order) = diff(before_edges, &self.doc.edges);
        Patch { nodes, node_order, edges, edge_order }
    }

    fn record(&mut self, patch: Patch, group: Option<String>) {
        if patch.is_empty() {
            return;
        }
        self.dirty = true;
        self.redo.clear();
        let merge = group.is_some() && group == self.open_group && !self.undo.is_empty();
        if merge {
            let top = self.undo.last_mut().expect("hay pasos para deshacer");
            merge_changes(&mut top.nodes, patch.nodes);
            merge_order(&mut top.node_order, patch.node_order);
            merge_changes(&mut top.edges, patch.edges);
            merge_order(&mut top.edge_order, patch.edge_order);
            top.compact();
            if top.is_empty() {
                self.undo.pop();
                self.open_group = None;
                return;
            }
        } else {
            self.undo.push(patch);
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.open_group = group;
    }

    /// Cambios para la interfaz, leídos del estado actual.
    fn delta(&self, patch: &Patch, created: Vec<String>) -> BoardDelta {
        let nodes: HashMap<&str, &Node> = self.doc.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let rects: HashMap<&str, Rect> = nodes.iter().map(|(k, n)| (*k, n.rect())).collect();
        let edges: HashMap<&str, &Edge> = self.doc.edges.iter().map(|e| (e.id.as_str(), e)).collect();
        let mut delta = BoardDelta { created, ..BoardDelta::default() };
        for (id, _, _) in &patch.nodes {
            match nodes.get(id.as_str()) {
                Some(n) => delta.cards.push(card_of(n)),
                None => delta.removed_cards.push(id.clone()),
            }
        }
        for (id, _, _) in &patch.edges {
            match edges.get(id.as_str()).and_then(|e| arrow_of(e, &rects)) {
                Some(arrow) => delta.arrows.push(arrow),
                None => delta.removed_arrows.push(id.clone()),
            }
        }
        if patch.node_order.is_some() {
            delta.order = Some(self.doc.nodes.iter().map(|n| n.id.clone()).collect());
        }
        delta
    }

    fn mutate(&mut self, op: Op) -> Result<Vec<String>, NexoError> {
        match op {
            Op::AddCard { x, y, width, height, text, color } => {
                let w = if width > 0.0 { width.max(MIN_W) } else { DEFAULT_W };
                let h = if height > 0.0 { height.max(MIN_H) } else { estimate_height(&text, w) };
                let id = self.fresh_id();
                let mut node = Node::text(id.clone(), x.round(), y.round(), w.round(), h.round(), text);
                node.color = clean(color);
                self.doc.nodes.push(node);
                Ok(vec![id])
            }
            Op::AddConnected { from, text } => {
                let parent = self.node(&from)?.clone();
                let w = if parent.is_group() { DEFAULT_W } else { parent.width.max(MIN_W).round() };
                let h = estimate_height(&text, w);
                let (x, y) = self.child_spot(&parent, w, h);
                let id = self.fresh_id();
                self.doc.nodes.push(Node::text(id.clone(), x, y, w, h, text));
                self.connect(&from, &id, None);
                Ok(vec![id])
            }
            Op::AddSibling { of, text } => {
                let parent = self
                    .doc
                    .edges
                    .iter()
                    .find(|e| e.to_node == of)
                    .map(|e| e.from_node.clone())
                    .filter(|p| self.has_node(p));
                if let Some(parent) = parent {
                    return self.mutate(Op::AddConnected { from: parent, text });
                }
                let sibling = self.node(&of)?.clone();
                let w = sibling.width.max(MIN_W).round();
                let h = estimate_height(&text, w);
                let (x, y) = self.free_spot(sibling.x, sibling.y + sibling.height + GAP_Y, w, h);
                let id = self.fresh_id();
                self.doc.nodes.push(Node::text(id.clone(), x, y, w, h, text));
                Ok(vec![id])
            }
            Op::SetText { id, text } => {
                let node = self.node_mut(&id)?;
                match node.kind.as_str() {
                    "group" => node.label = Some(text),
                    "file" | "link" => {}
                    _ => node.text = Some(text),
                }
                Ok(Vec::new())
            }
            Op::Move { ids, dx, dy } => {
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                for n in self.doc.nodes.iter_mut().filter(|n| set.contains(n.id.as_str())) {
                    n.x = (n.x + dx).round();
                    n.y = (n.y + dy).round();
                }
                self.reflow(&ids);
                Ok(Vec::new())
            }
            Op::SetFrame { id, x, y, width, height } => {
                let node = self.node_mut(&id)?;
                node.x = x.round();
                node.y = y.round();
                node.width = width.max(MIN_W).round();
                node.height = height.max(MIN_H).round();
                self.reflow(&[id]);
                Ok(Vec::new())
            }
            Op::SetColor { ids, color } => {
                let color = clean(color);
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                for n in self.doc.nodes.iter_mut().filter(|n| set.contains(n.id.as_str())) {
                    n.color = color.clone();
                }
                for e in self.doc.edges.iter_mut().filter(|e| set.contains(e.id.as_str())) {
                    e.color = color.clone();
                }
                Ok(Vec::new())
            }
            Op::Delete { ids } => {
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                self.doc.nodes.retain(|n| !set.contains(n.id.as_str()));
                self.doc.edges.retain(|e| {
                    !set.contains(e.id.as_str())
                        && !set.contains(e.from_node.as_str())
                        && !set.contains(e.to_node.as_str())
                });
                Ok(Vec::new())
            }
            Op::Connect { from, to, label } => {
                if from == to {
                    return Ok(Vec::new());
                }
                self.node(&from)?;
                self.node(&to)?;
                if !self.doc.edges.iter().any(|e| e.from_node == from && e.to_node == to) {
                    self.connect(&from, &to, clean(label));
                }
                Ok(Vec::new())
            }
            Op::SetLabel { id, label } => {
                self.edge_mut(&id)?.label = clean(label);
                Ok(Vec::new())
            }
            Op::SetEnds { id, from_end, to_end } => {
                let edge = self.edge_mut(&id)?;
                edge.from_end = (from_end != EndKind::Plain).then_some(from_end);
                edge.to_end = (to_end != EndKind::Arrow).then_some(to_end);
                Ok(Vec::new())
            }
            Op::Reverse { id } => {
                let edge = self.edge_mut(&id)?;
                std::mem::swap(&mut edge.from_node, &mut edge.to_node);
                std::mem::swap(&mut edge.from_side, &mut edge.to_side);
                Ok(Vec::new())
            }
            Op::ToFront { ids } => {
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                let (front, back): (Vec<Node>, Vec<Node>) = std::mem::take(&mut self.doc.nodes)
                    .into_iter()
                    .partition(|n| set.contains(n.id.as_str()));
                self.doc.nodes = back;
                self.doc.nodes.extend(front);
                Ok(Vec::new())
            }
            Op::Duplicate { ids, dx, dy } => {
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                let originals: Vec<Node> =
                    self.doc.nodes.iter().filter(|n| set.contains(n.id.as_str())).cloned().collect();
                let mut map: HashMap<String, String> = HashMap::new();
                let mut created = Vec::new();
                for mut node in originals {
                    let id = self.fresh_id();
                    map.insert(node.id.clone(), id.clone());
                    node.id = id.clone();
                    node.x = (node.x + dx).round();
                    node.y = (node.y + dy).round();
                    self.doc.nodes.push(node);
                    created.push(id);
                }
                let copies: Vec<Edge> = self
                    .doc
                    .edges
                    .iter()
                    .filter(|e| map.contains_key(&e.from_node) && map.contains_key(&e.to_node))
                    .cloned()
                    .collect();
                for mut edge in copies {
                    edge.id = self.fresh_id();
                    edge.from_node = map[&edge.from_node].clone();
                    edge.to_node = map[&edge.to_node].clone();
                    self.doc.edges.push(edge);
                }
                Ok(created)
            }
            Op::Arrange { ids } => {
                self.arrange(&ids);
                Ok(Vec::new())
            }
            Op::PasteList { text, x, y } => Ok(self.paste_list(&text, x, y)),
        }
    }

    fn node(&self, id: &str) -> Result<&Node, NexoError> {
        self.doc
            .nodes
            .iter()
            .find(|n| n.id == id)
            .ok_or_else(|| NexoError::NotFound { what: format!("tarjeta {id}") })
    }

    fn node_mut(&mut self, id: &str) -> Result<&mut Node, NexoError> {
        self.doc
            .nodes
            .iter_mut()
            .find(|n| n.id == id)
            .ok_or_else(|| NexoError::NotFound { what: format!("tarjeta {id}") })
    }

    fn edge_mut(&mut self, id: &str) -> Result<&mut Edge, NexoError> {
        self.doc
            .edges
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| NexoError::NotFound { what: format!("flecha {id}") })
    }

    fn has_node(&self, id: &str) -> bool {
        self.doc.nodes.iter().any(|n| n.id == id)
    }

    fn fresh_id(&self) -> String {
        loop {
            let id = new_id();
            let taken = self.doc.nodes.iter().any(|n| n.id == id) || self.doc.edges.iter().any(|e| e.id == id);
            if !taken {
                return id;
            }
        }
    }

    fn connect(&mut self, from: &str, to: &str, label: Option<String>) -> String {
        let (from_side, to_side) = match (self.node(from), self.node(to)) {
            (Ok(a), Ok(b)) => best_sides(a.rect(), b.rect()),
            _ => (Side::Right, Side::Left),
        };
        let id = self.fresh_id();
        let mut edge = Edge::new(id.clone(), from.to_string(), from_side, to.to_string(), to_side);
        edge.label = label;
        self.doc.edges.push(edge);
        id
    }

    /// Recalcula los lados de las flechas de las tarjetas que cambiaron.
    fn reflow(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let rects: HashMap<&str, Rect> = self.doc.nodes.iter().map(|n| (n.id.as_str(), n.rect())).collect();
        for edge in self.doc.edges.iter_mut() {
            if !(set.contains(edge.from_node.as_str()) || set.contains(edge.to_node.as_str())) {
                continue;
            }
            if let (Some(a), Some(b)) = (rects.get(edge.from_node.as_str()), rects.get(edge.to_node.as_str())) {
                let (from_side, to_side) = best_sides(*a, *b);
                edge.from_side = Some(from_side);
                edge.to_side = Some(to_side);
            }
        }
    }

    /// Sitio para un hijo nuevo: a la derecha del padre, debajo de sus
    /// otros hijos y sin pisar ninguna tarjeta.
    fn child_spot(&self, parent: &Node, w: f64, h: f64) -> (f64, f64) {
        let x = parent.x + parent.width + GAP_X;
        let lowest = self
            .doc
            .edges
            .iter()
            .filter(|e| e.from_node == parent.id)
            .filter_map(|e| self.doc.nodes.iter().find(|n| n.id == e.to_node))
            .filter(|child| child.x >= parent.x + parent.width)
            .map(|child| child.y + child.height)
            .fold(None, |acc: Option<f64>, b| Some(acc.map_or(b, |a| a.max(b))));
        let y = lowest.map_or(parent.y, |bottom| bottom + GAP_Y);
        self.free_spot(x, y, w, h)
    }

    /// Baja el rectángulo hasta que no toque ninguna tarjeta.
    fn free_spot(&self, x: f64, y: f64, w: f64, h: f64) -> (f64, f64) {
        let mut y = y;
        for _ in 0..1000 {
            let probe = Rect::new(x, y, w, h);
            let hit = self
                .doc
                .nodes
                .iter()
                .filter(|n| !n.is_group())
                .find(|n| n.rect().intersects(&probe, GAP_Y / 2.0));
            match hit {
                Some(n) => y = n.y + n.height + GAP_Y,
                None => break,
            }
        }
        (x.round(), y.round())
    }

    fn arrange(&mut self, ids: &[String]) {
        let wanted: Option<HashSet<&str>> =
            (!ids.is_empty()).then(|| ids.iter().map(String::as_str).collect());
        let idx: Vec<usize> = self
            .doc
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.is_group() && wanted.as_ref().is_none_or(|w| w.contains(n.id.as_str())))
            .map(|(i, _)| i)
            .collect();
        if idx.len() < 2 {
            return;
        }
        let positions = {
            let slot: HashMap<&str, usize> =
                idx.iter().enumerate().map(|(k, &i)| (self.doc.nodes[i].id.as_str(), k)).collect();
            let lnodes: Vec<layout::LNode> = idx
                .iter()
                .map(|&i| {
                    let n = &self.doc.nodes[i];
                    layout::LNode { x: n.x, y: n.y, w: n.width, h: n.height }
                })
                .collect();
            let ledges: Vec<(usize, usize)> = self
                .doc
                .edges
                .iter()
                .filter_map(|e| Some((*slot.get(e.from_node.as_str())?, *slot.get(e.to_node.as_str())?)))
                .collect();
            layout::layered(&lnodes, &ledges)
        };
        let moved: Vec<String> = idx.iter().map(|&i| self.doc.nodes[i].id.clone()).collect();
        for (k, &i) in idx.iter().enumerate() {
            let (x, y) = positions[k];
            self.doc.nodes[i].x = x.round();
            self.doc.nodes[i].y = y.round();
        }
        self.reflow(&moved);
    }

    fn paste_list(&mut self, text: &str, x: f64, y: f64) -> Vec<String> {
        let items = paste::parse_list(text);
        if items.is_empty() {
            return Vec::new();
        }
        let heights: Vec<f64> = items.iter().map(|it| estimate_height(&it.text, DEFAULT_W)).collect();
        let rel = paste::tree_positions(&items, &heights, DEFAULT_W, GAP_X, PASTE_ROW_GAP);
        let block_w = rel.iter().map(|p| p.0).fold(0.0, f64::max) + DEFAULT_W;
        let block_h = rel.iter().zip(&heights).map(|(p, h)| p.1 + h).fold(0.0, f64::max);
        let (bx, by) = self.free_spot(x, y, block_w, block_h);

        let mut ids = Vec::with_capacity(items.len());
        for (k, item) in items.iter().enumerate() {
            let id = self.fresh_id();
            self.doc.nodes.push(Node::text(
                id.clone(),
                (bx + rel[k].0).round(),
                (by + rel[k].1).round(),
                DEFAULT_W,
                heights[k],
                item.text.clone(),
            ));
            ids.push(id);
        }
        for (k, item) in items.iter().enumerate() {
            if let Some(parent) = item.parent {
                let id = self.fresh_id();
                self.doc
                    .edges
                    .push(Edge::new(id, ids[parent].clone(), Side::Right, ids[k].clone(), Side::Left));
            }
        }
        ids
    }
}

/// Altura aproximada para un texto; la interfaz la ajusta luego al medir.
pub fn estimate_height(text: &str, width: f64) -> f64 {
    let per_line = ((width - 24.0) / 7.4).floor().max(8.0) as usize;
    let lines: usize = text
        .split('\n')
        .map(|l| l.chars().count().max(1).div_ceil(per_line))
        .sum::<usize>()
        .max(1);
    (22.0 + lines as f64 * 18.0).max(MIN_H).round()
}

fn clean(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn card_of(n: &Node) -> Card {
    Card {
        id: n.id.clone(),
        kind: n.kind.clone(),
        x: n.x,
        y: n.y,
        width: n.width,
        height: n.height,
        color: n.color.clone(),
        text: n.display_text(),
    }
}

fn arrow_of(e: &Edge, rects: &HashMap<&str, Rect>) -> Option<Arrow> {
    let a = rects.get(e.from_node.as_str())?;
    let b = rects.get(e.to_node.as_str())?;
    let (from_side, to_side) = best_sides(*a, *b);
    Some(Arrow {
        id: e.id.clone(),
        from: e.from_node.clone(),
        from_side: e.from_side.unwrap_or(from_side),
        from_end: e.from_end.unwrap_or(EndKind::Plain),
        to: e.to_node.clone(),
        to_side: e.to_side.unwrap_or(to_side),
        to_end: e.to_end.unwrap_or(EndKind::Arrow),
        color: e.color.clone(),
        label: e.label.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(board: &mut Board, x: f64, y: f64, text: &str) -> String {
        let d = board
            .apply(
                Op::AddCard { x, y, width: 0.0, height: 0.0, text: text.into(), color: None },
                None,
            )
            .unwrap();
        d.created[0].clone()
    }

    #[test]
    fn undo_and_redo_restore_exact_state() {
        let mut b = Board::new(CanvasDoc::default());
        let empty = b.doc.clone();
        let a = add(&mut b, 0.0, 0.0, "A");
        let c = add(&mut b, 400.0, 0.0, "C");
        b.apply(Op::Connect { from: a.clone(), to: c.clone(), label: Some("lleva a".into()) }, None).unwrap();
        b.apply(Op::Move { ids: vec![c.clone()], dx: 0.0, dy: 300.0 }, None).unwrap();
        b.apply(Op::SetColor { ids: vec![a.clone()], color: Some("4".into()) }, None).unwrap();
        b.apply(Op::ToFront { ids: vec![a.clone()] }, None).unwrap();
        b.apply(Op::Delete { ids: vec![a.clone()] }, None).unwrap();
        let full = b.doc.clone();
        assert!(full.edges.is_empty(), "borrar la tarjeta borra sus flechas");

        while b.undo().is_some() {}
        assert_eq!(b.doc, empty);
        while b.redo().is_some() {}
        assert_eq!(b.doc, full);
    }

    #[test]
    fn grouped_typing_is_one_undo_step() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "");
        for text in ["H", "Ho", "Hola"] {
            b.apply(Op::SetText { id: a.clone(), text: text.into() }, Some("edit-1".into())).unwrap();
        }
        assert_eq!(b.undo.len(), 2);
        b.undo();
        assert_eq!(b.doc.nodes[0].text.as_deref(), Some(""));
        // Tras deshacer, el mismo grupo ya no se funde con pasos viejos.
        b.apply(Op::SetText { id: a.clone(), text: "X".into() }, Some("edit-1".into())).unwrap();
        assert_eq!(b.undo.len(), 2);
    }

    #[test]
    fn create_and_discard_in_one_group_leaves_no_step() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "A");
        let d = b
            .apply(Op::AddConnected { from: a.clone(), text: String::new() }, Some("g".into()))
            .unwrap();
        let child = d.created[0].clone();
        assert_eq!(d.arrows.len(), 1);
        b.apply(Op::Delete { ids: vec![child] }, Some("g".into())).unwrap();
        assert_eq!(b.undo.len(), 1);
        assert_eq!(b.doc.nodes.len(), 1);
        assert!(b.doc.edges.is_empty());
    }

    #[test]
    fn connected_children_stack_to_the_right() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "Padre");
        let c1 = b.apply(Op::AddConnected { from: a.clone(), text: "Uno".into() }, None).unwrap().created[0].clone();
        let c2 = b.apply(Op::AddConnected { from: a.clone(), text: "Dos".into() }, None).unwrap().created[0].clone();
        let s = b.apply(Op::AddSibling { of: c2.clone(), text: "Tres".into() }, None).unwrap().created[0].clone();
        let get = |id: &str| b.doc.nodes.iter().find(|n| n.id == id).unwrap().rect();
        let (pa, p1, p2, p3) = (get(&a), get(&c1), get(&c2), get(&s));
        assert!(p1.x > pa.right() && p1.y == pa.y);
        assert!(p2.x == p1.x && p2.y > p1.bottom());
        assert!(p3.x == p1.x && p3.y > p2.bottom());
        assert_eq!(b.doc.edges.len(), 3);
        assert!(b.doc.edges.iter().all(|e| e.from_side == Some(Side::Right)));
    }

    #[test]
    fn moving_a_card_updates_arrow_sides() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "A");
        let c = add(&mut b, 500.0, 0.0, "C");
        b.apply(Op::Connect { from: a.clone(), to: c.clone(), label: None }, None).unwrap();
        let d = b.apply(Op::Move { ids: vec![c.clone()], dx: -500.0, dy: 400.0 }, None).unwrap();
        assert_eq!(d.arrows.len(), 1);
        assert_eq!((d.arrows[0].from_side, d.arrows[0].to_side), (Side::Bottom, Side::Top));
    }

    #[test]
    fn duplicate_copies_inner_arrows_only() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "A");
        let c = add(&mut b, 400.0, 0.0, "C");
        let z = add(&mut b, 800.0, 0.0, "Z");
        b.apply(Op::Connect { from: a.clone(), to: c.clone(), label: None }, None).unwrap();
        b.apply(Op::Connect { from: c.clone(), to: z.clone(), label: None }, None).unwrap();
        let d = b.apply(Op::Duplicate { ids: vec![a, c], dx: 0.0, dy: 200.0 }, None).unwrap();
        assert_eq!(d.created.len(), 2);
        assert_eq!(b.doc.edges.len(), 3);
    }

    #[test]
    fn paste_list_and_arrange() {
        let mut b = Board::new(CanvasDoc::default());
        add(&mut b, 0.0, 0.0, "Ya estaba aquí");
        let d = b
            .apply(
                Op::PasteList { text: "• Idea\n\t◦ Detalle\n\t◦ Otro\n• Suelta".into(), x: 0.0, y: 0.0 },
                None,
            )
            .unwrap();
        assert_eq!(d.created.len(), 4);
        assert_eq!(d.arrows.len(), 2);
        // El bloque pegado no pisa la tarjeta existente.
        let rects: Vec<Rect> = b.doc.nodes.iter().map(Node::rect).collect();
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(!rects[i].intersects(&rects[j], 0.0));
            }
        }
        let d = b.apply(Op::Arrange { ids: vec![] }, None).unwrap();
        assert!(!d.cards.is_empty());
        let rects: Vec<Rect> = b.doc.nodes.iter().map(Node::rect).collect();
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(!rects[i].intersects(&rects[j], 0.0));
            }
        }
        b.undo();
        b.undo();
        assert_eq!(b.doc.nodes.len(), 1);
    }

    #[test]
    fn fit_heights_does_not_add_undo_steps() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "A");
        let steps = b.undo.len();
        let d = b.fit_heights(&[HeightFit { id: a.clone(), height: 120.0 }]);
        assert_eq!(d.cards[0].height, 120.0);
        assert_eq!(b.undo.len(), steps);
        assert!(b.dirty);
    }

    #[test]
    fn errors_leave_board_untouched() {
        let mut b = Board::new(CanvasDoc::default());
        add(&mut b, 0.0, 0.0, "A");
        let before = b.doc.clone();
        assert!(b.apply(Op::SetText { id: "nope".into(), text: "x".into() }, None).is_err());
        assert_eq!(b.doc, before);
    }
}
