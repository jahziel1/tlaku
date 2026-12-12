//! Trazado por línea central: el eje de cada trazo como trayectoria abierta (o un lazo cerrado).
//!
//! 1. Adelgazamiento de Zhang y Suen (1984, "A fast parallel algorithm for thinning digital
//!    patterns", CACM 27(3)): algoritmo publicado, implementado aquí desde su descripción. Una
//!    lista de trabajo evita recorrer toda la imagen en cada vuelta.
//! 2. Limpieza de escalones (píxeles en "L" que sobran) para que cada línea tenga ancho de 1 px.
//! 3. El esqueleto se recorre como un grafo: los nodos son extremos (un vecino) y cruces (tres o
//!    más; los píxeles de cruce contiguos forman un solo nodo en su centroide) y las aristas son
//!    las cadenas de píxeles entre ellos. Los lazos sin nodos salen como cerrados.
//!    Dos cruces pegados (un cruce de rectas en ángulo agudo deja dos) se funden en uno cuando los
//!    separa menos que unos cuantos anchos de trazo.
//! 4. Poda de ramitas: una arista que va de un extremo a un cruce y mide menos de `spur_px` se
//!    quita (lo más corta primero), y el cruce que queda con dos aristas las une.
//! 5. En cada cruce se unen las aristas que siguen derecho (giro menor a 30 grados): una «T» da
//!    dos trazos y una «X», dos.
//!
//! 6. Los extremos libres se alargan hasta donde el trazo conserva su ancho: el adelgazamiento los
//!    deja casi un píxel y medio antes del centro del remate.
//!
//! Todo en píxeles de la imagen (Y hacia abajo, centro del píxel en `+0.5`).

use crate::binarize::Bitmap;

/// Un trazo en píxeles: puntos y si es un lazo cerrado (el primer punto no se repite al final).
pub(crate) struct Stroke {
    pub points: Vec<(f64, f64)>,
    pub closed: bool,
}

/// Radio máximo del trazo (px) que se mide; más ancho no se alarga ni se funde.
const MAX_HALF_WIDTH: f64 = 40.0;
/// Giro máximo (grados) con el que dos aristas de un cruce cuentan como una sola línea recta.
const STRAIGHT_THROUGH_DEG: f64 = 30.0;
/// Dos cruces unidos por una arista más corta que esto por el radio del trazo se funden en uno.
const MERGE_JUNCTIONS_RADII: f64 = 6.0;
/// Distancia (px) del cruce a la que se mide la dirección de una arista.
const DIRECTION_PROBE_PX: f64 = 6.0;

/// Vecinos P2..P9 de Zhang-Suen, en sentido horario desde el norte, como desplazamientos
/// `(dx, dy)`.
const RING: [(isize, isize); 8] = [
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
];

/// Cuadrícula con un píxel de margen vacío alrededor, para vecinos sin comprobar bordes.
struct Grid {
    stride: usize,
    cells: Vec<u8>,
}

impl Grid {
    fn from_bitmap(bm: &Bitmap) -> Self {
        let stride = bm.w + 2;
        let h = bm.h + 2;
        let mut cells = vec![0u8; stride * h];
        for y in 0..bm.h {
            for x in 0..bm.w {
                cells[(y + 1) * stride + x + 1] = u8::from(bm.ink[y * bm.w + x]);
            }
        }
        Self { stride, cells }
    }

    fn offset(&self, d: (isize, isize)) -> isize {
        d.1 * self.stride as isize + d.0
    }

    /// Los ocho vecinos (P2..P9) del píxel interior `i`.
    fn ring(&self, i: usize) -> [u8; 8] {
        let mut out = [0u8; 8];
        for (k, d) in RING.iter().enumerate() {
            out[k] = self.cells[(i as isize + self.offset(*d)) as usize];
        }
        out
    }

    fn neighbor(&self, i: usize, k: usize) -> usize {
        (i as isize + self.offset(RING[k])) as usize
    }

    fn to_px(&self, i: usize) -> (f64, f64) {
        (
            (i % self.stride) as f64 - 1.0 + 0.5,
            (i / self.stride) as f64 - 1.0 + 0.5,
        )
    }
}

/// Transiciones 0 -> 1 al recorrer el anillo de vecinos (el número de cruces de Zhang-Suen).
fn transitions(p: &[u8; 8]) -> u32 {
    (0..8).filter(|&k| p[k] == 0 && p[(k + 1) % 8] == 1).count() as u32
}

