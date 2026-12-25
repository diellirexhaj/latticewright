//! Solves K u = f for a body of cubes.
//!
//! Conjugate gradients alone need thousands of steps, because every step carries a force only one
//! cube further. So each step is prepared on coarser and coarser grids, where the load crosses the
//! whole part at once. The matrices of these grids are built from the fine one (Galerkin), not from
//! an averaged material: walls that are thinner than a coarse cube keep their stiffness.

use crate::element::{Blocks, Matrix};
use crate::real::Real;
use crate::voxels::{Body, FULL, Field, Grid, field, take};
use rayon::prelude::*;

/// A symmetric 24 x 24 matrix as 13 diagonals that wrap around. The first and the last one hold
/// half of the value, since every pair is visited twice there.
const PACKED: usize = 312;

fn pack(k: &[[f64; 24]; 24], out: &mut [f32]) {
    for d in 0..13 {
        let f = if d == 0 || d == 12 { 0.5 } else { 1.0 };
        for i in 0..24 {
            out[d * 24 + i] = (f * k[i][(i + d) % 24]) as f32;
        }
    }
}

fn unpack(k: &[f32]) -> [[f64; 24]; 24] {
    let mut out = [[0.0; 24]; 24];
    for d in 0..13 {
        for i in 0..24 {
            let (v, j) = (k[d * 24 + i] as f64, (i + d) % 24);
            out[i][j] += v;
            out[j][i] += v;
        }
    }
    out
}

#[inline(always)]
fn times<T: Real>(k: &[f32], x: &[T; 48]) -> [T; 24] {
    let mut a = [T::default(); 24];
    let mut b = [T::default(); 48];
    for (d, row) in k.as_chunks::<24>().0.iter().enumerate().take(13) {
        let (Some(ahead), Some(back)) = (x[d..].first_chunk::<24>(), b[d..].first_chunk_mut::<24>()) else { continue };
        for i in 0..24 {
            let c = T::of(row[i] as f64);
            a[i] += c * ahead[i];
            back[i] += c * x[i];
        }
    }
    for i in 0..24 {
        a[i] += b[i] + b[i + 24];
    }
    a
}

/// How the corners of a fine cube at place `o` of `r` follow the corners of the coarse cube.
fn weights(o: [usize; 3], r: usize) -> [[f64; 8]; 8] {
    std::array::from_fn(|a| {
        std::array::from_fn(|b| {
            (0..3)
                .map(|p| {
                    let t = (o[p] + (a >> p & 1)) as f64 / r as f64;
                    if b >> p & 1 == 1 { t } else { 1.0 - t }
                })
                .product()
        })
    })
}

/// w' K w, for movements that are held (`held` has one bit per axis for each fine corner).
fn coarsen(k: &[[f64; 24]; 24], w: &[[f64; 8]; 8], held: &[u8; 8]) -> [[f64; 24]; 24] {
    let free = |i: usize| held[i / 3] >> (i % 3) & 1 == 0;
    let mut kw = [[0.0; 24]; 24];
    for i in (0..24).filter(|i| free(*i)) {
        for j in (0..24).filter(|j| free(*j)) {
            let v = k[i][j];
            for b in 0..8 {
                kw[i][3 * b + j % 3] += v * w[j / 3][b];
            }
        }
    }
    let mut out = [[0.0; 24]; 24];
    for i in (0..24).filter(|i| free(*i)) {
        for b in 0..8 {
            let f = w[i / 3][b];
            if f != 0.0 {
                for j in 0..24 {
                    out[3 * b + i % 3][j] += f * kw[i][j];
                }
            }
        }
    }
    out
}

enum Stiffness {
    /// The same for every cube, times its filled share.
    Same { blocks: Blocks, scale: f64, diagonal: Vec<f32> },
    /// Every cube has its own.
    Own { k: Vec<f32>, inverse: Vec<[f32; 6]> },
}

pub struct Level {
    pub body: Body,
    stiffness: Stiffness,
    /// Corners that are held, with one bit per axis.
    held: Vec<(u32, u8)>,
    /// Largest eigenvalue after division by the diagonal.
    top: f64,
    work: [Field<f32>; 4],
}

/// How much coarser the first grid below the finest is.
const JUMP: usize = 4;

