//! The finished part: skin, solid zones and the lattice in between, as one distance.

use crate::cells::Cell;
use crate::part::{Part, Shape, Space, between};
use crate::vec3::*;
use crate::voxels::{FULL, Grid};
use rayon::prelude::*;
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

/// How the cells lie in the part.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Map {
    /// Rows along x, y and z.
    Box,
    /// `count` cells around an axis. The first cell begins at the distance `start` from it.
    Cylinder { centre: V, axis: V, count: usize, start: f64 },
    /// `count` cells around the middle, half as many from pole to pole.
    Sphere { centre: V, count: usize, start: f64 },
}

/// A place in the lattice.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// Position in cells.
    pub u: V,
    /// Length of the cell in mm along its three axes, here.
    pub s: V,
    /// The three axes, here.
    pub axes: [V; 3],
}

impl Spot {
    /// Edge of the cube cell that is filled as much as this stretched one by the same wall.
    pub fn even(&self) -> f64 {
        (self.s.iter().map(|s| 1.0 / (s * s)).sum::<f64>() / 3.0).sqrt().recip()
    }
}

impl Map {
    pub fn spot(&self, p: V, size: f64) -> Spot {
        match *self {
            Map::Box => Spot { u: mul(p, 1.0 / size), s: [size; 3], axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] },
            Map::Cylinder { centre, axis, count, start } => {
                let (e1, q) = (beside(axis), sub(p, centre));
                let e2 = cross(axis, e1);
                let (x, y, z) = (dot(q, e1), dot(q, e2), dot(q, axis));
                let r = x.hypot(y).max(1e-3);
                let out = add(mul(e1, x / r), mul(e2, y / r));
                let n = count as f64;
                Spot { u: [n * y.atan2(x) / TAU, z / size, (r - start) / size], s: [TAU * r / n, size, size], axes: [cross(axis, out), axis, out] }
            }
            Map::Sphere { centre, count, start } => {
                let q = sub(p, centre);
                let r = len(q).max(1e-3);
                let flat = q[0].hypot(q[1]).max(1e-3);
                let out = mul(q, 1.0 / r);
                let east = [-q[1] / flat, q[0] / flat, 0.0];
                let (n, m) = (count as f64, (count as f64 / 2.0).round().max(1.0));
                Spot {
                    u: [n * q[1].atan2(q[0]) / TAU, m * flat.atan2(q[2]) / PI, (r - start) / size],
                    s: [TAU * flat / n, PI * r / m, size],
                    axes: [east, cross(east, out), out],
                }
            }
        }
    }
}

/// What is between the skin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Inside {
    Solid,
    Empty,
    Lattice,
}

#[derive(Clone)]
pub struct Lattice {
    pub part: Arc<Part>,
    pub space: Arc<Space>,
    pub cell: &'static Cell,
    pub size: f64,
    pub map: Map,
    pub skin: f64,
    pub inside: Inside,
    /// Grid of the averaged calculation. The walls in mm sit in the middle of its cubes.
    pub grid: Grid,
    pub walls: Arc<Vec<f32>>,
}

impl Lattice {
    #[inline]
    pub fn wall(&self, p: V) -> f64 {
        between(&self.grid, &self.walls, p)
    }

    /// Filled share of the lattice at a place.
    pub fn density(&self, p: V) -> f64 {
        self.cell.density(self.wall(p) / self.map.spot(p, self.size).even())
    }

    /// Distance to the lattice alone, as if it went on for ever. Below zero in the walls.
    #[inline]
    pub fn cells(&self, p: V, wall: f64) -> f64 {
        match self.inside {
            Inside::Solid => -9.0,
            Inside::Empty => 9.0,
            Inside::Lattice => {
                let s = self.map.spot(p, self.size);
                self.cell.distance_in(s.u, s.s, self.size, wall)
            }
        }
    }

    /// The finished part, below zero in the material. `d`, `keep` and `skin`: the distances of `Space`.
    #[inline]
    pub fn finish(&self, p: V, [d, keep, skin]: V) -> f64 {
        let solid = (-(skin + self.skin)).min(keep);
        // The lattice only matters where neither the outside nor something solid decides alone.
        if d > 0.8 * self.grid.h || solid < d.min(-self.grid.h) {
            return d.max(solid);
        }
        d.max(solid.min(self.cells(p, self.wall(p))))
    }

    /// The finished part with the exact surface.
    pub fn exact(&self, p: V) -> f64 {
        let mut s = self.space.at(p);
        if s[0].abs() < 2.0 * self.space.grid.h + self.skin {
            let d = self.part.distance(p);
            if !self.space.open {
                s[2] = d;
            }
            s[0] = d;
        }
        self.finish(p, s)
    }

    /// The finished part from the sampled distances. The examples are exact here as well.
    #[inline]
    pub fn quick(&self, p: V) -> f64 {
        if self.part.shape == Shape::Mesh { self.finish(p, self.space.at(p)) } else { self.exact(p) }
    }

