//! Calculations with a known answer. The program can run them on any computer, and the tests of
//! this library run the same ones.

use crate::cells::{CELLS, find};
use crate::element::{Law, blocks, isotropic, stiffness};
use crate::grip::Grip;
use crate::homog::{average, fill, fill_with, inverse, pulls};
use crate::lattice::Map;
use crate::multigrid::{Level, Solver};
use crate::part::{Part, Shape};
use crate::proof::stress_at;
use crate::study::{Plan, towards_zero};
use crate::tables::{NU, Table, law};
use crate::vec3::*;
use crate::voxels::{Body, FULL, Field, Grid, field};
use std::sync::OnceLock;
use std::time::Instant;

/// How ours has to compare with the known number.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Rule {
    /// No further off than this share.
    Within(f64),
    /// Not above it.
    Below,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Check {
    pub id: String,
    pub name: String,
    /// What is compared, with its unit.
    pub what: String,
    /// Where the known number comes from.
    pub source: String,
    pub known: f64,
    pub ours: f64,
    pub rule: Rule,
    /// How large the calculation was.
    pub size: String,
    pub seconds: f64,
}

impl Check {
    /// How far off, as a share of the known number.
    pub fn off(&self) -> f64 {
        if self.known == 0.0 { self.ours } else { self.ours / self.known - 1.0 }
    }

    pub fn holds(&self) -> bool {
        match self.rule {
            Rule::Within(t) => self.off().abs() <= t,
            Rule::Below => self.ours <= self.known,
        }
    }
}

/// Everything there is to check, in the order of the list.
pub const ALL: [&str; 18] = [
    "cube",
    "side",
    "plates",
    "beam",
    "twist",
    "hole",
    "hole-limit",
    "plate",
    "octet",
    "cubic",
    "bound",
    "gyroid",
    "tables",
    "map",
    "wall",
    "forces",
    "mesh",
    "doubt",
];

/// Stiffness of the gyroid, 20 % filled, with more and more cubes along its edge. Calculated by
/// `sheet_with`, stored because the last ones take minutes.
pub const FINER: &[(usize, f64)] = &[(16, 0.079432), (24, 0.073044), (32, 0.071252), (48, 0.070399), (64, 0.069912), (80, 0.069787), (96, 0.069670)];

/// The answers from the computer of the author, to show before anybody has run them here.
pub fn stored() -> &'static [Check] {
    static ALL: OnceLock<Vec<Check>> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(include_str!("known.json")).unwrap_or_default())
}

struct Made {
    name: &'static str,
    what: &'static str,
    source: &'static str,
    known: f64,
    ours: f64,
    rule: Rule,
    size: String,
}

pub fn run(id: &str) -> Option<Check> {
    let clock = Instant::now();
    let m = match id {
        "cube" => cube(false),
        "side" => cube(true),
        "plates" => plates(),
        "beam" => beam(),
        "twist" => turned(),
        "hole" => {
            let v = hole(20);
            Made {
                name: "Stress at a round hole",
                what: "peak, times the pull",
                source: "Southwell, Gough and Goodier, (27 − 15ν) / (2 (7 − 5ν))",
                known: hole_known(),
                ours: v,
                rule: Rule::Within(0.05),
                size: "50³ cubes, 20 per radius".into(),
            }
        }
        "hole-limit" => {
            let g = towards_zero((1.0 / 14.0, hole(14)), (1.0 / 21.0, hole(21)));
            Made {
                name: "The same, two sizes of cubes",
                what: "for endlessly small cubes",
                source: "the same exact solution",
                known: hole_known(),
                ours: g.value,
                rule: Rule::Within(0.03),
                size: "35³ and 53³ cubes".into(),
            }
        }
        "plate" => plate(),
        "octet" => struts("octet"),
        "cubic" => struts("cubic"),
        "bound" => bound(),
        "gyroid" => sheet(),
        "tables" => tables(),
        "map" => map(),
        "wall" => wall(),
        "forces" => forces(),
        "mesh" => mesh(),
        "doubt" => doubt(),
        _ => return None,
    };
    Some(Check {
        id: id.into(),
        name: m.name.into(),
        what: m.what.into(),
        source: m.source.into(),
        known: m.known,
        ours: m.ours,
        rule: m.rule,
        size: m.size,
        seconds: clock.elapsed().as_secs_f64(),
    })
}

