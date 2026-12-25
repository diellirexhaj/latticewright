//! The quick calculation: large cubes, in which the lattice is a softer, averaged material. It
//! says where walls should be thick. It proves nothing.

use crate::element::{GAUSS, Law, Matrix, inner_strains, isotropic, stiffness, strains};
use crate::grip::Grip;
use crate::homog::{strain, stress};
use crate::lattice::Map;
use crate::multigrid::{Level, Solver, Trace};
use crate::part::Space;
use crate::tables::{NU, Six, Table, law, turn};
use crate::voxels::{Body, Field, Grid, field};
use rayon::prelude::*;

/// Shares of the cubes that stay solid and that become lattice.
pub struct Shares {
    pub grid: Grid,
    pub solid: Vec<f32>,
    pub core: Vec<f32>,
}

/// A cube with less than this is left out.
const LITTLE: f32 = 0.02;

impl Shares {
    pub fn new(grid: Grid, space: &Space, skin: f64) -> Self {
        const M: usize = 4;
        let h = grid.h;
        let w = h / M as f64;
        let both: Vec<[f32; 2]> = (0..grid.len())
            .into_par_iter()
            .with_min_len(64)
            .map(|e| {
                let [i, j, k] = grid.place(e);
                let c = space.at(grid.centre(i, j, k));
                if c[0] > h {
                    return [0.0; 2];
                }
                if c[0] < -skin - h && c[2] < -skin - h && c[1] > h {
                    return [0.0, 1.0];
                }
                let o = grid.corner(i, j, k);
                let mut sum = [0.0; 2];
                for q in 0..M * M * M {
                    let p = [o[0] + ((q % M) as f64 + 0.5) * w, o[1] + ((q / M % M) as f64 + 0.5) * w, o[2] + ((q / M / M) as f64 + 0.5) * w];
                    let [d, keep, s] = space.at(p);
                    // A soft edge, or a thin skin would fall between the points.
                    let all = (0.5 - d / w).clamp(0.0, 1.0);
                    let solid = all.min((0.5 - keep / w).max(0.5 + (s + skin) / w).clamp(0.0, 1.0));
                    sum[0] += solid;
                    sum[1] += all - solid;
                }
                sum.map(|v| (v / (M * M * M) as f64) as f32)
            })
            .collect();
        Self { grid, solid: both.iter().map(|b| b[0]).collect(), core: both.iter().map(|b| b[1]).collect() }
    }

    /// Volume of the solid and of the lattice space in mm³.
    pub fn volumes(&self) -> [f64; 2] {
        let v = self.grid.h.powi(3);
        [&self.solid, &self.core].map(|a| a.iter().map(|s| *s as f64).sum::<f64>() * v)
    }

    pub fn is_core(&self, e: usize) -> bool {
        self.core[e] > LITTLE
    }

    /// The cubes that take part.
    pub fn body(&self) -> Body {
        let fill: Vec<u8> = (0..self.solid.len())
            .map(|e| {
                let all = self.solid[e] + if self.is_core(e) { self.core[e] } else { 0.0 };
                if all > LITTLE { (all * 255.0).clamp(1.0, 255.0) as u8 } else { 0 }
            })
            .collect();
        Body::new(self.grid.clone(), &fill, false)
    }
}

pub struct Averaged {
    pub cubes: usize,
    pub corners: usize,
    pub traces: Vec<Trace>,
    /// Movement of the pushed faces along the force, for each case, in mm.
    pub movement: Vec<f64>,
    /// Largest movement anywhere, for each case.
    pub top: Vec<f64>,
    /// Movements of all corners, for each case.
    pub u: Vec<Field<f64>>,
    /// Stress in the material in MPa, the worst of all cases, for every place of the grid.
    pub stress: Vec<f32>,
    /// How much energy a denser lattice would save, for every place of the grid.
    pub gain: Vec<f32>,
}

/// Averaged law of one cube, for a solid with E = 1.
fn mixed(solid: f64, core: f64, cell: &Six, axes: &[[f64; 3]; 3]) -> Law {
    let (s, c) = (isotropic(1.0, NU), if core > 0.0 { turn(&law(cell), axes) } else { [[0.0; 6]; 6] });
    std::array::from_fn(|i| std::array::from_fn(|j| solid * s[i][j] + core * c[i][j]))
}

pub fn mises(s: &[f64; 6]) -> f64 {
    let d = (s[0] - s[1]).powi(2) + (s[1] - s[2]).powi(2) + (s[2] - s[0]).powi(2);
    (0.5 * d + 3.0 * (s[3] * s[3] + s[4] * s[4] + s[5] * s[5])).sqrt()
}