impl Level {
    /// Cubes of one material. `k` belongs to a cube of edge 1.
    pub fn same(body: Body, k: &Matrix, held: &[u8]) -> Self {
        let blocks = crate::element::blocks(k);
        let scale = body.grid.h;
        let d = (k[0][0] * scale) as f32;
        let diagonal = body.around().into_iter().map(|a| if a > 0.0 { 1.0 / (a * d) } else { 0.0 }).collect();
        // No sum of cubes can be stiffer against its own diagonal than a single cube.
        let top = largest(k) / k[0][0];
        let held = sparse(held);
        Self { stiffness: Stiffness::Same { blocks, scale, diagonal }, held, top, work: Default::default(), body }
    }

    /// Cubes with their own matrices, given by a function of the number and place of the cube.
    pub fn own(body: Body, held: &[u8], of: impl Fn(usize, [usize; 3]) -> Matrix + Sync) -> Self {
        let mut k = vec![0f32; body.len() * PACKED];
        layers(&body, &mut k).into_par_iter().for_each(|(layer, k)| {
            let runs = body.layer(layer);
            let first = runs.first().map_or(0, |r| r.first as usize);
            for r in runs {
                r.each(&mut |e, at, c| {
                    let mut m = of(e, at);
                    let held: [u8; 8] = std::array::from_fn(|n| held.get(c[n] as usize).copied().unwrap_or(0));
                    if held.iter().any(|h| *h > 0) {
                        for i in 0..24 {
                            for j in 0..24 {
                                if held[i / 3] >> (i % 3) & 1 == 1 || held[j / 3] >> (j % 3) & 1 == 1 {
                                    m[i][j] = 0.0;
                                }
                            }
                        }
                    }
                    let e = e - first;
                    pack(&m, &mut k[e * PACKED..(e + 1) * PACKED]);
                });
            }
        });
        Self::finish(body, k, sparse(held))
    }

    fn finish(body: Body, k: Vec<f32>, held: Vec<(u32, u8)>) -> Self {
        let inverse = inverses(&body, &k);
        let mut level = Self { body, stiffness: Stiffness::Own { k, inverse }, held, top: 0.0, work: Default::default() };
        level.top = level.power() * 1.05;
        level
    }

    /// The next coarser grid.
    fn coarser(&self, held: &[u8]) -> Self {
        let r = if matches!(self.stiffness, Stiffness::Same { .. }) { JUMP } else { 2 };
        let fine = &self.body;
        let grid = Grid { n: fine.grid.n.map(|n| n.div_ceil(r)), h: fine.grid.h * r as f64, lo: fine.grid.lo };
        let mut occupied = vec![0u8; grid.len()];
        for run in &fine.runs {
            let [i, j, l] = run.at.map(|v| v as usize);
            let start = grid.index(i / r, j / r, l / r);
            occupied[start..=start + (i + run.len as usize - 1) / r - i / r].fill(1);
        }
        let body = Body::new(grid, &occupied, fine.wrap);
        drop(occupied);
        let map = body.lookup();
        let places: Vec<[[f64; 8]; 8]> = (0..r * r * r).map(|p| weights([p % r, p / r % r, p / r / r], r)).collect();
        // The matrices of a full cube at each place, for the finest grid.
        let mut ready = Vec::new();
        let mut one = [[0.0; 24]; 24];
        if let Stiffness::Same { blocks, scale, .. } = &self.stiffness {
            one = crate::element::from_blocks(blocks).map(|r| r.map(|v| v * scale));
            ready = vec![0f32; places.len() * PACKED];
            for (w, out) in places.iter().zip(ready.chunks_mut(PACKED)) {
                pack(&coarsen(&one, w, &[0; 8]), out);
            }
        }
        let mut k = vec![0f32; body.len() * PACKED];
        let arch = pulp::Arch::new();
        layers(&body, &mut k).into_par_iter().for_each(|(layer, k)| {
            let first = body.layer(layer).first().map_or(0, |r| r.first as usize);
            for l in layer * r..((layer + 1) * r).min(fine.grid.n[2]) {
                for run in fine.layer(l) {
                    run.each(&mut |e, [x, y, z], c| {
                        let to = map[body.grid.index(x / r, y / r, z / r)] as usize - first;
                        let out = &mut k[to * PACKED..(to + 1) * PACKED];
                        let p = x % r + r * (y % r + r * (z % r));
                        let held: [u8; 8] = std::array::from_fn(|n| held.get(c[n] as usize).copied().unwrap_or(0));
                        let holds = held.iter().any(|h| *h > 0);
                        match &self.stiffness {
                            Stiffness::Same { .. } => {
                                let a = fine.fill[e] as f32 / FULL as f32;
                                if holds {
                                    let mut m = [0f32; PACKED];
                                    pack(&coarsen(&one, &places[p], &held), &mut m);
                                    out.iter_mut().zip(&m).for_each(|(o, m)| *o += a * m);
                                } else {
                                    let m = &ready[p * PACKED..(p + 1) * PACKED];
                                    arch.dispatch(
                                        #[inline(always)]
                                        || out.iter_mut().zip(m).for_each(|(o, m)| *o += a * m),
                                    );
                                }
                            }
                            // Held movements are already empty in these matrices.
                            Stiffness::Own { k, .. } => {
                                let mut m = [0f32; PACKED];
                                pack(&coarsen(&unpack(&k[e * PACKED..(e + 1) * PACKED]), &places[p], &[0; 8]), &mut m);
                                out.iter_mut().zip(&m).for_each(|(o, m)| *o += m);
                            }
                        }
                    });
                }
            }
        });
        Self::finish(body, k, Vec::new())
    }

