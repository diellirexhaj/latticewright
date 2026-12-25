//! Surfaces made of triangles: reading order, holes, repair, nearest point and rays.

use crate::vec3::*;
use rayon::prelude::*;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub points: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// What is wrong with a surface. All zero means closed, with every triangle facing outwards.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Faults {
    /// Edges with a triangle on one side only.
    pub open: usize,
    /// Edges whose two triangles run the same way round, so one of them is inside out.
    pub flipped: usize,
    /// Edges with more than two triangles.
    pub crowded: usize,
    /// Triangles without an area.
    pub empty: usize,
    /// The volume is negative: everything is inside out.
    pub inside_out: bool,
    /// Somewhere on the first fault, in mm.
    pub at: Option<[f32; 3]>,
}

impl Faults {
    pub fn none(&self) -> bool {
        self.open + self.flipped + self.crowded + self.empty == 0 && !self.inside_out
    }

    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        let mut add = |n: usize, one: &str, many: &str| {
            if n > 0 {
                parts.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        };
        add(self.open, "open edge", "open edges");
        add(self.flipped, "edge between triangles that face different ways", "edges between triangles that face different ways");
        add(self.crowded, "edge with more than two triangles", "edges with more than two triangles");
        add(self.empty, "triangle without an area", "triangles without an area");
        if self.inside_out {
            parts.push("the surface is inside out".into());
        }
        if parts.is_empty() {
            return "closed".into();
        }
        let mut text = parts.join(", ");
        if let Some([x, y, z]) = self.at {
            text += &format!(", first at x {x:.1}, y {y:.1}, z {z:.1} mm");
        }
        text
    }
}

fn key(a: u32, b: u32) -> u64 {
    (a.min(b) as u64) << 32 | a.max(b) as u64
}

impl Mesh {
    pub fn point(&self, i: u32) -> V {
        self.points[i as usize].map(f64::from)
    }

    pub fn corners(&self, t: usize) -> [V; 3] {
        self.triangles[t].map(|i| self.point(i))
    }

    /// Twice the area, along the outward direction.
    pub fn normal(&self, t: usize) -> V {
        let [a, b, c] = self.corners(t);
        cross(sub(b, a), sub(c, a))
    }

