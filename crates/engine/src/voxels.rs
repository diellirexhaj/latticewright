//! A body made of equal cubes, some of them only partly filled, and the product of its stiffness
//! with a movement.
//!
//! Nothing is stored per cube but its filled share. Cubes that lie side by side along x form a run,
//! and so do their corners. That keeps the memory small and lets the processor take eight cubes at
//! a time.

use crate::element::Blocks;
use crate::real::Real;
use rayon::prelude::*;

/// A box of equal cubes. Numbers run along x first, then y, then z.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Grid {
    pub n: [usize; 3],
    pub h: f64,
    pub lo: [f64; 3],
}

impl Grid {
    /// The smallest grid with cubes of size h that covers a box, with one row to spare.
    pub fn around(lo: [f64; 3], hi: [f64; 3], h: f64) -> Self {
        let n = std::array::from_fn(|a| ((hi[a] - lo[a]) / h - 1e-6).ceil().max(1.0) as usize + 2);
        // Centred, so that a symmetric part gets a symmetric grid.
        let lo = std::array::from_fn(|a| (lo[a] + hi[a]) / 2.0 - n[a] as f64 * h / 2.0);
        Self { n, h, lo }
    }

    pub fn len(&self) -> usize {
        self.n[0] * self.n[1] * self.n[2]
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn index(&self, i: usize, j: usize, k: usize) -> usize {
        i + self.n[0] * (j + self.n[1] * k)
    }

    pub fn place(&self, e: usize) -> [usize; 3] {
        let (r, i) = (e / self.n[0], e % self.n[0]);
        [i, r % self.n[1], r / self.n[1]]
    }

    pub fn centre(&self, i: usize, j: usize, k: usize) -> [f64; 3] {
        [self.lo[0] + (i as f64 + 0.5) * self.h, self.lo[1] + (j as f64 + 0.5) * self.h, self.lo[2] + (k as f64 + 0.5) * self.h]
    }

    pub fn corner(&self, i: usize, j: usize, k: usize) -> [f64; 3] {
        [self.lo[0] + i as f64 * self.h, self.lo[1] + j as f64 * self.h, self.lo[2] + k as f64 * self.h]
    }
}

/// A fill of one.
pub const FULL: u8 = 255;

pub fn share(fill: u8) -> f64 {
    fill as f64 / FULL as f64
}

/// One number for each axis and corner.
pub type Field<T> = [Vec<T>; 3];

pub fn field<T: Real>(n: usize) -> Field<T> {
    std::array::from_fn(|_| vec![T::default(); n])
}

/// Cubes side by side along x.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub at: [u32; 3],
    pub len: u32,
    /// Number of its first cube.
    pub first: u32,
    /// Lower corners along x of its first cube, at (y, z), (y + 1, z), (y, z + 1), (y + 1, z + 1).
    pub near: [u32; 4],
    /// The upper ones. They only differ from near + 1 where a repeating body starts again.
    pub far: [u32; 4],
}

/// Corners side by side along x.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub from: u32,
    pub len: u32,
    pub first: u32,
}

/// Layers that one thread handles at a time. Chunks with even numbers never touch the same corners,
/// neither do those with odd numbers.
#[derive(Clone)]
pub struct Chunks {
    pub layers: Vec<[usize; 2]>,
    /// First corner of each layer of corners.
    pub nodes: Vec<u32>,
    /// The body repeats, its last layer writes into the first one.
    pub wrap: bool,
}

impl Chunks {
    pub fn new(work: &[u32], nodes: Vec<u32>, wrap: bool) -> Self {
        let count = work.len() - 1;
        if wrap {
            return Self { layers: vec![[0, count]], nodes, wrap };
        }
        let total = work[count] as usize;
        let goal = (total / (rayon::current_num_threads() * 6)).max(1);
        let (mut layers, mut start) = (Vec::new(), 0);
        for k in 0..count {
            if (work[k + 1] - work[start]) as usize >= goal || k + 1 == count {
                layers.push([start, k + 1]);
                start = k + 1;
            }
        }
        Self { layers, nodes, wrap }
    }