/// ¿Se puede quitar el píxel en este paso (0 o 1) del algoritmo?
fn deletable(p: &[u8; 8], step: usize) -> bool {
    let b: u8 = p.iter().sum();
    if !(2..=6).contains(&b) || transitions(p) != 1 {
        return false;
    }
    // P2 = p[0], P4 = p[2], P6 = p[4], P8 = p[6].
    let (p2, p4, p6, p8) = (p[0], p[2], p[4], p[6]);
    if step == 0 {
        p2 * p4 * p6 == 0 && p4 * p6 * p8 == 0
    } else {
        p2 * p4 * p8 == 0 && p2 * p6 * p8 == 0
    }
}

/// Adelgaza en sitio hasta que ninguna vuelta quita nada.
fn thin(g: &mut Grid) {
    let len = g.cells.len();
    let mut in_work = vec![false; len];
    let mut touched = vec![0u32; len];
    let mut work: Vec<usize> = Vec::new();
    for (i, queued) in in_work.iter_mut().enumerate() {
        if g.cells[i] == 1 && g.ring(i).contains(&0) {
            work.push(i);
            *queued = true;
        }
    }
    let mut round = 0u32;
    while !work.is_empty() {
        round += 1;
        for step in 0..2 {
            let mut gone = Vec::new();
            for &i in &work {
                if g.cells[i] == 1 && deletable(&g.ring(i), step) {
                    gone.push(i);
                }
            }
            for &i in &gone {
                g.cells[i] = 0;
            }
            for &i in &gone {
                for k in 0..8 {
                    let n = g.neighbor(i, k);
                    if g.cells[n] == 1 {
                        touched[n] = round;
                        if !in_work[n] {
                            in_work[n] = true;
                            work.push(n);
                        }
                    }
                }
            }
        }
        work.retain(|&i| {
            let keep = g.cells[i] == 1 && touched[i] == round;
            if !keep {
                in_work[i] = false;
            }
            keep
        });
    }
}

