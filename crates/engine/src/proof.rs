//! The calculation on the real walls: small cubes of the solid material, partly filled at the
//! surface. Nothing is averaged here.

use crate::averaged::mises;
use crate::element::{isotropic, stiffness};
use crate::grip::Grip;
use crate::homog::{strain, stress};
use crate::multigrid::{Level, Solver, Trace};
use crate::tables::NU;
use crate::vec3::V;
use crate::voxels::{Body, FULL, Field, Grid, field};
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Material {
    /// Stiffness in MPa.
    pub e: f64,
    /// Stress in MPa at which it stays bent.
    pub strength: f64,
    /// Pull in MPa that tears two printed layers apart.
    pub layers: f64,
    /// g/cm³.
    pub density: f64,
}

/// What a set of stresses looks like, without the places.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spread {
    /// Half, 99 % and 99.9 % of the material have less than this.
    pub half: f64,
    pub most: f64,
    pub nearly_all: f64,
    pub peak: f64,
    pub peak_at: V,
}

pub struct Proof {
    pub h: f64,
    pub cubes: usize,
    pub corners: usize,
    pub bytes: usize,
    /// Volume of the material in mm³.
    pub volume: f64,
    /// Pieces that hang on nothing, and their volume in mm³. They are left out.
    pub loose: (usize, f64),
    pub traces: Vec<Trace>,
    pub movement: Vec<f64>,
    pub top: Vec<f64>,
    /// Sum of the forces in the supports, for each case.
    pub support: Vec<V>,
    /// Stress and pull between the layers in MPa for each cube, the worst of all cases.
    pub stress: Vec<f32>,
    pub pull: Vec<f32>,
    pub stresses: Spread,
    pub pulls: Spread,
    pub body: Body,
    pub u: Vec<Field<f64>>,
}

/// A cube filled less than this is left out.
const LITTLE: u8 = 8;

/// Removes everything that is not connected with the largest piece through the sides of cubes.
/// Returns how many other pieces there were and how many full cubes they add up to.
pub fn only_largest(grid: &Grid, fill: &mut [u8]) -> (usize, f64) {
    let [nx, ny, nz] = grid.n;
    // Runs along x, joined with touching runs of the row before and the layer below.
    let mut runs: Vec<(u32, u32)> = Vec::new();
    let mut rows = vec![0u32];
    let mut parent: Vec<u32> = Vec::new();
    fn root(p: &mut [u32], mut i: u32) -> u32 {
        while p[i as usize] != i {
            p[i as usize] = p[p[i as usize] as usize];
            i = p[i as usize];
        }
        i
    }
    for row in 0..ny * nz {
        let line = &mut fill[row * nx..(row + 1) * nx];
        let mut i = 0;
        while i < nx {
            if line[i] < LITTLE {
                line[i] = 0;
                i += 1;
                continue;
            }
            let from = i;
            while i < nx && line[i] >= LITTLE {
                i += 1;
            }
            let me = runs.len() as u32;
            runs.push((from as u32, i as u32));
            parent.push(me);
            for before in [(row % ny > 0).then(|| row - 1), (row >= ny).then(|| row - ny)].into_iter().flatten() {
                for o in rows[before]..rows[before + 1] {
                    let (a, b) = runs[o as usize];
                    if a < i as u32 && b > from as u32 {
                        let (x, y) = (root(&mut parent, me), root(&mut parent, o));
                        parent[x.max(y) as usize] = x.min(y);
                    }
                }
            }
        }
        rows.push(runs.len() as u32);
    }
    let mut size = std::collections::HashMap::<u32, u64>::new();
    let of: Vec<u32> = (0..runs.len() as u32).map(|r| root(&mut parent, r)).collect();
    for row in 0..ny * nz {
        for r in rows[row]..rows[row + 1] {
            let (a, b) = runs[r as usize];
            *size.entry(of[r as usize]).or_default() += fill[row * nx + a as usize..row * nx + b as usize].iter().map(|f| *f as u64).sum::<u64>();
        }
    }
    let Some(main) = size.iter().max_by_key(|s| (*s.1, std::cmp::Reverse(*s.0))).map(|s| *s.0) else { return (0, 0.0) };
    for row in 0..ny * nz {
        for r in rows[row]..rows[row + 1] {
            if of[r as usize] != main {
                let (a, b) = runs[r as usize];
                fill[row * nx + a as usize..row * nx + b as usize].fill(0);
            }
        }
    }
    let rest: u64 = size.iter().filter(|s| *s.0 != main).map(|s| *s.1).sum();
    (size.len() - 1, rest as f64 / FULL as f64)
}