    /// Runs `work` for all chunks. It gets the layers, the number of the first corner it may write
    /// to, and these corners.
    pub fn scatter<T: Real>(&self, out: &mut Field<T>, work: impl Fn([usize; 2], usize, &mut [&mut [T]; 3]) + Sync) {
        if self.wrap || self.layers.len() < 3 {
            let [x, y, z] = out;
            for l in &self.layers {
                work(*l, 0, &mut [&mut x[..], &mut y[..], &mut z[..]]);
            }
            return;
        }
        for colour in 0..2 {
            let mut parts = Vec::with_capacity(self.layers.len() / 2 + 1);
            let [mut x, mut y, mut z] = out.each_mut().map(|v| &mut v[..]);
            let mut done = 0;
            for l in self.layers.iter().skip(colour).step_by(2) {
                let (from, to) = (self.nodes[l[0]] as usize, self.nodes[l[1] + 1] as usize);
                let part = [&mut x, &mut y, &mut z].map(|v| take(v, from - done, to - from));
                done = to;
                parts.push((*l, from, part));
            }
            parts.into_par_iter().for_each(|(l, from, mut part)| work(l, from, &mut part));
        }
    }
}

/// Cuts a piece out of a slice and leaves what comes after it.
pub fn take<'a, T>(rest: &mut &'a mut [T], skip: usize, len: usize) -> &'a mut [T] {
    let (part, after) = std::mem::take(rest).split_at_mut(skip).1.split_at_mut(len);
    *rest = after;
    part
}

#[derive(Clone)]
pub struct Body {
    pub grid: Grid,
    pub wrap: bool,
    /// Filled share of every cube that holds material.
    pub fill: Vec<u8>,
    pub runs: Vec<Run>,
    /// First run of each layer.
    pub run_layers: Vec<u32>,
    pub rows: Vec<Row>,
    /// First entry of `rows` for each line of corners along x.
    pub lines: Vec<u32>,
    pub chunks: Chunks,
    /// Number of corners.
    pub nn: usize,
}

const NONE: u32 = u32::MAX;