    pub fn volume(&self) -> f64 {
        // Measured from the middle, so that a part far away from zero loses no digits.
        let (lo, hi) = self.bounds();
        let o = mul(add(lo, hi), 0.5);
        let one = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| sub(self.point(i), o));
            dot(a, cross(b, c))
        };
        self.triangles.par_chunks(1 << 14).map(|c| c.iter().map(one).sum::<f64>()).sum::<f64>() / 6.0
    }

    pub fn area(&self) -> f64 {
        (0..self.triangles.len()).map(|t| len(self.normal(t))).sum::<f64>() / 2.0
    }

    pub fn bounds(&self) -> (V, V) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &self.points {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        if self.points.is_empty() { ([0.0; 3], [0.0; 3]) } else { (lo.map(f64::from), hi.map(f64::from)) }
    }

    /// Joins points with exactly the same numbers.
    pub fn join(&mut self) {
        let mut order: Vec<u32> = (0..self.points.len() as u32).collect();
        let key = |i: &u32| self.points[*i as usize].map(|v| (v + 0.0).to_bits());
        order.par_sort_unstable_by_key(|i| (key(i), *i));
        let mut to = vec![0u32; order.len()];
        let mut points: Vec<[f32; 3]> = Vec::new();
        for (n, i) in order.iter().enumerate() {
            if n == 0 || key(i) != key(&order[n - 1]) {
                points.push(self.points[*i as usize]);
            }
            to[*i as usize] = points.len() as u32 - 1;
        }
        self.points = points;
        self.triangles.par_iter_mut().for_each(|t| *t = t.map(|i| to[i as usize]));
    }

    /// Joins points that are closer than `gap`. An STL file has no shared points at all.
    pub fn weld(&mut self, gap: f64) {
        let gap = gap.max(1e-9);
        let cell = |p: &[f32; 3]| p.map(|v| (v as f64 / gap).floor() as i64);
        let mut seen: HashMap<[i64; 3], Vec<u32>> = HashMap::with_capacity(self.points.len() / 4);
        let mut points: Vec<[f32; 3]> = Vec::new();
        let mut to = Vec::with_capacity(self.points.len());
        for p in &self.points {
            let c = cell(p);
            let mut found = None;
            'search: for q in 0..27 {
                let near = [c[0] + q % 3 - 1, c[1] + q / 3 % 3 - 1, c[2] + q / 9 - 1];
                for i in seen.get(&near).into_iter().flatten() {
                    let d = (0..3).map(|a| (points[*i as usize][a] as f64 - p[a] as f64).powi(2)).sum::<f64>();
                    if d <= gap * gap {
                        found = Some(*i);
                        break 'search;
                    }
                }
            }
            to.push(found.unwrap_or_else(|| {
                points.push(*p);
                let i = points.len() as u32 - 1;
                seen.entry(c).or_default().push(i);
                i
            }));
        }
        self.points = points;
        self.triangles.iter_mut().for_each(|t| *t = t.map(|i| to[i as usize]));
    }

    /// Both triangles at every edge. More than two are left out here and counted by `faults`.
    fn edges(&self) -> HashMap<u64, Vec<(u32, bool)>> {
        let mut map: HashMap<u64, Vec<(u32, bool)>> = HashMap::with_capacity(self.triangles.len() * 3 / 2);
        for (t, c) in self.triangles.iter().enumerate() {
            for e in 0..3 {
                let (a, b) = (c[e], c[(e + 1) % 3]);
                map.entry(key(a, b)).or_default().push((t as u32, a < b));
            }
        }
        map
    }

    pub fn faults(&self) -> Faults {
        let mut f = Faults::default();
        let mut first = u64::MAX;
        // Sorted instead of a map: this also has to be quick for ten million triangles.
        let mut all: Vec<(u64, bool)> = Vec::with_capacity(self.triangles.len() * 3);
        for (t, c) in self.triangles.iter().enumerate() {
            if c[0] == c[1] || c[1] == c[2] || c[0] == c[2] || len(self.normal(t)) == 0.0 {
                f.empty += 1;
            }
            for e in 0..3 {
                let (a, b) = (c[e], c[(e + 1) % 3]);
                all.push((key(a, b), a < b));
            }
        }
        all.par_sort_unstable();
        let mut i = 0;
        while i < all.len() {
            let from = i;
            let mut up = 0;
            while i < all.len() && all[i].0 == all[from].0 {
                up += usize::from(all[i].1);
                i += 1;
            }
            let bad = match i - from {
                1 => &mut f.open,
                2 if up != 1 => &mut f.flipped,
                2 => continue,
                _ => &mut f.crowded,
            };
            *bad += 1;
            first = first.min(all[from].0);
        }
        if first != u64::MAX {
            f.at = self.points.get((first >> 32) as usize).copied();
        }
        f.inside_out = f.open + f.flipped + f.crowded == 0 && self.volume() < 0.0;
        f
    }

    /// Repairs what can be repaired without guessing the shape: points that should be one, empty
    /// and double triangles, triangles that face the wrong way, and small flat holes. Says what it did.
    pub fn repair(&mut self) -> Vec<String> {
        let mut done = Vec::new();
        // A surface that is closed already has no points to join. Its closest points can belong to
        // different places.
        let closed = |m: &Self| {
            let f = m.faults();
            f.open + f.crowded + f.flipped == 0
        };
        if closed(self) || {
            self.join();
            closed(self)
        } {
            let turned = self.face_outwards();
            if turned > 0 {
                done.push(format!("turned {turned} {} inside out", if turned == 1 { "body" } else { "bodies" }));
            }
            return done;
        }
        let (lo, hi) = self.bounds();
        let size = len(sub(hi, lo));
        self.weld(size * 1e-6);
        let before = self.triangles.len();
        let mut seen = std::collections::HashSet::with_capacity(before);
        let points = &self.points;
        self.triangles.retain(|t| {
            let [a, b, c] = t.map(|i| points[i as usize].map(f64::from));
            let mut s = *t;
            s.sort_unstable();
            t[0] != t[1] && t[1] != t[2] && t[0] != t[2] && len(cross(sub(b, a), sub(c, a))) > 0.0 && seen.insert(s)
        });
        if self.triangles.len() < before {
            done.push(format!("removed {} empty or double triangles", before - self.triangles.len()));
        }
        let turned = self.face_one_way();
        if turned > 0 {
            done.push(format!("turned {turned} triangles round"));
        }
        let closed = self.close_flat_holes();
        if closed > 0 {
            done.push(format!("closed {closed} flat {}", if closed == 1 { "hole" } else { "holes" }));
        }
        let turned = self.face_outwards();
        if turned > 0 {
            done.push(format!("turned {turned} {} inside out", if turned == 1 { "body" } else { "bodies" }));
        }
        done
    }

    /// Makes neighbours run the same way round. Returns how many triangles were turned.
    fn face_one_way(&mut self) -> usize {
        let edges = self.edges();
        let mut state = vec![0u8; self.triangles.len()];
        let mut turned = 0;
        for start in 0..self.triangles.len() {
            if state[start] != 0 {
                continue;
            }
            state[start] = 1;
            let (mut group, mut next) = (vec![start], 0);
            while next < group.len() {
                let t = group[next];
                next += 1;
                let c = self.triangles[t];
                for e in 0..3 {
                    let (a, b) = (c[e], c[(e + 1) % 3]);
                    let pair = &edges[&key(a, b)];
                    if pair.len() != 2 {
                        continue;
                    }
                    let own = pair.iter().find(|p| p.0 as usize == t);
                    let other = pair.iter().find(|p| p.0 as usize != t);
                    if let (Some(own), Some(other)) = (own, other)
                        && state[other.0 as usize] == 0
                    {
                        let same = own.1 == other.1;
                        state[other.0 as usize] = if same { 3 - state[t] } else { state[t] };
                        group.push(other.0 as usize);
                    }
                }
            }
            // The smaller half was wrong.
            let two = group.iter().filter(|t| state[**t] == 2).count();
            let wrong = if two * 2 <= group.len() { 2 } else { 1 };
            for t in group.iter().filter(|t| state[**t] == wrong) {
                self.triangles[*t].swap(1, 2);
                turned += 1;
            }
        }
        turned
    }

    /// Number of the piece each triangle belongs to, and how many pieces there are.
    pub fn pieces(&self) -> (Vec<u32>, usize) {
        let mut parent: Vec<u32> = (0..self.points.len() as u32).collect();
        fn root(p: &mut [u32], mut i: u32) -> u32 {
            while p[i as usize] != i {
                p[i as usize] = p[p[i as usize] as usize];
                i = p[i as usize];
            }
            i
        }
        for t in &self.triangles {
            let a = root(&mut parent, t[0]);
            for i in &t[1..] {
                let b = root(&mut parent, *i);
                parent[b as usize] = a;
            }
        }
        let mut names = HashMap::new();
        let of = self
            .triangles
            .iter()
            .map(|t| {
                let r = root(&mut parent, t[0]);
                let n = names.len() as u32;
                *names.entry(r).or_insert(n)
            })
            .collect();
        (of, names.len())
    }

    /// Turns closed pieces that are inside out, unless they are a hollow inside another piece.
    fn face_outwards(&mut self) -> usize {
        let (_, count) = self.pieces();
        // With several pieces a negative one may be a hollow, so only the whole is judged.
        if self.volume() < 0.0 {
            self.triangles.iter_mut().for_each(|t| t.swap(1, 2));
            return count;
        }
        0
    }

    fn close_flat_holes(&mut self) -> usize {
        // Follow the open edges round, each one against the direction of its triangle.
        let mut next: HashMap<u32, u32> = HashMap::new();
        for (k, pair) in self.edges() {
            if let [(_, up)] = pair[..] {
                let (low, high) = ((k >> 32) as u32, k as u32);
                let (from, to) = if up { (high, low) } else { (low, high) };
                if next.insert(from, to).is_some() {
                    // Two holes touch in one point. Nobody can say which way round to go.
                    return 0;
                }
            }
        }
        let mut closed = 0;
        let mut starts: Vec<u32> = next.keys().copied().collect();
        starts.sort_unstable();
        for s in starts {
            let mut ring = Vec::new();
            let mut at = s;
            while let Some(to) = next.remove(&at) {
                ring.push(at);
                at = to;
            }
            if at == s
                && ring.len() >= 3
                && let Some(new) = self.fill_ring(&ring)
            {
                self.triangles.extend(new);
                closed += 1;
            }
        }
        closed
    }

    /// Triangles for a flat ring of points, by cutting off one corner after the other.
    fn fill_ring(&self, ring: &[u32]) -> Option<Vec<[u32; 3]>> {
        let p: Vec<V> = ring.iter().map(|i| self.point(*i)).collect();
        let n = unit((0..p.len()).map(|i| cross(p[i], p[(i + 1) % p.len()])).fold([0.0; 3], add));
        let (lo, hi) = self.bounds();
        let flat = 1e-3 * len(sub(hi, lo));
        if len(n) < 0.5 || p.iter().any(|q| dot(sub(*q, p[0]), n).abs() > flat) {
            return None;
        }
        let turn = |a: usize, b: usize, c: usize| dot(cross(sub(p[b], p[a]), sub(p[c], p[b])), n);
        let mut left: Vec<usize> = (0..p.len()).collect();
        let mut out = Vec::new();
        while left.len() > 3 {
            let m = left.len();
            let ear = (0..m).find(|i| {
                let (a, b, c) = (left[(i + m - 1) % m], left[*i], left[(i + 1) % m]);
                turn(a, b, c) > 0.0 && left.iter().all(|q| [a, b, c].contains(q) || turn(a, b, *q) <= 0.0 || turn(b, c, *q) <= 0.0 || turn(c, a, *q) <= 0.0)
            })?;
            out.push([left[(ear + m - 1) % m], left[ear], left[(ear + 1) % m]]);
            left.remove(ear);
        }
        out.push([left[0], left[1], left[2]]);
        Some(out.into_iter().map(|t| t.map(|i| ring[i])).collect())
    }
}