/// Memory for a calculation with so many cubes, all vectors and all coarser grids included.
/// Measured on lattices with walls of two to four cubes.
pub fn bytes(cubes: f64) -> f64 {
    190.0 * cubes
}

pub enum Step {
    /// The cubes are there: so many, and so many corners.
    Cubes(usize, usize),
    /// Case, step, and what is left of the load.
    Solve(usize, usize, f64),
}

/// `grip` says which corners are held and pushed. `start` gives movements to begin with, at a place,
/// for each case.
#[allow(clippy::too_many_arguments)]
pub fn solve(
    grid: Grid,
    mut fill: Vec<u8>,
    grip: &dyn Fn(&Body) -> Result<Grip, String>,
    material: &Material,
    layers: V,
    start: Option<&(dyn Fn(usize, V) -> V + Sync)>,
    tolerance: f64,
    watch: &mut dyn FnMut(Step) -> bool,
) -> Result<Proof, String> {
    let h = grid.h;
    let (pieces, rest) = only_largest(&grid, &mut fill);
    let body = Body::new(grid, &fill, false);
    drop(fill);
    if body.is_empty() {
        return Err("there is no material left".into());
    }
    let grip = grip(&body)?;
    let cases = grip.pulls.len();
    if !watch(Step::Cubes(body.len(), body.nn)) {
        return Err(crate::study::STOPPED.into());
    }
    let law = isotropic(material.e, NU);
    let (k, _) = stiffness(&law, true);
    let mut u: Vec<Field<f64>> = Vec::new();
    for case in 0..cases {
        let mut f = field(body.nn);
        if let Some(start) = start {
            body.each_node(|n, at| {
                let v = start(case, body.grid.corner(at[0], at[1], at[2]));
                (0..3).for_each(|a| f[a][n] = if grip.held[n] >> a & 1 == 1 { 0.0 } else { v[a] });
            });
        }
        u.push(f);
    }
    let mut solver = Solver::new(Level::same(body, &k, &grip.held), &grip.held);
    let mut out = Proof {
        h,
        cubes: solver.levels[0].body.len(),
        corners: solver.levels[0].body.nn,
        // Six short and two long numbers along three axes for each corner while it runs, and the movements.
        bytes: solver.bytes() + solver.levels[0].body.nn * (3 * (5 * 4 + 2 * 8) + 24 * (cases - 1)),
        volume: solver.levels[0].body.volume(),
        loose: (pieces, rest * h.powi(3)),
        traces: Vec::new(),
        movement: Vec::new(),
        top: Vec::new(),
        support: Vec::new(),
        stress: Vec::new(),
        pull: Vec::new(),
        stresses: Spread::default(),
        pulls: Spread::default(),
        body: Body::new(Grid { n: [1; 3], h, lo: [0.0; 3] }, &[0], false),
        u: Vec::new(),
    };
    for (case, u) in u.iter_mut().enumerate() {
        let f = grip.load(case);
        let trace = solver.solve(&f, u, tolerance, 600, &mut |s, l| watch(Step::Solve(case, s, l)));
        if trace.stopped {
            return Err(crate::study::STOPPED.into());
        }
        if !(trace.left < 1e-2) {
            return Err(format!("the calculation does not come to rest, {:.1} % of the load is left", 100.0 * trace.left));
        }
        out.traces.push(trace);
        out.movement.push(grip.movement(case, u));
        let n = u[0].len();
        out.top.push((0..n).into_par_iter().map(|n| (0..3).map(|a| u[a][n] * u[a][n]).sum::<f64>()).reduce(|| 0.0, f64::max).sqrt());
        // The supports push back with what the material pulls at them.
        let mut r = field::<f64>(n);
        solver.levels[0].body.apply(&crate::element::blocks(&k), h, u, &mut r);
        out.support.push(std::array::from_fn(|a| r[a].iter().zip(&grip.held).filter(|(_, h)| **h >> a & 1 == 1).map(|(r, _)| r).sum()));
    }
    out.body = solver.levels.swap_remove(0).body;
    drop(solver);
    (out.stress, out.pull) = stresses(&out.body, &u, &law, layers);
    out.stresses = spread(&out.body, &out.stress);
    out.pulls = spread(&out.body, &out.pull);
    out.u = u;
    Ok(out)
}