    /// out += f * K u
    pub fn apply<T: Real>(&self, f: f64, u: &Field<T>, out: &mut Field<T>) {
        match &self.stiffness {
            Stiffness::Same { blocks, scale, .. } => self.body.apply(blocks, f * scale, u, out),
            Stiffness::Own { k, .. } => {
                let arch = pulp::Arch::new();
                let f = T::of(f);
                self.body.chunks.scatter(out, |layers, base, out| {
                    let runs = &self.body.runs[self.body.run_layers[layers[0]] as usize..self.body.run_layers[layers[1]] as usize];
                    arch.dispatch(
                        #[inline(always)]
                        || {
                            for r in runs {
                                for q in 0..r.len as usize {
                                    let at: [usize; 8] = std::array::from_fn(|n| if n & 1 == 0 { r.near[n >> 1] } else { r.far[n >> 1] } as usize + q);
                                    let mut x = [T::default(); 48];
                                    for n in 0..8 {
                                        for p in 0..3 {
                                            let v = u[p][at[n]] * f;
                                            x[3 * n + p] = v;
                                            x[3 * n + p + 24] = v;
                                        }
                                    }
                                    let e = r.first as usize + q;
                                    let y = times(&k[e * PACKED..(e + 1) * PACKED], &x);
                                    for n in 0..8 {
                                        for p in 0..3 {
                                            out[p][at[n] - base] += y[3 * n + p];
                                        }
                                    }
                                }
                            }
                        },
                    );
                });
            }
        }
        for (n, m) in &self.held {
            for (p, out) in out.iter_mut().enumerate() {
                if m >> p & 1 == 1 {
                    out[*n as usize] = T::default();
                }
            }
        }
    }

    /// d = a * d + b * r / diagonal, and z += d
    fn relax(&self, a: f32, b: f32, r: &Field<f32>, d: &mut Field<f32>, z: &mut Field<f32>) {
        const N: usize = 1 << 14;
        let [dx, dy, dz] = d;
        let [zx, zy, zz] = z;
        let arch = pulp::Arch::new();
        let parts = (dx.par_chunks_mut(N), dy.par_chunks_mut(N), dz.par_chunks_mut(N), zx.par_chunks_mut(N), zy.par_chunks_mut(N), zz.par_chunks_mut(N));
        parts.into_par_iter().enumerate().for_each(|(c, (dx, dy, dz, zx, zy, zz))| {
            let s = c * N;
            let (d, z) = ([dx, dy, dz], [zx, zy, zz]);
            match &self.stiffness {
                Stiffness::Same { diagonal, .. } => {
                    for ((d, z), r) in d.into_iter().zip(z).zip(r) {
                        let (r, g) = (&r[s..s + d.len()], &diagonal[s..s + d.len()]);
                        arch.dispatch(
                            #[inline(always)]
                            || {
                                for (((d, z), r), g) in d.iter_mut().zip(z).zip(r).zip(g) {
                                    *d = a * *d + b * r * g;
                                    *z += *d;
                                }
                            },
                        );
                    }
                }
                Stiffness::Own { inverse, .. } => {
                    for i in 0..d[0].len() {
                        let g = &inverse[s + i];
                        let [x, y, w] = [r[0][s + i], r[1][s + i], r[2][s + i]];
                        let v = [g[0] * x + g[5] * y + g[4] * w, g[5] * x + g[1] * y + g[3] * w, g[4] * x + g[3] * y + g[2] * w];
                        for p in 0..3 {
                            d[p][i] = a * d[p][i] + b * v[p];
                            z[p][i] += d[p][i];
                        }
                    }
                }
            }
        });
    }

