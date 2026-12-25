//! Checks on the finished walls before printing: thickness, overhang, hollows and loose pieces.

use crate::lattice::{Inside, Lattice, spread};
use crate::vec3::*;
use crate::voxels::{FULL, Grid};
use rayon::prelude::*;

/// A wall measured straight through.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Place {
    pub at: V,
    /// Measured and wanted thickness in mm.
    pub wall: f64,
    pub wanted: f64,
    /// Outward direction of the surface.
    pub normal: V,
}

/// A hollow that nothing can get out of.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Hollow {
    pub volume: f64,
    pub at: V,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Walls {
    pub places: Vec<Place>,
    /// Surface of the lattice in mm².
    pub area: f64,
    /// Share of the lattice surface that hangs over by more than 45 degrees, for printing along the
    /// chosen direction.
    pub hangs: f64,
    /// Hollows without a way out, largest first, on cubes of `step` mm. A way that is thinner than
    /// such a cube counts as closed.
    pub hollows: Vec<Hollow>,
    pub loose: (usize, f64),
    pub step: f64,
    pub nozzle: f64,
}

/// Points to begin with. About one in thirty lands close enough to a wall.
const TRIES: usize = 150_000;

pub fn check(l: &Lattice, up: V, nozzle: f64) -> Walls {
    let (lo, size) = (l.part.lo, sub(l.part.hi, l.part.lo));
    let band = 0.12;
    let lattice = l.inside == Inside::Lattice;
    let places: Vec<Place> = (1..if lattice { TRIES } else { 1 })
        .into_par_iter()
        .with_min_len(512)
        .filter_map(|i| {
            let p: V = std::array::from_fn(|a| lo[a] + spread(i, a) * size[a]);
            let inner = |p: V| {
                let s = l.space.at(p);
                s[0] < -0.02 && s[2] < -l.skin - 0.02 && s[1] > 0.02
            };
            let s = l.space.at(p);
            if s[2] > -l.skin - 0.3 || s[1] < 0.3 {
                return None;
            }
            let wanted = l.wall(p);
            let f = |p: V| l.cells(p, l.wall(p));
            let d = f(p);
            if d.abs() > band {
                return None;
            }
            let e = 0.01;
            let g: V = std::array::from_fn(|a| {
                let (mut x, mut y) = (p, p);
                x[a] += e;
                y[a] -= e;
                f(x) - f(y)
            });
            if len(g) < 1e-6 {
                return None;
            }
            let n = unit(g);
            let p = sub(p, mul(n, d));
            let step = 0.06;
            let mut t = step;
            let through = loop {
                let q = sub(p, mul(n, t));
                if !inner(q) || t > 6.0 {
                    return None;
                }
                if f(q) > 0.0 {
                    break t;
                }
                t += step;
            };
            if through < 2.5 * step {
                return None;
            }
            let (mut a, mut b) = (through - step, through);
            for _ in 0..7 {
                let m = 0.5 * (a + b);
                if f(sub(p, mul(n, m))) > 0.0 { b = m } else { a = m }
            }
            Some(Place { at: p, wall: 0.5 * (a + b), wanted, normal: n })
        })
        .collect();
    let area = places.len() as f64 / TRIES as f64 * size[0] * size[1] * size[2] / (2.0 * band);
    let hangs = places.iter().filter(|p| dot(p.normal, up) < -std::f64::consts::FRAC_1_SQRT_2).count() as f64 / places.len().max(1) as f64;
    let step = (size[0] * size[1] * size[2] / 4e6).cbrt().max(0.3);
    let grid = Grid::around(l.part.lo, l.part.hi, step);
    let mut fill = l.fill(&grid);
    let hollows = hollows(&grid, &fill);
    let loose = crate::proof::only_largest(&grid, &mut fill);
    Walls { places, area, hangs, hollows, loose: (loose.0, loose.1 * step.powi(3)), step, nozzle }
}

/// Empty spaces that are not connected to the outside through the sides of cubes.
fn hollows(grid: &Grid, fill: &[u8]) -> Vec<Hollow> {
    let [nx, ny, nz] = grid.n;
    let empty = |e: usize| fill[e] < FULL / 2;
    let mut seen = vec![false; fill.len()];
    let mut out = Vec::new();
    let flood = |start: usize, seen: &mut Vec<bool>| {
        let mut stack = vec![start];
        seen[start] = true;
        let (mut n, mut sum) = (0usize, [0.0; 3]);
        while let Some(e) = stack.pop() {
            let [i, j, k] = grid.place(e);
            n += 1;
            sum = add(sum, grid.centre(i, j, k));
            let mut go = |yes: bool, q: usize| {
                if yes && !seen[q] && empty(q) {
                    seen[q] = true;
                    stack.push(q);
                }
            };
            go(i > 0, e.wrapping_sub(1));
            go(i + 1 < nx, e + 1);
            go(j > 0, e.wrapping_sub(nx));
            go(j + 1 < ny, e + nx);
            go(k > 0, e.wrapping_sub(nx * ny));
            go(k + 1 < nz, e + nx * ny);
        }
        (n, mul(sum, 1.0 / n as f64))
    };
    // The first cube of the grid lies outside of the part.
    flood(0, &mut seen);
    let least = (2.0 / grid.h.powi(3)).max(8.0) as usize;
    for e in 0..fill.len() {
        if !seen[e] && empty(e) {
            let (n, at) = flood(e, &mut seen);
            // Splinters between a skin and a wall hold nothing worth a word.
            if n >= least {
                out.push(Hollow { volume: n as f64 * grid.h.powi(3), at });
            }
        }
    }
    out.sort_by(|a, b| b.volume.total_cmp(&a.volume));
    out
}