fn cube(side: bool) -> Made {
    let a = average([12; 3], &vec![FULL; 12 * 12 * 12], NU, true, 1e-8);
    let s = inverse(&a.c);
    if side {
        Made {
            name: "Solid cube, side strain",
            what: "Poisson's number comes back",
            source: "exact",
            known: NU,
            ours: -s[0][1] / s[0][0],
            rule: Rule::Within(1e-3),
            size: "12³ cubes".into(),
        }
    } else {
        Made {
            name: "Solid cube, pulled",
            what: "stiffness comes back",
            source: "exact",
            known: 1.0,
            ours: 1.0 / s[0][0],
            rule: Rule::Within(1e-3),
            size: "12³ cubes".into(),
        }
    }
}

fn plates() -> Made {
    let a = average([24; 3], &fill_with(24, |u| (u[2] - 0.5).abs() - 0.25), NU, true, 1e-8);
    Made {
        name: "Plates, half of the space",
        what: "stiffness along them",
        source: "0.5 / (1 − ν²), exact",
        known: 0.5 / (1.0 - NU * NU),
        ours: a.c[0][0],
        rule: Rule::Within(1e-3),
        size: "24³ cubes".into(),
    }
}

/// Solves with given movements at held corners. Returns all movements.
fn with_movements(body: Body, law: &Law, held: &[u8], mut u: Field<f64>, load: Option<Field<f64>>) -> (Body, Field<f64>) {
    let (k, _) = stiffness(law, true);
    let n = body.nn;
    let mut f = load.unwrap_or_else(|| field(n));
    body.apply(&blocks(&k), -body.grid.h, &u, &mut f);
    for a in 0..3 {
        f[a].iter_mut().zip(held).filter(|(_, h)| **h >> a & 1 == 1).for_each(|(f, _)| *f = 0.0);
    }
    let mut solver = Solver::new(Level::same(body, &k, held), held);
    let mut d = field(n);
    solver.solve(&f, &mut d, 1e-8, 200, &mut |_, _| true);
    for a in 0..3 {
        u[a].iter_mut().zip(&d[a]).for_each(|(u, d)| *u += d);
    }
    (solver.levels.swap_remove(0).body, u)
}

/// A beam of 60 x 10 x 10 mm held at one end, pulled down with 20 N at the other.
fn beam() -> Made {
    let (e, p, l, b) = (1500.0f64, 20.0f64, 60.0f64, 10.0f64);
    let n = 10;
    let grid = Grid { n: [6 * n, n, n], h: b / n as f64, lo: [0.0; 3] };
    let body = Body::new(grid.clone(), &vec![FULL; grid.len()], false);
    // How the shear spreads over a square section, and the end section kept free to change its shape.
    let (inertia, shear) = (b.powi(4) / 12.0, e / (2.0 * (1.0 + NU)));
    let kappa = 10.0 * (1.0 + NU) / (12.0 + 11.0 * NU);
    let known = p * l.powi(3) / (3.0 * e * inertia) + p * l / (kappa * shear * b * b);
    let mut held = vec![0u8; body.nn];
    let mut f = field::<f64>(body.nn);
    let mut end = Vec::new();
    body.each_node(|c, at| {
        if at[0] == 0 {
            held[c] = 1 | if at[2] == n / 2 { 4 } else { 0 } | if at[1] == n / 2 { 2 } else { 0 };
        }
        if at[0] == 6 * n {
            // Shear stress of a beam: a parabola over the height, summed up on each corner.
            let half = |q: usize| if q == 0 || q == n { 0.5 } else { 1.0 };
            let y = 2.0 * at[2] as f64 / n as f64 - 1.0;
            let w = half(at[1]) * (1.0 - y * y);
            end.push((c, w));
        }
    });
    let all: f64 = end.iter().map(|e| e.1).sum();
    end.iter().for_each(|(c, w)| f[2][*c] = -p * w / all);
    let u = field(body.nn);
    let (_, u) = with_movements(body, &isotropic(e, NU), &held, u, Some(f));
    let ours = -end.iter().map(|(c, w)| u[2][*c] * w / all).sum::<f64>();
    Made {
        name: "Beam of 60 × 10 × 10 mm",
        what: "bend at the end in mm",
        source: "Timoshenko, F L³ / 3EI + F L / κGA",
        known,
        ours,
        rule: Rule::Within(0.02),
        size: "60 × 10 × 10 cubes".into(),
    }
}