    /// Largest eigenvalue of the matrix divided by its diagonal, from below.
    fn power(&self) -> f64 {
        let n = self.body.nn;
        let mut v: Field<f32> = std::array::from_fn(|p| (0..n).map(|i| ((i * 7919 + p * 104729) % 1009) as f32 / 1009.0 - 0.5).collect());
        let mut top = 1.0;
        for _ in 0..12 {
            let mut av = field::<f32>(n);
            self.apply(1.0, &v, &mut av);
            let (mut w, mut d) = (field::<f32>(n), field::<f32>(n));
            self.relax(0.0, 1.0, &av, &mut d, &mut w);
            let size = dot(&w, &w).sqrt();
            let before = dot(&v, &v).sqrt();
            if !(size > 0.0) {
                break;
            }
            top = size / before;
            w.iter_mut().flatten().for_each(|x| *x /= size as f32);
            v = w;
        }
        top
    }

    /// Smooths out what is short: a polynomial of the matrix that is small on the upper part of the
    /// spectrum. On entry `res` is what is missing; `last` asks to keep it up to date.
    fn smooth(&self, steps: usize, reach: f64, res: &mut Field<f32>, d: &mut Field<f32>, z: &mut Field<f32>, last: bool) {
        let (hi, lo) = (self.top, self.top / reach);
        let (mid, half) = ((hi + lo) / 2.0, (hi - lo) / 2.0);
        let sigma = mid / half;
        let mut rho = 1.0 / sigma;
        self.relax(0.0, (1.0 / mid) as f32, res, d, z);
        for s in 1..=steps {
            if s < steps || last {
                self.apply(-1.0, d, res);
                self.clear(res);
            }
            if s < steps {
                let next = 1.0 / (2.0 * sigma - rho);
                self.relax((next * rho) as f32, (2.0 * next / half) as f32, res, d, z);
                rho = next;
            }
        }
    }

    fn clear(&self, v: &mut Field<f32>) {
        for (n, m) in &self.held {
            for (p, v) in v.iter_mut().enumerate() {
                if m >> p & 1 == 1 {
                    v[*n as usize] = 0.0;
                }
            }
        }
    }

    fn bytes(&self) -> usize {
        let own = match &self.stiffness {
            Stiffness::Same { diagonal, .. } => 4 * diagonal.len(),
            Stiffness::Own { k, inverse } => 4 * k.len() + 24 * inverse.len(),
        };
        own + self.body.bytes()
    }
}

fn sparse(held: &[u8]) -> Vec<(u32, u8)> {
    held.iter().enumerate().filter(|(_, h)| **h > 0).map(|(n, h)| (n as u32, *h)).collect()
}

/// The part of `k` that belongs to each layer of cubes.
fn layers<'a>(body: &Body, k: &'a mut [f32]) -> Vec<(usize, &'a mut [f32])> {
    let mut rest = k;
    (0..body.grid.n[2])
        .map(|l| {
            let count: usize = body.layer(l).iter().map(|r| r.len as usize).sum();
            (l, take(&mut rest, 0, count * PACKED))
        })
        .filter(|(_, k)| !k.is_empty())
        .collect()
}

/// Largest eigenvalue of a symmetric matrix.
fn largest(k: &Matrix) -> f64 {
    let mut v: [f64; 24] = std::array::from_fn(|i| ((i * 7 % 11) as f64 - 4.7) / 5.0);
    let mut top = 0.0;
    for _ in 0..500 {
        let w: [f64; 24] = std::array::from_fn(|i| k[i].iter().zip(&v).map(|(a, b)| a * b).sum());
        top = w.iter().map(|x| x * x).sum::<f64>().sqrt();
        v = w.map(|x| x / top);
    }
    top
}

/// Inverse of the 3 x 3 block on the diagonal for every corner.
fn inverses(body: &Body, k: &[f32]) -> Vec<[f32; 6]> {
    let mut sum = vec![[0f64; 6]; body.nn];
    body.each(|e, _, c| {
        let k = &k[e * PACKED..(e + 1) * PACKED];
        for (n, c) in c.iter().enumerate() {
            let at = |i: usize, j: usize| k[(j - i) * 24 + 3 * n + i] as f64;
            let s = &mut sum[*c as usize];
            for i in 0..3 {
                s[i] += 2.0 * at(i, i);
            }
            s[3] += at(1, 2);
            s[4] += at(0, 2);
            s[5] += at(0, 1);
        }
    });
    sum.into_iter()
        .map(|s| {
            // A direction in which nothing pulls back stays where it is.
            let top = s[0].max(s[1]).max(s[2]);
            let free = |i: usize| s[i] > 1e-9 * top;
            let [a, b, c] = [0, 1, 2].map(|i| if free(i) { s[i] } else { 1.0 });
            let off = |v: f64, i: usize, j: usize| if free(i) && free(j) { v } else { 0.0 };
            let (d, e, f) = (off(s[3], 1, 2), off(s[4], 0, 2), off(s[5], 0, 1));
            let det = a * (b * c - d * d) - f * (f * c - d * e) + e * (f * d - b * e);
            if !(det > 1e-12 * a * b * c) {
                return [0, 1, 2, 3, 4, 5].map(|i| if i < 3 && free(i) { (1.0 / s[i]) as f32 } else { 0.0 });
            }
            let g = |v: f64, i: usize, j: usize| if free(i) && free(j) { (v / det) as f32 } else { 0.0 };
            [g(b * c - d * d, 0, 0), g(a * c - e * e, 1, 1), g(a * b - f * f, 2, 2), g(e * f - a * d, 1, 2), g(f * d - b * e, 0, 2), g(d * e - f * c, 0, 1)]
        })
        .collect()
}