/// `density`: share of the lattice that is filled, for every place of the grid. `e`: stiffness of
/// the solid in MPa. `start`: movements to begin with.
#[allow(clippy::too_many_arguments)]
pub fn solve(
    shares: &Shares,
    body: Body,
    grip: &Grip,
    table: &Table,
    map: &Map,
    size: f64,
    density: &[f32],
    e: f64,
    start: Option<Vec<Field<f64>>>,
    watch: &mut dyn FnMut(usize, f64) -> bool,
) -> (Averaged, Body) {
    let grid = shares.grid.clone();
    let h = grid.h;
    let axes = |at: [usize; 3]| map.spot(grid.centre(at[0], at[1], at[2]), size).axes;
    let of = |at: [usize; 3]| {
        let q = shares.grid.index(at[0], at[1], at[2]);
        let core = if shares.is_core(q) { shares.core[q] as f64 } else { 0.0 };
        (q, shares.solid[q] as f64, core)
    };
    let cube = |at: [usize; 3]| -> Law {
        let (q, solid, core) = of(at);
        mixed(solid, core, &table.at(density[q] as f64), &axes(at))
    };
    let same: Matrix = stiffness(&isotropic(1.0, NU), true).0;
    let matrix = |_: usize, at: [usize; 3]| -> Matrix {
        let (_, solid, core) = of(at);
        let f = e * h;
        if core == 0.0 { same.map(|r| r.map(|v| v * f * solid)) } else { stiffness(&cube(at), true).0.map(|r| r.map(|v| v * f)) }
    };
    let mut solver = Solver::new(Level::own(body, &grip.held, matrix), &grip.held);
    let (cubes, nn) = (solver.levels[0].body.len(), solver.levels[0].body.nn);
    let mut out = Averaged {
        cubes,
        corners: nn,
        traces: Vec::new(),
        movement: Vec::new(),
        top: Vec::new(),
        u: Vec::new(),
        stress: vec![0.0; shares.grid.len()],
        gain: vec![0.0; shares.grid.len()],
    };
    let mut start = start.unwrap_or_default();
    for case in 0..grip.pulls.len() {
        let f = grip.load(case);
        let mut u = if case < start.len() { std::mem::take(&mut start[case]) } else { field(nn) };
        out.traces.push(solver.solve(&f, &mut u, 1e-6, 400, watch));
        out.movement.push(grip.movement(case, &u));
        out.top.push((0..nn).map(|n| (0..3).map(|a| u[a][n] * u[a][n]).sum::<f64>()).fold(0.0, f64::max).sqrt());
        out.u.push(u);
    }
    // What happens inside of the cubes.
    let body = solver.levels.swap_remove(0).body;
    let mut list = Vec::with_capacity(body.len());
    body.each(|_, at, c| list.push((at, *c)));
    let s1 = isotropic(1.0, NU);
    let after: Vec<(usize, f32, f32)> = list
        .par_iter()
        .map(|(at, c)| {
            let (q, solid, core) = of(*at);
            let (rho, axes) = (density[q] as f64, axes(*at));
            let (mut worst, mut gain) = (0.0f64, 0.0);
            let lattice = turn(&law(&table.at(rho)), &axes);
            let more = (core > 0.0).then(|| (turn(&law(&table.slope(rho)), &axes), stiffness(&cube(*at), true).1));
            for u in &out.u {
                let mean = strain(u, c, h);
                let s = if core > solid { mises(&stress(&lattice, &mean)) / rho.max(0.05) } else { mises(&stress(&s1, &mean)) };
                worst = worst.max(s * e);
                if let Some((more, inner)) = &more {
                    let ue: [f64; 24] = std::array::from_fn(|i| u[i % 3][c[i / 3] as usize]);
                    let a: [f64; 9] = std::array::from_fn(|i| -(0..24).map(|j| inner[i][j] * ue[j]).sum::<f64>());
                    for g in 0..8 {
                        let p = [GAUSS[g & 1], GAUSS[g >> 1 & 1], GAUSS[g >> 2]];
                        let (b, w) = (strains(p), inner_strains(p));
                        let s: [f64; 6] =
                            std::array::from_fn(|i| ((0..24).map(|j| b[i][j] * ue[j]).sum::<f64>() + (0..9).map(|j| w[i][j] * a[j]).sum::<f64>()) / h);
                        let t = stress(more, &s);
                        gain += e * 0.125 * (0..6).map(|i| s[i] * t[i]).sum::<f64>();
                    }
                }
            }
            (q, worst as f32, gain as f32)
        })
        .collect();
    for (q, s, g) in after {
        out.stress[q] = s;
        out.gain[q] = g;
    }
    (out, body)
}