/// Stress by von Mises, and pull across the layers, in the middle of each cube, the worst of all movements.
pub fn stresses(body: &Body, u: &[Field<f64>], law: &crate::element::Law, layers: V) -> (Vec<f32>, Vec<f32>) {
    let mut both = vec![[0f32; 2]; body.len()];
    let mut parts: Vec<(usize, &mut [[f32; 2]])> = Vec::new();
    let mut rest = &mut both[..];
    for k in 0..body.grid.n[2] {
        let n = body.layer(k).iter().map(|r| r.len as usize).sum();
        let (a, b) = std::mem::take(&mut rest).split_at_mut(n);
        parts.push((k, a));
        rest = b;
    }
    parts.into_par_iter().for_each(|(k, out)| {
        let mut i = 0;
        for r in body.layer(k) {
            r.each(&mut |_, _, c| {
                for u in u {
                    let s = stress(law, &strain(u, c, body.grid.h));
                    let n = layers;
                    let across =
                        s[0] * n[0] * n[0] + s[1] * n[1] * n[1] + s[2] * n[2] * n[2] + 2.0 * (s[3] * n[1] * n[2] + s[4] * n[2] * n[0] + s[5] * n[0] * n[1]);
                    out[i][0] = out[i][0].max(mises(&s) as f32);
                    out[i][1] = out[i][1].max(across as f32);
                }
                i += 1;
            });
        }
    });
    (both.iter().map(|b| b[0]).collect(), both.iter().map(|b| b[1]).collect())
}

/// Stress at a point of the surface. The numbers in the middle of partly filled cubes are far too
/// high and those of the first full ones too low, so a curved surface (all terms up to the second
/// power) is laid through all cubes that are at least half full, and read at the point.
/// `mirror`: the body goes on behind the lower side of the grid, for models of one half or quarter.
pub fn stress_at(body: &Body, u: &Field<f64>, law: &crate::element::Law, p: V, mirror: [bool; 3]) -> Option<[f64; 6]> {
    const REACH: f64 = 3.2;
    const N: usize = 10;
    let g = &body.grid;
    let from: [usize; 3] = std::array::from_fn(|a| ((p[a] - g.lo[a]) / g.h - REACH - 1.0).max(0.0) as usize);
    let to: [usize; 3] = std::array::from_fn(|a| (((p[a] - g.lo[a]) / g.h + REACH + 1.0).max(0.0) as usize).min(g.n[a]));
    let mut m = [[0.0f64; N + 6]; N];
    let mut count = 0;
    for k in from[2]..to[2] {
        for r in body
            .layer(k)
            .iter()
            .filter(|r| (from[1]..to[1]).contains(&(r.at[1] as usize)) && (r.at[0] as usize) < to[0] && (r.at[0] + r.len) as usize > from[0])
        {
            r.each(&mut |e, at, c| {
                if at[0] < from[0] || at[0] >= to[0] || body.fill[e] < FULL / 2 {
                    return;
                }
                let s = stress(law, &strain(u, c, g.h));
                let q = g.centre(at[0], at[1], at[2]);
                for side in 0..8 {
                    if (0..3).any(|a| side >> a & 1 == 1 && !mirror[a]) {
                        continue;
                    }
                    let flip = |a: usize| if side >> a & 1 == 1 { -1.0 } else { 1.0 };
                    let d: V = std::array::from_fn(|a| (g.lo[a] + flip(a) * (q[a] - g.lo[a]) - p[a]) / g.h);
                    let far = crate::vec3::len(d);
                    if far > REACH {
                        continue;
                    }
                    let w = 1.05 - far / REACH;
                    let t = [1.0, d[0], d[1], d[2], d[0] * d[0], d[1] * d[1], d[2] * d[2], d[1] * d[2], d[2] * d[0], d[0] * d[1]];
                    // Shear changes its sign in a mirror.
                    let s = [s[0], s[1], s[2], s[3] * flip(1) * flip(2), s[4] * flip(2) * flip(0), s[5] * flip(0) * flip(1)];
                    for i in 0..N {
                        (0..N).for_each(|j| m[i][j] += w * t[i] * t[j]);
                        (0..6).for_each(|j| m[i][N + j] += w * t[i] * s[j]);
                    }
                    count += 1;
                }
            });
        }
    }
    if count < 4 {
        return None;
    }
    // A little price on steep curves decides what a thin wall leaves open.
    for i in 1..N {
        m[i][i] += count as f64 * if i < 4 { 1e-4 } else { 1e-3 };
    }
    for c in 0..N {
        let p = (c..N).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs())).unwrap_or(c);
        m.swap(c, p);
        if m[c][c].abs() < 1e-12 {
            return None;
        }
        for r in 0..N {
            if r != c {
                let f = m[r][c] / m[c][c];
                for j in c..N + 6 {
                    m[r][j] -= f * m[c][j];
                }
            }
        }
    }
    Some(std::array::from_fn(|j| m[0][N + j] / m[0][0]))
}

