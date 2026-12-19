//! «Ordenar»: acomoda las tarjetas por capas siguiendo las flechas.
//!
//! Cada grupo de tarjetas conectadas se ordena de izquierda a derecha
//! (las flechas apuntan hacia la derecha), uno debajo de otro. Las tarjetas
//! sueltas van en una cuadrícula al final. Nunca hay solapes y la esquina
//! superior izquierda del conjunto se queda donde estaba.

use std::collections::{BTreeMap, HashSet, VecDeque};

/// Separación horizontal entre capas.
pub const H_GAP: f64 = 80.0;
/// Separación vertical entre tarjetas de una misma capa.
pub const V_GAP: f64 = 24.0;
/// Separación entre grupos conectados distintos.
const COMPONENT_GAP: f64 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LNode {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Devuelve la nueva posición (esquina superior izquierda) de cada nodo.
pub fn layered(nodes: &[LNode], edges: &[(usize, usize)]) -> Vec<(f64, f64)> {
    let n = nodes.len();
    if n == 0 {
        return Vec::new();
    }

    // Aristas válidas, sin bucles ni duplicados.
    let mut seen = HashSet::new();
    let edges: Vec<(usize, usize)> = edges
        .iter()
        .copied()
        .filter(|&(a, b)| a != b && a < n && b < n && seen.insert((a, b)))
        .collect();

    // Grupos conectados (ignorando la dirección).
    let mut uf = UnionFind::new(n);
    for &(a, b) in &edges {
        uf.union(a, b);
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        groups.entry(uf.find(i)).or_default().push(i);
    }
    let by_position = |a: &usize, b: &usize| {
        let (na, nb) = (&nodes[*a], &nodes[*b]);
        na.y.total_cmp(&nb.y).then(na.x.total_cmp(&nb.x))
    };
    let mut connected: Vec<Vec<usize>> = Vec::new();
    let mut singles: Vec<usize> = Vec::new();
    for mut g in groups.into_values() {
        if g.len() > 1 {
            g.sort_by(by_position);
            connected.push(g);
        } else {
            singles.push(g[0]);
        }
    }
    connected.sort_by(|a, b| by_position(&a[0], &b[0]));
    singles.sort_by(by_position);

    let origin_x = nodes.iter().map(|n| n.x).fold(f64::INFINITY, f64::min);
    let origin_y = nodes.iter().map(|n| n.y).fold(f64::INFINITY, f64::min);

    // Cada grupo solo necesita sus propias flechas. Mantén el orden de entrada.
    let mut by_component = vec![Vec::new(); n];
    for (a, b) in edges {
        by_component[uf.find(a)].push((a, b));
    }
    let mut out = vec![(0.0, 0.0); n];
    let mut cursor_y = origin_y;
    for group in &connected {
        let local = layout_component(group, nodes, &by_component[uf.find(group[0])]);
        let mut bottom: f64 = 0.0;
        for (k, &g) in group.iter().enumerate() {
            let (x, y) = local[k];
            out[g] = (origin_x + x, cursor_y + y);
            bottom = bottom.max(y + nodes[g].h);
        }
        cursor_y += bottom + COMPONENT_GAP;
    }

    if !singles.is_empty() {
        let cols = ((singles.len() as f64).sqrt().ceil() as usize).max(1);
        let col_w = singles.iter().map(|&i| nodes[i].w).fold(0.0, f64::max) + V_GAP;
        for row in singles.chunks(cols) {
            let row_h = row.iter().map(|&i| nodes[i].h).fold(0.0, f64::max);
            for (c, &i) in row.iter().enumerate() {
                out[i] = (origin_x + c as f64 * col_w, cursor_y);
            }
            cursor_y += row_h + V_GAP;
        }
    }
    out
}

/// Ordena un grupo conectado. Devuelve posiciones relativas a (0, 0).
fn layout_component(group: &[usize], nodes: &[LNode], edges: &[(usize, usize)]) -> Vec<(f64, f64)> {
    let m = group.len();
    let local: std::collections::HashMap<usize, usize> =
        group.iter().enumerate().map(|(k, &g)| (g, k)).collect();
    let w = |v: usize| nodes[group[v]].w;
    let h = |v: usize| nodes[group[v]].h;

    let mut out_adj = vec![Vec::new(); m];
    let mut indeg0 = vec![0usize; m];
    for &(a, b) in edges {
        if let (Some(&la), Some(&lb)) = (local.get(&a), local.get(&b)) {
            out_adj[la].push(lb);
            indeg0[lb] += 1;
        }
    }

    // 1. Romper ciclos: DFS que invierte las aristas que vuelven atrás.
    //    Se empieza por las tarjetas que no reciben flechas.
    let mut roots: Vec<usize> = (0..m).collect();
    roots.sort_by_key(|&v| (indeg0[v] > 0, v));
    let mut state = vec![0u8; m]; // 0 sin visitar, 1 en la pila, 2 terminado
    let mut dag: Vec<(usize, usize)> = Vec::new();
    for &r in &roots {
        if state[r] != 0 {
            continue;
        }
        state[r] = 1;
        let mut stack: Vec<(usize, usize)> = vec![(r, 0)];
        while let Some(&(u, i)) = stack.last() {
            if i < out_adj[u].len() {
                stack.last_mut().expect("pila no vacía").1 += 1;
                let v = out_adj[u][i];
                match state[v] {
                    0 => {
                        dag.push((u, v));
                        state[v] = 1;
                        stack.push((v, 0));
                    }
                    1 => dag.push((v, u)),
                    _ => dag.push((u, v)),
                }
            } else {
                state[u] = 2;
                stack.pop();
            }
        }
    }
    let mut uniq = HashSet::new();
    dag.retain(|e| e.0 != e.1 && uniq.insert(*e));

    let mut succ = vec![Vec::new(); m];
    let mut pred = vec![Vec::new(); m];
    let mut indeg = vec![0usize; m];
    for &(a, b) in &dag {
        succ[a].push(b);
        pred[b].push(a);
        indeg[b] += 1;
    }

    // 2. Capas por camino más largo (orden topológico de Kahn).
    let mut layer = vec![0usize; m];
    let mut queue: VecDeque<usize> = (0..m).filter(|&v| indeg[v] == 0).collect();
    let mut remaining = indeg.clone();
    while let Some(u) = queue.pop_front() {
        for &v in &succ[u] {
            layer[v] = layer[v].max(layer[u] + 1);
            remaining[v] -= 1;
            if remaining[v] == 0 {
                queue.push_back(v);
            }
        }
    }
    // Las fuentes se acercan a sus hijos para acortar flechas largas.
    for v in 0..m {
        if pred[v].is_empty() && !succ[v].is_empty() {
            let min_child = succ[v].iter().map(|&s| layer[s]).min().unwrap_or(1);
            layer[v] = min_child.saturating_sub(1);
        }
    }

    let num_layers = layer.iter().copied().max().unwrap_or(0) + 1;
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); num_layers];
    for v in 0..m {
        layers[layer[v]].push(v); // `group` ya viene ordenado por posición
    }

    // 3. Orden dentro de cada capa: baricentro, varias pasadas.
    let mut pos = vec![0.0f64; m];
    for l in &layers {
        for (i, &v) in l.iter().enumerate() {
            pos[v] = i as f64;
        }
    }
    for _ in 0..4 {
        for l in layers.iter_mut().skip(1) {
            sort_by_barycenter(l, &pred, &mut pos);
        }
        for l in layers.iter_mut().rev().skip(1) {
            sort_by_barycenter(l, &succ, &mut pos);
        }
    }

    // 4. Coordenadas: columnas por capa, cada tarjeta cerca de sus padres.
    let mut layer_x = vec![0.0; num_layers];
    let mut acc = 0.0;
    for l in 0..num_layers {
        layer_x[l] = acc;
        acc += layers[l].iter().map(|&v| w(v)).fold(0.0, f64::max) + H_GAP;
    }
    let mut ys = vec![0.0f64; m];
    for layer in &layers {
        let mut cursor = 0.0f64;
        for &v in layer {
            let desired = if pred[v].is_empty() {
                cursor
            } else {
                let sum: f64 = pred[v].iter().map(|&p| ys[p] + h(p) / 2.0).sum();
                sum / pred[v].len() as f64 - h(v) / 2.0
            };
            let y = desired.max(cursor);
            ys[v] = y;
            cursor = y + h(v) + V_GAP;
        }
    }
    // Pasada inversa: centra a cada padre frente a sus hijos si hay espacio.
    for l in (0..num_layers.saturating_sub(1)).rev() {
        let mut cursor = f64::NEG_INFINITY;
        let count = layers[l].len();
        for i in 0..count {
            let v = layers[l][i];
            let next_top = if i + 1 < count {
                ys[layers[l][i + 1]] - V_GAP - h(v)
            } else {
                f64::INFINITY
            };
            if !succ[v].is_empty() {
                let sum: f64 = succ[v].iter().map(|&s| ys[s] + h(s) / 2.0).sum();
                let desired = sum / succ[v].len() as f64 - h(v) / 2.0;
                // Entre la tarjeta de arriba y la de abajo, sin solaparse.
                ys[v] = desired.min(next_top.max(cursor)).max(cursor);
            }
            cursor = ys[v] + h(v) + V_GAP;
        }
    }

    let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
    (0..m).map(|v| (layer_x[layer[v]], ys[v] - min_y)).collect()
}