pub fn dot<T: Real>(a: &Field<T>, b: &Field<T>) -> f64 {
    let one = |a: &Vec<T>, b: &Vec<T>| -> f64 {
        let arch = pulp::Arch::new();
        let part = |(a, b): (&[T], &[T])| {
            arch.dispatch(
                #[inline(always)]
                || {
                    let mut s = [0f64; 8];
                    let (a8, ar) = a.as_chunks::<8>();
                    let (b8, br) = b.as_chunks::<8>();
                    for (x, y) in a8.iter().zip(b8) {
                        for l in 0..8 {
                            s[l] += x[l].f64() * y[l].f64();
                        }
                    }
                    s.iter().sum::<f64>() + ar.iter().zip(br).map(|(x, y)| x.f64() * y.f64()).sum::<f64>()
                },
            )
        };
        // Summed up in a fixed order, so that the answer is the same every time.
        let parts: Vec<f64> = a.par_chunks(1 << 15).zip(b.par_chunks(1 << 15)).map(part).collect();
        parts.iter().sum()
    };
    (0..3).map(|p| one(&a[p], &b[p])).sum()
}

/// Lines of the coarse corners around a line of fine corners, with their shares.
fn around(coarse: &Body, r: usize, j: usize, k: usize) -> [(usize, f32); 4] {
    let [_, my, mz] = coarse.corners();
    let (u, v) = ((j % r) as f32 / r as f32, (k % r) as f32 / r as f32);
    std::array::from_fn(|c| {
        let (b, a) = (c & 1, c >> 1);
        let w = if b == 1 { u } else { 1.0 - u } * if a == 1 { v } else { 1.0 - v };
        ((j / r + b) % my + my * ((k / r + a) % mz), w)
    })
}

/// fine += what the coarse grid found
fn lift(coarse: &Body, fine: &Body, r: usize, from: &Field<f32>, to: &mut Field<f32>) {
    let [_, my, mz] = fine.corners();
    let wide = coarse.corners()[0];
    let mut rest = to.each_mut().map(|v| &mut v[..]);
    let mut jobs = Vec::with_capacity(mz);
    for k in 0..mz {
        let count = (fine.chunks.nodes[k + 1] - fine.chunks.nodes[k]) as usize;
        let [x, y, z] = &mut rest;
        jobs.push((k, [take(x, 0, count), take(y, 0, count), take(z, 0, count)]));
    }
    jobs.into_par_iter().for_each(|(k, to)| {
        let base = fine.chunks.nodes[k] as usize;
        let mut buffer = vec![[0f32; 3]; wide + 2];
        for j in 0..my {
            let rows = fine.line(j, k);
            if rows.is_empty() {
                continue;
            }
            buffer.fill([0.0; 3]);
            for (l, w) in around(coarse, r, j, k) {
                if w > 0.0 {
                    for row in &coarse.rows[coarse.lines[l] as usize..coarse.lines[l + 1] as usize] {
                        for q in 0..row.len as usize {
                            let b = &mut buffer[row.from as usize + q];
                            for p in 0..3 {
                                b[p] += w * from[p][row.first as usize + q];
                            }
                        }
                    }
                }
            }
            if coarse.wrap {
                buffer[wide] = buffer[0];
            }
            for row in rows {
                for q in 0..row.len as usize {
                    let i = row.from as usize + q;
                    let (a, b, t) = (buffer[i / r], buffer[i / r + 1], (i % r) as f32 / r as f32);
                    for p in 0..3 {
                        to[p][row.first as usize + q - base] += a[p] + (b[p] - a[p]) * t;
                    }
                }
            }
        }
    });
}