/// Where a point is nearest to a surface.
#[derive(Clone, Copy, Debug)]
pub struct Near {
    /// Below zero inside.
    pub distance: f64,
    pub triangle: u32,
    pub point: V,
}

struct Node {
    lo: [f32; 3],
    hi: [f32; 3],
    /// First triangle of a leaf, or number of the second child. The first child comes right after.
    link: u32,
    /// Triangles in a leaf, 0 for all others.
    count: u32,
    /// All outward directions times area, added up, and the middle of the triangles: far away a
    /// group of triangles looks like one.
    sum: [f32; 3],
    middle: [f32; 3],
    reach: f32,
}

/// Triangles in a tree of boxes, for quick questions.
pub struct Tree {
    nodes: Vec<Node>,
    order: Vec<u32>,
    corners: Vec<[V; 3]>,
    /// Outward directions of each triangle: its own, of its three edges and of its three corners.
    sides: Vec<[[f32; 3]; 7]>,
    /// The surface runs through itself, so the nearest triangle does not say what is inside.
    pub tangled: bool,
}

impl Tree {
    pub fn new(mesh: &Mesh) -> Self {
        let n = mesh.triangles.len();
        let corners: Vec<[V; 3]> = (0..n).map(|t| mesh.corners(t)).collect();
        // Directions at edges and corners, weighted by the angle (Baerentzen and Aanaes 2005).
        let mut at_point = vec![[0.0; 3]; mesh.points.len()];
        let mut at_edge: HashMap<u64, V> = HashMap::with_capacity(n * 3 / 2);
        for (t, c) in corners.iter().enumerate() {
            let own = unit(mesh.normal(t));
            for e in 0..3 {
                let (u, v) = (unit(sub(c[(e + 1) % 3], c[e])), unit(sub(c[(e + 2) % 3], c[e])));
                let angle = dot(u, v).clamp(-1.0, 1.0).acos();
                let i = mesh.triangles[t][e];
                at_point[i as usize] = add(at_point[i as usize], mul(own, angle));
                let s = at_edge.entry(key(i, mesh.triangles[t][(e + 1) % 3])).or_default();
                *s = add(*s, own);
            }
        }
        let sides = (0..n)
            .map(|t| {
                let c = mesh.triangles[t];
                let edge = |e: usize| at_edge[&key(c[e], c[(e + 1) % 3])];
                [unit(mesh.normal(t)), edge(0), edge(1), edge(2), at_point[c[0] as usize], at_point[c[1] as usize], at_point[c[2] as usize]]
                    .map(|v| unit(v).map(|x| x as f32))
            })
            .collect();
        let mut order: Vec<u32> = (0..n as u32).collect();
        let centres: Vec<V> = corners.iter().map(|c| mul(add(add(c[0], c[1]), c[2]), 1.0 / 3.0)).collect();
        let mut nodes = Vec::with_capacity(n / 2 + 1);
        if n > 0 {
            split(&mut nodes, &mut order, 0, &centres, &corners);
        }
        Self { nodes, order, corners, sides, tangled: false }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Nearest point of the surface, if it is not further away than `most`.
    pub fn nearest(&self, p: V, most: f64) -> Option<Near> {
        let mut best = most * most;
        let mut found = None;
        let mut stack = [(0u32, 0f64); 64];
        let mut top = 1;
        if self.nodes.is_empty() {
            return None;
        }
        stack[0] = (0, away(&self.nodes[0], p));
        while top > 0 {
            top -= 1;
            let (i, d) = stack[top];
            if d > best {
                continue;
            }
            let node = &self.nodes[i as usize];
            if node.count > 0 {
                for t in &self.order[node.link as usize..(node.link + node.count) as usize] {
                    let (q, part) = closest(p, &self.corners[*t as usize]);
                    let r = sub(p, q);
                    let d = dot(r, r);
                    if d < best || (found.is_none() && d <= best) {
                        best = d;
                        found = Some((*t, q, part));
                    }
                }
                continue;
            }
            let (a, b) = (i + 1, node.link);
            let (da, db) = (away(&self.nodes[a as usize], p), away(&self.nodes[b as usize], p));
            let pair = if da < db { [(b, db), (a, da)] } else { [(a, da), (b, db)] };
            for c in pair {
                if c.1 <= best && top < stack.len() {
                    stack[top] = c;
                    top += 1;
                }
            }
        }
        let (triangle, point, part) = found?;
        let out = self.sides[triangle as usize][part].map(f64::from);
        let inside = if self.tangled { self.turns(p) > 0.5 } else { dot(sub(p, point), out) < 0.0 };
        Some(Near { distance: if inside { -best.sqrt() } else { best.sqrt() }, triangle, point })
    }

    /// Below zero inside.
    pub fn distance(&self, p: V) -> f64 {
        self.nearest(p, f64::MAX.sqrt()).map_or(f64::MAX, |n| n.distance)
    }

    /// How often the surface winds around a point: 1 inside, 0 outside, also for surfaces with
    /// small holes or with bodies that run into each other (Barill and others 2018).
    pub fn turns(&self, p: V) -> f64 {
        let mut sum = 0.0;
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let node = &self.nodes[i as usize];
            let r = sub(node.middle.map(f64::from), p);
            let d = len(r);
            if d > 2.5 * node.reach as f64 {
                sum += dot(node.sum.map(f64::from), r) / (d * d * d);
            } else if node.count > 0 {
                for t in &self.order[node.link as usize..(node.link + node.count) as usize] {
                    let [a, b, c] = self.corners[*t as usize].map(|v| sub(v, p));
                    let (la, lb, lc) = (len(a), len(b), len(c));
                    let det = dot(a, cross(b, c));
                    sum += 2.0 * det.atan2(la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb);
                }
            } else {
                stack.push(i + 1);
                stack.push(node.link);
            }
        }
        sum / (4.0 * std::f64::consts::PI)
    }