/// Mean over everything closer than `radius`, weighted by distance and share. Only inside the lattice.
pub fn smooth(values: &[f32], shares: &Shares, radius: f64) -> Vec<f32> {
    let g = &shares.grid;
    let r = (radius / g.h).ceil() as i64;
    let mut near = Vec::new();
    for c in -r..=r {
        for b in -r..=r {
            for a in -r..=r {
                let w = radius - ((a * a + b * b + c * c) as f64).sqrt() * g.h;
                if w > 0.0 {
                    near.push((a, b, c, w as f32));
                }
            }
        }
    }
    (0..g.len())
        .into_par_iter()
        .with_min_len(256)
        .map(|e| {
            if !shares.is_core(e) {
                return 0.0;
            }
            let at = g.place(e).map(|v| v as i64);
            let (mut s, mut t) = (0.0, 0.0);
            for (a, b, c, w) in &near {
                let p = [at[0] + a, at[1] + b, at[2] + c];
                if (0..3).all(|i| p[i] >= 0 && p[i] < g.n[i] as i64) {
                    let q = g.index(p[0] as usize, p[1] as usize, p[2] as usize);
                    if shares.is_core(q) {
                        s += w * shares.core[q] * values[q];
                        t += w * shares.core[q];
                    }
                }
            }
            s / t
        })
        .collect()
}

/// One step towards the stiffest part for a given volume of the lattice: more where it saves much
/// energy, less where it saves little (optimality criteria). Returns the largest change.
pub fn regrade(shares: &Shares, density: &mut [f32], gain: &[f32], volume: f64, limits: &(dyn Fn(usize) -> [f64; 2] + Sync), step: f64) -> f64 {
    let v = shares.grid.h.powi(3);
    let next = |density: &[f32], e: usize, price: f64| {
        let (d, limits) = (density[e] as f64, limits(e));
        (d * (gain[e].max(0.0) as f64 / price).sqrt()).clamp((d - step).max(limits[0]), (d + step).min(limits[1]).max(limits[0]))
    };
    let core: Vec<usize> = (0..density.len()).filter(|e| shares.is_core(*e)).collect();
    let sum = |density: &[f32], price: f64| core.par_iter().map(|e| next(density, *e, price) * shares.core[*e] as f64).sum::<f64>() * v;
    let most = gain.iter().fold(0.0f32, |a, b| a.max(*b)) as f64;
    let (mut lo, mut hi) = (most * 1e-12 + 1e-300, most * 1e6 + 1e-290);
    for _ in 0..90 {
        let m = (lo * hi).sqrt();
        if sum(density, m) > volume { lo = m } else { hi = m }
    }
    let price = (lo * hi).sqrt();
    let new: Vec<(usize, f64)> = core.iter().map(|e| (*e, next(density, *e, price))).collect();
    let mut change = 0.0f64;
    for (e, d) in new {
        change = change.max((d - density[e] as f64).abs());
        density[e] = d as f32;
    }
    change
}

/// Carries the numbers of the lattice a few cubes outwards, so that the empty places next to it do
/// not pull the walls down.
pub fn carry_out(values: &mut [f32], known: impl Fn(usize) -> bool, grid: &Grid, rounds: usize) {
    let [nx, ny, nz] = grid.n;
    let mut ok: Vec<bool> = (0..values.len()).map(known).collect();
    for _ in 0..rounds {
        let new: Vec<(usize, f32)> = (0..values.len())
            .into_par_iter()
            .with_min_len(4096)
            .filter(|e| !ok[*e])
            .filter_map(|e| {
                let [i, j, k] = grid.place(e);
                let (mut s, mut n) = (0.0, 0.0);
                let mut take = |yes: bool, q: usize| {
                    if yes && ok[q] {
                        s += values[q];
                        n += 1.0;
                    }
                };
                take(i > 0, e.wrapping_sub(1));
                take(i + 1 < nx, e + 1);
                take(j > 0, e.wrapping_sub(nx));
                take(j + 1 < ny, e + nx);
                take(k > 0, e.wrapping_sub(nx * ny));
                take(k + 1 < nz, e + nx * ny);
                (n > 0.0).then_some((e, s / n))
            })
            .collect();
        if new.is_empty() {
            break;
        }
        for (e, v) in new {
            values[e] = v;
            ok[e] = true;
        }
    }
}