impl Body {
    /// Takes every cube that is not empty. `wrap`: the right side touches the left side again, and
    /// so on for all three axes.
    pub fn new(grid: Grid, fill: &[u8], wrap: bool) -> Self {
        let [nx, ny, nz] = grid.n;
        let corners = if wrap { [nx, ny, nz] } else { [nx + 1, ny + 1, nz + 1] };
        let (mut rows, mut lines, mut node_layers) = (Vec::new(), Vec::with_capacity(corners[1] * corners[2] + 1), Vec::with_capacity(nz + 2));
        let mut nn = 0u32;
        let mut used = vec![false; corners[0]];
        for k in 0..corners[2] {
            node_layers.push(nn);
            for j in 0..corners[1] {
                lines.push(rows.len() as u32);
                used.fill(false);
                let mut any = false;
                for (dj, dk) in [(1, 1), (0, 1), (1, 0), (0, 0)] {
                    let (j, k) = if wrap { ((j + ny - dj) % ny, (k + nz - dk) % nz) } else { (j.wrapping_sub(dj), k.wrapping_sub(dk)) };
                    if j >= ny || k >= nz {
                        continue;
                    }
                    let start = grid.index(0, j, k);
                    for (i, f) in fill[start..start + nx].iter().enumerate() {
                        if *f > 0 {
                            any = true;
                            used[i] = true;
                            used[(i + 1) % corners[0]] = true;
                        }
                    }
                }
                if !any {
                    continue;
                }
                let mut i = 0;
                while i < used.len() {
                    let from = i;
                    while i < used.len() && used[i] {
                        i += 1;
                    }
                    if i > from {
                        rows.push(Row { from: from as u32, len: (i - from) as u32, first: nn });
                        nn += (i - from) as u32;
                    }
                    i += 1;
                }
            }
        }
        node_layers.push(nn);
        if !wrap {
            // Chunks look up the end of the layer above them.
            node_layers.push(nn);
        }
        lines.push(rows.len() as u32);

        let find = |i: usize, j: usize, k: usize| {
            let (i, j, k) = (i % corners[0], j % corners[1], k % corners[2]);
            let l = j + corners[1] * k;
            let part = &rows[lines[l] as usize..lines[l + 1] as usize];
            let r = part[part.partition_point(|r| (r.from + r.len) as usize <= i)];
            r.first + i as u32 - r.from
        };
        let (mut runs, mut run_layers, mut shares, mut work) = (Vec::new(), vec![0], Vec::new(), vec![0]);
        for k in 0..nz {
            for j in 0..ny {
                let start = grid.index(0, j, k);
                let line = &fill[start..start + nx];
                let mut i = 0;
                while i < nx {
                    if line[i] == 0 {
                        i += 1;
                        continue;
                    }
                    let from = i;
                    while i < nx && line[i] > 0 && !(wrap && i + 1 == nx && i > from) {
                        i += 1;
                    }
                    let near = std::array::from_fn(|c| find(from, j + (c & 1), k + (c >> 1)));
                    let far = std::array::from_fn(|c| find(from + 1, j + (c & 1), k + (c >> 1)));
                    runs.push(Run { at: [from as u32, j as u32, k as u32], len: (i - from) as u32, first: shares.len() as u32, near, far });
                    shares.extend_from_slice(&line[from..i]);
                }
            }
            run_layers.push(runs.len() as u32);
            work.push(shares.len() as u32);
        }
        shares.shrink_to_fit();
        runs.shrink_to_fit();
        rows.shrink_to_fit();
        let chunks = Chunks::new(&work, node_layers, wrap);
        Self { grid, wrap, fill: shares, runs, run_layers, rows, lines, chunks, nn: nn as usize }
    }

    pub fn len(&self) -> usize {
        self.fill.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fill.is_empty()
    }

    /// Volume of the material.
    pub fn volume(&self) -> f64 {
        self.fill.iter().map(|f| *f as u64).sum::<u64>() as f64 / FULL as f64 * self.grid.h.powi(3)
    }

    /// Calls f with the number, the place and the eight corners of every cube.
    pub fn each(&self, mut f: impl FnMut(usize, [usize; 3], &[u32; 8])) {
        for r in &self.runs {
            r.each(&mut f);
        }
    }

    /// Number of the corner at a place in the grid of corners, if it belongs to the body.
    pub fn node(&self, at: [usize; 3]) -> Option<usize> {
        let [_, my, mz] = self.corners();
        if at[1] >= my || at[2] >= mz {
            return None;
        }
        let part = self.line(at[1], at[2]);
        let r = part.get(part.partition_point(|r| (r.from + r.len) as usize <= at[0]))?;
        (r.from as usize <= at[0]).then(|| r.first as usize + at[0] - r.from as usize)
    }

    /// Runs of one layer of cubes.
    pub fn layer(&self, k: usize) -> &[Run] {
        &self.runs[self.run_layers[k] as usize..self.run_layers[k + 1] as usize]
    }

    /// Corners along x at one place in y and z.
    pub fn line(&self, j: usize, k: usize) -> &[Row] {
        let l = j + self.corners()[1] * k;
        &self.rows[self.lines[l] as usize..self.lines[l + 1] as usize]
    }

    pub fn bytes(&self) -> usize {
        self.fill.len() + self.runs.len() * size_of::<Run>() + self.rows.len() * size_of::<Row>() + 4 * self.lines.len()
    }