    /// First triangle that a ray meets, with the way to it. `ok` may refuse one.
    pub fn hit(&self, from: V, way: V, ok: impl Fn(f64) -> bool) -> Option<(f64, u32)> {
        let mut best: Option<(f64, u32)> = None;
        let inv = way.map(|v| 1.0 / v);
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let node = &self.nodes[i as usize];
            let (mut near, mut far) = (0.0f64, best.map_or(f64::MAX, |b| b.0));
            for a in 0..3 {
                let (x, y) = ((node.lo[a] as f64 - from[a]) * inv[a], (node.hi[a] as f64 - from[a]) * inv[a]);
                near = near.max(x.min(y));
                far = far.min(x.max(y));
            }
            if near > far * (1.0 + 1e-9) {
                continue;
            }
            if node.count == 0 {
                stack.push(i + 1);
                stack.push(node.link);
                continue;
            }
            for t in &self.order[node.link as usize..(node.link + node.count) as usize] {
                if let Some(d) = meets(from, way, &self.corners[*t as usize])
                    && best.is_none_or(|b| d < b.0)
                    && ok(d)
                {
                    best = Some((d, *t));
                }
            }
        }
        best
    }

    /// Finds triangles that cut through each other, and stops after `most` of them.
    pub fn crossings(&self, mesh: &Mesh, most: usize) -> Vec<[u32; 2]> {
        let found = std::sync::Mutex::new(Vec::new());
        let full = std::sync::atomic::AtomicBool::new(false);
        (0..self.corners.len()).into_par_iter().for_each(|t| {
            if full.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            let c = &self.corners[t];
            let lo: [f32; 3] = std::array::from_fn(|a| down(c[0][a].min(c[1][a]).min(c[2][a])));
            let hi: [f32; 3] = std::array::from_fn(|a| up(c[0][a].max(c[1][a]).max(c[2][a])));
            let mut stack = vec![0u32];
            while let Some(i) = stack.pop() {
                let node = &self.nodes[i as usize];
                if (0..3).any(|a| node.lo[a] > hi[a] || node.hi[a] < lo[a]) {
                    continue;
                }
                if node.count == 0 {
                    stack.push(i + 1);
                    stack.push(node.link);
                    continue;
                }
                for o in &self.order[node.link as usize..(node.link + node.count) as usize] {
                    if (*o as usize) > t && cross_each_other(mesh, t as u32, *o) {
                        let mut f = found.lock().unwrap_or_else(|e| e.into_inner());
                        f.push([t as u32, *o]);
                        if f.len() >= most {
                            full.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                }
            }
        });
        let mut found = found.into_inner().unwrap_or_else(|e| e.into_inner());
        found.sort_unstable();
        found
    }
}

/// Rounded so that a box never becomes too small.
fn down(v: f64) -> f32 {
    let f = v as f32;
    if f as f64 > v { f.next_down() } else { f }
}
fn up(v: f64) -> f32 {
    let f = v as f32;
    if (f as f64) < v { f.next_up() } else { f }
}

fn split(nodes: &mut Vec<Node>, order: &mut [u32], start: usize, centres: &[V], corners: &[[V; 3]]) {
    let (mut lo, mut hi, mut clo, mut chi) = ([f64::MAX; 3], [f64::MIN; 3], [f64::MAX; 3], [f64::MIN; 3]);
    let (mut sum, mut middle, mut area) = ([0.0; 3], [0.0; 3], 0.0);
    for t in order.iter() {
        let c = &corners[*t as usize];
        let n = mul(cross(sub(c[1], c[0]), sub(c[2], c[0])), 0.5);
        let a = len(n);
        sum = add(sum, n);
        middle = add(middle, mul(centres[*t as usize], a));
        area += a;
        for x in 0..3 {
            for p in c {
                lo[x] = lo[x].min(p[x]);
                hi[x] = hi[x].max(p[x]);
            }
            clo[x] = clo[x].min(centres[*t as usize][x]);
            chi[x] = chi[x].max(centres[*t as usize][x]);
        }
    }
    let middle = if area > 0.0 { mul(middle, 1.0 / area) } else { lo };
    let reach = order.iter().flat_map(|t| corners[*t as usize]).map(|p| len(sub(p, middle))).fold(0.0, f64::max);
    let me = nodes.len();
    nodes.push(Node {
        lo: lo.map(down),
        hi: hi.map(up),
        link: start as u32,
        count: order.len() as u32,
        sum: sum.map(|v| v as f32),
        middle: middle.map(|v| v as f32),
        reach: up(reach),
    });
    if order.len() <= 4 {
        return;
    }
    let wide = (0..3).max_by(|a, b| (chi[*a] - clo[*a]).total_cmp(&(chi[*b] - clo[*b]))).unwrap_or(0);
    let half = order.len() / 2;
    order.select_nth_unstable_by(half, |a, b| centres[*a as usize][wide].total_cmp(&centres[*b as usize][wide]));
    let (left, right) = order.split_at_mut(half);
    split(nodes, left, start, centres, corners);
    nodes[me].link = nodes.len() as u32;
    nodes[me].count = 0;
    split(nodes, right, start + half, centres, corners);
}

/// Square of the distance to a box.
#[inline]
fn away(n: &Node, p: V) -> f64 {
    let mut s = 0.0;
    for a in 0..3 {
        let d = (n.lo[a] as f64 - p[a]).max(p[a] - n.hi[a] as f64).max(0.0);
        s += d * d;
    }
    s
}

/// Nearest point of a triangle and the part it is on: 0 the inside, 1 to 3 an edge, 4 to 6 a corner.
/// After Ericson, Real-Time Collision Detection, section 5.1.5.
fn closest(p: V, t: &[V; 3]) -> (V, usize) {
    let [a, b, c] = *t;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, 4);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, 5);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (add(a, mul(ab, d1 / (d1 - d3))), 1);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, 6);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (add(a, mul(ac, d2 / (d2 - d6))), 3);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return (add(b, mul(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)))), 2);
    }
    let f = 1.0 / (va + vb + vc);
    (add(a, add(mul(ab, vb * f), mul(ac, vc * f))), 0)
}

