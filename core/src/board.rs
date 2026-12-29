//! Un tablero en memoria: operaciones, deshacer/rehacer y los cambios que
//! se mandan a la interfaz.
//!
//! Cada operación se guarda como un parche «antes/después» con solo lo que
//! cambió. Las operaciones con el mismo `group` (escribir en una tarjeta,
//! arrastrar) se funden en un único paso de deshacer.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::canvas::{new_id, unique_id, CanvasDoc, Edge, EndKind, Node, Side};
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
#[derive(Debug, Clone, PartialEq, uniffi::Record, serde::Serialize)]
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
#[derive(Debug, Clone, PartialEq, uniffi::Record, serde::Serialize)]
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
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record, serde::Serialize)]
pub struct BoardDelta {
    pub cards: Vec<Card>,
    pub removed_cards: Vec<String>,
    pub arrows: Vec<Arrow>,
    pub removed_arrows: Vec<String>,
    /// Orden completo (de abajo arriba) de las tarjetas, solo si cambió.
    pub order: Option<Vec<String>>,
    /// Posición de las flechas que se reinsertan al deshacer un borrado.
    pub arrow_order: Option<Vec<String>>,
    /// Tarjetas creadas por la operación.
    pub created: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record, serde::Deserialize)]
pub struct HeightFit {
    pub id: String,
    pub height: f64,
}

/// Todo lo que se puede hacer en un tablero.
#[derive(Debug, Clone, PartialEq, uniffi::Enum, serde::Deserialize)]
#[serde(tag = "type")]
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
    /// El portapapeles ya recibió este texto. Si la tarjeta cambió entretanto,
    /// no borrar ni una parte de la selección.
    Cut { expected: HashMap<String, String> },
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
// Solo los elementos retirados o recolocados. El resto conserva su orden relativo.
type Slots = Vec<(usize, String)>;
type Order = Option<(Slots, Slots)>;

/// Durante un desplazamiento el orden no cambia. Los índices son válidos al
/// deshacer en orden inverso, incluso si luego se borran o reordenan tarjetas.
#[derive(Debug, Clone)]
struct Movement {
    index: usize,
    from: (f64, f64),
    to: (f64, f64),
}

#[derive(Debug, Clone, Default)]
struct Patch {
    moves: Vec<Movement>,
    sequence: u64,
    bytes: usize,
    nodes: Vec<Change<Node>>,
    node_order: Order,
    edges: Vec<Change<Edge>>,
    edge_order: Order,
}

impl Patch {
    fn is_empty(&self) -> bool {
        self.moves.is_empty() && self.nodes.is_empty()
            && self.edges.is_empty()
            && self.node_order.is_none()
            && self.edge_order.is_none()
    }

    /// Estimación de las reservas de los parches, incluidas las cadenas de
    /// texto y los datos que llegaron de otros editores de JSON Canvas.
    fn estimated_bytes(&self) -> usize {
        fn vector<T>(v: &Vec<T>) -> usize {
            v.capacity() * size_of::<T>()
        }
        fn extra(map: &serde_json::Map<String, serde_json::Value>) -> usize {
            map.iter().map(|(k, v)| k.capacity() + size_of_val(v) + payload(v)).sum()
        }
        fn payload(value: &serde_json::Value) -> usize {
            use serde_json::Value;
            match value {
                Value::String(s) => s.capacity(),
                Value::Array(a) => vector(a) + a.iter().map(payload).sum::<usize>(),
                Value::Object(o) => extra(o),
                _ => 0,
            }
        }
        fn strings(fields: &[&Option<String>]) -> usize {
            fields.iter().filter_map(|s| s.as_ref()).map(String::capacity).sum()
        }
        let mut bytes = size_of::<Self>() + vector(&self.moves) + vector(&self.nodes) + vector(&self.edges);
        for (id, a, b) in &self.nodes {
            bytes += id.capacity();
            for n in a.iter().chain(b) {
                bytes += n.id.capacity() + n.kind.capacity() + extra(&n.extra)
                    + strings(&[&n.color, &n.text, &n.file, &n.url, &n.label]);
            }
        }
        for (id, a, b) in &self.edges {
            bytes += id.capacity();
            for e in a.iter().chain(b) {
                bytes += e.id.capacity() + e.from_node.capacity() + e.to_node.capacity()
                    + extra(&e.extra) + strings(&[&e.color, &e.label]);
            }
        }
        for (a, b) in self.node_order.iter().chain(&self.edge_order) {
            bytes += vector(a) + vector(b) + a.iter().chain(b).map(|(_, id)| id.capacity()).sum::<usize>();
        }
        bytes
    }

