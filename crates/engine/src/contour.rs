//! Turns "inside or outside" into a closed surface of triangles.
//!
//! Marching cubes, with a table that is worked out here instead of copied. Two rules make the
//! result closed and free of folds, whatever the shape is: neighbouring cubes cut their common side
//! in the same way, and no inner edge of a cut lies in a side of the cube, where the neighbour could
//! draw the same edge again. Every point sits strictly inside its own grid edge.

use crate::mesh::{Mesh, cut_each_other};
use crate::vec3::*;
use crate::voxels::Grid;
use rayon::prelude::*;
use std::sync::OnceLock;

/// The two corners of each of the 12 edges. Edges 0 to 3 run along x, 4 to 7 along y, 8 to 11 along z.
const EDGES: [[usize; 2]; 12] = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
/// Corners of the six sides, against the clock when seen from outside.
const SIDES: [[usize; 4]; 6] = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
/// Stands for a point in the middle of a cut. Cut number c uses CENTRE + c.
const CENTRE: u8 = 12;

struct Case {
    triangles: Vec<[u8; 3]>,
    /// Edges around each cut that needs a point in its middle.
    centres: Vec<Vec<u8>>,
    /// All cuts, as rings of edges.
    rings: Vec<Vec<u8>>,
    /// Several cuts or long ones can cut through each other when the points lie in unlucky places.
    risky: bool,
}

fn table() -> &'static [Case] {
    static T: OnceLock<Vec<Case>> = OnceLock::new();
    T.get_or_init(|| (0..256).map(case).collect())
}

fn edge(a: usize, b: usize) -> usize {
    EDGES.iter().position(|e| *e == [a.min(b), a.max(b)]).unwrap_or(0)
}

fn same_side(a: usize, b: usize) -> bool {
    SIDES.iter().any(|s| [a, b].iter().all(|e| EDGES[*e].iter().all(|c| s.contains(c))))
}

fn case(inside: usize) -> Case {
    let is = |c: usize| inside >> c & 1 == 1;
    let mut next = [usize::MAX; 12];
    for s in SIDES {
        // Each group of inside corners along the border of the side is cut off on its own.
        for i in 0..4 {
            if !is(s[i]) && is(s[(i + 1) % 4]) {
                let enter = edge(s[i], s[(i + 1) % 4]);
                let mut j = i + 1;
                while is(s[(j + 1) % 4]) {
                    j += 1;
                }
                next[enter] = edge(s[j % 4], s[(j + 1) % 4]);
            }
        }
    }
    let mut out = Case { triangles: Vec::new(), centres: Vec::new(), rings: Vec::new(), risky: false };
    let mut seen = [false; 12];
    for start in 0..12 {
        if next[start] == usize::MAX || seen[start] {
            continue;
        }
        let (mut ring, mut e) = (Vec::new(), start);
        while !seen[e] {
            seen[e] = true;
            ring.push(e);
            e = next[e];
        }
        match triangulate(&ring) {
            Some(t) => out.triangles.extend(t.iter().map(|t| t.map(|i| ring[i] as u8))),
            None => {
                let c = CENTRE + out.centres.len() as u8;
                for i in 0..ring.len() {
                    out.triangles.push([ring[i] as u8, ring[(i + 1) % ring.len()] as u8, c]);
                }
                out.centres.push(ring.iter().map(|e| *e as u8).collect());
            }
        }
        out.risky |= ring.len() > 4 || !out.rings.is_empty();
        out.rings.push(ring.iter().map(|e| *e as u8).collect());
    }
    out
}

/// Whether any two triangles of a cube cut through each other.
fn tangled(triangles: &[[u8; 3]], point: &impl Fn(u8) -> V) -> bool {
    triangles.iter().enumerate().any(|(i, a)| triangles[..i].iter().any(|b| cut_each_other(a.map(u32::from), &a.map(point), b.map(u32::from), &b.map(point))))
}