/// Way to a triangle along a ray, from both sides.
fn meets(from: V, way: V, t: &[V; 3]) -> Option<f64> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let h = cross(way, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-14 {
        return None;
    }
    let s = sub(from, t[0]);
    let u = dot(s, h) / det;
    let q = cross(s, e1);
    let v = dot(way, q) / det;
    if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    let d = dot(e2, q) / det;
    (d > 1e-9).then_some(d)
}

fn cross_each_other(mesh: &Mesh, a: u32, b: u32) -> bool {
    let (ta, tb) = (mesh.triangles[a as usize], mesh.triangles[b as usize]);
    cut_each_other(ta, &mesh.corners(a as usize), tb, &mesh.corners(b as usize))
}

/// Whether two triangles cut through each other. Sharing a corner or an edge does not count.
pub fn cut_each_other(ta: [u32; 3], ca: &[V; 3], tb: [u32; 3], cb: &[V; 3]) -> bool {
    let shared = ta.iter().filter(|i| tb.contains(i)).count();
    if shared >= 2 {
        // Folded flat onto each other is the only way to overlap.
        let normal = |c: &[V; 3]| unit(cross(sub(c[1], c[0]), sub(c[2], c[0])));
        return shared == 3 || dot(normal(ca), normal(cb)) < -1.0 + 1e-12;
    }
    let edges = |t: &[u32; 3], c: &[V; 3], other: &[u32; 3], o: &[V; 3]| {
        (0..3).any(|e| {
            let (i, j) = (t[e], t[(e + 1) % 3]);
            // An edge that starts in a common corner touches the other triangle there anyway. With
            // one common corner the edge opposite of it is the only one that can pass through.
            !other.contains(&i) && !other.contains(&j) && pierces(c[e], c[(e + 1) % 3], o)
        })
    };
    edges(&ta, ca, &tb, cb) || edges(&tb, cb, &ta, ca)
}

