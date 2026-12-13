//! «Pegar lista»: convierte texto con viñetas en tarjetas conectadas.
//!
//! Cada línea es una idea. La sangría (tabs o espacios) dice quién cuelga de
//! quién, y eso se vuelve una flecha del padre al hijo. Una lista sin
//! sangría queda como una columna de tarjetas sueltas.

#[derive(Debug, Clone, PartialEq)]
pub struct ListItem {
    pub text: String,
    pub depth: usize,
    pub parent: Option<usize>,
}

const BULLETS: &[char] = &[
    '-', '*', '+', '•', '◦', '▪', '▫', '‣', '–', '—', '·', '○', '●', '■', '➤', '►',
];

pub fn parse_list(input: &str) -> Vec<ListItem> {
    let normalized = input
        .replace("\r\n", "\n")
        .replace(['\r', '\u{2028}', '\u{2029}'], "\n");

    // (tabs, espacios, texto)
    let mut raw: Vec<(usize, usize, String)> = Vec::new();
    for line in normalized.split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        let mut tabs = 0;
        let mut spaces = 0;
        for c in line.chars() {
            match c {
                '\t' => tabs += 1,
                ' ' | '\u{a0}' => spaces += 1,
                _ => break,
            }
        }
        let text = strip_marker(line);
        if text.is_empty() {
            continue;
        }
        raw.push((tabs, spaces, text));
    }
    if raw.is_empty() {
        return Vec::new();
    }

    // Cuántos espacios equivalen a un nivel (2 o 4 normalmente).
    let unit = raw
        .iter()
        .map(|r| r.1)
        .filter(|&s| s > 1)
        .min()
        .unwrap_or(2)
        .max(2);
    let levels: Vec<usize> = raw.iter().map(|r| r.0 + r.1 / unit).collect();
    let min_level = levels.iter().copied().min().unwrap_or(0);

    let mut items: Vec<ListItem> = Vec::with_capacity(raw.len());
    let mut stack: Vec<usize> = Vec::new();
    let mut prev_depth = 0usize;
    for (i, (_, _, text)) in raw.into_iter().enumerate() {
        let mut depth = levels[i] - min_level;
        if i == 0 {
            depth = 0;
        } else if depth > prev_depth + 1 {
            depth = prev_depth + 1;
        }
        stack.truncate(depth);
        let parent = if depth > 0 { stack.last().copied() } else { None };
        stack.push(i);
        items.push(ListItem { text, depth, parent });
        prev_depth = depth;
    }
    items
}

/// Posiciones relativas para las tarjetas de una lista pegada.
///
/// El primer hijo queda a la derecha de su padre, en la misma fila; los
/// demás van en filas nuevas. Así se respeta el orden de la lista.
pub fn tree_positions(items: &[ListItem], heights: &[f64], width: f64, gap_x: f64, gap_y: f64) -> Vec<(f64, f64)> {
    let n = items.len();
    let mut pos = vec![(0.0, 0.0); n];
    let mut has_child = vec![false; n];
    let mut bottom = 0.0f64;
    for i in 0..n {
        let x = items[i].depth as f64 * (width + gap_x);
        let y = match items[i].parent {
            Some(p) if !has_child[p] => pos[p].1,
            _ if i == 0 => 0.0,
            _ => bottom + gap_y,
        };
        if let Some(p) = items[i].parent {
            has_child[p] = true;
        }
        pos[i] = (x, y);
        bottom = bottom.max(y + heights[i]);
    }
    pos
}

/// Quita viñetas y números; las casillas se guardan como `- [ ]` / `- [x]`.
fn strip_marker(line: &str) -> String {
    let s = line.trim();

    const BOXES: &[(&str, bool)] = &[
        ("- [ ]", false),
        ("- [x]", true),
        ("- [X]", true),
        ("* [ ]", false),
        ("* [x]", true),
        ("* [X]", true),
        ("[ ]", false),
        ("[x]", true),
        ("[X]", true),
    ];
    for &(prefix, checked) in BOXES {
        if let Some(rest) = s.strip_prefix(prefix) {
            return checkbox(rest, checked);
        }
    }
    const BOX_SYMBOLS: &[(char, bool)] = &[
        ('☐', false),
        ('□', false),
        ('☑', true),
        ('☒', true),
        ('✅', true),
        ('✓', true),
        ('✔', true),
    ];
    for &(symbol, checked) in BOX_SYMBOLS {
        if let Some(rest) = s.strip_prefix(symbol) {
            if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                return checkbox(rest, checked);
            }
        }
    }

    let mut chars = s.chars();
    if let Some(first) = chars.next() {
        let rest = chars.as_str();
        if BULLETS.contains(&first) && rest.starts_with(char::is_whitespace) {
            // Puede venir una casilla detrás de la viñeta: «- ☐ Algo».
            return strip_marker(rest);
        }
    }

    let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
    if (1..=3).contains(&digits) {
        let rest = &s[digits..];
        if let Some(r) = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')')) {
            if r.starts_with(char::is_whitespace) {
                return r.trim().to_string();
            }
        }
    }
    s.to_string()
}