/// Each cube counts as much as it holds material.
pub fn spread(body: &Body, values: &[f32]) -> Spread {
    let top = values.par_iter().copied().reduce(|| 0.0, f32::max);
    if top <= 0.0 {
        return Spread::default();
    }
    const N: usize = 20_000;
    let mut bins = vec![0u64; N + 1];
    for (v, f) in values.iter().zip(&body.fill) {
        bins[(v / top * N as f32) as usize] += *f as u64;
    }
    let all: u64 = bins.iter().sum();
    let below = |share: f64| {
        let mut sum = 0;
        let i = bins
            .iter()
            .position(|b| {
                sum += b;
                sum as f64 >= share * all as f64
            })
            .unwrap_or(N);
        (i as f64 + 0.5) / N as f64 * top as f64
    };
    let at = values.iter().position(|v| *v == top).unwrap_or(0);
    let run = body.runs[body.runs.partition_point(|r| r.first as usize <= at) - 1];
    let [i, j, k] = run.at.map(|v| v as usize);
    Spread { half: below(0.5), most: below(0.99), nearly_all: below(0.999), peak: top as f64, peak_at: body.grid.centre(i + at - run.first as usize, j, k) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loose_pieces_are_found_and_removed() {
        let grid = Grid { n: [10, 9, 8], h: 1.0, lo: [0.0; 3] };
        let mut fill = vec![0u8; grid.len()];
        for k in 0..8 {
            for j in 0..9 {
                for i in 0..10 {
                    // A U that is closed far away from its start, a loose block of 8, and dust.
                    let u = k == 0 && (j == 0 || j == 8 || i == 9);
                    let block = (3..5).contains(&i) && (3..5).contains(&j) && (3..5).contains(&k);
                    fill[grid.index(i, j, k)] = if u || block {
                        255
                    } else if [i, j, k] == [7, 5, 6] {
                        51
                    } else if k == 7 {
                        3
                    } else {
                        0
                    };
                }
            }
        }
        // Touches the U with an edge only, which holds nothing.
        fill[grid.index(4, 1, 1)] = 255;
        let (n, v) = only_largest(&grid, &mut fill);
        assert_eq!(n, 3);
        assert!((v - 9.2).abs() < 1e-9, "{v}");
        assert_eq!(fill.iter().filter(|f| **f > 0).count(), 10 + 10 + 7);
    }
}