    fn move_to(&mut self, index: usize, n: &mut Node, x: f64, y: f64) {
        let to = (x.round(), y.round());
        let from = (n.x, n.y);
        if from != to {
            self.moves.push(Movement { index, from, to });
            (n.x, n.y) = to;
        }
    }

    // Un grupo que combina desplazamientos con altas, bajas u otras ediciones
    // necesita identificadores estables. Solo en ese caso materializa los nodos.
    fn expand_moves(&mut self, nodes: &[Node]) {
        for m in std::mem::take(&mut self.moves) {
            let n = &nodes[m.index];
            let mut before = n.clone();
            (before.x, before.y) = m.from;
            self.nodes.push((n.id.clone(), Some(before), Some(n.clone())));
        }
    }

    fn merge_moves(&mut self, next: Vec<Movement>) {
        if self.moves.iter().map(|m| m.index).eq(next.iter().map(|m| m.index)) {
            for (prev, m) in self.moves.iter_mut().zip(next) {
                prev.to = m.to;
            }
        } else {
            let indices: HashMap<_, _> = self.moves.iter().enumerate().map(|(i, m)| (m.index, i)).collect();
            for m in next {
                if let Some(&i) = indices.get(&m.index) {
                    self.moves[i].to = m.to;
                } else {
                    self.moves.push(m);
                }
            }
        }
        self.moves.retain(|m| m.from != m.to);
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

fn keys<T: Keyed>(items: &[T]) -> Vec<String> {
    items.iter().map(|t| t.key().to_owned()).collect()
}

fn edit<T: Keyed + Clone + PartialEq>(changes: &mut Vec<Change<T>>, item: &mut T, f: impl FnOnce(&mut T)) {
    let before = item.clone();
    f(item);
    if *item != before {
        changes.push((item.key().to_owned(), Some(before), Some(item.clone())));
    }
}

fn delete<T: Keyed + Clone>(
    items: &mut Vec<T>,
    changes: &mut Vec<Change<T>>,
    remove: impl Fn(&T) -> bool,
) -> Order {
    let mut removed = Vec::new();
    let mut index = 0;
    items.retain(|item| {
        let keep = !remove(item);
        if !keep {
            removed.push((index, item.key().to_owned()));
            changes.push((item.key().to_owned(), Some(item.clone()), None));
        }
        index += 1;
        keep
    });
    (!removed.is_empty()).then_some((removed, Vec::new()))
}

// Las posiciones de destino están ordenadas. Reconstruir en una pasada
// evita desplazar el vector una vez por cada tarjeta de una selección.
fn place_ids(mut ids: Vec<String>, from: &Slots, to: &Slots) -> Vec<String> {
    let take: HashSet<_> = from.iter().map(|(_, id)| id.as_str()).collect();
    ids.retain(|id| !take.contains(id.as_str()));
    if to.is_empty() {
        return ids;
    }
    let mut result = Vec::with_capacity(ids.len() + to.len());
    let mut stable = ids.into_iter();
    for (index, id) in to {
        result.extend(stable.by_ref().take(index - result.len()));
        result.push(id.clone());
    }
    result.extend(stable);
    result
}

fn restore_items<T: Keyed + Clone>(items: &mut Vec<T>, changes: &[Change<T>], order: &Order, backward: bool) {
    if order.is_none() && changes.is_empty() {
        return;
    }
    // Sin bajas ni reordenaciones, basta actualizar en sitio y quitar o
    // reponer las altas del final. Se mantiene el orden del pegado.
    let Some((old_order, new_order)) = order else {
        if let [(id, Some(before), Some(after))] = changes {
            if let Some(item) = items.iter_mut().find(|item| item.key() == id) {
                item.clone_from(if backward { before } else { after });
            }
            return;
        }
        let mut updates = HashMap::new();
        let mut added = 0;
        for (id, before, after) in changes {
            if let (Some(before), Some(after)) = (before, after) {
                updates.insert(id.as_str(), if backward { before } else { after });
            } else if let (None, Some(value)) = (before, after) {
                added += 1;
                if !backward {
                    items.push(value.clone());
                }
            }
        }
        if backward {
            items.truncate(items.len() - added);
        }
        if !updates.is_empty() {
            for item in items {
                if let Some(value) = updates.get(item.key()) {
                    item.clone_from(value);
                }
            }
        }
        return;
    };
    let (from, to) = if backward { (new_order, old_order) } else { (old_order, new_order) };
    let wanted = place_ids(keys(items), from, to);
    let mut map: HashMap<String, T> = items.drain(..).map(|t| (t.key().to_owned(), t)).collect();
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
    for id in &wanted {
        if let Some(value) = map.remove(id) {
            items.push(value);
        }
    }
    debug_assert!(map.is_empty());
}

fn merge_changes<T>(prev: &mut Vec<Change<T>>, next: Vec<Change<T>>) {
    // Al arrastrar una selección, sus tarjetas se repiten en el mismo orden.
    if prev.iter().map(|c| &c.0).eq(next.iter().map(|c| &c.0)) {
        for (slot, change) in prev.iter_mut().zip(next) {
            slot.2 = change.2;
        }
        return;
    }
    for (id, before, after) in next {
        if let Some(slot) = prev.iter_mut().find(|c| c.0 == id) {
            slot.2 = after;
        } else {
            prev.push((id, before, after));
        }
    }
}

// Solo los grupos que mezclan cambios de orden con otros cambios
// estructurales requieren reconstruir temporalmente el orden inicial.
fn merge_order<T: Keyed>(items: &[T], prev: &mut Order, next: Order, earlier: &[Change<T>], later: &[Change<T>]) {
    if next.is_none() && (prev.is_none() || !later.iter().any(|c| c.1.is_none())) {
        return;
    }
    let mut touched = HashSet::new();
    let mut initial = keys(items);
    for (order, changes) in [(&next, later), (&*prev, earlier)] {
        if let Some((before, after)) = order {
            touched.extend(before.iter().chain(after).map(|(_, id)| id.as_str()));
            initial = place_ids(initial, after, before);
        } else {
            let added = changes.iter().filter(|c| c.1.is_none()).map(|c| c.0.as_str());
            initial.truncate(initial.len() - added.clone().count());
            touched.extend(added);
        }
    }
    let before = initial.into_iter().enumerate().filter(|(_, id)| touched.contains(id.as_str())).collect();
    let after = items.iter().enumerate().filter(|(_, n)| touched.contains(n.key()))
        .map(|(i, n)| (i, n.key().to_owned())).collect();
    *prev = Some((before, after));
}

pub struct Board {
    pub doc: Arc<CanvasDoc>,
    undo: Vec<Patch>,
    redo: Vec<Patch>,
    open_group: Option<String>,
    pub dirty: bool,
    pub revision: u64,
}

impl Board {
    pub fn new(doc: CanvasDoc) -> Board {
        Board { doc: Arc::new(doc), undo: Vec::new(), redo: Vec::new(), open_group: None, dirty: false, revision: 0 }
    }

    /// Guardado y búsqueda comparten una instantánea de solo lectura. El
    /// documento se copia únicamente si llega una edición mientras se usa.
    fn doc_mut(&mut self) -> &mut CanvasDoc {
        Arc::make_mut(&mut self.doc)
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn history_len(&self) -> usize {
        self.undo.len() + self.redo.len()
    }

    pub fn history_bytes(&self) -> usize {
        self.undo.iter().chain(&self.redo).map(|p| p.bytes).sum()
    }

    pub fn oldest_step(&self) -> Option<u64> {
        self.undo.first().or_else(|| self.redo.first()).map(|p| p.sequence)
    }

    /// Recorta desde el extremo lejano, sin romper la secuencia de rehacer.
    pub fn discard_oldest(&mut self) -> usize {
        let stack = if self.undo.is_empty() { &mut self.redo } else { &mut self.undo };
        stack.remove(0).bytes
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
        if group.is_some() && group == self.open_group && !matches!(op, Op::Move { .. } | Op::Arrange { .. }) {
            if let Some(prev) = self.undo.last_mut() {
                if !prev.moves.is_empty() {
                    prev.expand_moves(&self.doc.nodes);
                    prev.bytes = prev.estimated_bytes();
                }
            }
        }
        let mut patch = Patch::default();
        let nodes = self.doc.nodes.len();
        let edges = self.doc.edges.len();
        let created = self.mutate(op, &mut patch)?;
        for n in self.doc.nodes.iter().skip(nodes) {
            patch.nodes.push((n.id.clone(), None, Some(n.clone())));
        }
        for e in self.doc.edges.iter().skip(edges) {
            patch.edges.push((e.id.clone(), None, Some(e.clone())));
        }
        let delta = self.delta(&patch, created, false);
        self.record(patch, group);
        Ok(delta)
    }

    /// Ajusta alturas al contenido sin crear un paso de deshacer.
    pub fn fit_heights(&mut self, fits: &[HeightFit]) -> BoardDelta {
        let mut cards = Vec::new();
        let mut fit = |node: &mut Node, height: f64| {
            let height = height.max(MIN_H).round();
            if (node.height - height).abs() >= 1.0 {
                node.height = height;
                cards.push(card_of(node));
            }
        };
        match fits {
            [] => return BoardDelta::default(),
            [one] => {
                if let Ok(node) = self.node_mut(&one.id) {
                    fit(node, one.height);
                }
            }
            _ => {
                let heights: HashMap<_, _> = fits.iter().map(|f| (f.id.as_str(), f.height)).collect();
                for node in &mut self.doc_mut().nodes {
                    if let Some(&height) = heights.get(node.id.as_str()) {
                        fit(node, height);
                    }
                }
            }
        }
        if cards.is_empty() {
            return BoardDelta::default();
        }
        self.changed();
        let mut patch = Patch::default();
        let touched = cards.iter().map(|c| c.id.as_str()).collect();
        self.reflow(&touched, &mut patch);
        BoardDelta { cards, ..self.delta(&patch, Vec::new(), false) }
    }

    pub fn undo(&mut self) -> Option<BoardDelta> {
        let patch = self.undo.pop()?;
        let doc = self.doc_mut();
        for m in &patch.moves {
            let n = &mut doc.nodes[m.index];
            (n.x, n.y) = m.from;
        }
        restore_items(&mut doc.nodes, &patch.nodes, &patch.node_order, true);
        restore_items(&mut doc.edges, &patch.edges, &patch.edge_order, true);
        let delta = self.delta(&patch, Vec::new(), true);
        self.redo.push(patch);
        self.open_group = None;
        self.changed();
        Some(delta)
    }

    pub fn redo(&mut self) -> Option<BoardDelta> {
        let patch = self.redo.pop()?;
        let doc = self.doc_mut();
        for m in &patch.moves {
            let n = &mut doc.nodes[m.index];
            (n.x, n.y) = m.to;
        }
        restore_items(&mut doc.nodes, &patch.nodes, &patch.node_order, false);
        restore_items(&mut doc.edges, &patch.edges, &patch.edge_order, false);
        let delta = self.delta(&patch, Vec::new(), false);
        self.undo.push(patch);
        self.open_group = None;
        self.changed();
        Some(delta)
    }

    fn record(&mut self, mut patch: Patch, group: Option<String>) {
        if patch.is_empty() {
            return;
        }
        self.changed();
        self.redo.clear();
        let merge = group.is_some() && group == self.open_group && !self.undo.is_empty();
        if merge {
            let top = self.undo.last_mut().expect("hay pasos para deshacer");
            if !top.nodes.is_empty() || top.node_order.is_some() {
                patch.expand_moves(&self.doc.nodes);
            }
            top.merge_moves(patch.moves);
            merge_order(&self.doc.nodes, &mut top.node_order, patch.node_order, &top.nodes, &patch.nodes);
            merge_order(&self.doc.edges, &mut top.edge_order, patch.edge_order, &top.edges, &patch.edges);
            merge_changes(&mut top.nodes, patch.nodes);
            merge_changes(&mut top.edges, patch.edges);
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
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let top = self.undo.last_mut().expect("paso registrado");
        top.sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        top.bytes = top.estimated_bytes();
        self.open_group = group;
    }

    /// El parche ya contiene los valores que recibe la interfaz en cada dirección.
    fn delta(&self, patch: &Patch, created: Vec<String>, backward: bool) -> BoardDelta {
        let mut delta = BoardDelta { created, ..BoardDelta::default() };
        delta.cards.extend(patch.moves.iter().map(|m| card_of(&self.doc.nodes[m.index])));
        for (id, before, after) in &patch.nodes {
            match if backward { before } else { after } {
                Some(n) => delta.cards.push(card_of(n)),
                None => delta.removed_cards.push(id.clone()),
            }
        }
        let mut rects = None;
        for (id, before, after) in &patch.edges {
            let edge = if backward { before } else { after };
            match edge.as_ref().and_then(|e| arrow_of(e, rects.get_or_insert_with(|| self.rects()))) {
                Some(arrow) => delta.arrows.push(arrow),
                None => delta.removed_arrows.push(id.clone()),
            }
        }
        if patch.node_order.is_some() || patch.nodes.iter().any(|c| c.1.is_none()) {
            delta.order = Some(keys(&self.doc.nodes));
        }
        if backward && patch.edge_order.is_some() {
            delta.arrow_order = Some(keys(&self.doc.edges));
        }
        delta
    }

    /// Cada operación valida las referencias antes de modificar el documento.
    /// Las altas se registran en apply, las ediciones y bajas aquí.
    fn mutate(&mut self, op: Op, patch: &mut Patch) -> Result<Vec<String>, NexoError> {
        match op {
            Op::AddCard { x, y, width, height, text, color } => {
                let w = if width > 0.0 { width.max(MIN_W) } else { DEFAULT_W };
                let h = if height > 0.0 { height.max(MIN_H) } else { estimate_height(&text, w) };
                let id = self.fresh_id();
                let mut node = Node::text(id.clone(), x.round(), y.round(), w.round(), h.round(), text);
                node.color = clean(color);
                self.doc_mut().nodes.push(node);
                Ok(vec![id])
            }
            Op::AddConnected { from, text } => {
                let parent = self.node(&from)?;
                let w = if parent.is_group() { DEFAULT_W } else { parent.width.max(MIN_W).round() };
                let h = estimate_height(&text, w);
                let (x, y) = self.child_spot(parent, w, h);
                let id = self.fresh_id();
                self.doc_mut().nodes.push(Node::text(id.clone(), x, y, w, h, text));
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
                    return self.mutate(Op::AddConnected { from: parent, text }, patch);
                }
                let sibling = self.node(&of)?;
                let w = sibling.width.max(MIN_W).round();
                let h = estimate_height(&text, w);
                let (x, y) = self.free_spot(sibling.x, sibling.y + sibling.height + GAP_Y, w, h);
                let id = self.fresh_id();
                self.doc_mut().nodes.push(Node::text(id.clone(), x, y, w, h, text));
                Ok(vec![id])
            }
            Op::SetText { id, text } => {
                edit(&mut patch.nodes, self.node_mut(&id)?, |node| match node.kind.as_str() {
                    "group" => node.label = Some(text),
                    "file" | "link" => {}
                    _ => node.text = Some(text),
                });
                Ok(Vec::new())
            }
            Op::Move { ids, dx, dy } => {
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                for (i, n) in self.doc_mut().nodes.iter_mut().enumerate() {
                    if set.contains(n.id.as_str()) {
                        patch.move_to(i, n, n.x + dx, n.y + dy);
                    }
                }
                self.reflow(&set, patch);
                Ok(Vec::new())
            }
            Op::SetFrame { id, x, y, width, height } => {
                edit(&mut patch.nodes, self.node_mut(&id)?, |node| {
                    node.x = x.round();
                    node.y = y.round();
                    node.width = width.max(MIN_W).round();
                    node.height = height.max(MIN_H).round();
                });
                self.reflow(&HashSet::from([id.as_str()]), patch);
                Ok(Vec::new())
            }
            Op::SetColor { ids, color } => {
                let color = clean(color);
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                for n in self.doc_mut().nodes.iter_mut().filter(|n| set.contains(n.id.as_str())) {
                    edit(&mut patch.nodes, n, |n| n.color = color.clone());
                }
                for e in self.doc_mut().edges.iter_mut().filter(|e| set.contains(e.id.as_str())) {
                    edit(&mut patch.edges, e, |e| e.color = color.clone());
                }
                Ok(Vec::new())
            }
            Op::Cut { expected } => {
                let matched = self.doc.nodes.iter().filter(|n| {
                    n.kind != "group" && expected.get(&n.id).is_some_and(|text| text == n.display_text())
                }).count();
                if matched != expected.len() || expected.is_empty() {
                    return Err(NexoError::Io {
                        msg: "La selección cambió. Se copió el texto y se conservaron las tarjetas.".into(),
                    });
                }
                self.mutate(Op::Delete { ids: expected.into_keys().collect() }, patch)
            }
            Op::Delete { ids } => {
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                patch.node_order =
                    delete(&mut self.doc_mut().nodes, &mut patch.nodes, |n| set.contains(n.id.as_str()));
                patch.edge_order = delete(&mut self.doc_mut().edges, &mut patch.edges, |e| {
                    set.contains(e.id.as_str())
                        || set.contains(e.from_node.as_str())
                        || set.contains(e.to_node.as_str())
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
                edit(&mut patch.edges, self.edge_mut(&id)?, |e| e.label = clean(label));
                Ok(Vec::new())
            }
            Op::SetEnds { id, from_end, to_end } => {
                edit(&mut patch.edges, self.edge_mut(&id)?, |edge| {
                    edge.from_end = (from_end != EndKind::Plain).then_some(from_end);
                    edge.to_end = (to_end != EndKind::Arrow).then_some(to_end);
                });
                Ok(Vec::new())
            }
            Op::Reverse { id } => {
                edit(&mut patch.edges, self.edge_mut(&id)?, |edge| {
                    std::mem::swap(&mut edge.from_node, &mut edge.to_node);
                    std::mem::swap(&mut edge.from_side, &mut edge.to_side);
                });
                Ok(Vec::new())
            }
            Op::ToFront { ids } => {
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                let before: Slots = self.doc.nodes.iter().enumerate()
                    .filter(|(_, n)| set.contains(n.id.as_str()))
                    .map(|(i, n)| (i, n.id.clone())).collect();
                let start = self.doc.nodes.len() - before.len();
                if before.first().is_some_and(|(i, _)| *i != start) {
                    let after = before.iter().enumerate().map(|(i, (_, id))| (start + i, id.clone())).collect();
                    self.doc_mut().nodes.sort_by_key(|n| set.contains(n.id.as_str()));
                    patch.node_order = Some((before, after));
                }
                Ok(Vec::new())
            }
            Op::Duplicate { ids, dx, dy } => {
                let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                let originals: Vec<Node> =
                    self.doc.nodes.iter().filter(|n| set.contains(n.id.as_str())).cloned().collect();
                let mut used = self.used_ids();
                let mut map: HashMap<String, String> = HashMap::new();
                let mut created = Vec::new();
                for mut node in originals {
                    let id = unique_id(&mut used);
                    map.insert(node.id.clone(), id.clone());
                    node.id = id.clone();
                    node.x = (node.x + dx).round();
                    node.y = (node.y + dy).round();
                    self.doc_mut().nodes.push(node);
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
                    edge.id = unique_id(&mut used);
                    edge.from_node = map[&edge.from_node].clone();
                    edge.to_node = map[&edge.to_node].clone();
                    self.doc_mut().edges.push(edge);
                }
                Ok(created)
            }
            Op::Arrange { ids } => {
                self.arrange(&ids, patch);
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
        self.doc_mut()
            .nodes
            .iter_mut()
            .find(|n| n.id == id)
            .ok_or_else(|| NexoError::NotFound { what: format!("tarjeta {id}") })
    }

    fn edge_mut(&mut self, id: &str) -> Result<&mut Edge, NexoError> {
        self.doc_mut()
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

    /// Al pegar o duplicar en bloque, se comprueba la unicidad de cada id en O(1).
    fn used_ids(&self) -> HashSet<String> {
        self.doc.nodes.iter().map(|n| n.id.clone())
            .chain(self.doc.edges.iter().map(|e| e.id.clone()))
            .collect()
    }

    fn connect(&mut self, from: &str, to: &str, label: Option<String>) -> String {
        let (from_side, to_side) = match (self.node(from), self.node(to)) {
            (Ok(a), Ok(b)) => best_sides(a.rect(), b.rect()),
            _ => (Side::Right, Side::Left),
        };
        let id = self.fresh_id();
        let mut edge = Edge::new(id.clone(), from.to_string(), from_side, to.to_string(), to_side);
        edge.label = label;
        self.doc_mut().edges.push(edge);
        id
    }

    /// Recalcula los lados de las flechas de las tarjetas que cambiaron.
    fn reflow(&mut self, set: &HashSet<&str>, patch: &mut Patch) {
        if set.is_empty() || self.doc.edges.is_empty() {
            return;
        }
        let doc = self.doc_mut();
        let rects: HashMap<&str, Rect> = doc.nodes.iter().map(|n| (n.id.as_str(), n.rect())).collect();
        for edge in &mut doc.edges {
            if !(set.contains(edge.from_node.as_str()) || set.contains(edge.to_node.as_str())) {
                continue;
            }
            if let (Some(a), Some(b)) = (rects.get(edge.from_node.as_str()), rects.get(edge.to_node.as_str())) {
                let (from_side, to_side) = best_sides(*a, *b);
                if edge.from_side != Some(from_side) || edge.to_side != Some(to_side) {
                    edit(&mut patch.edges, edge, |edge| {
                        edge.from_side = Some(from_side);
                        edge.to_side = Some(to_side);
                    });
                }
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

    fn arrange(&mut self, ids: &[String], patch: &mut Patch) {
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
        let doc = self.doc_mut();
        for (k, &i) in idx.iter().enumerate() {
            let (x, y) = positions[k];
            patch.move_to(i, &mut doc.nodes[i], x, y);
        }
        self.reflow(&moved.iter().map(String::as_str).collect(), patch);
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

        let mut used = self.used_ids();
        let mut ids = Vec::with_capacity(items.len());
        for (k, item) in items.iter().enumerate() {
            let id = unique_id(&mut used);
            self.doc_mut().nodes.push(Node::text(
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
                let id = unique_id(&mut used);
                self.doc_mut()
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
        text: n.display_text().to_owned(),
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
    fn append_and_redo_keep_the_order_without_two_lists_per_step() {
        let mut b = Board::new(CanvasDoc::default());
        let first = add(&mut b, 0.0, 0.0, "Primera");
        let d = b.apply(
            Op::PasteList { text: "A\n\tB\n\tC\nD\n\tE".into(), x: 0.0, y: 300.0 },
            None,
        ).unwrap();
        let full = b.doc.clone();
        let patch = b.undo.last().unwrap();
        assert!(patch.node_order.is_none() && patch.edge_order.is_none());
        assert_eq!(d.order, Some(keys(&full.nodes)));
        let undo = b.undo().unwrap();
        assert_eq!(undo.order, Some(vec![first]));
        assert_eq!(undo.removed_cards, d.created);
        assert_eq!(undo.removed_arrows.len(), 3);
        let redo = b.redo().unwrap();
        assert_eq!(redo.order, d.order);
        assert_eq!(redo.cards, d.cards);
        assert_eq!(redo.arrows, d.arrows);
        assert_eq!(b.doc, full);
    }

    #[test]
    fn merged_inserts_deletes_and_reordering_restore_both_orders() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "A");
        let c = add(&mut b, 400.0, 0.0, "C");
        b.apply(Op::Connect { from: a.clone(), to: c.clone(), label: None }, None).unwrap();
        let initial = b.doc.clone();
        let group = Some("operaciones".to_owned());
        b.apply(Op::AddConnected { from: a.clone(), text: "B".into() }, group.clone()).unwrap();
        b.apply(Op::ToFront { ids: vec![a.clone()] }, group.clone()).unwrap();
        b.apply(Op::Delete { ids: vec![c] }, group.clone()).unwrap();
        b.apply(Op::AddConnected { from: a, text: "D".into() }, group).unwrap();
        let full = b.doc.clone();
        assert_eq!(b.undo().unwrap().order, Some(keys(&initial.nodes)));
        assert_eq!(b.doc, initial);
        assert_eq!(b.redo().unwrap().order, Some(keys(&full.nodes)));
        assert_eq!(b.doc, full);
    }

    #[test]
    fn grouped_drag_and_insertion_update_only_the_affected_items() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "A");
        let c = add(&mut b, 400.0, 0.0, "C");
        add(&mut b, 800.0, 0.0, "Otra");
        let initial = b.doc.clone();
        let group = Some("grupo".to_owned());
        for _ in 0..3 {
            let op = Op::Move { ids: vec![c.clone(), a.clone()], dx: 5.0, dy: 2.0 };
            let delta = b.apply(op, group.clone()).unwrap();
            assert_eq!(delta.cards.len(), 2);
            assert!(delta.order.is_none());
        }
        let d = b.apply(Op::AddConnected { from: c, text: "D".into() }, group.clone()).unwrap();
        let edge = d.arrows[0].id.clone();
        b.apply(Op::Reverse { id: edge.clone() }, group.clone()).unwrap();
        b.apply(Op::SetLabel { id: edge, label: Some("flecha".into()) }, group).unwrap();
        let full = b.doc.clone();
        assert!(b.undo.last().unwrap().node_order.is_none());
        assert_eq!(b.undo().unwrap().removed_cards, d.created);
        assert_eq!(b.doc, initial);
        assert_eq!(b.redo().unwrap().arrows, b.arrows());
        assert_eq!(b.doc, full);
    }

    #[test]
    fn unchanged_edits_do_not_dirty_the_board_or_clear_redo() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "A");
        add(&mut b, 400.0, 0.0, "B");
        b.undo();
        b.dirty = false;
        let d = b.apply(Op::SetText { id: a.clone(), text: "A".into() }, None).unwrap();
        assert_eq!(d, BoardDelta::default());
        assert_eq!(b.apply(Op::ToFront { ids: vec![a] }, None).unwrap(), BoardDelta::default());
        assert!(!b.dirty);
        assert!(b.can_redo());
    }

    #[test]
    fn batch_heights_send_only_net_changes_and_recompute_arrow_sides() {
        let mut b = Board::new(CanvasDoc::default());
        let a = add(&mut b, 0.0, 0.0, "A");
        let c = add(&mut b, 280.0, 500.0, "C");
        b.apply(Op::Connect { from: a.clone(), to: c.clone(), label: None }, None).unwrap();
        assert_eq!(b.arrows()[0].from_side, Side::Bottom);
        let d = b.fit_heights(&[
            HeightFit { id: c.clone(), height: 120.0 },
            HeightFit { id: a.clone(), height: 550.0 },
            HeightFit { id: "ausente".into(), height: 40.0 },
            HeightFit { id: c, height: 40.0 },
        ]);
        assert_eq!(d.cards.len(), 1);
        assert_eq!(d.cards[0].id, a);
        assert_eq!(d.arrows, b.arrows());
        assert_eq!(d.arrows[0].from_side, Side::Right);
        assert_eq!(b.fit_heights(&[]), BoardDelta::default());
    }

    #[test]
    fn sparse_deletes_and_reordering_restore_non_adjacent_cards_and_edges() {
        let mut b = Board::new(CanvasDoc::default());
        let ids = b.apply(Op::PasteList {
            text: "A\n\tB\n\tC\n\tD\nE\n\tF\n\tG".into(), x: 0., y: 0.,
        }, None).unwrap().created;
        let before = b.doc.clone();
        let group = Some("sparse".to_owned());
        let chosen = |i: usize, j: usize| vec![ids[i].clone(), ids[j].clone()];
        b.apply(Op::Delete { ids: chosen(1, 5) }, group.clone()).unwrap();
        let patch = b.undo.last().unwrap();
        assert_eq!(patch.node_order.as_ref().unwrap().0.len(), 2);
        assert_eq!(patch.edge_order.as_ref().unwrap().0.len(), 2);
        b.apply(Op::ToFront { ids: chosen(0, 3) }, group.clone()).unwrap();
        b.apply(Op::Delete { ids: chosen(2, 3) }, group.clone()).unwrap();
        b.apply(Op::Move { ids: chosen(0, 6), dx: 30., dy: 50. }, group).unwrap();
        let after = b.doc.clone();
        for _ in 0..3 {
            let delta = b.undo().unwrap();
            assert_eq!(delta.arrow_order, Some(keys(&before.edges)));
            assert_eq!(b.doc, before);
            b.redo().unwrap();
            assert_eq!(b.doc, after);
        }
    }

    #[test]
    fn full_history_round_trips_mixed_edits_and_selections() {
        let mut b = Board::new(CanvasDoc::default());
        b.apply(Op::PasteList { text: "A\n\tB\n\tC\n".repeat(10), x: 0., y: 0. }, None).unwrap();
        let mut snapshots = vec![b.doc.clone()];
        let mut rng = fastrand::Rng::with_seed(91);
        for step in 0..MAX_UNDO {
            let group = Some(format!("paso {step}"));
            let pick = |b: &Board, rng: &mut fastrand::Rng| {
                b.doc.nodes[rng.usize(0..b.doc.nodes.len())].id.clone()
            };
            let id = pick(&b, &mut rng);
            b.apply(Op::SetText { id, text: format!("Texto {step}") }, group.clone()).unwrap();
            for _ in 0..3 {
                let id = pick(&b, &mut rng);
                let ids = vec![id.clone(), pick(&b, &mut rng)];
                let op = match rng.usize(0..6) {
                    0 => Op::ToFront { ids },
                    1 if b.doc.nodes.len() > 5 => Op::Delete { ids: vec![id] },
                    2 => Op::AddConnected { from: id, text: "Idea".into() },
                    3 => Op::Arrange { ids },
                    _ => Op::Move { ids, dx: 30., dy: -10. },
                };
                b.apply(op, group.clone()).unwrap();
            }
            snapshots.push(b.doc.clone());
        }
        assert_eq!(b.history_len(), MAX_UNDO);
        for expected in snapshots.iter().rev().skip(1) {
            b.undo().unwrap();
            assert_eq!(&b.doc, expected);
        }
        assert!(!b.can_undo());
        for expected in snapshots.iter().skip(1) {
            b.redo().unwrap();
            assert_eq!(&b.doc, expected);
        }
        assert!(!b.can_redo());
    }

    #[test]
    fn grouped_movement_stores_coordinates_and_keeps_metadata() {
        let mut b = Board::new(CanvasDoc::default());
        let id = add(&mut b, 0., 0., &"á".repeat(100_000));
        b.doc_mut().nodes[0].extra.insert("custom".into(), serde_json::json!(["ext"]));
        let other = add(&mut b, 400., 0., "Otra");
        let before = b.doc.clone();
        let group = Some("drag".to_owned());
        for ids in [vec![id.clone()], vec![other.clone(), id.clone()]] {
            b.apply(Op::Move { ids, dx: 10., dy: 20. }, group.clone()).unwrap();
        }
        let patch = b.undo.last().unwrap();
        assert!(patch.nodes.is_empty() && patch.moves.len() == 2 && patch.bytes < 1024);
        let moved = b.doc.clone();
        b.apply(Op::Delete { ids: vec![id] }, None).unwrap();
        b.undo().unwrap();
        assert_eq!(b.doc, moved);
        b.undo().unwrap();
        assert_eq!(b.doc, before);
        b.redo().unwrap();
        assert_eq!(b.doc, moved);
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