/// Quita los píxeles de esquina que sobran en las escaleras: los que tienen justo dos vecinos en
/// cruz, perpendiculares, y se pueden quitar sin partir la línea.
fn remove_stair_corners(g: &mut Grid) {
    for i in 0..g.cells.len() {
        if g.cells[i] != 1 {
            continue;
        }
        let p = g.ring(i);
        // Cruz: N = p[0], E = p[2], S = p[4], W = p[6].
        let cross = [p[0], p[2], p[4], p[6]];
        let n4: u8 = cross.iter().sum();
        let perpendicular = (cross[0] + cross[2] == 1) && (cross[1] + cross[3] == 1);
        if n4 == 2 && perpendicular && transitions(&p) == 1 {
            g.cells[i] = 0;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Grafo del esqueleto.

struct Edge {
    a: usize,
    b: usize,
    /// De `a` a `b`, incluidas las posiciones de ambos nodos.
    pts: Vec<(f64, f64)>,
}

struct Graph {
    nodes: Vec<(f64, f64)>,
    edges: Vec<Option<Edge>>,
    adj: Vec<Vec<usize>>,
}

fn remove_one(v: &mut Vec<usize>, x: usize) {
    if let Some(pos) = v.iter().position(|&e| e == x) {
        v.swap_remove(pos);
    }
}

fn path_len(pts: &[(f64, f64)]) -> f64 {
    pts.windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum()
}

impl Graph {
    fn edge(&self, e: usize) -> &Edge {
        self.edges[e].as_ref().expect("arista viva")
    }

    fn degree(&self, n: usize) -> usize {
        self.adj[n].len()
    }

    /// Puntos de la arista `e` ordenados para que terminen en el nodo `side` (0 = `a`, 1 = `b`).
    fn toward(&self, e: usize, side: usize) -> Vec<(f64, f64)> {
        let edge = self.edge(e);
        let mut pts = edge.pts.clone();
        if side == 0 {
            pts.reverse();
        }
        pts
    }

    fn far_node(&self, e: usize, side: usize) -> usize {
        let edge = self.edge(e);
        if side == 1 { edge.a } else { edge.b }
    }

    /// Une las aristas `e1` (por su lado `s1`) y `e2` (lado `s2`), que se tocan en el nodo `at`,
    /// en una sola. Devuelve su id.
    fn join(&mut self, at: usize, e1: usize, s1: usize, e2: usize, s2: usize) -> usize {
        let mut pts = self.toward(e1, s1);
        let mut second = self.toward(e2, s2);
        second.reverse();
        pts.extend(second.into_iter().skip(1));
        let a = self.far_node(e1, s1);
        let b = self.far_node(e2, s2);
        self.edges[e1] = None;
        self.edges[e2] = None;
        remove_one(&mut self.adj[at], e1);
        remove_one(&mut self.adj[at], e2);
        remove_one(&mut self.adj[a], e1);
        remove_one(&mut self.adj[b], e2);
        let id = self.edges.len();
        self.edges.push(Some(Edge { a, b, pts }));
        self.adj[a].push(id);
        self.adj[b].push(id);
        id
    }

    /// Si el nodo tiene exactamente dos aristas distintas, las une.
    fn merge_if_pass_through(&mut self, n: usize) {
        if self.degree(n) != 2 {
            return;
        }
        let (e1, e2) = (self.adj[n][0], self.adj[n][1]);
        if e1 == e2 {
            return;
        }
        let side = |g: &Graph, e: usize| {
            let edge = g.edge(e);
            if edge.b == n { 1 } else { 0 }
        };
        // Una arista que es un lazo en este nodo (a == b == n) no se une con otra.
        if self.edge(e1).a == self.edge(e1).b || self.edge(e2).a == self.edge(e2).b {
            return;
        }
        let (s1, s2) = (side(self, e1), side(self, e2));
        self.join(n, e1, s1, e2, s2);
    }

    /// Funde los cruces que quedan pegados (arista entre dos cruces más corta que
    /// `MERGE_JUNCTIONS_RADII` radios del trazo), los más cercanos primero.
    fn merge_close_junctions(&mut self, bm: &Bitmap) {
        let mut radius: Vec<Option<f64>> = vec![None; self.nodes.len()];
        loop {
            let mut cands: Vec<(f64, usize)> = Vec::new();
            for id in 0..self.edges.len() {
                let Some(e) = &self.edges[id] else { continue };
                if e.a == e.b || self.degree(e.a) < 3 || self.degree(e.b) < 3 {
                    continue;
                }
                // Solo si esta es la única arista entre los dos (si no, se crearía un lazo).
                let twins = self.adj[e.a]
                    .iter()
                    .filter(|&&f| {
                        let g = self.edge(f);
                        (g.a == e.a && g.b == e.b) || (g.a == e.b && g.b == e.a)
                    })
                    .count();
                if twins != 1 {
                    continue;
                }
                let len = path_len(&e.pts);
                let (a, b) = (e.a, e.b);
                let r = [a, b]
                    .map(|n| {
                        *radius[n].get_or_insert_with(|| {
                            dist_to_background(bm, self.nodes[n], MAX_HALF_WIDTH)
                        })
                    })
                    .into_iter()
                    .fold(0.0, f64::max);
                if len < MERGE_JUNCTIONS_RADII * r {
                    cands.push((len, id));
                }
            }
            if cands.is_empty() {
                return;
            }
            cands.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut changed = false;
            for (_, id) in cands {
                let Some(e) = &self.edges[id] else { continue };
                let (a, b) = (e.a, e.b);
                if self.degree(a) < 3 || self.degree(b) < 3 {
                    continue;
                }
                // Los vecinos de un nodo ya tocado en esta vuelta se revisan en la siguiente.
                if radius[a].is_none() || radius[b].is_none() {
                    continue;
                }
                self.contract(id);
                radius[a] = None;
                changed = true;
            }
            if !changed {
                return;
            }
        }
    }

    /// Funde el nodo `b` de la arista `id` en su otro nodo `a`, en el punto medio.
    fn contract(&mut self, id: usize) {
        let (a, b) = {
            let e = self.edge(id);
            (e.a, e.b)
        };
        let mid = (
            (self.nodes[a].0 + self.nodes[b].0) / 2.0,
            (self.nodes[a].1 + self.nodes[b].1) / 2.0,
        );
        self.edges[id] = None;
        remove_one(&mut self.adj[a], id);
        remove_one(&mut self.adj[b], id);
        let moved = std::mem::take(&mut self.adj[b]);
        for &f in &moved {
            if let Some(edge) = &mut self.edges[f] {
                if edge.a == b {
                    edge.a = a;
                    edge.pts[0] = mid;
                }
                if edge.b == b {
                    edge.b = a;
                    let last = edge.pts.len() - 1;
                    edge.pts[last] = mid;
                }
            }
        }
        self.adj[a].extend(moved);
        for &f in &self.adj[a] {
            if let Some(edge) = &mut self.edges[f] {
                if edge.a == a {
                    edge.pts[0] = mid;
                }
                if edge.b == a {
                    let last = edge.pts.len() - 1;
                    edge.pts[last] = mid;
                }
            }
        }
        self.nodes[a] = mid;
    }

    /// Quita las ramitas (extremo a cruce) más cortas que `spur`, las más cortas primero.
    fn prune_spurs(&mut self, spur: f64) {
        if spur <= 0.0 {
            return;
        }
        loop {
            let mut spurs: Vec<(f64, usize)> = Vec::new();
            for (id, e) in self.edges.iter().enumerate() {
                let Some(e) = e else { continue };
                if e.a == e.b {
                    continue;
                }
                let (da, db) = (self.degree(e.a), self.degree(e.b));
                if (da == 1 && db >= 3) || (db == 1 && da >= 3) {
                    let len = path_len(&e.pts);
                    if len < spur {
                        spurs.push((len, id));
                    }
                }
            }
            if spurs.is_empty() {
                return;
            }
            spurs.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut removed = false;
            for (_, id) in spurs {
                let Some(e) = &self.edges[id] else { continue };
                let (a, b) = (e.a, e.b);
                let (da, db) = (self.degree(a), self.degree(b));
                let junction = if da == 1 && db >= 3 {
                    b
                } else if db == 1 && da >= 3 {
                    a
                } else {
                    continue;
                };
                self.edges[id] = None;
                remove_one(&mut self.adj[a], id);
                remove_one(&mut self.adj[b], id);
                removed = true;
                self.merge_if_pass_through(junction);
            }
            if !removed {
                return;
            }
        }
    }

    /// Dirección (vector unitario) con la que la arista `e` sale del nodo en su lado `side`.
    fn outgoing(&self, e: usize, side: usize) -> (f64, f64) {
        let mut pts = self.toward(e, side);
        pts.reverse(); // ahora empieza en el nodo
        let origin = pts[0];
        let mut target = *pts.last().expect("arista con puntos");
        for p in &pts[1..] {
            if (p.0 - origin.0).hypot(p.1 - origin.1) >= DIRECTION_PROBE_PX {
                target = *p;
                break;
            }
        }
        let (dx, dy) = (target.0 - origin.0, target.1 - origin.1);
        let n = dx.hypot(dy);
        if n < 1e-9 {
            (0.0, 0.0)
        } else {
            (dx / n, dy / n)
        }
    }

    /// En cada cruce con tres o más aristas, une las que siguen derecho.
    fn pair_straight(&mut self) {
        let limit = (180.0 - STRAIGHT_THROUGH_DEG).to_radians().cos();
        for n in 0..self.nodes.len() {
            if self.degree(n) < 3 {
                continue;
            }
            // Extremos de aristas (arista, lado) que llegan al nodo; los lazos no se unen.
            let mut ends: Vec<(usize, usize)> = Vec::new();
            for &e in &self.adj[n] {
                let edge = self.edge(e);
                if edge.a == edge.b {
                    continue;
                }
                ends.push((e, usize::from(edge.b == n)));
            }
            let dirs: Vec<(f64, f64)> = ends.iter().map(|&(e, s)| self.outgoing(e, s)).collect();
            let mut cands: Vec<(f64, usize, usize)> = Vec::new();
            for i in 0..ends.len() {
                for j in i + 1..ends.len() {
                    let dot = dirs[i].0 * dirs[j].0 + dirs[i].1 * dirs[j].1;
                    // Opuestas: el producto escalar es cercano a -1.
                    if dot <= limit {
                        cands.push((dot, i, j));
                    }
                }
            }
            cands.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut used = vec![false; ends.len()];
            let mut pairs = Vec::new();
            for (_, i, j) in cands {
                if !used[i] && !used[j] {
                    used[i] = true;
                    used[j] = true;
                    pairs.push((ends[i], ends[j]));
                }
            }
            for ((e1, s1), (e2, s2)) in pairs {
                self.join(n, e1, s1, e2, s2);
            }
        }
    }
}

/// Esqueleto del mapa de tinta como trazos en píxeles. `spur_px` poda ramitas cortas (0 = no).
pub(crate) fn trace_centerlines(bm: &Bitmap, spur_px: f64) -> Vec<Stroke> {
    let mut g = Grid::from_bitmap(bm);
    thin(&mut g);
    remove_stair_corners(&mut g);
    let (mut graph, seen) = build_graph(&g);
    let cycles = find_cycles(&g, &seen);
    graph.merge_close_junctions(bm);
    for n in 0..graph.nodes.len() {
        graph.merge_if_pass_through(n);
    }
    graph.prune_spurs(spur_px);
    graph.pair_straight();
    let mut strokes = Vec::new();
    for e in graph.edges.iter().flatten() {
        if e.pts.len() < 2 {
            continue;
        }
        let mut pts = e.pts.clone();
        if e.a != e.b {
            if graph.degree(e.a) == 1 {
                pts.reverse();
                extend_end(bm, &mut pts);
                pts.reverse();
            }
            if graph.degree(e.b) == 1 {
                extend_end(bm, &mut pts);
            }
        }
        if e.a == e.b && e.pts.len() >= 4 {
            pts.pop();
            strokes.push(Stroke {
                points: pts,
                closed: true,
            });
        } else {
            strokes.push(Stroke {
                points: pts,
                closed: false,
            });
        }
    }
    strokes.extend(cycles);
    strokes
}

/// Construye el grafo. Devuelve también los píxeles ya usados (nodos y cadenas), para
/// encontrar después los lazos sin nodos.
fn build_graph(g: &Grid) -> (Graph, Vec<bool>) {
    let len = g.cells.len();
    let degree = |i: usize| -> u8 { g.ring(i).iter().sum() };
    let deg: Vec<u8> = (0..len)
        .map(|i| if g.cells[i] == 1 { degree(i) } else { 0 })
        .collect();
    let is_node = |i: usize| g.cells[i] == 1 && (deg[i] == 1 || deg[i] >= 3);

    // Nodos: cada extremo solo, y cada grupo contiguo de píxeles de cruce.
    let mut node_of = vec![usize::MAX; len];
    let mut nodes: Vec<(f64, f64)> = Vec::new();
    for i in 0..len {
        if !is_node(i) || node_of[i] != usize::MAX {
            continue;
        }
        let id = nodes.len();
        node_of[i] = id;
        if deg[i] == 1 {
            nodes.push(g.to_px(i));
            continue;
        }
        let mut stack = vec![i];
        let (mut sx, mut sy, mut count) = (0.0, 0.0, 0.0);
        while let Some(c) = stack.pop() {
            let (x, y) = g.to_px(c);
            sx += x;
            sy += y;
            count += 1.0;
            for k in 0..8 {
                let n = g.neighbor(c, k);
                if is_node(n) && deg[n] >= 3 && node_of[n] == usize::MAX {
                    node_of[n] = id;
                    stack.push(n);
                }
            }
        }
        nodes.push((sx / count, sy / count));
    }

    let mut graph = Graph {
        adj: vec![Vec::new(); nodes.len()],
        nodes,
        edges: Vec::new(),
    };
    let mut visited = vec![false; len];
    let mut direct: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    for p in 0..len {
        if node_of[p] == usize::MAX {
            continue;
        }
        let from = node_of[p];
        for k in 0..8 {
            let q = g.neighbor(p, k);
            if g.cells[q] == 0 || node_of[q] == from {
                continue;
            }
            let mut pts = vec![graph.nodes[from]];
            let to = if node_of[q] != usize::MAX {
                // Dos nodos pegados.
                if !direct.insert((p.min(q), p.max(q))) {
                    continue;
                }
                node_of[q]
            } else {
                if visited[q] {
                    continue;
                }
                let (mut prev, mut cur) = (p, q);
                loop {
                    visited[cur] = true;
                    pts.push(g.to_px(cur));
                    let next = (0..8)
                        .map(|k| g.neighbor(cur, k))
                        .find(|&n| g.cells[n] == 1 && n != prev);
                    let Some(next) = next else {
                        // No debería pasar: una cadena sin salida.
                        break;
                    };
                    if node_of[next] != usize::MAX {
                        prev = next;
                        break;
                    }
                    if visited[next] {
                        break;
                    }
                    prev = cur;
                    cur = next;
                }
                if node_of[prev] == usize::MAX {
                    continue;
                }
                node_of[prev]
            };
            pts.push(graph.nodes[to]);
            if from == to && pts.len() < 5 {
                continue;
            }
            let id = graph.edges.len();
            graph.edges.push(Some(Edge {
                a: from,
                b: to,
                pts,
            }));
            graph.adj[from].push(id);
            graph.adj[to].push(id);
        }
    }
    for i in 0..len {
        if node_of[i] != usize::MAX {
            visited[i] = true;
        }
    }
    (graph, visited)
}

/// Lazos del esqueleto que no pasan por ningún nodo (círculos, anillos): cadenas de píxeles con
/// dos vecinos que no se recorrieron al armar el grafo.
fn find_cycles(g: &Grid, visited: &[bool]) -> Vec<Stroke> {
    let mut seen = visited.to_vec();
    let mut out = Vec::new();
    for start in 0..g.cells.len() {
        if g.cells[start] != 1 || seen[start] {
            continue;
        }
        let mut pts = vec![g.to_px(start)];
        seen[start] = true;
        let mut prev = start;
        let mut cur = (0..8)
            .map(|k| g.neighbor(start, k))
            .find(|&n| g.cells[n] == 1 && !seen[n]);
        while let Some(c) = cur {
            seen[c] = true;
            pts.push(g.to_px(c));
            let next = (0..8)
                .map(|k| g.neighbor(c, k))
                .find(|&n| g.cells[n] == 1 && n != prev && !seen[n]);
            prev = c;
            cur = next;
        }
        if pts.len() >= 4 {
            out.push(Stroke {
                points: pts,
                closed: true,
            });
        }
    }
    out
}

/// Distancia (px) de `p` al fondo más cercano (lo de fuera de la imagen cuenta como fondo),
/// medida al borde del píxel; se detiene en `limit`.
fn dist_to_background(bm: &Bitmap, p: (f64, f64), limit: f64) -> f64 {
    let (cx, cy) = (p.0.floor() as i64, p.1.floor() as i64);
    let mut best = limit + 0.5;
    let mut k = 0i64;
    while (k as f64) <= best + 1.0 {
        for dy in -k..=k {
            for dx in -k..=k {
                if dx.abs().max(dy.abs()) != k {
                    continue;
                }
                let (x, y) = (cx + dx, cy + dy);
                let ink = x >= 0
                    && y >= 0
                    && (x as usize) < bm.w
                    && (y as usize) < bm.h
                    && bm.ink[y as usize * bm.w + x as usize];
                if !ink {
                    let d = (x as f64 + 0.5 - p.0).hypot(y as f64 + 0.5 - p.1);
                    best = best.min(d);
                }
            }
        }
        k += 1;
    }
    (best - 0.5).clamp(0.0, limit)
}

/// Alarga el último punto de `pts` en la dirección del trazo mientras el ancho se mantenga: así
/// el extremo llega al centro del remate y no se queda corto.
fn extend_end(bm: &Bitmap, pts: &mut [(f64, f64)]) {
    let n = pts.len();
    if n < 3 {
        return;
    }
    let end = pts[n - 1];
    // Radio del trazo: lo más ancho entre el extremo y unos pocos píxeles atrás.
    let mut walked = 0.0;
    let mut radius = dist_to_background(bm, end, MAX_HALF_WIDTH);
    let mut back = end;
    for i in (0..n - 1).rev() {
        walked += (pts[i + 1].0 - pts[i].0).hypot(pts[i + 1].1 - pts[i].1);
        if walked > 6.0 {
            break;
        }
        back = pts[i];
        radius = radius.max(dist_to_background(bm, pts[i], MAX_HALF_WIDTH));
    }
    if radius < 1.0 || radius >= MAX_HALF_WIDTH {
        return;
    }
    // Dirección: desde el punto de hace unos 4 px hasta el extremo.
    let mut from = back;
    let mut acc = 0.0;
    for i in (0..n - 1).rev() {
        acc += (pts[i + 1].0 - pts[i].0).hypot(pts[i + 1].1 - pts[i].1);
        from = pts[i];
        if acc >= 4.0 {
            break;
        }
    }
    let (dx, dy) = (end.0 - from.0, end.1 - from.1);
    let norm = dx.hypot(dy);
    if norm < 1e-9 {
        return;
    }
    let (ux, uy) = (dx / norm, dy / norm);
    let mut t = 0.0;
    let max_t = radius * 2.0;
    while t + 0.5 <= max_t {
        let p = (end.0 + ux * (t + 0.5), end.1 + uy * (t + 0.5));
        if dist_to_background(bm, p, MAX_HALF_WIDTH) < radius * 0.9 {
            break;
        }
        t += 0.5;
    }
    if t > 0.0 {
        pts[n - 1] = (end.0 + ux * t, end.1 + uy * t);
    }
}