/// The other way round: coarse += the forces of the fine grid
fn lower(fine: &Body, coarse: &Body, r: usize, from: &Field<f32>, to: &mut Field<f32>) {
    let [_, my, mz] = fine.corners();
    let wide = coarse.corners()[0];
    let count = coarse.grid.n[2] + usize::from(!coarse.wrap);
    let work = |big: usize, base: usize, to: &mut [&mut [f32]; 3]| {
        let mut buffer = vec![[0f32; 3]; wide + 2];
        for k in big * r..((big + 1) * r).min(mz) {
            for j in 0..my {
                let rows = fine.line(j, k);
                if rows.is_empty() {
                    continue;
                }
                buffer.fill([0.0; 3]);
                for row in rows {
                    for q in 0..row.len as usize {
                        let i = row.from as usize + q;
                        let t = (i % r) as f32 / r as f32;
                        for p in 0..3 {
                            let v = from[p][row.first as usize + q];
                            buffer[i / r][p] += v * (1.0 - t);
                            buffer[i / r + 1][p] += v * t;
                        }
                    }
                }
                if coarse.wrap {
                    let last = buffer[wide];
                    (0..3).for_each(|p| buffer[0][p] += last[p]);
                }
                for (l, w) in around(coarse, r, j, k) {
                    if w > 0.0 {
                        for row in &coarse.rows[coarse.lines[l] as usize..coarse.lines[l + 1] as usize] {
                            for q in 0..row.len as usize {
                                let b = buffer[row.from as usize + q];
                                for p in 0..3 {
                                    to[p][row.first as usize + q - base] += w * b[p];
                                }
                            }
                        }
                    }
                }
            }
        }
    };
    if coarse.wrap {
        let [x, y, z] = to;
        (0..count).for_each(|big| work(big, 0, &mut [&mut x[..], &mut y[..], &mut z[..]]));
        return;
    }
    // Two neighbouring coarse layers share corners, so every other one runs at the same time.
    let nodes = &coarse.chunks.nodes;
    for colour in 0..2 {
        let mut rest = to.each_mut().map(|v| &mut v[..]);
        let (mut done, mut jobs) = (0, Vec::new());
        for big in (colour..count).step_by(2) {
            let (a, b) = (nodes[big] as usize, nodes[(big + 2).min(nodes.len() - 1)] as usize);
            let [x, y, z] = &mut rest;
            jobs.push((big, a, [take(x, a - done, b - a), take(y, a - done, b - a), take(z, a - done, b - a)]));
            done = b;
        }
        jobs.into_par_iter().for_each(|(big, base, mut to)| work(big, base, &mut to));
    }
}

/// The coarsest grid, solved exactly.
struct Bottom {
    n: usize,
    /// Lower half, row by row.
    l: Vec<f64>,
    wrap: bool,
}

impl Bottom {
    fn new(level: &Level) -> Self {
        let n = 3 * level.body.nn;
        let mut a = vec![0f64; n * n];
        if let Stiffness::Own { k, .. } = &level.stiffness {
            level.body.each(|e, _, c| {
                let m = unpack(&k[e * PACKED..(e + 1) * PACKED]);
                for i in 0..24 {
                    for j in 0..24 {
                        a[(3 * c[i / 3] as usize + i % 3) * n + 3 * c[j / 3] as usize + j % 3] += m[i][j];
                    }
                }
            });
        }
        let top = (0..n).map(|i| a[i * n + i]).fold(0.0, f64::max).max(1e-300);
        for i in 0..n {
            // The matrix was rounded to short numbers, which may leave it a little below zero.
            a[i * n + i] += top * if a[i * n + i] > 1e-9 * top { 1e-6 } else { 1.0 };
            if level.body.wrap {
                // Nothing holds a repeating body, so moving it as a whole gets a price.
                (i % 3..n).step_by(3).for_each(|j| a[i * n + j] += top / n as f64);
            }
        }
        for i in 0..n {
            let (above, row) = a.split_at_mut(i * n);
            let row = &mut row[..n];
            for j in 0..=i {
                let other = if j < i { &above[j * n..j * n + n] } else { &[][..] };
                if j < i {
                    let s: f64 = row[..j].iter().zip(&other[..j]).map(|(a, b)| a * b).sum();
                    row[j] = (row[j] - s) / other[j];
                } else {
                    let s: f64 = row[..i].iter().map(|v| v * v).sum();
                    row[i] = (row[i] - s).max(1e-14 * top).sqrt();
                }
            }
        }
        Self { n, l: a, wrap: level.body.wrap }
    }