/// A cell pulled along a slanted direction must be as stiff as its turned matrix says.
fn turned() -> Made {
    use crate::tables::turn;
    // Layers turned by 90 degrees through the rotation of the matrix, against layers built that way.
    let flat = average([16; 3], &fill_with(16, |u| (u[2] - 0.5).abs() - 0.15), NU, true, 1e-8);
    let upright = average([16; 3], &fill_with(16, |u| (u[0] - 0.5).abs() - 0.15), NU, true, 1e-8);
    let t = turn(&flat.c, &[[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]);
    let mut worst = 0.0f64;
    for i in 0..6 {
        for j in 0..6 {
            worst = worst.max((t[i][j] - upright.c[i][j]).abs());
        }
    }
    Made {
        name: "Cells in another direction",
        what: "largest number that differs",
        source: "the cell built that way",
        known: 0.0,
        ours: worst / flat.c[0][0],
        rule: Rule::Within(1e-4),
        size: "16³ cubes".into(),
    }
}

fn hole_known() -> f64 {
    (27.0 - 15.0 * NU) / (2.0 * (7.0 - 5.0 * NU))
}

/// Movement around a round hole of radius 1 in an endless block of stiffness 1 that is pulled with
/// 1 along z.
fn around_hole(p: V) -> V {
    let g = 1.0 / (2.0 * (1.0 + NU));
    let (r, rho) = (len(p), p[0].hypot(p[1]));
    let (c, s) = (p[2] / r, rho / r);
    let (c2, s2) = (c * c - s * s, 2.0 * s * c);
    let q = 1.0 / (8.0 * g * (7.0 - 5.0 * NU));
    let (a, b, d) = (-(13.0 - 10.0 * NU) * q, q, 5.0 * (1.0 - 2.0 * NU) * q);
    let out = -a / r.powi(2) - 3.0 * b / r.powi(4) + ((5.0 - 4.0 * NU) / (1.0 - 2.0 * NU) * d / r.powi(2) - 9.0 * b / r.powi(4)) * c2;
    let along = -(2.0 * d / r.powi(2) + 6.0 * b / r.powi(4)) * s2;
    let side = if rho > 1e-12 { (out * s + along * c) / rho } else { 0.0 };
    [p[0] * (side - NU), p[1] * (side - NU), p[2] + out * c - along * s]
}

/// Stress at the widest place of the hole, with `n` cubes per radius.
pub fn hole(n: usize) -> f64 {
    let h = 1.0 / n as f64;
    let m = (2.5 * n as f64).round() as usize;
    let grid = Grid { n: [m; 3], h, lo: [0.0; 3] };
    let fill = shares(&grid, |p| 1.0 - len(p));
    let body = Body::new(grid.clone(), &fill, false);
    let mut held = vec![0u8; body.nn];
    let mut u = field::<f64>(body.nn);
    body.each_node(|i, at| {
        if at.contains(&m) {
            held[i] = 7;
            let v = around_hole(grid.corner(at[0], at[1], at[2]));
            (0..3).for_each(|a| u[a][i] = v[a]);
        } else {
            held[i] = (0..3).fold(0, |b, a| b | u8::from(at[a] == 0) << a);
        }
    });
    let law = isotropic(1.0, NU);
    let (body, u) = with_movements(body, &law, &held, u, None);
    stress_at(&body, &u, &law, [1.0, 0.0, 0.0], [true; 3]).map_or(0.0, |s| s[2])
}

fn shares(grid: &Grid, distance: impl Fn(V) -> f64 + Sync) -> Vec<u8> {
    use rayon::prelude::*;
    const M: usize = 4;
    let w = grid.h / M as f64;
    (0..grid.len())
        .into_par_iter()
        .with_min_len(512)
        .map(|e| {
            let [i, j, k] = grid.place(e);
            let d = distance(grid.centre(i, j, k));
            if d.abs() > 1.6 * grid.h {
                return if d < 0.0 { FULL } else { 0 };
            }
            let o = grid.corner(i, j, k);
            let s: f64 = (0..M * M * M)
                .map(|q| {
                    (0.5 - distance([o[0] + ((q % M) as f64 + 0.5) * w, o[1] + ((q / M % M) as f64 + 0.5) * w, o[2] + ((q / M / M) as f64 + 0.5) * w]) / w)
                        .clamp(0.0, 1.0)
                })
                .sum();
            (s / (M * M * M) as f64 * FULL as f64).round() as u8
        })
        .collect()
}

/// Thick plate with an oval hole under pressure, a quarter of it (NAFEMS LE10). Stress along y at
/// the edge of the hole on the upper side, in MPa.
fn plate() -> Made {
    let ours = oval_plate(24);
    Made {
        name: "Thick plate with an oval hole",
        what: "stress at point D in MPa",
        source: "NAFEMS LE10",
        known: -5.38,
        ours,
        rule: Rule::Within(0.05),
        size: "24 cubes over the height".into(),
    }
}

pub fn oval_plate(n: usize) -> f64 {
    let h = 0.6 / n as f64;
    // Distance to an oval, right to first order. That is enough for shares of cubes.
    let oval = |p: V, a: f64, b: f64| {
        let f = (p[0] / a).powi(2) + (p[1] / b).powi(2);
        let g = 2.0 * (p[0] / (a * a)).hypot(p[1] / (b * b));
        (f - 1.0) / g.max(1e-9)
    };
    let outer = |p: V| oval(p, 3.25, 2.75);
    let grid = Grid { n: [(3.25 / h).ceil() as usize + 1, (2.75 / h).ceil() as usize + 1, n], h, lo: [0.0; 3] };
    // The outer edge cannot move sideways, so what is beyond it does not matter. Full cubes there
    // leave the corners that are held in the right place.
    let fill: Vec<u8> = shares(&grid, |p| -oval(p, 2.0, 1.0))
        .into_iter()
        .enumerate()
        .map(|(e, f)| {
            let [i, j, k] = grid.place(e);
            if outer(grid.centre(i, j, k)) > 0.9 * h { 0 } else { f }
        })
        .collect();
    let body = Body::new(grid.clone(), &fill, false);
    let mut held = vec![0u8; body.nn];
    let mut f = field::<f64>(body.nn);
    body.each_node(|c, at| {
        let p = grid.corner(at[0], at[1], at[2]);
        let edge = outer(p) > -0.5 * h;
        held[c] = u8::from(at[0] == 0 || edge) | u8::from(at[1] == 0 || edge) << 1 | u8::from(edge && at[2] == n / 2) << 2;
    });
    let law = isotropic(210_000.0, NU);
    body.each(|e, at, c| {
        if at[2] == n - 1 {
            let [i, j, k] = at;
            // Only the part of the cube inside the outer edge is pressed.
            let inside = (0.5 - outer(grid.centre(i, j, k)) / h).clamp(0.0, 1.0);
            (4..8).for_each(|m| f[2][c[m] as usize] -= h * h / 4.0 * body.fill[e] as f64 / FULL as f64 * inside);
        }
    });
    let u = field(body.nn);
    let (body, u) = with_movements(body, &law, &held, u, Some(f));
    stress_at(&body, &u, &law, [2.0, 0.0, 0.6], [false, true, false]).map_or(0.0, |s| s[1])
}

/// Struts that are only pulled or pushed: the stiffness is the share of the solid times a number
/// that follows from their directions. The joints make it stiffer by about the thickness of a strut
/// over its length, which grows like the root of the filled share. So two thin ones are followed
/// back to nothing along that root.
fn struts(id: &'static str) -> Made {
    let cell = &CELLS[find(id).map_or(0, |c| c.number())];
    // `long`: length of all struts in a cell of edge 1.
    let (name, source, known, long) = if id == "octet" {
        ("Octet, endlessly thin", "Deshpande, Fleck, Ashby 2001, ρ / 9", 1.0 / 9.0, 12.0 * 2f64.sqrt())
    } else {
        ("Cubic frame, endlessly thin", "a third of the struts carry, ρ / 3", 1.0 / 3.0, 3.0)
    };
    // Real struts have joints, which make them shorter and stiffer. Three thicknesses and a parabola
    // through them show where that ends. Six or seven cubes across a strut each time.
    let [a, b, c] = [(0.05, 128), (0.1, 64), (0.15, 48)].map(|(w, n): (f64, usize)| {
        let s = pulls([n; 3], &fill(cell, w, n), NU, true, 1e-5, &[0])[0].0;
        let e = s[0] - 2.0 * s[1] * s[1] / (s[0] + s[1]);
        e / (long * std::f64::consts::PI * w * w / 4.0)
    });
    Made {
        name,
        what: "stiffness over struts volume",
        source,
        known,
        ours: 3.0 * a - 3.0 * b + c,
        rule: Rule::Within(0.05),
        size: "48³ to 128³ cubes, struts of 0.15, 0.1 and 0.05 cells".into(),
    }
}

/// The upper bound of Hashin and Shtrikman for a solid with holes: against pressure from all sides,
/// and against a pull if it is equally stiff in every direction. The solid has E = 1.
pub fn upper_bound(d: f64) -> [f64; 2] {
    let (k, g) = (1.0 / (3.0 * (1.0 - 2.0 * NU)), 1.0 / (2.0 * (1.0 + NU)));
    let bulk = k + (1.0 - d) / (-1.0 / k + 3.0 * d / (3.0 * k + 4.0 * g));
    let shear = g + (1.0 - d) / (-1.0 / g + 6.0 * d * (k + 2.0 * g) / (5.0 * g * (3.0 * k + 4.0 * g)));
    [bulk, 9.0 * bulk * shear / (3.0 * bulk + shear)]
}

/// Stiffness against pressure from all sides.
pub fn bulk(c: &crate::tables::Six) -> f64 {
    (2.0 * c[0] + c[3] + 2.0 * c[1] + 4.0 * c[2]) / 9.0
}

/// No mixture with holes can be stiffer against pressure from all sides than Hashin and Shtrikman's
/// bound. The cell that comes closest to it.
fn bound() -> Made {
    let mut worst = 0.0f64;
    let mut n = 0;
    for cell in &CELLS {
        let t = Table::of(cell);
        for (d, c) in t.density.iter().zip(&t.c) {
            worst = worst.max(bulk(c) / upper_bound(*d)[0]);
            n += 1;
        }
    }
    Made {
        name: "All below the upper bound",
        what: "the highest share of the bound",
        source: "Hashin and Shtrikman 1963",
        known: 1.0,
        ours: worst,
        rule: Rule::Below,
        size: format!("{n} cells and densities"),
    }
}

/// Stiffness of the gyroid, 20 % filled, in n³ cubes.
pub fn sheet_with(n: usize) -> f64 {
    let cell = &CELLS[0];
    let a = average([n; 3], &fill(cell, cell.wall(0.2), n), NU, true, 1e-6);
    1.0 / inverse(&a.c)[0][0]
}

/// The estimate from coarse cubes against a much finer calculation.
fn sheet() -> Made {
    let e = sheet_with;
    let g = towards_zero((1.0 / 24.0, e(24)), (1.0 / 36.0, e(36)));
    Made {
        name: "Gyroid, 20 % filled",
        what: "from 24³ and 36³ cubes",
        source: "our own, with 72³ cubes",
        known: e(72),
        ours: g.value,
        rule: Rule::Within(0.05),
        size: "up to 72³ cubes".into(),
    }
}

fn tables() -> Made {
    let cell = &CELLS[2];
    let a = crate::tables::entry(cell, 0.2, 48);
    let t = law(&Table::of(cell).at(a.density));
    Made {
        name: "Stored numbers of a cell",
        what: "diamond, 20 % filled, stiffness",
        source: "worked out again now",
        known: 1.0 / inverse(&a.c)[0][0],
        ours: 1.0 / inverse(&t)[0][0],
        rule: Rule::Within(0.005),
        size: "48³ cubes".into(),
    }
}

fn map() -> Made {
    let map = Map::Cylinder { centre: [0.0; 3], axis: [0.0, 0.0, 1.0], count: 24, start: 2.0 };
    let (e1, e2) = (beside([0.0, 0.0, 1.0]), cross([0.0, 0.0, 1.0], beside([0.0, 0.0, 1.0])));
    let mut worst = 0.0f64;
    for i in 0..4000 {
        let (r, z) = (8.0 + 0.009 * i as f64, 0.013 * i as f64);
        let d = |y: f64| {
            let s = map.spot(add(add(mul(e1, -r), mul(e2, y)), [0.0, 0.0, z]), 8.0);
            CELLS[0].distance_in(s.u, s.s, 8.0, 1.0)
        };
        worst = worst.max((d(1e-9) - d(-1e-9)).abs());
    }
    Made {
        name: "Cells around an axis close",
        what: "gap in mm at 360°",
        source: "exact",
        known: 0.0,
        ours: worst,
        rule: Rule::Within(1e-6),
        size: "4 000 places".into(),
    }
}

/// Walls of the lattice in stretched cells, measured through the wall.
fn wall() -> Made {
    let map = Map::Cylinder { centre: [0.0; 3], axis: [0.0, 0.0, 1.0], count: 24, start: 2.0 };
    let f = |p: V| {
        let s = map.spot(p, 8.0);
        CELLS[0].distance_in(s.u, s.s, 8.0, 1.0)
    };
    let (mut sum, mut n) = (0.0, 0.0);
    for i in 1..60_000 {
        let p = [0.754_877_7, 0.569_840_3, 0.330_1].map(|s| (i as f64 * s).fract() * 84.0 - 42.0);
        let d = f(p);
        if p[0].hypot(p[1]) < 16.0 || d.abs() > 0.1 {
            continue;
        }
        let e = 1e-4;
        let g = unit(std::array::from_fn(|a| {
            let mut q = p;
            q[a] += e;
            f(q) - d
        }));
        let p = sub(p, mul(g, d));
        if let Some(t) = (2..150).map(|i| 0.02 * i as f64).find(|t| f(sub(p, mul(g, *t))) > 0.0) {
            sum += t - 0.01;
            n += 1.0;
        }
    }
    Made {
        name: "Wall in stretched cells",
        what: "measured, for 1 mm wanted",
        source: "exact",
        known: 1.0,
        ours: sum / f64::max(n, 1.0),
        rule: Rule::Within(0.05),
        size: format!("{n} places"),
    }
}

/// What pushes the bracket has to arrive in its screws, after a real solve.
fn forces() -> Made {
    let made = || -> Result<f64, String> {
        let part = Part::example(Shape::Bracket)?;
        let plan = Plan::new(&part);
        let grid = Grid::around(part.lo, part.hi, 1.5);
        let fill = shares(&grid, |p| part.distance(p));
        let grip = |b: &Body| Grip::new(&part, b, &plan.holds, &plan.cases);
        let r = crate::proof::solve(grid, fill, &grip, &plan.material, plan.upright(), None, 1e-7, &mut |_| true)?;
        Ok(-r.support[0][0])
    };
    Made {
        name: "Forces arrive in the supports",
        what: "bracket, 800 N sideways",
        source: "all that pushes is held",
        known: 800.0,
        ours: made().unwrap_or(0.0),
        rule: Rule::Within(1e-3),
        size: "bracket in cubes of 1.5 mm".into(),
    }
}

fn mesh() -> Made {
    let cell = &CELLS[0];
    let ball = |p: V| (len(p) - 14.0).max(cell.distance(mul(p, 1.0 / 8.0), 0.15) * 8.0);
    let grid = Grid::around([-14.0; 3], [14.0; 3], 0.35);
    let m = crate::contour::surface(&grid, &ball, &mut |_| true).unwrap_or_default();
    let volume = shares(&grid, ball).iter().map(|f| *f as f64).sum::<f64>() / FULL as f64 * grid.h.powi(3);
    // A surface with a fault counts as no volume at all.
    let ours = if m.faults().none() { m.volume() } else { 0.0 };
    Made {
        name: "Gyroid ball is closed",
        what: "volume of the mesh, mm³",
        source: "volume by sampling",
        known: volume,
        ours,
        rule: Rule::Within(0.01),
        size: format!("{} triangles", m.triangles.len()),
    }
}

/// The range that the program names must contain the answer of much finer cubes.
fn doubt() -> Made {
    let cell = &CELLS[2];
    let e = |n: usize| {
        let a = average([n; 3], &fill(cell, 0.09, n), NU, true, 1e-6);
        inverse(&a.c)[0][0]
    };
    let best = e(80);
    let mut worst = 0.0f64;
    for (a, b) in [(16, 24), (20, 30), (24, 36)] {
        let g = towards_zero((1.0 / a as f64, e(a)), (1.0 / b as f64, e(b)));
        worst = worst.max((g.value - best).abs() / g.range);
    }
    Made {
        name: "± holds the fine answer",
        what: "distance as a share of the ±",
        source: "our own, with 80³ cubes",
        known: 1.0,
        ours: worst,
        rule: Rule::Below,
        size: "three pairs of sizes".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_answers_are_complete_and_right() {
        assert_eq!(stored().iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ALL);
        assert!((sheet_with(FINER[0].0) / FINER[0].1 - 1.0).abs() < 1e-3);
    }

    /// The same calculations as on the checks page. None may lie outside, and none may be missing.
    #[test]
    fn all_known_answers() {
        for id in ALL {
            let c = run(id).unwrap_or_else(|| panic!("{id} is not there"));
            println!("{:<12} known {:>9.5} ours {:>9.5} {:+.2} %  {:.1} s", c.id, c.known, c.ours, 100.0 * c.off(), c.seconds);
            assert!(c.holds(), "{id}: known {} ours {}", c.known, c.ours);
        }
    }
}