impl Walls {
    /// Share of the walls thinner than this.
    pub fn below(&self, wall: f64) -> f64 {
        self.places.iter().filter(|p| p.wall < wall).count() as f64 / self.places.len().max(1) as f64
    }

    /// One line of the nozzle is about an eighth wider than the nozzle.
    pub fn line(&self) -> f64 {
        1.125 * self.nozzle
    }

    pub fn mean(&self) -> f64 {
        self.places.iter().map(|p| p.wall).sum::<f64>() / self.places.len().max(1) as f64
    }

    /// Share of the walls that are within 5 % of what was wanted.
    pub fn true_to_plan(&self) -> f64 {
        self.places.iter().filter(|p| (p.wall / p.wanted - 1.0).abs() < 0.05).count() as f64 / self.places.len().max(1) as f64
    }

    /// The thinnest places that are not next to each other.
    pub fn thinnest(&self, count: usize, apart: f64) -> Vec<Place> {
        let mut all: Vec<&Place> = self.places.iter().collect();
        all.sort_by(|a, b| a.wall.total_cmp(&b.wall));
        let mut out: Vec<Place> = Vec::new();
        for p in all {
            if out.iter().all(|q| len(sub(q.at, p.at)) > apart) {
                out.push(*p);
                if out.len() == count {
                    break;
                }
            }
        }
        out
    }

    /// Everything a person should know before printing, one line each. The flag says that it needs care.
    pub fn verdict(&self) -> Vec<(bool, String)> {
        let mut out = Vec::new();
        if !self.places.is_empty() {
            let b = self.below(self.line());
            let least = self.places.iter().map(|p| p.wall).fold(f64::MAX, f64::min);
            out.push((
                b > 0.0,
                if b > 0.0 {
                    format!("{:.1} % of the walls are thinner than one line of {:.2} mm, the thinnest {least:.2} mm", 100.0 * b, self.line())
                } else {
                    format!("all walls are thicker than one line of {:.2} mm, the thinnest {least:.2} mm", self.line())
                },
            ));
            out.push((self.hangs > 0.25, format!("{:.0} % of the lattice surface hangs over by more than 45°", 100.0 * self.hangs)));
        }
        let v: f64 = self.hollows.iter().map(|h| h.volume).sum();
        out.push((
            !self.hollows.is_empty(),
            match self.hollows.len() {
                0 => "no closed hollows, powder and resin get out".into(),
                n => format!(
                    "{n} closed {}, {:.1} cm³. Fine for a filament printer. For powder or resin leave a face open",
                    if n == 1 { "hollow" } else { "hollows" },
                    v * 1e-3
                ),
            },
        ));
        out.push((
            self.loose.0 > 0,
            match self.loose.0 {
                0 => "no loose pieces".into(),
                n => format!("{n} loose {}, {:.0} mm³", if n == 1 { "piece" } else { "pieces" }, self.loose.1),
            },
        ));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_hollows_are_found() {
        let grid = Grid { n: [30, 20, 20], h: 1.0, lo: [0.0; 3] };
        let mut fill = vec![0u8; grid.len()];
        for e in 0..grid.len() {
            let [i, j, k] = grid.place(e);
            let shell = |x: usize| (x..x + 10).contains(&i) && (5..15).contains(&j) && (5..15).contains(&k);
            let inner = |x: usize| (x + 1..x + 9).contains(&i) && (6..14).contains(&j) && (6..14).contains(&k);
            // Two boxes, the second one with a door.
            if (shell(2) && !inner(2)) || (shell(16) && !inner(16)) {
                fill[e] = 255;
            }
            if [i, j, k] == [20, 5, 9] {
                fill[e] = 0;
            }
        }
        let h = hollows(&grid, &fill);
        assert_eq!(h.len(), 1);
        assert!((h[0].volume - 512.0).abs() < 1e-9 && (h[0].at[0] - 7.0).abs() < 1e-9);
    }
}