/// Cuts a ring into triangles without an inner edge that lies in a side of the cube.
fn triangulate(ring: &[usize]) -> Option<Vec<[usize; 3]>> {
    fn go(ring: &[usize], i: usize, j: usize) -> Option<Vec<[usize; 3]>> {
        if j - i < 2 {
            return Some(Vec::new());
        }
        let ok = |a: usize, b: usize| b - a == 1 || (a == 0 && b == ring.len() - 1) || !same_side(ring[a], ring[b]);
        // Begin in the middle: that gives rounder triangles.
        let mut middle: Vec<usize> = (i + 1..j).collect();
        middle.sort_by_key(|m| (2 * m).abs_diff(i + j));
        for m in middle {
            if ok(i, m)
                && ok(m, j)
                && let (Some(mut a), Some(b)) = (go(ring, i, m), go(ring, m, j))
            {
                a.extend(b);
                a.push([i, m, j]);
                return Some(a);
            }
        }
        None
    }
    go(ring, 0, ring.len() - 1)
}

/// How many layers are worked on at a time.
const SLAB: usize = 24;

/// Closed surface around everything where `f` is below zero. The border of the grid has to lie
/// outside, or everything there has to be inside. `watch` hears the share that is done.
pub fn surface(grid: &Grid, f: &(impl Fn(V) -> f64 + Sync), watch: &mut dyn FnMut(f64) -> bool) -> Option<Mesh> {
    let [nx, ny, nz] = grid.n;
    let (mx, my) = (nx + 1, ny + 1);
    let cases = table();
    let layer = |k: usize| -> Vec<f32> {
        (0..mx * my)
            .into_par_iter()
            .with_min_len(2048)
            .map(|q| {
                let v = f(grid.corner(q % mx, q / mx, k)) as f32;
                // Zero counts as outside.
                if v == 0.0 { f32::MIN_POSITIVE } else { v }
            })
            .collect()
    };
    let mut mesh = Mesh::default();
    // Points on the edges that start in a layer: along x, y and z for each corner.
    let mut last: Option<(Vec<f32>, Vec<[u32; 3]>)> = None;
    let mut k0 = 0;
    while k0 < nz {
        let k1 = (k0 + SLAB).min(nz);
        // One layer more than cubes, and one more for the edges that go up from it.
        let first = if last.is_some() { k0 + 1 } else { k0 };
        let mut values: Vec<Vec<f32>> = Vec::with_capacity(SLAB + 2);
        if let Some((v, _)) = &last {
            values.push(v.clone());
        }
        for k in first..=k1 {
            values.push(layer(k));
        }
        let top = if k1 < nz { Some(layer(k1 + 1)) } else { None };
        let mut ids: Vec<Vec<[u32; 3]>> = Vec::new();
        if let Some((_, i)) = last.take() {
            ids.push(i);
        }
        let made: Vec<(Vec<V>, Vec<[u32; 3]>)> = (first..=k1)
            .into_par_iter()
            .map(|k| {
                let here = &values[k - k0];
                let above = values.get(k - k0 + 1).or(top.as_ref().filter(|_| k == k1));
                let mut points = Vec::new();
                let mut ids = vec![[u32::MAX; 3]; mx * my];
                for (q, v) in here.iter().enumerate() {
                    let (i, j) = (q % mx, q / mx);
                    let ends = [(i < nx).then(|| here[q + 1]), (j < ny).then(|| here[q + mx]), above.map(|a| a[q])];
                    for (a, w) in ends.into_iter().enumerate() {
                        if let Some(w) = w
                            && (*v < 0.0) != (w < 0.0)
                        {
                            ids[q][a] = points.len() as u32;
                            points.push(crossing(grid, f, [i, j, k], a, *v as f64, w as f64));
                        }
                    }
                }
                (points, ids)
            })
            .collect();
        for (points, mut layer) in made {
            let base = mesh.points.len() as u32;
            layer.par_iter_mut().flatten().for_each(|i| *i = if *i == u32::MAX { *i } else { *i + base });
            mesh.points.extend(points.iter().map(|p| p.map(|v| v as f32)));
            ids.push(layer);
        }
        let parts: Vec<(Vec<[u32; 3]>, Vec<[f32; 3]>)> = (k0..k1)
            .into_par_iter()
            .map(|k| {
                let (low, high) = (&values[k - k0], &values[k - k0 + 1]);
                let (il, ih) = (&ids[k - k0], &ids[k - k0 + 1]);
                let (mut triangles, mut centres) = (Vec::new(), Vec::<[f32; 3]>::new());
                for j in 0..ny {
                    for i in 0..nx {
                        let q = i + mx * j;
                        let corner = [low[q], low[q + 1], low[q + mx], low[q + mx + 1], high[q], high[q + 1], high[q + mx], high[q + mx + 1]];
                        let inside = corner.iter().enumerate().fold(0, |s, (n, v)| s | usize::from(*v < 0.0) << n);
                        if inside == 0 || inside == 255 {
                            continue;
                        }
                        let made = centres.len() as u32;
                        let at = |e: u8| match e {
                            0 => il[q][0],
                            1 => il[q + mx][0],
                            2 => ih[q][0],
                            3 => ih[q + mx][0],
                            4 => il[q][1],
                            5 => il[q + 1][1],
                            6 => ih[q][1],
                            7 => ih[q + 1][1],
                            8 => il[q][2],
                            9 => il[q + 1][2],
                            10 => il[q + mx][2],
                            11 => il[q + mx + 1][2],
                            // Centres get their numbers when all layers are together.
                            _ => u32::MAX - made - (e - CENTRE) as u32,
                        };
                        let c = &cases[inside];
                        let place = |e: u8| mesh.points[at(e) as usize].map(f64::from);
                        let middle = |ring: &[u8]| mul(ring.iter().fold([0.0; 3], |s, e| add(s, place(*e))), 1.0 / ring.len() as f64);
                        let mut own: Vec<V> = c.centres.iter().map(|r| middle(r)).collect();
                        let mut fans: Vec<[u8; 3]> = Vec::new();
                        if c.risky && tangled(&c.triangles, &|e| if e < CENTRE { place(e) } else { own[(e - CENTRE) as usize] }) {
                            // Every cut as a fan around a point inside. The closer these points are to the
                            // middle of the cube, the less the fans can touch: from the middle itself
                            // each one fills its own cone.
                            fans = c
                                .rings
                                .iter()
                                .enumerate()
                                .flat_map(|(n, r)| (0..r.len()).map(move |i| [r[i], r[(i + 1) % r.len()], CENTRE + n as u8]))
                                .collect();
                            let o = grid.centre(i, j, k);
                            for pull in [1.0, 0.3, 0.1, 0.02] {
                                own = c.rings.iter().map(|r| add(o, mul(sub(middle(r), o), pull))).collect();
                                if !tangled(&fans, &|e| if e < CENTRE { place(e) } else { own[(e - CENTRE) as usize] }) {
                                    break;
                                }
                            }
                        }
                        triangles.extend(if fans.is_empty() { &c.triangles } else { &fans }.iter().map(|t| t.map(at)));
                        centres.extend(own.iter().map(|p| p.map(|v| v as f32)));
                    }
                }
                (triangles, centres)
            })
            .collect();
        for (triangles, centres) in parts {
            let base = mesh.points.len() as u32;
            let from = u32::MAX - centres.len() as u32;
            mesh.triangles.extend(triangles.iter().map(|t| t.map(|i| if i > from { base + (u32::MAX - i) } else { i })));
            mesh.points.extend(centres);
        }
        if let (Some(v), Some(i)) = (values.pop(), ids.pop()) {
            last = Some((v, i));
        }
        k0 = k1;
        if !watch(k0 as f64 / nz as f64) {
            return None;
        }
    }
    Some(mesh)
}