    /// How many corners there are along each axis.
    pub fn corners(&self) -> [usize; 3] {
        self.grid.n.map(|n| n + usize::from(!self.wrap))
    }

    /// Calls f with the number and the place of every corner.
    pub fn each_node(&self, mut f: impl FnMut(usize, [usize; 3])) {
        let [_, my, mz] = self.corners();
        for k in 0..mz {
            for j in 0..my {
                for r in self.line(j, k) {
                    for q in 0..r.len {
                        f((r.first + q) as usize, [(r.from + q) as usize, j, k]);
                    }
                }
            }
        }
    }

    /// Number of the cube at each place, for looking up neighbours.
    pub fn lookup(&self) -> Vec<u32> {
        let mut map = vec![NONE; self.grid.len()];
        for r in &self.runs {
            let start = self.grid.index(r.at[0] as usize, r.at[1] as usize, r.at[2] as usize);
            for q in 0..r.len as usize {
                map[start + q] = r.first + q as u32;
            }
        }
        map
    }

    /// out += scale * K u, with the same stiffness for every cube, times its filled share.
    pub fn apply<T: Real>(&self, k: &Blocks, scale: f64, u: &Field<T>, out: &mut Field<T>) {
        let g = k.map(|b| b.map(|r| r.map(|v| T::of(v * scale / FULL as f64))));
        let arch = pulp::Arch::new();
        self.chunks.scatter(out, |layers, base, out| {
            let runs = &self.runs[self.run_layers[layers[0]] as usize..self.run_layers[layers[1]] as usize];
            arch.dispatch(
                #[inline(always)]
                || {
                    for r in runs {
                        along(r, &self.fill, &g, u, base, out);
                    }
                },
            );
        });
    }

    /// Sum of the filled shares around each corner. The diagonal of the matrix is this times one number.
    pub fn around(&self) -> Vec<f32> {
        let mut sum = vec![0u32; self.nn];
        self.each(|e, _, c| c.iter().for_each(|c| sum[*c as usize] += self.fill[e] as u32));
        sum.into_iter().map(|s| s as f32 / FULL as f32).collect()
    }
}

impl Run {
    #[inline]
    pub fn each(&self, f: &mut impl FnMut(usize, [usize; 3], &[u32; 8])) {
        let [i, j, k] = self.at.map(|v| v as usize);
        for q in 0..self.len {
            let c = std::array::from_fn(|n| if n & 1 == 0 { self.near[n >> 1] } else { self.far[n >> 1] } + q);
            f((self.first + q) as usize, [i + q as usize, j, k], &c);
        }
    }
}

/// So many cubes at a time.
const W: usize = 8;

/// One run: movements of the corners into sign patterns, eight small products, and back.
#[inline(always)]
fn along<T: Real>(run: &Run, fill: &[u8], g: &[[[T; 3]; 3]; 8], u: &Field<T>, base: usize, out: &mut [&mut [T]; 3]) {
    let len = run.len as usize;
    let mut q = 0;
    while q < len {
        let m = (len - q).min(W);
        let mut a = [T::default(); W];
        for (a, f) in a.iter_mut().zip(&fill[run.first as usize + q..run.first as usize + q + m]) {
            *a = T::of(*f as f64);
        }
        let at: [usize; 8] = std::array::from_fn(|n| if n & 1 == 0 { run.near[n >> 1] } else { run.far[n >> 1] } as usize + q);
        let mut hat = [[[T::default(); W]; 8]; 3];
        for p in 0..3 {
            for n in 0..8 {
                hat[p][n] = load(&u[p], at[n], m);
            }
            patterns(&mut hat[p]);
        }
        let mut res = [[[T::default(); W]; 8]; 3];
        for c in 0..8 {
            for p in 0..3 {
                let r = &mut res[p][c ^ (1 << p)];
                for l in 0..W {
                    r[l] = (g[c][p][0] * hat[0][c ^ 1][l] + g[c][p][1] * hat[1][c ^ 2][l] + g[c][p][2] * hat[2][c ^ 4][l]) * a[l];
                }
            }
        }
        for p in 0..3 {
            patterns(&mut res[p]);
            for n in 0..8 {
                store(out[p], at[n] - base, m, &res[p][n]);
            }
        }
        q += m;
    }
}

