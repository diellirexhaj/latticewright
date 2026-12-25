//! The 20 cells: nine sheets (triply periodic minimal surfaces) and eleven kinds of struts.
//!
//! A position inside a cell is given in cells, so one period goes from 0 to 1 along each axis.

use rayon::prelude::*;
use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Number of the sheet.
    Sheet(u8),
    /// Struts.
    Struts,
}

/// Everything the program knows about a cell beforehand.
pub struct Cell {
    /// What to type.
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    /// Struts in one corner of the cell where x >= y >= z, from the centre (0) to its sides (0.5).
    /// All others follow by mirrors. Unused places repeat the first one.
    pub struts: [[f64; 6]; 2],
    pub count: usize,
    /// Upright struts at the edges, which the mirrors above do not give.
    pub upright: bool,
    /// Four struts meet at every joint, as the atoms in a diamond do. Has no mirrors.
    pub tetra: bool,
}

const fn sheet(n: u8, id: &'static str, name: &'static str) -> Cell {
    Cell { id, name, kind: Kind::Sheet(n), struts: [[0.0; 6]; 2], count: 0, upright: false, tetra: false }
}

const fn struts(id: &'static str, name: &'static str, a: [f64; 6], b: Option<[f64; 6]>, upright: bool) -> Cell {
    let (count, b) = match b {
        Some(b) => (2, b),
        None => (1, a),
    };
    Cell { id, name, kind: Kind::Struts, struts: [a, b], count, upright, tetra: false }
}

const H: f64 = 0.5;
const Q: f64 = 0.25;

pub static CELLS: [Cell; 20] = [
    sheet(0, "gyroid", "Gyroid"),
    sheet(1, "schwarz", "Schwarz P"),
    sheet(2, "diamond", "Diamond"),
    sheet(3, "iwp", "I-WP"),
    sheet(4, "neovius", "Neovius"),
    sheet(5, "frd", "F-RD"),
    sheet(6, "fischer", "Fischer-Koch S"),
    sheet(7, "lidinoid", "Lidinoid"),
    sheet(8, "splitp", "Split P"),
    struts("cubic", "Simple cubic", [H, H, 0.0, H, H, H], None, false),
    struts("bcc", "BCC", [0.0, 0.0, 0.0, H, H, H], None, false),
    struts("bccz", "BCC-Z", [0.0, 0.0, 0.0, H, H, H], None, true),
    struts("fcc", "FCC", [H, 0.0, 0.0, H, H, H], None, false),
    struts("fccz", "FCC-Z", [H, 0.0, 0.0, H, H, H], None, true),
    struts("octahedron", "Octahedron", [H, 0.0, 0.0, 0.0, H, 0.0], None, false),
    struts("octet", "Octet", [H, 0.0, 0.0, H, H, H], Some([H, 0.0, 0.0, 0.0, H, 0.0]), false),
    struts("cubicbcc", "Cubic + BCC", [H, H, 0.0, H, H, H], Some([0.0, 0.0, 0.0, H, H, H]), false),
    struts("kelvin", "Kelvin", [H, Q, 0.0, H, 0.0, Q], Some([H, Q, 0.0, Q, H, 0.0]), false),
    Cell { id: "strutdia", name: "Diamond struts", kind: Kind::Struts, struts: [[0.0; 6]; 2], count: 0, upright: false, tetra: true },
    struts("rhombic", "Rhombic dodeca", [Q, Q, Q, H, H, H], Some([Q, Q, Q, H, 0.0, 0.0]), false),
];

pub fn find(id: &str) -> Option<&'static Cell> {
    let id = id.to_lowercase();
    CELLS.iter().find(|c| c.id == id || c.name.to_lowercase() == id)
}

