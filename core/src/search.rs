//! Búsqueda en todos los tableros, sin acentos ni mayúsculas:
//! «accion» encuentra «Acción» y «nino» encuentra «Niño».

use std::collections::HashMap;

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

use crate::canvas::CanvasDoc;
use crate::store::{FileStamp, Store};

/// Un resultado. `match_start` y `match_len` están en unidades UTF-16
/// dentro de `snippet`, listas para resaltar en Swift/AppKit.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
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
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfd() {
        if !is_combining_mark(c) {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// Como [`fold`], pero recuerda de qué carácter original sale cada uno.
fn fold_with_map(s: &str) -> (Vec<char>, Vec<usize>) {
    let mut out = Vec::with_capacity(s.len());
    let mut map = Vec::with_capacity(s.len());
    for (i, c) in s.chars().enumerate() {
        for d in std::iter::once(c).nfd() {
            if is_combining_mark(d) {
                continue;
            }
            for l in d.to_lowercase() {
                out.push(l);
                map.push(i);
            }
        }
    }
    (out, map)
}

/// Fragmento alrededor de la primera aparición de `term` (ya plegado).
pub fn snippet(original: &str, term: &str) -> (String, u32, u32) {
    let (folded, map) = fold_with_map(original);
    let needle: Vec<char> = term.chars().collect();
    let chars: Vec<char> = original.chars().collect();
    let found = if needle.is_empty() || needle.len() > folded.len() {
        None
    } else {
        folded.windows(needle.len()).position(|w| w == needle.as_slice())
    };
    let (start, end) = match found {
        Some(p) => (map[p], map[p + needle.len() - 1] + 1),
        None => (0, 0),
    };

    const BEFORE: usize = 30;
    const AFTER: usize = 90;
    let from = start.saturating_sub(BEFORE);
    let to = (end + AFTER).min(chars.len());
    let flat = |cs: &[char]| -> String {
        cs.iter()
            .map(|&c| if c == '\n' || c == '\t' { ' ' } else { c })
            .collect()
    };

    let mut out = String::new();
    if from > 0 {
        out.push('…');
    }
    out.push_str(&flat(&chars[from..start]));
    let match_start = out.encode_utf16().count() as u32;
    let matched = flat(&chars[start..end]);
    let match_len = matched.encode_utf16().count() as u32;
    out.push_str(&matched);
    out.push_str(&flat(&chars[end..to]));
    if to < chars.len() {
        out.push('…');
    }
    (out, match_start, match_len)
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
        live: &HashMap<String, &CanvasDoc>,
        query: &str,
        limit: usize,
    ) -> Vec<SearchHit> {
        let terms: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
        if terms.is_empty() {
            return Vec::new();
        }
        let Ok(files) = store.list() else {
            return Vec::new();
        };
        let matches = |folded: &str| terms.iter().all(|t| folded.contains(t.as_str()));

        let mut title_hits = Vec::new();
        let mut card_hits = Vec::new();
        for file in &files {
            if matches(&fold(&file.title)) {
                let (snip, start, len) = snippet(&file.title, &terms[0]);
                title_hits.push(SearchHit {
                    board: file.id.clone(),
                    board_title: file.title.clone(),
                    card: None,
                    snippet: snip,
                    match_start: start,
                    match_len: len,
                });
            }

            let mut push = |card_id: &str, text: &str| {
                let (snip, start, len) = snippet(text, &terms[0]);
                card_hits.push(SearchHit {
                    board: file.id.clone(),
                    board_title: file.title.clone(),
                    card: Some(card_id.to_string()),
                    snippet: snip,
                    match_start: start,
                    match_len: len,
                });
            };

            if let Some(doc) = live.get(&file.id) {
                for node in &doc.nodes {
                    let text = node.display_text();
                    if !text.is_empty() && matches(&fold(&text)) {
                        push(&node.id, &text);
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
                            .iter()
                            .map(|n| {
                                let text = n.display_text();
                                let folded = fold(&text);
                                (n.id.clone(), text, folded)
                            })
                            .filter(|(_, text, _)| !text.is_empty())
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
                    if matches(folded) {
                        push(id, text);
                    }
                }
            }
        }

        title_hits.extend(card_hits);
        title_hits.truncate(limit);
        title_hits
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
        let (snip, start, len) = snippet(text, "accion");
        let utf16: Vec<u16> = snip.encode_utf16().collect();
        let highlighted =
            String::from_utf16(&utf16[start as usize..(start + len) as usize]).unwrap();
        assert_eq!(highlighted, "Acción");
        assert!(!snip.contains('\n'));
    }

    #[test]
    fn snippet_trims_long_text() {
        let text = format!("{}objetivo{}", "a".repeat(200), "b".repeat(200));
        let (snip, start, len) = snippet(&text, "objetivo");
        assert!(snip.starts_with('…') && snip.ends_with('…'));
        assert_eq!(len, 8);
        assert!(start > 0);
    }
}
