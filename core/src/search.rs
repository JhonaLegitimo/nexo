//! Búsqueda en todos los tableros, sin acentos ni mayúsculas:
//! «accion» encuentra «Acción» y «nino» encuentra «Niño».

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use unicode_normalization::char::{decompose_canonical, is_combining_mark};

use crate::canvas::CanvasDoc;
use crate::store::{BoardFile, FileStamp, Store};

/// Un resultado. `match_start` y `match_len` están en unidades UTF-16
/// dentro de `snippet`, listas para resaltar en Swift/AppKit.
#[derive(Debug, Clone, PartialEq, uniffi::Record, serde::Serialize)]
pub struct SearchHit {
    pub board: String,
    pub board_title: String,
    /// `None` cuando coincide el título del tablero.
    pub card: Option<String>,
    pub snippet: String,
    pub match_start: u32,
    pub match_len: u32,
}

/// Minúsculas y sin marcas diacríticas.
fn fold_char(c: char, mut push: impl FnMut(char)) {
    if c.is_ascii() {
        push(c.to_ascii_lowercase());
        return;
    }
    decompose_canonical(c, |d| {
        if !is_combining_mark(d) {
            d.to_lowercase().for_each(&mut push);
        }
    });
}

fn fold(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        fold_char(c, |d| out.push(d));
    }
    out
}

/// Convierte el intervalo en bytes del texto plegado al original, sin
/// construir un mapa de toda la tarjeta para cada resultado.
fn original_range(text: &str, folded: Range<usize>) -> Range<usize> {
    let mut offset = 0;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if offset <= folded.start {
            start = i;
        }
        fold_char(c, |d| offset += d.len_utf8());
        if offset >= folded.end {
            return start..i + c.len_utf8();
        }
    }
    0..0
}

fn snippet(text: &str, folded: Range<usize>) -> (String, u32, u32) {
    const BEFORE: usize = 30;
    const AFTER: usize = 90;
    let Range { start, end } = original_range(text, folded);
    let from = text[..start].char_indices().rev().nth(BEFORE - 1).map_or(0, |(i, _)| i);
    let to = text[end..].char_indices().nth(AFTER).map_or(text.len(), |(i, _)| end + i);

    let mut out = String::with_capacity(to - from + 6);
    if from > 0 {
        out.push('…');
    }
    let match_start = text[from..start].encode_utf16().count() + usize::from(from > 0);
    let match_len = text[start..end].encode_utf16().count();
    out.extend(text[from..to].chars().map(|c| match c {
        '\n' | '\t' => ' ',
        _ => c,
    }));
    if to < text.len() {
        out.push('…');
    }
    (out, match_start as u32, match_len as u32)
}

struct CachedBoard {
    stamp: FileStamp,
    /// (id de la tarjeta, texto original, texto plegado)
    cards: Vec<(String, String, String)>,
}

/// Textos de los tableros que no están abiertos, para no releerlos cada vez.
#[derive(Default)]
pub struct SearchCache {
    boards: HashMap<String, CachedBoard>,
}

impl SearchCache {
    pub fn forget(&mut self, board: &str) {
        self.boards.remove(board);
    }