/// Sine and cosine of three angles, given in whole turns. This is where most of the time goes when a
/// lattice is sampled, and three at once are many times faster than the ones of the system.
#[inline]
fn sin_cos(u: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    // Half of the angle lies within a quarter turn, where 17 terms are exact to twelve digits.
    let a = u.map(|u| (u - (u + 0.5).floor()) * PI);
    let q = a.map(|a| a * a);
    let series = |c: [f64; 8]| {
        let mut r = [c[0]; 3];
        for c in &c[1..] {
            for i in 0..3 {
                r[i] = r[i] * q[i] + c;
            }
        }
        r
    };
    let s = series([-1.0 / 1_307_674_368_000.0, 1.0 / 6_227_020_800.0, -1.0 / 39_916_800.0, 1.0 / 362_880.0, -1.0 / 5040.0, 1.0 / 120.0, -1.0 / 6.0, 1.0]);
    let c = series([-1.0 / 87_178_291_200.0, 1.0 / 479_001_600.0, -1.0 / 3_628_800.0, 1.0 / 40_320.0, -1.0 / 720.0, 1.0 / 24.0, -0.5, 1.0]);
    let (mut sin, mut cos) = ([0.0; 3], [0.0; 3]);
    for i in 0..3 {
        let s = s[i] * a[i];
        sin[i] = 2.0 * s * c[i];
        cos[i] = 1.0 - 2.0 * s * s;
    }
    (sin, cos)
}

/// Value of a sheet function and its slope for the angle, at a place in the cell.
#[inline]
pub fn sheet_value(n: u8, u: [f64; 3]) -> (f64, [f64; 3]) {
    let ([sx, sy, sz], [cx, cy, cz]) = sin_cos(u);
    let (s2x, s2y, s2z) = (2.0 * sx * cx, 2.0 * sy * cy, 2.0 * sz * cz);
    let (c2x, c2y, c2z) = (1.0 - 2.0 * sx * sx, 1.0 - 2.0 * sy * sy, 1.0 - 2.0 * sz * sz);
    match n {
        0 => (sx * cy + sy * cz + sz * cx, [cx * cy - sz * sx, cy * cz - sx * sy, cz * cx - sy * sz]),
        1 => (cx + cy + cz, [-sx, -sy, -sz]),
        2 => (
            sx * sy * sz + sx * cy * cz + cx * sy * cz + cx * cy * sz,
            [
                cx * sy * sz + cx * cy * cz - sx * sy * cz - sx * cy * sz,
                sx * cy * sz - sx * sy * cz + cx * cy * cz - cx * sy * sz,
                sx * sy * cz - sx * cy * sz - cx * sy * sz + cx * cy * cz,
            ],
        ),
        3 => (
            2.0 * (cx * cy + cy * cz + cz * cx) - (c2x + c2y + c2z),
            [2.0 * (s2x - sx * (cy + cz)), 2.0 * (s2y - sy * (cx + cz)), 2.0 * (s2z - sz * (cx + cy))],
        ),
        4 => (3.0 * (cx + cy + cz) + 4.0 * cx * cy * cz, [-sx * (3.0 + 4.0 * cy * cz), -sy * (3.0 + 4.0 * cx * cz), -sz * (3.0 + 4.0 * cx * cy)]),
        5 => (
            4.0 * cx * cy * cz - (c2x * c2y + c2y * c2z + c2z * c2x),
            [2.0 * s2x * (c2y + c2z) - 4.0 * sx * cy * cz, 2.0 * s2y * (c2x + c2z) - 4.0 * cx * sy * cz, 2.0 * s2z * (c2x + c2y) - 4.0 * cx * cy * sz],
        ),
        6 => (
            c2x * sy * cz + cx * c2y * sz + sx * cy * c2z,
            [
                cx * cy * c2z - 2.0 * s2x * sy * cz - sx * c2y * sz,
                c2x * cy * cz - 2.0 * cx * s2y * sz - sx * sy * c2z,
                cx * c2y * cz - c2x * sy * sz - 2.0 * sx * cy * s2z,
            ],
        ),
        7 => (
            s2x * cy * sz + s2y * cz * sx + s2z * cx * sy - c2x * c2y - c2y * c2z - c2z * c2x + 0.3,
            [
                2.0 * c2x * cy * sz + s2y * cz * cx - s2z * sx * sy + 2.0 * s2x * (c2y + c2z),
                2.0 * c2y * cz * sx + s2z * cx * cy - s2x * sy * sz + 2.0 * s2y * (c2x + c2z),
                2.0 * c2z * cx * sy + s2x * cy * cz - s2y * sz * sx + 2.0 * s2z * (c2x + c2y),
            ],
        ),
        _ => (
            1.1 * (s2x * sz * cy + s2y * sx * cz + s2z * sy * cx) - 0.2 * (c2x * c2y + c2y * c2z + c2z * c2x) - 0.4 * (c2x + c2y + c2z),
            [
                1.1 * (2.0 * c2x * sz * cy + s2y * cx * cz - s2z * sy * sx) + 0.4 * s2x * (c2y + c2z) + 0.8 * s2x,
                1.1 * (2.0 * c2y * sx * cz + s2z * cy * cx - s2x * sz * sy) + 0.4 * s2y * (c2x + c2z) + 0.8 * s2y,
                1.1 * (2.0 * c2z * sy * cx + s2x * cz * cy - s2y * sx * sz) + 0.4 * s2z * (c2x + c2y) + 0.8 * s2z,
            ],
        ),
    }
}