/// Whether the line from p to q passes through the inside of a triangle.
fn pierces(p: V, q: V, t: &[V; 3]) -> bool {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let size = len(n);
    if size == 0.0 {
        return false;
    }
    let (dp, dq) = (dot(sub(p, t[0]), n), dot(sub(q, t[0]), n));
    let tiny = 1e-9 * size * (len(sub(q, p)) + size.sqrt());
    if dp * dq >= 0.0 || dp.abs() < tiny || dq.abs() < tiny {
        return false;
    }
    let x = add(p, mul(sub(q, p), dp / (dp - dq)));
    (0..3).all(|e| dot(cross(sub(t[(e + 1) % 3], t[e]), sub(x, t[e])), n) > 1e-9 * size * size)
}

/// Shapes to test with.
pub mod shapes {
    use super::*;

    pub fn block(lo: V, hi: V) -> Mesh {
        let points = (0..8).map(|n| std::array::from_fn(|a| if n >> a & 1 == 1 { hi[a] } else { lo[a] } as f32)).collect();
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let triangles = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        Mesh { points, triangles }
    }

    /// A ball of 20 triangles, each split `times` into four.
    pub fn ball(centre: V, radius: f64, times: usize) -> Mesh {
        let g = (1.0 + 5f64.sqrt()) / 2.0;
        let mut p: Vec<V> = Vec::new();
        for (a, b) in [(-1.0, g), (1.0, g), (-1.0, -g), (1.0, -g)] {
            p.push([a, b, 0.0]);
        }
        for (a, b) in [(-1.0, g), (1.0, g), (-1.0, -g), (1.0, -g)] {
            p.push([0.0, a, b]);
        }
        for (a, b) in [(-1.0, g), (1.0, g), (-1.0, -g), (1.0, -g)] {
            p.push([b, 0.0, a]);
        }
        let mut t: Vec<[u32; 3]> = Vec::new();
        for i in 0..12u32 {
            for j in i + 1..12 {
                for k in j + 1..12 {
                    let d = |a: u32, b: u32| len(sub(p[a as usize], p[b as usize]));
                    if d(i, j) < 2.1 && d(j, k) < 2.1 && d(i, k) < 2.1 {
                        let n = cross(sub(p[j as usize], p[i as usize]), sub(p[k as usize], p[i as usize]));
                        t.push(if dot(n, p[i as usize]) > 0.0 { [i, j, k] } else { [i, k, j] });
                    }
                }
            }
        }
        for _ in 0..times {
            let mut middle: HashMap<u64, u32> = HashMap::new();
            let mut next = Vec::new();
            for c in &t {
                let m: [u32; 3] = std::array::from_fn(|e| {
                    let (a, b) = (c[e], c[(e + 1) % 3]);
                    *middle.entry(key(a, b)).or_insert_with(|| {
                        p.push(mul(add(p[a as usize], p[b as usize]), 0.5));
                        p.len() as u32 - 1
                    })
                });
                next.extend([[c[0], m[0], m[2]], [c[1], m[1], m[0]], [c[2], m[2], m[1]], m]);
            }
            t = next;
        }
        Mesh { points: p.iter().map(|v| add(mul(unit(*v), radius), centre).map(|x| x as f32)).collect(), triangles: t }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spots(n: usize, size: f64) -> impl Iterator<Item = V> {
        (0..n).map(move |i| [0.754_877_7, 0.569_840_3, 0.330_1].map(|s| ((i as f64 * s).fract() - 0.5) * size))
    }

    #[test]
    fn a_block_is_closed_and_has_its_volume() {
        let m = shapes::block([1.0, 2.0, 3.0], [3.0, 5.0, 7.0]);
        assert!(m.faults().none(), "{}", m.faults().text());
        assert!((m.volume() - 24.0).abs() < 1e-9);
        assert!((m.area() - 52.0).abs() < 1e-9);
    }

    #[test]
    fn distance_to_a_block_and_a_ball_is_the_known_one() {
        let block = Tree::new(&shapes::block([-3.0, -2.0, -1.0], [3.0, 2.0, 1.0]));
        let ball = Tree::new(&shapes::ball([0.0; 3], 3.0, 5));
        for p in spots(4000, 10.0) {
            let q = [p[0].abs() - 3.0, p[1].abs() - 2.0, p[2].abs() - 1.0];
            let want = len(q.map(|v| v.max(0.0))) + q[0].max(q[1]).max(q[2]).min(0.0);
            assert!((block.distance(p) - want).abs() < 1e-6, "{p:?} {} {want}", block.distance(p));
            assert!((ball.distance(p) - (len(p) - 3.0)).abs() < 2e-3, "{p:?}");
            assert!((ball.turns(p) - f64::from(len(p) < 3.0)).abs() < 0.05 || (len(p) - 3.0).abs() < 0.2);
        }
    }

    #[test]
    fn rays_find_the_first_wall() {
        let tree = Tree::new(&shapes::block([-1.0; 3], [1.0; 3]));
        let (d, _) = tree.hit([-5.0, 0.1, 0.2], [1.0, 0.0, 0.0], |_| true).unwrap();
        assert!((d - 4.0).abs() < 1e-9);
        let (d, _) = tree.hit([-5.0, 0.1, 0.2], [1.0, 0.0, 0.0], |d| d > 5.0).unwrap();
        assert!((d - 6.0).abs() < 1e-9);
        assert!(tree.hit([-5.0, 3.0, 0.0], [1.0, 0.0, 0.0], |_| true).is_none());
    }

    #[test]
    fn every_fault_is_named_and_repaired() {
        let good = shapes::ball([5.0, 0.0, 0.0], 3.0, 2);
        // Loose triangles, as in an STL file.
        let mut soup = Mesh::default();
        for t in &good.triangles {
            for i in t {
                soup.points.push(good.points[*i as usize]);
            }
            let n = soup.points.len() as u32;
            soup.triangles.push([n - 3, n - 2, n - 1]);
        }
        assert_eq!(soup.faults().open, 3 * good.triangles.len());
        let mut m = soup.clone();
        assert!(m.repair().is_empty());
        assert!(m.faults().none());
        // A few triangles the wrong way round.
        let mut m = good.clone();
        for t in [3, 50, 51, 200] {
            m.triangles[t].swap(0, 1);
        }
        assert!(m.faults().flipped > 0);
        assert_eq!(m.repair(), ["turned 4 triangles round"]);
        assert!(m.faults().none());
        // Everything inside out.
        let mut m = good.clone();
        m.triangles.iter_mut().for_each(|t| t.swap(0, 1));
        assert!(m.faults().inside_out);
        m.repair();
        assert!(m.faults().none() && m.volume() > 0.0);
        // A missing side is flat and can be closed.
        let mut m = shapes::block([0.0; 3], [2.0; 3]);
        m.triangles.truncate(10);
        assert_eq!(m.faults().open, 4);
        assert_eq!(m.repair(), ["closed 1 flat hole"]);
        assert!(m.faults().none() && (m.volume() - 8.0).abs() < 1e-9);
        // A piece missing from a ball is not flat, so nobody guesses.
        let mut m = good.clone();
        let gone = m.triangles[0];
        m.triangles.retain(|t| !t.iter().any(|i| gone.contains(i)));
        let open = m.faults().open;
        m.repair();
        assert!(open > 0 && m.faults().open == open);
    }

    #[test]
    fn bodies_that_cross_are_found() {
        let mut m = shapes::block([0.0; 3], [2.0; 3]);
        assert!(Tree::new(&m).crossings(&m, 10).is_empty());
        let b = shapes::block([1.0, 0.5, 0.5], [3.0, 1.5, 1.5]);
        m.triangles.extend(b.triangles.iter().map(|t| t.map(|i| i + 8)));
        m.points.extend(&b.points);
        assert_eq!(m.pieces().1, 2);
        assert!(!Tree::new(&m).crossings(&m, 10).is_empty());
        let mut t = Tree::new(&m);
        t.tangled = true;
        assert!(t.distance([1.5, 1.0, 1.0]) < 0.0 && t.distance([2.5, 1.0, 1.0]) < 0.0 && t.distance([2.5, 1.8, 1.0]) > 0.0);
    }
}