    /// Everything that is not skin, solid zone or outside: the hollow between the walls. Below zero
    /// in the hollow.
    pub fn hollow(&self, p: V) -> f64 {
        let mut s = self.space.at(p);
        if s[0] > 0.3 * self.skin {
            return s[0];
        }
        if s[0].abs() < 2.0 * self.space.grid.h + self.skin {
            s[0] = self.part.distance(p);
            s[2] = s[0];
        }
        let near = (s[2] + self.skin).max(-s[1]);
        if near > self.grid.h { near } else { near.max(-self.cells(p, self.wall(p))) }
    }

    /// Filled share of each cube of a grid. 0 is empty, 255 is full.
    pub fn fill(&self, grid: &Grid) -> Vec<u8> {
        let layer = grid.n[0] * grid.n[1];
        let mut out = vec![0u8; grid.len()];
        out.par_chunks_mut(layer.max(1)).enumerate().for_each(|(k, out)| {
            for (q, o) in out.iter_mut().enumerate() {
                *o = self.share(grid, [q % grid.n[0], q / grid.n[0], k]);
            }
        });
        out
    }

    /// Filled share of one cube, from 64 places in it. Where the surface is far away one look is enough.
    pub fn share(&self, grid: &Grid, [i, j, k]: [usize; 3]) -> u8 {
        // The distance to some sheets is a poor guess in the middle of their holes.
        let sure = if self.inside != Inside::Lattice || self.cell.exact() { 1.15 } else { 2.8 };
        self.share_within(grid, [i, j, k], sure)
    }

    /// `sure`: distance, in edges of a cube, from which on the whole cube is as its middle is. Half
    /// a diagonal is 0.87. More, because the distance to a wall is not exact away from it.
    fn share_within(&self, grid: &Grid, [i, j, k]: [usize; 3], sure: f64) -> u8 {
        let h = grid.h;
        let c = grid.centre(i, j, k);
        let d = self.quick(c);
        if d.abs() > sure * h {
            return if d < 0.0 { FULL } else { 0 };
        }
        let (half, w) = (0.25 * h, 0.125 * h);
        let step = |c: V, q: usize, by: f64| {
            [c[0] + if q & 1 == 1 { by } else { -by }, c[1] + if q & 2 == 2 { by } else { -by }, c[2] + if q & 4 == 4 { by } else { -by }]
        };
        let sum: f64 = (0..8)
            .map(|q| {
                let c = step(c, q, half);
                let d = self.quick(c);
                if d.abs() > sure * 2.0 * half {
                    return if d < 0.0 { 8.0 } else { 0.0 };
                }
                (0..8).map(|q| (0.5 - self.quick(step(c, q, w)) / (2.0 * w)).clamp(0.0, 1.0)).sum()
            })
            .sum();
        (sum / 64.0 * FULL as f64).round() as u8
    }

    /// The thinnest wall that is asked for, in mm, or `None` without a lattice.
    pub fn thinnest(&self) -> Option<f64> {
        let walls = (0..self.grid.len()).filter_map(|e| {
            let [i, j, k] = self.grid.place(e);
            let p = self.grid.centre(i, j, k);
            let s = self.space.at(p);
            (s[2] < -self.skin && s[1] > 0.0 && s[0] < 0.0).then(|| self.wall(p))
        });
        if self.inside == Inside::Lattice { walls.reduce(f64::min) } else { None }
    }

    /// Volume in mm³, from two million places spread evenly over the box. Good to about 0.05 %.
    pub fn volume(&self) -> f64 {
        const COUNT: usize = 2_000_000;
        let (lo, size) = (self.part.lo, sub(self.part.hi, self.part.lo));
        let hits: usize =
            (0..COUNT).into_par_iter().with_min_len(8192).filter(|i| self.quick(std::array::from_fn(|a| lo[a] + spread(*i, a) * size[a])) < 0.0).count();
        hits as f64 / COUNT as f64 * size[0] * size[1] * size[2]
    }
}