    fn solve(&self, r: &Field<f32>, z: &mut Field<f32>) {
        let n = self.n;
        // A repeating body may float: only what is left without the mean matters.
        let mean = |v: &[f32]| if self.wrap { v.iter().map(|x| *x as f64).sum::<f64>() / v.len() as f64 } else { 0.0 };
        let m = [0, 1, 2].map(|p| mean(&r[p]));
        let mut x: Vec<f64> = (0..n).map(|i| r[i % 3][i / 3] as f64 - m[i % 3]).collect();
        for i in 0..n {
            let row = &self.l[i * n..i * n + n];
            let s: f64 = row[..i].iter().zip(&x).map(|(a, b)| a * b).sum();
            x[i] = (x[i] - s) / row[i];
        }
        for i in (0..n).rev() {
            let row = &self.l[i * n..i * n + n];
            x[i] /= row[i];
            let v = x[i];
            x[..i].iter_mut().zip(row).for_each(|(x, a)| *x -= a * v);
        }
        for i in 0..n {
            z[i % 3][i / 3] = x[i] as f32;
        }
        let m = [0, 1, 2].map(|p| mean(&z[p]) as f32);
        z.iter_mut().zip(m).for_each(|(z, m)| z.iter_mut().for_each(|v| *v -= m));
    }
}

/// How the smoothing is done: steps and the part of the spectrum it covers, on the finest and on
/// all other grids.
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    pub fine: (usize, f64),
    pub coarse: (usize, f64),
}

impl Default for Tuning {
    fn default() -> Self {
        Self { fine: (4, 20.0), coarse: (3, 8.0) }
    }
}

pub struct Solver {
    pub levels: Vec<Level>,
    bottom: Bottom,
    pub tuning: Tuning,
}

/// What came out of a solve.
#[derive(Clone, Debug, Default)]
pub struct Trace {
    /// What was left of the load after each step, as a share of it.
    pub steps: Vec<f64>,
    /// The same, checked at the end with exact numbers.
    pub left: f64,
    pub stopped: bool,
}

/// So many corners are few enough to be solved exactly.
const FEW: usize = 220;

impl Solver {
    pub fn new(top: Level, held: &[u8]) -> Self {
        let mut levels = vec![top];
        loop {
            let last = &levels[levels.len() - 1];
            let own = matches!(last.stiffness, Stiffness::Own { .. });
            let odd = last.body.wrap && last.body.grid.n.iter().any(|n| n % 2 == 1);
            if own && (last.body.nn <= FEW || last.body.grid.n.iter().all(|n| *n < 2) || odd) {
                break;
            }
            let next = last.coarser(if levels.len() == 1 { held } else { &[] });
            levels.push(next);
        }
        let bottom = Bottom::new(&levels[levels.len() - 1]);
        for l in &mut levels[1..] {
            l.work = std::array::from_fn(|_| field(l.body.nn));
        }
        Self { levels, bottom, tuning: Tuning::default() }
    }

    /// Memory without the vectors of the finest grid.
    pub fn bytes(&self) -> usize {
        self.levels.iter().map(|l| l.bytes() + if l.work[0][0].is_empty() { 0 } else { 48 * l.body.nn }).sum::<usize>() + 8 * self.bottom.l.len()
    }

    /// z = an approximate answer to K z = r on a level.
    fn cycle(
        levels: &mut [Level],
        bottom: &Bottom,
        tuning: &Tuning,
        first: bool,
        r: &Field<f32>,
        z: &mut Field<f32>,
        res: &mut Field<f32>,
        d: &mut Field<f32>,
    ) {
        let Some((level, below)) = levels.split_first_mut() else { return };
        if below.is_empty() {
            bottom.solve(r, z);
            return;
        }
        let (steps, reach) = if first { tuning.fine } else { tuning.coarse };
        copy(r, res);
        z.par_iter_mut().for_each(|v| v.fill(0.0));
        level.smooth(steps, reach, res, d, z, true);
        let ratio = if matches!(level.stiffness, Stiffness::Same { .. }) { JUMP } else { 2 };
        let [mut cr, mut cz, mut cres, mut cd] = std::mem::take(&mut below[0].work);
        cr.iter_mut().for_each(|v| v.fill(0.0));
        lower(&level.body, &below[0].body, ratio, res, &mut cr);
        Self::cycle(below, bottom, tuning, false, &cr, &mut cz, &mut cres, &mut cd);
        lift(&below[0].body, &level.body, ratio, &cz, z);
        level.clear(z);
        below[0].work = [cr, cz, cres, cd];
        copy(r, res);
        level.apply(-1.0, z, res);
        level.smooth(steps, reach, res, d, z, false);
    }