    pub fn search(
        &mut self,
        store: &Store,
        live: impl Fn(&str) -> Option<Arc<CanvasDoc>>,
        cancelled: impl Fn() -> bool,
        query: &str,
        limit: usize,
    ) -> Vec<SearchHit> {
        let query = fold(query);
        let terms: Vec<_> = query.split_whitespace().collect();
        if terms.is_empty() || limit == 0 {
            return Vec::new();
        }
        let Ok(files) = store.list() else {
            return Vec::new();
        };
        if !self.boards.is_empty() {
            let present: HashSet<_> = files.iter().map(|f| f.id.as_str()).collect();
            self.boards.retain(|id, _| present.contains(id.as_str()));
        }
        // Los títulos van primero, incluso si un tablero más reciente ya
        // aporta suficientes tarjetas para llenar la lista.
        let mut hits = Vec::new();
        let mut collect = |file: &BoardFile, card: Option<&str>, text: &str, folded: &str| {
            let Some(start) = folded.find(terms[0]) else { return false };
            if !terms[1..].iter().all(|&t| folded.contains(t)) {
                return false;
            }
            let (snippet, match_start, match_len) = snippet(text, start..start + terms[0].len());
            hits.push(SearchHit {
                board: file.id.clone(),
                board_title: file.title.clone(),
                card: card.map(str::to_owned),
                snippet,
                match_start,
                match_len,
            });
            hits.len() == limit
        };
        for file in &files {
            if cancelled() { return Vec::new(); }
            if collect(file, None, &file.title, &fold(&file.title)) {
                return hits;
            }
        }
        for file in &files {
            if cancelled() { return Vec::new(); }
            if let Some(doc) = live(&file.id) {
                self.forget(&file.id);
                for node in &doc.nodes {
                    if cancelled() { return Vec::new(); }
                    let text = node.display_text();
                    if !text.is_empty() && collect(file, Some(&node.id), text, &fold(text)) {
                        return hits;
                    }
                }
                continue;
            }

            let fresh = self
                .boards
                .get(&file.id)
                .is_some_and(|c| c.stamp == file.stamp);
            if !fresh {
                match store.read(&file.id) {
                    Ok((doc, stamp)) => {
                        let cards = doc
                            .nodes
                            .into_iter()
                            .filter(|n| !n.display_text().is_empty())
                            .map(|n| {
                                let text = n.display_text().to_owned();
                                let folded = fold(&text);
                                (n.id, text, folded)
                            })
                            .collect();
                        self.boards.insert(file.id.clone(), CachedBoard { stamp, cards });
                    }
                    Err(_) => {
                        self.boards.remove(&file.id);
                    }
                }
            }
            if let Some(cached) = self.boards.get(&file.id) {
                for (id, text, folded) in &cached.cards {
                    if cancelled() { return Vec::new(); }
                    if collect(file, Some(id), text, folded) {
                        return hits;
                    }
                }
            }
        }

        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_removes_accents_and_case() {
        assert_eq!(fold("Acción ÁRBOL Niño ¿Qué?"), "accion arbol nino ¿que?");
    }

    #[test]
    fn snippet_highlights_original_text() {
        let text = "Plan:\nrevisar la Acción principal mañana";
        let offset = fold(text).find("accion").unwrap();
        let (snip, start, len) = snippet(text, offset..offset + 6);
        let utf16: Vec<u16> = snip.encode_utf16().collect();
        let highlighted =
            String::from_utf16(&utf16[start as usize..(start + len) as usize]).unwrap();
        assert_eq!(highlighted, "Acción");
        assert!(!snip.contains('\n'));
    }

    #[test]
    fn snippet_maps_emoji_and_combining_accents_to_utf16() {
        let text = format!("{} 🗂️\tAccio\u{301}n y 📌", "ñ".repeat(60));
        let folded = fold(&text);
        for (term, expected) in [("accion", "Accio\u{301}n"), ("📌", "📌")] {
            let offset = folded.find(term).unwrap();
            let (snip, start, len) = snippet(&text, offset..offset + term.len());
            let utf16: Vec<_> = snip.encode_utf16().skip(start as usize).take(len as usize).collect();
            assert_eq!(String::from_utf16(&utf16).unwrap(), expected);
            assert!(snip.starts_with('…'));
        }
    }

    #[test]
    fn snippet_trims_long_text() {
        let text = format!("{}objetivo{}", "a".repeat(200), "b".repeat(200));
        let (snip, start, len) = snippet(&text, 200..208);
        assert!(snip.starts_with('…') && snip.ends_with('…'));
        assert_eq!(len, 8);
        assert!(start > 0);
    }
}