fn sort_by_barycenter(layer: &mut [usize], neighbours: &[Vec<usize>], pos: &mut [f64]) {
    if layer.len() < 2 {
        return;
    }
    let key = |v: usize| -> f64 {
        let ns = &neighbours[v];
        if ns.is_empty() {
            pos[v]
        } else {
            ns.iter().map(|&u| pos[u]).sum::<f64>() / ns.len() as f64
        }
    };
    let mut keyed: Vec<(f64, usize)> = layer.iter().map(|&v| (key(v), v)).collect();
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Solo esta capa ha cambiado de orden.
    for (i, (slot, (_, v))) in layer.iter_mut().zip(keyed).enumerate() {
        *slot = v;
        pos[v] = i as f64;
    }
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> UnionFind {
        UnionFind { parent: (0..n).collect() }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

    fn card(x: f64, y: f64) -> LNode {
        LNode { x, y, w: 260.0, h: 60.0 }
    }

    fn assert_no_overlaps(nodes: &[LNode], pos: &[(f64, f64)]) {
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                let a = Rect::new(pos[i].0, pos[i].1, nodes[i].w, nodes[i].h);
                let b = Rect::new(pos[j].0, pos[j].1, nodes[j].w, nodes[j].h);
                assert!(!a.intersects(&b, 0.0), "se solapan {i} y {j}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn chain_goes_left_to_right() {
        let nodes = vec![card(500.0, 500.0), card(0.0, 0.0), card(900.0, -300.0)];
        let pos = layered(&nodes, &[(0, 1), (1, 2)]);
        assert!(pos[0].0 < pos[1].0 && pos[1].0 < pos[2].0);
        assert_no_overlaps(&nodes, &pos);
        // La esquina superior izquierda del conjunto no se mueve.
        let min_x = pos.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let min_y = pos.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        assert_eq!((min_x, min_y), (0.0, -300.0));
    }

    #[test]
    fn siblings_share_a_column() {
        let nodes = vec![card(0.0, 0.0), card(10.0, 10.0), card(20.0, 20.0), card(30.0, 30.0)];
        let pos = layered(&nodes, &[(0, 1), (0, 2), (0, 3)]);
        assert_eq!(pos[1].0, pos[2].0);
        assert_eq!(pos[2].0, pos[3].0);
        assert!(pos[0].0 < pos[1].0);
        assert_no_overlaps(&nodes, &pos);
        // El padre queda centrado frente a sus hijos.
        let parent_center = pos[0].1 + 30.0;
        let kids_center = (pos[1].1 + pos[3].1 + 60.0) / 2.0;
        assert!((parent_center - kids_center).abs() < 1.0);
    }

    #[test]
    fn cycles_terminate_without_overlaps() {
        let nodes = vec![card(0.0, 0.0), card(0.0, 0.0), card(0.0, 0.0)];
        let pos = layered(&nodes, &[(0, 1), (1, 2), (2, 0), (1, 1), (0, 1)]);
        assert_no_overlaps(&nodes, &pos);
    }

    #[test]
    fn loose_cards_form_a_grid_below() {
        let nodes = vec![card(0.0, 0.0), card(0.0, 0.0), card(5.0, 5.0), card(9.0, 9.0), card(1.0, 1.0)];
        let pos = layered(&nodes, &[(0, 1)]);
        assert_no_overlaps(&nodes, &pos);
        let connected_bottom = pos[0].1.max(pos[1].1) + 60.0;
        for p in &pos[2..] {
            assert!(p.1 >= connected_bottom);
        }
    }

    #[test]
    fn random_graphs_never_overlap() {
        let mut rng = fastrand::Rng::with_seed(7);
        for _ in 0..60 {
            let n = rng.usize(1..40);
            let nodes: Vec<LNode> = (0..n)
                .map(|_| LNode {
                    x: rng.f64() * 2000.0 - 1000.0,
                    y: rng.f64() * 2000.0 - 1000.0,
                    w: 80.0 + rng.f64() * 300.0,
                    h: 40.0 + rng.f64() * 200.0,
                })
                .collect();
            let edges: Vec<(usize, usize)> = (0..rng.usize(0..n * 2))
                .map(|_| (rng.usize(0..n), rng.usize(0..n)))
                .collect();
            let pos = layered(&nodes, &edges);
            assert_eq!(pos.len(), n);
            assert_no_overlaps(&nodes, &pos);
        }
    }
}