    /// Improves `u` until what is left of the load is less than `tolerance` of it. `watch` hears
    /// about every step and may stop the work by saying false.
    pub fn solve(&mut self, f: &Field<f64>, u: &mut Field<f64>, tolerance: f64, most: usize, watch: &mut dyn FnMut(usize, f64) -> bool) -> Trace {
        let n = self.levels[0].body.nn;
        let size = dot(f, f).sqrt();
        let mut trace = Trace::default();
        if size == 0.0 {
            u.iter_mut().for_each(|v| v.fill(0.0));
            return trace;
        }
        let (mut r, mut z, mut p) = (field::<f32>(n), field::<f32>(n), field::<f32>(n));
        let (mut q, mut d) = (field::<f32>(n), field::<f32>(n));
        let tuning = self.tuning;
        // Steps run with short numbers, now and then the rest is worked out again with long ones.
        for _ in 0..8 {
            let left = self.rest(f, u, &mut r);
            trace.left = left / size;
            if trace.left < tolerance || trace.steps.len() >= most || trace.stopped {
                break;
            }
            // Short numbers are good for about five digits before the rest has to be renewed.
            let goal = (tolerance * 0.7).max(trace.left * 1e-5) * size;
            let mut rz = 0.0;
            p.iter_mut().for_each(|v| v.fill(0.0));
            while trace.steps.len() < most {
                Self::cycle(&mut self.levels, &self.bottom, &tuning, true, &r, &mut z, &mut q, &mut d);
                let new = dot(&r, &z);
                if !(new > 0.0) {
                    break;
                }
                let beta = if rz > 0.0 { (new / rz) as f32 } else { 0.0 };
                rz = new;
                blend(&z, beta, &mut p);
                q.par_iter_mut().for_each(|v| v.fill(0.0));
                self.levels[0].apply(1.0, &p, &mut q);
                let pq = dot(&p, &q);
                if !(pq > 0.0) {
                    break;
                }
                let alpha = rz / pq;
                add(alpha, &p, u);
                add(-alpha, &q, &mut r);
                let left = dot(&r, &r).sqrt();
                trace.steps.push(left / size);
                if !watch(trace.steps.len(), left / size) {
                    trace.stopped = true;
                    break;
                }
                if left < goal {
                    break;
                }
            }
        }
        trace
    }

    /// r = f - K u, worked out with long numbers. Returns its size.
    fn rest(&self, f: &Field<f64>, u: &Field<f64>, r: &mut Field<f32>) -> f64 {
        let mut long = f.clone();
        self.levels[0].apply(-1.0, u, &mut long);
        for (r, l) in r.iter_mut().zip(&long) {
            r.iter_mut().zip(l).for_each(|(r, l)| *r = *l as f32);
        }
        dot(&long, &long).sqrt()
    }
}

fn copy(from: &Field<f32>, to: &mut Field<f32>) {
    from.par_iter().zip(to).for_each(|(a, b)| b.copy_from_slice(a));
}

/// to = from + beta * to
fn blend(from: &Field<f32>, beta: f32, to: &mut Field<f32>) {
    for (a, b) in from.iter().zip(to) {
        b.par_chunks_mut(1 << 15).zip(a.par_chunks(1 << 15)).for_each(|(b, a)| b.iter_mut().zip(a).for_each(|(b, a)| *b = a + beta * *b));
    }
}

/// to += f * from
fn add<T: Real>(f: f64, from: &Field<f32>, to: &mut Field<T>) {
    for (a, b) in from.iter().zip(to) {
        b.par_chunks_mut(1 << 15).zip(a.par_chunks(1 << 15)).for_each(|(b, a)| b.iter_mut().zip(a).for_each(|(b, a)| *b += T::of(f * *a as f64)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_matrix_multiplies_like_the_full_one() {
        let mut k = [[0.0; 24]; 24];
        for i in 0..24 {
            for j in 0..=i {
                k[i][j] = ((i * 31 + j * 17) % 23) as f64 - 11.0;
                k[j][i] = k[i][j];
            }
        }
        let mut p = [0f32; PACKED];
        pack(&k, &mut p);
        assert_eq!(unpack(&p), k);
        let x: [f64; 24] = std::array::from_fn(|i| (i as f64 * 0.7).cos());
        let twice: [f64; 48] = std::array::from_fn(|i| x[i % 24]);
        let y = times(&p, &twice);
        for i in 0..24 {
            let want: f64 = (0..24).map(|j| k[i][j] * x[j]).sum();
            assert!((y[i] - want).abs() < 1e-9);
        }
    }
}