#[inline(always)]
fn load<T: Real>(v: &[T], at: usize, m: usize) -> [T; W] {
    // Reading beyond the run is harmless, these places count nothing.
    if let Some(s) = v.get(at..at + W) {
        let mut a = [T::default(); W];
        a.copy_from_slice(s);
        return a;
    }
    let mut a = [T::default(); W];
    a[..m].copy_from_slice(&v[at..at + m]);
    a
}

#[inline(always)]
fn store<T: Real>(v: &mut [T], at: usize, m: usize, a: &[T; W]) {
    if let Some(s) = v.get_mut(at..at + W) {
        for l in 0..W {
            s[l] += a[l];
        }
    } else {
        for (s, a) in v[at..at + m].iter_mut().zip(a) {
            *s += *a;
        }
    }
}

/// Sums and differences over the corners, one axis after the other.
#[inline(always)]
fn patterns<T: Real>(v: &mut [[T; W]; 8]) {
    for b in [1, 2, 4] {
        for n in 0..8 {
            if n & b == 0 {
                for l in 0..W {
                    let (x, y) = (v[n][l], v[n | b][l]);
                    v[n][l] = x + y;
                    v[n | b][l] = x - y;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::{blocks, isotropic, stiffness};

    fn noise(n: usize, seed: u64) -> impl Iterator<Item = f64> {
        let mut s = seed;
        (0..n).map(move |_| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 33) as f64 / (1u64 << 31) as f64
        })
    }

    #[test]
    fn product_is_the_sum_over_all_cubes() {
        for wrap in [false, true] {
            let grid = Grid { n: [23, 12, 40], h: 1.0, lo: [0.0; 3] };
            let fill: Vec<u8> = noise(grid.len(), 5).map(|v| if v < 0.5 { 0 } else { (v * 255.0) as u8 }).collect();
            let body = Body::new(grid.clone(), &fill, wrap);
            assert_eq!(body.len(), fill.iter().filter(|f| **f > 0).count());
            let (k, _) = stiffness(&isotropic(2.0, 0.3), true);
            let u: Field<f64> = std::array::from_fn(|a| noise(body.nn, 7 + a as u64).collect());
            let mut want = field::<f64>(body.nn);
            let mut seen = 0;
            body.each(|e, [i, j, l], c| {
                assert_eq!(body.fill[e], fill[grid.index(i, j, l)]);
                seen += 1;
                let m = body.corners();
                for (n, c) in c.iter().enumerate() {
                    let at = [(i + (n & 1)) % m[0], (j + (n >> 1 & 1)) % m[1], (l + (n >> 2)) % m[2]];
                    assert_eq!(body.node(at), Some(*c as usize));
                }
                for a in 0..24 {
                    let f: f64 = (0..24).map(|b| k[a][b] * u[b % 3][c[b / 3] as usize]).sum();
                    want[a % 3][c[a / 3] as usize] += 0.5 * share(body.fill[e]) * f;
                }
            });
            assert_eq!(seen, body.len());
            let mut got = field::<f64>(body.nn);
            body.apply(&blocks(&k), 0.5, &u, &mut got);
            for a in 0..3 {
                for (g, w) in got[a].iter().zip(&want[a]) {
                    assert!((g - w).abs() < 1e-12, "{g} {w}");
                }
            }
            let mut nodes = 0;
            body.each_node(|n, at| {
                assert_eq!((n, body.node(at)), (nodes, Some(n)));
                nodes += 1;
            });
            assert_eq!(nodes, body.nn);
        }
    }
}