/// Where the surface crosses an edge of the grid.
fn crossing(grid: &Grid, f: &impl Fn(V) -> f64, [i, j, k]: [usize; 3], axis: usize, a: f64, b: f64) -> V {
    let mut p = grid.corner(i, j, k);
    let start = p[axis];
    let (mut lo, mut hi, mut fa, mut fb) = (0.0, 1.0, a, b);
    let mut t = 0.5;
    // The secant between the ends, but never far from the middle twice (Illinois method).
    let mut side = 0;
    for _ in 0..12 {
        t = (lo * fb - hi * fa) / (fb - fa);
        p[axis] = start + t * grid.h;
        let v = f(p);
        if v.abs() < 1e-5 * grid.h || hi - lo < 1e-4 {
            break;
        }
        if (v < 0.0) == (a < 0.0) {
            (lo, fa) = (t, v);
            if side == 1 {
                fb *= 0.5;
            }
            side = 1;
        } else {
            (hi, fb) = (t, v);
            if side == 2 {
                fa *= 0.5;
            }
            side = 2;
        }
    }
    // Two points on the same spot would make a triangle without an area.
    p[axis] = start + t.clamp(0.02, 0.98) * grid.h;
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Tree;

    #[test]
    fn no_case_draws_an_edge_in_a_side() {
        let mut middles = 0;
        for (n, c) in table().iter().enumerate() {
            middles += c.centres.len();
            // Each inner edge is used once in each direction, all others lie on the sides.
            let mut count = std::collections::HashMap::new();
            for t in &c.triangles {
                for e in 0..3 {
                    *count.entry((t[e], t[(e + 1) % 3])).or_insert(0) += 1;
                }
            }
            for ((a, b), k) in &count {
                assert_eq!(*k, 1, "case {n}");
                if count.contains_key(&(*b, *a)) {
                    assert!(*a >= CENTRE || *b >= CENTRE || !same_side(*a as usize, *b as usize), "case {n}");
                } else {
                    assert!(same_side(*a as usize, *b as usize), "case {n}");
                }
            }
        }
        assert!(middles < 100, "{middles}");
    }

    #[test]
    fn a_ball_has_its_volume() {
        let grid = Grid::around([-5.0; 3], [5.0; 3], 0.25);
        let m = surface(&grid, &|p| len(p) - 4.0, &mut |_| true).unwrap();
        assert!(m.faults().none(), "{}", m.faults().text());
        let want = 4.0 / 3.0 * std::f64::consts::PI * 64.0;
        assert!((m.volume() / want - 1.0).abs() < 2e-3, "{} {want}", m.volume());
        assert!(m.points.iter().all(|p| (len(p.map(f64::from)) - 4.0).abs() < 0.01));
    }

    /// Random numbers on every corner reach all cases and all neighbours. If this is closed,
    /// everything is.
    #[test]
    fn noise_gives_closed_surfaces_without_folds() {
        for seed in 0..6 {
            let grid = Grid { n: [18, 17, 60], h: 1.0, lo: [0.0; 3] };
            let f = |p: V| {
                let q = p.map(|v| (v + 1e-9).floor());
                let edge = (0..3).any(|a| q[a] <= 0.0 || q[a] >= grid.n[a] as f64);
                let noise = |q: V| ((q[0] * 12.9898 + q[1] * 78.233 + q[2] * 37.719 + seed as f64).sin() * 43758.5453).fract();
                if edge { 1.0 } else { noise(q) * if seed % 2 == 0 { 1.0 } else { noise(add(q, [7.0; 3])).abs().powi(6) } }
            };
            let m = surface(&grid, &f, &mut |_| true).unwrap();
            assert!(m.triangles.len() > 10_000);
            assert!(m.faults().none(), "{}", m.faults().text());
            let cut = Tree::new(&m).crossings(&m, 5);
            assert!(cut.is_empty(), "{:?}", cut.iter().map(|t| (m.corners(t[0] as usize), m.corners(t[1] as usize))).next());
        }
    }
}