/// Distance to a strut from a to b.
#[inline]
fn to_strut(p: [f64; 3], s: &[f64; 6]) -> f64 {
    let b = [s[3] - s[0], s[4] - s[1], s[5] - s[2]];
    let a = [p[0] - s[0], p[1] - s[1], p[2] - s[2]];
    let h = ((a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / (b[0] * b[0] + b[1] * b[1] + b[2] * b[2])).clamp(0.0, 1.0);
    let d = [a[0] - h * b[0], a[1] - h * b[1], a[2] - h * b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Joints of the diamond struts.
pub const JOINTS: [[f64; 3]; 4] = [[0.25, 0.25, 0.25], [0.75, 0.75, 0.25], [0.75, 0.25, 0.75], [0.25, 0.75, 0.75]];
pub const ARMS: [[f64; 6]; 4] =
    [[0.0, 0.0, 0.0, -0.25, -0.25, -0.25], [0.0, 0.0, 0.0, -0.25, 0.25, 0.25], [0.0, 0.0, 0.0, 0.25, -0.25, 0.25], [0.0, 0.0, 0.0, 0.25, 0.25, -0.25]];

impl Cell {
    pub fn number(&self) -> usize {
        CELLS.iter().position(|c| c.id == self.id).unwrap_or(0)
    }

    pub fn is_sheet(&self) -> bool {
        matches!(self.kind, Kind::Sheet(_))
    }

    /// Whether `distance` is right far away from the walls as well. For the sheets with many small
    /// holes it is only right close to them.
    pub fn exact(&self) -> bool {
        match self.kind {
            Kind::Struts => true,
            Kind::Sheet(n) => n < 4,
        }
    }

    /// Distance to the middle of the struts, in cells.
    pub fn to_struts(&self, u: [f64; 3]) -> f64 {
        if self.tetra {
            let f = u.map(|v| v - v.floor());
            let mut d = 9.0f64;
            for j in &JOINTS {
                let x: [f64; 3] = std::array::from_fn(|a| f[a] - j[a] - (f[a] - j[a]).round());
                for arm in &ARMS {
                    d = d.min(to_strut(x, arm));
                }
            }
            return d;
        }
        let [mut x, mut y, mut z] = u.map(|v| (v - 0.5 - (v - 0.5).round()).abs());
        let mut d = if self.upright { (0.5 - x).hypot(0.5 - y) } else { 9.0 };
        if x < y {
            std::mem::swap(&mut x, &mut y);
        }
        if y < z {
            std::mem::swap(&mut y, &mut z);
        }
        if x < y {
            std::mem::swap(&mut x, &mut y);
        }
        for s in &self.struts[..self.count] {
            d = d.min(to_strut([x, y, z], s));
        }
        d
    }

    /// Distance in mm to the middle of the struts, in a cell that measures `s` mm along its three axes.
    pub fn to_struts_in(&self, u: [f64; 3], s: [f64; 3]) -> f64 {
        let long = |a: [f64; 3]| (0..3).map(|i| (a[i] * s[i]).powi(2)).sum::<f64>();
        let far = |p: [f64; 3], t: &[f64; 6]| {
            let b: [f64; 3] = std::array::from_fn(|i| t[i + 3] - t[i]);
            let a: [f64; 3] = std::array::from_fn(|i| p[i] - t[i]);
            let along = (0..3).map(|i| a[i] * b[i] * s[i] * s[i]).sum::<f64>();
            let h = (along / long(b)).clamp(0.0, 1.0);
            long(std::array::from_fn(|i| a[i] - h * b[i]))
        };
        let mut d = f64::MAX;
        if self.tetra {
            let f = u.map(|v| v - v.floor());
            for j in &JOINTS {
                let x: [f64; 3] = std::array::from_fn(|a| f[a] - j[a] - (f[a] - j[a]).round());
                for arm in &ARMS {
                    d = d.min(far(x, arm));
                }
            }
            return d.sqrt();
        }
        // The three mirrors through the middle still hold, the ones that swap axes do not.
        let p = u.map(|v| (v - 0.5 - (v - 0.5).round()).abs());
        if self.upright {
            d = ((0.5 - p[0]) * s[0]).powi(2) + ((0.5 - p[1]) * s[1]).powi(2);
        }
        for t in &self.struts[..self.count] {
            for [a, b, c] in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
                d = d.min(far(p, &[t[a], t[b], t[c], t[a + 3], t[b + 3], t[c + 3]]));
            }
        }
        d.sqrt()
    }

    /// Distance in mm to a wall or strut of `wall` mm, in a cell of `s` mm along its three axes.
    /// `size` is the length that the cell was asked for.
    #[inline]
    pub fn distance_in(&self, u: [f64; 3], s: [f64; 3], size: f64, wall: f64) -> f64 {
        match self.kind {
            Kind::Struts if s == [size; 3] => self.to_struts(u) * size - wall / 2.0,
            Kind::Struts => self.to_struts_in(u, s) - wall / 2.0,
            Kind::Sheet(_) => self.sheet_distance(u, s, size, wall),
        }
    }

    #[inline]
    fn sheet_distance(&self, u: [f64; 3], s: [f64; 3], size: f64, wall: f64) -> f64 {
        self.to_middle(u, s, size) - wall / 2.0
    }

    /// Distance in mm to the middle of the nearest sheet.
    ///
    /// The function is not a distance. Its value divided by its slope says roughly where the middle
    /// of the wall is. A second look there, or at most a tenth of a cell away, tells how the
    /// function really falls on the way.
    #[inline]
    fn to_middle(&self, u: [f64; 3], s: [f64; 3], size: f64) -> f64 {
        let Kind::Sheet(n) = self.kind else { return f64::MAX };
        let (f, g) = sheet_value(n, u);
        let g = [g[0] * TAU / s[0], g[1] * TAU / s[1], g[2] * TAU / s[2]];
        let slope = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt().max(1e-9 / size);
        let d = f / slope;
        // In the middle itself there is nothing to improve, the two looks would only differ by the
        // last digits.
        if d.abs() < 1e-7 * size {
            return d.abs();
        }
        let far = LOOK * size;
        let step = d.clamp(-far, far);
        let (rest, _) = sheet_value(n, std::array::from_fn(|a| u[a] - step * g[a] / (slope * s[a])));
        let fall = f - rest;
        // Where it hardly falls, the next wall is far away. The limit has no step in it, or thick
        // walls would tear there.
        let most = 1.4 * d.abs().max(far);
        if fall * f <= 0.0 { most } else { (step * f / fall).abs().min(most) }
    }

    /// The thinnest wall that fills this point, for a straight cell of edge 1.
    fn filled_from(&self, u: [f64; 3]) -> f64 {
        if self.is_sheet() { 2.0 * self.to_middle(u, [1.0; 3], 1.0) } else { 2.0 * self.to_struts(u) }
    }

    /// Distance to a wall or strut of thickness `wall`, in a straight cell of edge 1.
    #[inline]
    pub fn distance(&self, u: [f64; 3], wall: f64) -> f64 {
        match self.kind {
            Kind::Struts => self.to_struts(u) - wall / 2.0,
            Kind::Sheet(_) => self.sheet_distance(u, [1.0; 3], 1.0, wall),
        }
    }

    /// Filled share of one cell with walls of this thickness, sampled on n³ points with a soft edge.
    pub fn sample(&self, wall: f64, n: usize) -> f64 {
        let h = 1.0 / n as f64;
        let mut s = 0.0;
        for i in 0..n * n * n {
            let u = [i % n, i / n % n, i / n / n].map(|v| (v as f64 + 0.5) * h);
            s += (0.5 - self.distance(u, wall) / h).clamp(0.0, 1.0);
        }
        s * h * h * h
    }

    /// How much is filled for 65 walls, divided by the wall (sheets) or its square (struts). That
    /// number changes slowly, so it can be read between the steps, down to the thinnest walls.
    ///
    /// The numbers are stored. Counting them at first use would need all threads, and a thread that
    /// waits for this table cannot count: the program would stand still.
    fn table(&self) -> &'static [f64] {
        static ALL: OnceLock<Vec<Vec<f64>>> = OnceLock::new();
        &ALL.get_or_init(|| serde_json::from_str(include_str!("filled.json")).unwrap_or_default())[self.number()]
    }

    /// Counts the numbers of `table`.
    pub fn count_filled(&self) -> Vec<f64> {
        let most = self.thickest();
        let bins = (1..POINTS + 1)
            .into_par_iter()
            .with_min_len(4096)
            .fold(
                || [0u32; STEPS + 1],
                |mut bins, i| {
                    let u = std::array::from_fn(|a| crate::lattice::spread(i, a));
                    let wall = self.filled_from(u);
                    let bin = (wall / most * STEPS as f64).max(0.0) as usize;
                    if bin < STEPS {
                        bins[bin + 1] += 1;
                    }
                    bins
                },
            )
            .reduce(|| [0; STEPS + 1], |a, b| std::array::from_fn(|i| a[i] + b[i]));
        let mut t = vec![0.0; STEPS + 1];
        let mut sum = 0;
        for i in 1..=STEPS {
            sum += bins[i];
            t[i] = sum as f64 / POINTS as f64 / self.law(most * i as f64 / STEPS as f64);
        }
        // The first steps hold too few points.
        for i in (0..4).rev() {
            t[i] = 2.0 * t[i + 1] - t[i + 2];
        }
        t.iter().map(|v| (v * 1e6).round() / 1e6).collect()
    }

    fn law(&self, wall: f64) -> f64 {
        if self.is_sheet() { wall } else { wall * wall }
    }

    /// The table ends here, in cells.
    fn thickest(&self) -> f64 {
        if self.is_sheet() { 0.42 } else { 0.5 }
    }

    /// Filled share for a wall, both measured in cells.
    pub fn density(&self, wall: f64) -> f64 {
        let t = self.table();
        let wall = wall.clamp(0.0, self.thickest());
        let f = wall / self.thickest() * STEPS as f64;
        let i = (f as usize).min(STEPS - 1);
        (t[i] + (t[i + 1] - t[i]) * (f - i as f64)) * self.law(wall)
    }

    /// The wall that gives this share.
    pub fn wall(&self, density: f64) -> f64 {
        let (mut lo, mut hi) = (0.0, self.thickest());
        for _ in 0..40 {
            let m = 0.5 * (lo + hi);
            if self.density(m) < density { lo = m } else { hi = m }
        }
        0.5 * (lo + hi)
    }

    /// The densest cell that still has holes.
    pub fn densest(&self) -> f64 {
        self.density(self.thickest())
    }
}

/// How far the second look at a sheet goes, in cells. The next sheet is always further away.
const LOOK: f64 = 0.1;
const STEPS: usize = 64;
const POINTS: usize = 2_000_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretched_struts_agree_with_straight_ones() {
        for c in CELLS.iter().filter(|c| !c.is_sheet()) {
            for i in 0..2000 {
                let u = [0.754_877_7, 0.569_840_3, 0.330_1].map(|s| i as f64 * s);
                assert!((c.to_struts_in(u, [8.0; 3]) - 8.0 * c.to_struts(u)).abs() < 1e-9, "{}", c.id);
            }
        }
        // Twice as long along x: the upright edges of a cube move apart.
        let c = find("cubic").unwrap();
        assert!((c.to_struts_in([0.25, 0.0, 0.5], [2.0, 1.0, 1.0]) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn fast_sine_is_right() {
        for i in -900..900 {
            let u = i as f64 * 0.00713;
            let (s, c) = sin_cos([u, u + 0.25, -u]);
            for (k, v) in [u, u + 0.25, -u].iter().enumerate() {
                assert!((s[k] - (v * TAU).sin()).abs() < 2e-10 && (c[k] - (v * TAU).cos()).abs() < 2e-10, "{u} {k}");
            }
        }
    }

    /// Rows of points that hit the middle of a wall exactly once were taken for holes.
    #[test]
    fn the_middle_of_a_wall_is_filled() {
        for c in CELLS.iter().filter(|c| c.is_sheet()) {
            for n in [40, 48, 72, 96] {
                for i in 0..n * n * n / 7 {
                    let e = i * 7;
                    let u = [e % n, e / n % n, e / n / n].map(|v| (v as f64 + 0.5) / n as f64);
                    if sheet_value(
                        match c.kind {
                            Kind::Sheet(n) => n,
                            _ => 0,
                        },
                        u,
                    )
                    .0
                    .abs()
                        < 1e-9
                    {
                        assert!(c.distance(u, 0.09) < -0.0449, "{} {u:?} {}", c.id, c.distance(u, 0.09));
                        assert!(c.filled_from(u) < 1e-6, "{} {u:?}", c.id);
                    }
                }
            }
        }
    }

    #[test]
    fn stored_shares_come_out_again() {
        for c in CELLS.iter().step_by(4) {
            assert_eq!(c.table(), c.count_filled(), "{}", c.id);
        }
    }

    #[test]
    fn filled_shares_are_right() {
        for c in &CELLS {
            for w in [0.06, 0.12, 0.2] {
                let (a, b) = (c.density(w), c.sample(w, 100));
                assert!((a / b - 1.0).abs() < 0.01, "{} {w}: {a} {b}", c.id);
                assert!((c.wall(a) - w).abs() < 1e-6);
            }
        }
        // Three struts of length 1 per cell, minus what they share in the joint.
        let c = find("cubic").unwrap();
        let (w, pi) = (0.02f64, std::f64::consts::PI);
        assert!((c.density(w) / (3.0 * pi * w * w / 4.0 - 2f64.sqrt() * w.powi(3)) - 1.0).abs() < 0.02, "{}", c.density(w));
    }

    #[test]
    fn no_two_cells_are_the_same() {
        let all: Vec<f64> = CELLS.iter().map(|c| c.sample(0.1, 24)).collect();
        for i in 0..20 {
            for j in 0..i {
                assert!((all[i] - all[j]).abs() > 1e-6, "{} {}", CELLS[i].id, CELLS[j].id);
            }
        }
    }
}