/// Places that fill a box evenly without lying in rows, the same ones every time.
#[inline]
pub fn spread(i: usize, axis: usize) -> f64 {
    (0.5 + i as f64 * [0.819_172_513_396_164_4, 0.671_043_606_703_789_3, 0.549_700_477_901_960_3][axis]).fract()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::{CELLS, find};

    fn some(n: usize, r: f64) -> impl Iterator<Item = V> {
        (1..=n).map(move |i| [0.754_877_7, 0.569_840_3, 0.330_1].map(|s| ((i as f64 * s).fract() * 2.0 - 1.0) * r))
    }

    #[test]
    fn axes_and_lengths_are_the_slopes_of_the_map() {
        let axis = unit([0.2, 0.5, 1.0]);
        for map in
            [Map::Box, Map::Cylinder { centre: [1.0, 2.0, 3.0], axis, count: 24, start: 2.0 }, Map::Sphere { centre: [1.0, 2.0, 3.0], count: 20, start: 2.0 }]
        {
            for p in some(500, 40.0) {
                let s = map.spot(p, 8.0);
                for a in 0..3 {
                    let e = 1e-5;
                    let q = map.spot(add(p, mul(s.axes[a], e)), 8.0);
                    for b in 0..3 {
                        let slope = (q.u[b] - s.u[b]) / e;
                        let want = if a == b { 1.0 / s.s[a] } else { 0.0 };
                        assert!(slope.abs() > 1e4 || (slope - want).abs() < 2e-3 * (1.0 + want), "{map:?} {p:?} {a}{b} {slope} {want}");
                    }
                    assert!((len(s.axes[a]) - 1.0).abs() < 1e-9);
                }
            }
        }
    }

    #[test]
    fn shortcuts_change_nothing() {
        let part = Arc::new(Part::example(Shape::Bar).unwrap());
        for id in CELLS.iter().map(|c| c.id) {
            let mut plan = crate::study::Plan::new(&part);
            plan.cell = id.into();
            let ground = crate::study::Ground::new(&part, &plan, None).unwrap();
            let (l, _) = ground.even(&plan, 0.8).unwrap();
            for h in [0.27, 0.6] {
                let grid = Grid::around(part.lo, part.hi, h);
                let (mut wrong, mut sum, mut n) = (0, [0.0; 2], 0);
                for i in 0..10_000 {
                    let at = std::array::from_fn(|a| (spread(i, a) * grid.n[a] as f64) as usize);
                    let (a, b) = (l.share(&grid, at) as f64 / 255.0, l.share_within(&grid, at, 4.0) as f64 / 255.0);
                    n += 1;
                    wrong += usize::from((a - b).abs() > 0.05);
                    sum = [sum[0] + a, sum[1] + b];
                }
                assert!(wrong < 20 && (sum[0] / sum[1] - 1.0).abs() < 5e-4, "{id} {h}: {wrong} of {n}, {:+.5}", sum[0] / sum[1] - 1.0);
            }
        }
    }

    #[test]
    fn volume_agrees_with_small_cubes() {
        let part = Arc::new(Part::example(Shape::Bar).unwrap());
        let plan = crate::study::Plan::new(&part);
        let ground = crate::study::Ground::new(&part, &plan, None).unwrap();
        let (l, _) = ground.even(&plan, 0.8).unwrap();
        let grid = Grid::around(part.lo, part.hi, 0.35);
        let cubes = l.fill(&grid).iter().map(|f| *f as f64).sum::<f64>() / FULL as f64 * grid.h.powi(3);
        assert!((l.volume() / cubes - 1.0).abs() < 2e-3, "{} {cubes}", l.volume());
    }

    #[test]
    fn cylinder_closes_and_walls_keep_their_thickness() {
        let map = Map::Cylinder { centre: [0.0; 3], axis: [0.0, 0.0, 1.0], count: 24, start: 2.0 };
        for c in &CELLS {
            for i in 0..200 {
                let (r, z) = (10.0 + 0.15 * i as f64, 0.37 * i as f64);
                // The seam is where the angle jumps.
                let e = beside([0.0, 0.0, 1.0]);
                let n = cross([0.0, 0.0, 1.0], e);
                let at = |y: f64| map.spot(add(add(mul(e, -r), mul(n, y)), [0.0, 0.0, z]), 8.0);
                let (a, b) = (at(1e-10), at(-1e-10));
                let (a, b) = (c.distance_in(a.u, a.s, 8.0, 1.0), c.distance_in(b.u, b.s, 8.0, 1.0));
                assert!((a - b).abs() < 1e-7, "{} {a} {b}", c.id);
            }
        }
        // Through a wall along its normal, far from the axis where cells are stretched.
        let c = find("schwarz").unwrap();
        let f = |p: V| {
            let s = map.spot(p, 8.0);
            c.distance_in(s.u, s.s, 8.0, 1.2)
        };
        let (mut n, mut good) = (0, 0);
        for p in some(20_000, 45.0) {
            let d = f(p);
            if p[0].hypot(p[1]) < 20.0 || d.abs() > 0.05 {
                continue;
            }
            let e = 1e-4;
            let g = unit(std::array::from_fn(|a| {
                let mut q = p;
                q[a] += e;
                f(q) - d
            }));
            let p = sub(p, mul(g, d));
            let Some(t) = (1..60).map(|i| 0.05 * i as f64).find(|t| f(sub(p, mul(g, *t))) > 0.0) else { continue };
            n += 1;
            good += usize::from((t - 1.2).abs() < 0.12);
        }
        assert!(n > 200 && good as f64 > 0.95 * n as f64, "{good} of {n}");
    }
}