fn checkbox(rest: &str, checked: bool) -> String {
    let text = rest.trim();
    if text.is_empty() {
        return String::new();
    }
    format!("- [{}] {}", if checked { "x" } else { " " }, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(items: &[ListItem]) -> Vec<&str> {
        items.iter().map(|i| i.text.as_str()).collect()
    }

    #[test]
    fn flat_list_has_no_parents() {
        let items = parse_list("Comprar pan\n\n- Llamar a Ana\n* Ideas del proyecto\n1. Primero\n2) Segundo");
        assert_eq!(
            texts(&items),
            ["Comprar pan", "Llamar a Ana", "Ideas del proyecto", "Primero", "Segundo"]
        );
        assert!(items.iter().all(|i| i.parent.is_none()));
    }

    #[test]
    fn apple_notes_bullets_and_tabs_make_a_tree() {
        let text = "• App de notas\n\t◦ Núcleo en Rust\n\t\t▪ JSON Canvas\n\t◦ Interfaz nativa\n• Otra idea";
        let items = parse_list(text);
        assert_eq!(
            texts(&items),
            ["App de notas", "Núcleo en Rust", "JSON Canvas", "Interfaz nativa", "Otra idea"]
        );
        let parents: Vec<Option<usize>> = items.iter().map(|i| i.parent).collect();
        assert_eq!(parents, [None, Some(0), Some(1), Some(0), None]);
    }

    #[test]
    fn markdown_spaces_and_checkboxes() {
        let text = "- Viaje\n    - [ ] Pasaporte\n    - [x] Vuelos\n        - Ventanilla\n- ☐ Revisar\n- [ ]\n";
        let items = parse_list(text);
        assert_eq!(
            texts(&items),
            ["Viaje", "- [ ] Pasaporte", "- [x] Vuelos", "Ventanilla", "- [ ] Revisar"]
        );
        let parents: Vec<Option<usize>> = items.iter().map(|i| i.parent).collect();
        assert_eq!(parents, [None, Some(0), Some(0), Some(2), None]);
    }

    #[test]
    fn checkbox_symbol_without_bullet() {
        let items = parse_list("☐ Pan\n☑ Leche\n-5 grados no es viñeta");
        assert_eq!(texts(&items), ["- [ ] Pan", "- [x] Leche", "-5 grados no es viñeta"]);
    }

    #[test]
    fn depth_jumps_are_clamped() {
        let items = parse_list("A\n\t\t\tB\n\tC");
        let depths: Vec<usize> = items.iter().map(|i| i.depth).collect();
        assert_eq!(depths, [0, 1, 1]);
        assert_eq!(items[1].parent, Some(0));
        assert_eq!(items[2].parent, Some(0));
    }

    #[test]
    fn positions_keep_order_and_never_overlap() {
        let items = parse_list("A\n\tA1\n\t\tA1a\n\tA2\nB\n\tB1");
        let heights = vec![60.0; items.len()];
        let pos = tree_positions(&items, &heights, 260.0, 80.0, 16.0);
        // A, A1 y A1a comparten fila; A2 va debajo; B más abajo.
        assert_eq!(pos[0].1, pos[1].1);
        assert_eq!(pos[1].1, pos[2].1);
        assert!(pos[3].1 > pos[1].1);
        assert!(pos[4].1 > pos[3].1);
        assert_eq!(pos[5].1, pos[4].1);
        assert_eq!(pos[1].0, 340.0);
        assert_eq!(pos[2].0, 680.0);
    }
}
