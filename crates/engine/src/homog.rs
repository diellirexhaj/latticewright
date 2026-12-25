//! Averaged stiffness of a cell that repeats in all directions.

use crate::cells::Cell;
use crate::element::{Law, isotropic, stiffness};
use crate::multigrid::{Level, Solver};
use crate::voxels::{Body, FULL, Field, Grid, field, share};
use rayon::prelude::*;

/// Filled share of each cube of one cell with n cubes per edge.
pub fn fill(cell: &Cell, wall: f64, n: usize) -> Vec<u8> {
    fill_with(n, |u| cell.distance(u, wall))
}

pub fn fill_with(n: usize, distance: impl Fn([f64; 3]) -> f64 + Sync) -> Vec<u8> {
    const M: usize = 4;
    let h = 1.0 / n as f64;
    (0..n * n * n)
        .into_par_iter()
        .map(|e| {
            let at = [e % n, e / n % n, e / n / n];
            let d = distance(at.map(|v| (v as f64 + 0.5) * h));
            // Far enough from the surface that no part of the cube can reach it.
            if d < -1.6 * h {
                return FULL;
            }
            if d > 1.6 * h {
                return 0;
            }
            // Each point counts for a small cube of its own with a soft edge, so that the share grows
            // smoothly with the wall.
            let w = h / M as f64;
            let sum: f64 = (0..M * M * M)
                .map(|q| {
                    let o = [q % M, q / M % M, q / M / M];
                    (0.5 - distance(std::array::from_fn(|a| at[a] as f64 * h + (o[a] as f64 + 0.5) * w)) / w).clamp(0.0, 1.0)
                })
                .sum();
            (sum / (M * M * M) as f64 * FULL as f64).round() as u8
        })
        .collect()
}

/// Mean strain of a cube of edge h from its corners: xx yy zz yz zx xy.
pub fn strain(u: &Field<f64>, c: &[u32; 8], h: f64) -> [f64; 6] {
    let mut g = [[0.0; 3]; 3];
    for (n, c) in c.iter().enumerate() {
        for (p, g) in g.iter_mut().enumerate() {
            let v = u[p][*c as usize];
            for (a, g) in g.iter_mut().enumerate() {
                *g += if n >> a & 1 == 1 { v } else { -v };
            }
        }
    }
    let f = 1.0 / (4.0 * h);
    [g[0][0] * f, g[1][1] * f, g[2][2] * f, (g[1][2] + g[2][1]) * f, (g[2][0] + g[0][2]) * f, (g[0][1] + g[1][0]) * f]
}

pub fn stress(c: &Law, e: &[f64; 6]) -> [f64; 6] {
    std::array::from_fn(|i| (0..6).map(|j| c[i][j] * e[j]).sum())
}

/// What a cell feels like from far away.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Averaged {
    /// For a solid with E = 1.
    pub c: Law,
    pub density: f64,
    /// Steps of the solver, over all load cases.
    pub steps: usize,
    /// What was left of the load after each step of the first pull.
    #[serde(default)]
    pub trace: Vec<f64>,
    pub cubes: usize,
}

/// Pulls (0 to 2) or shears (3 to 5) a cell that repeats. Returns the averaged stresses, and what was
/// left of the load after each step of the solver. The edge of the cell is 1.
pub fn pulls(grid: [usize; 3], fill: &[u8], nu: f64, inner: bool, tolerance: f64, ways: &[usize]) -> Vec<([f64; 6], Vec<f64>)> {
    let law = isotropic(1.0, nu);
    let (k, _) = stiffness(&law, inner);
    let grid = Grid { n: grid, h: 1.0 / grid[0] as f64, lo: [0.0; 3] };
    let volume = grid.len() as f64;
    ways.par_iter()
        .map(|way| {
            let way = *way;
            let body = Body::new(grid.clone(), fill, true);
            let mut e0 = [0.0; 6];
            e0[way] = 1.0;
            let s0 = stress(&law, &e0);
            let h = grid.h;
            let mut f = field::<f64>(body.nn);
            body.each(|e, _, c| {
                let a = share(body.fill[e]) * h * h / 4.0;
                for (n, c) in c.iter().enumerate() {
                    let s = |b: usize| if n >> b & 1 == 1 { a } else { -a };
                    let c = *c as usize;
                    f[0][c] -= s(0) * s0[0] + s(1) * s0[5] + s(2) * s0[4];
                    f[1][c] -= s(0) * s0[5] + s(1) * s0[1] + s(2) * s0[3];
                    f[2][c] -= s(0) * s0[4] + s(1) * s0[3] + s(2) * s0[2];
                }
            });
            let mut u = field::<f64>(body.nn);
            let mut solver = Solver::new(Level::same(body, &k, &[]), &[]);
            let trace = solver.solve(&f, &mut u, tolerance, 400, &mut |_, _| true);
            let mut sum = [0.0; 6];
            let body = &solver.levels[0].body;
            body.each(|e, _, c| {
                let mut s = strain(&u, c, h);
                s[way] += 1.0;
                let s = stress(&law, &s);
                (0..6).for_each(|i| sum[i] += s[i] * share(body.fill[e]));
            });
            (sum.map(|v| v / volume), trace.steps)
        })
        .collect()
}

/// The full stiffness of a cell from all six ways.
pub fn average(grid: [usize; 3], fill: &[u8], nu: f64, inner: bool, tolerance: f64) -> Averaged {
    let runs = pulls(grid, fill, nu, inner, tolerance, &[0, 1, 2, 3, 4, 5]);
    let mut c = [[0.0; 6]; 6];
    for i in 0..6 {
        for j in 0..6 {
            c[i][j] = 0.5 * (runs[i].0[j] + runs[j].0[i]);
        }
    }
    Averaged {
        c,
        density: fill.iter().map(|f| share(*f)).sum::<f64>() / fill.len() as f64,
        steps: runs.iter().map(|r| r.1.len()).sum(),
        trace: runs[0].1.clone(),
        cubes: fill.iter().filter(|f| **f > 0).count(),
    }
}

impl Averaged {
    /// Stiffness when pulled along each axis.
    pub fn pull(&self) -> [f64; 3] {
        let s = inverse(&self.c);
        [0, 1, 2].map(|i| 1.0 / s[i][i])
    }
}

/// Inverse of a symmetric 6 x 6 matrix.
pub fn inverse(c: &Law) -> Law {
    let mut a = *c;
    let mut b: Law = std::array::from_fn(|i| std::array::from_fn(|j| f64::from(i == j)));
    for p in 0..6 {
        let best = (p..6).max_by(|i, j| a[*i][p].abs().total_cmp(&a[*j][p].abs())).unwrap_or(p);
        a.swap(p, best);
        b.swap(p, best);
        let d = 1.0 / a[p][p];
        (0..6).for_each(|k| {
            a[p][k] *= d;
            b[p][k] *= d;
        });
        for r in (0..6).filter(|r| *r != p) {
            let f = a[r][p];
            for k in 0..6 {
                a[r][k] -= f * a[p][k];
                b[r][k] -= f * b[p][k];
            }
        }
    }
    b
}
