//! The part that gets lighter: one of the three examples, or a surface from a file.

use crate::contour;
use crate::lattice::spread;
use crate::mesh::{Faults, Mesh, Tree};
use crate::vec3::*;
use crate::voxels::Grid;
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Bracket,
    Wheel,
    Bar,
    Mesh,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Plane,
    /// Round, with the material outside or inside.
    Hole {
        radius: f64,
    },
    Round {
        radius: f64,
    },
    Curved,
}

/// A side of the part that can be held or pushed. Faces are numbered from 1.
#[derive(Clone, Debug)]
pub struct Face {
    pub name: String,
    pub kind: Kind,
    pub area: f64,
    pub centre: V,
    /// Mean outward direction. Short or zero for faces that go round.
    pub normal: V,
    /// Direction of the axis, for round faces.
    pub axis: V,
}

pub struct Part {
    /// What to type to open it again.
    pub source: String,
    pub name: String,
    pub shape: Shape,
    /// For the examples a fine picture of the formula, for files the real thing.
    pub mesh: Mesh,
    pub tree: Tree,
    /// Number of the face of every triangle, from 1.
    pub of: Vec<u16>,
    pub faces: Vec<Face>,
    pub lo: V,
    pub hi: V,
    /// In mm³.
    pub volume: f64,
    /// What was repaired and what is odd.
    pub notes: Vec<String>,
}

fn smooth_min(a: f64, b: f64, k: f64) -> f64 {
    let h = (k - (a - b).abs()).max(0.0);
    a.min(b) - h * h / (4.0 * k)
}

fn round_box(x: f64, y: f64, a: f64, b: f64, r: f64) -> f64 {
    let (u, v) = (x.abs() - a + r, y.abs() - b + r);
    u.max(v).min(0.0) + u.max(0.0).hypot(v.max(0.0)) - r
}

/// A flat outline pulled up to a height, with round edges.
fn pulled(d: f64, h: f64, r: f64) -> f64 {
    let (u, v) = (d + r, h + r);
    u.max(v).min(0.0) + u.max(0.0).hypot(v.max(0.0)) - r
}

/// The bracket: a foot of 92 x 44 x 10 mm with four screws, an arm of 28 mm, and a seat for two
/// bearings of 22 mm at x = 8, z = 62.
pub const SEAT: [f64; 2] = [8.0, 62.0];
const EYE: f64 = 15.5;
const SCREW: [f64; 2] = [37.5, 14.0];

/// Outline of the arm: from the foot to where the straight sides touch the round top.
pub fn arm() -> [[f64; 2]; 4] {
    let touch = |x: f64, z: f64, side: f64| {
        let (dx, dz) = (SEAT[0] - x, SEAT[1] - z);
        let far = dx.hypot(dz);
        let angle = dz.atan2(dx) + side * (EYE / far).asin();
        let l = (far * far - EYE * EYE).sqrt();
        [x + l * angle.cos(), z + l * angle.sin()]
    };
    let (l, r) = ([-30.0, 6.0], [25.0, 6.0]);
    [l, r, touch(r[0], r[1], -1.0), touch(l[0], l[1], 1.0)]
}

fn outline(x: f64, z: f64, p: &[[f64; 2]; 4]) -> f64 {
    let (mut d, mut s) = (1e9f64, 1.0);
    for i in 0..4 {
        let (a, b) = (p[i], p[(i + 3) % 4]);
        let (ex, ey, wx, wy) = (b[0] - a[0], b[1] - a[1], x - a[0], z - a[1]);
        let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
        d = d.min((wx - ex * t).powi(2) + (wy - ey * t).powi(2));
        let c = [z >= a[1], z < b[1], ex * wy > ey * wx];
        if c == [true; 3] || c == [false; 3] {
            s = -s;
        }
    }
    (s * d.sqrt()).min((x - SEAT[0]).hypot(z - SEAT[1]) - EYE)
}

fn bracket(p: V, arm: &[[f64; 2]; 4]) -> f64 {
    let [x, y, z] = p;
    let foot = pulled(round_box(x, y, 46.0, 22.0, 8.0), (z - 5.0).abs() - 5.0, 0.8);
    let arm = pulled(outline(x, z, arm), y.abs() - 14.0, 1.2);
    let (r, ay) = ((x - SEAT[0]).hypot(z - SEAT[1]), y.abs());
    let d = smooth_min(foot, arm, 9.0).max(-z).min(pulled(r - EYE, ay - 17.0, 0.8));
    let bore = (r - 7.0).min((r - 11.0).max(10.0 - ay));
    let hr = (x.abs() - SCREW[0]).hypot(ay - SCREW[1]);
    let bolt = (hr - 2.75).min((hr - 5.0).max(5.5 - z));
    d.max(-bore.min(bolt))
}

fn wheel(p: V) -> f64 {
    let (r, h) = (p[0].hypot(p[1]), (p[2] - 11.0).abs());
    let d = pulled(r - 42.0, h - 11.0, 1.2).max(3.2 - (r - 43.2).hypot(h));
    let d = d.min(pulled(r - 10.0, (p[2] - 12.5).abs() - 12.5, 0.8));
    // The shaft of 8 mm has a flat side.
    d.max(-(r - 4.0).max(p[0] - 3.2))
}

fn bar(p: V) -> f64 {
    pulled(round_box(p[0], p[1], 60.0, 10.0, 1.0), (p[2] - 10.0).abs() - 10.0, 1.0)
}

const BRACKET: [&str; 15] = [
    "underside",
    "top of the foot",
    "screw hole left front",
    "screw hole right front",
    "screw hole left back",
    "screw hole right back",
    "bearing seat",
    "bore",
    "sides of the foot",
    "rims of the eye",
    "front of the arm",
    "back of the arm",
    "left side of the arm",
    "right side of the arm",
    "shoulders of the seat",
];
const WHEEL: [&str; 5] = ["shaft", "tread", "upper side", "lower side", "where it touches the ground"];
const BAR: [&str; 6] = ["top", "underside", "sides and ends", "left support", "right support", "where the load sits"];

/// Number of the face of an example at a point of its surface.
fn face_of(shape: Shape, p: V) -> u16 {
    let [x, y, z] = p;
    match shape {
        Shape::Bracket => {
            let (r, ay) = ((x - SEAT[0]).hypot(z - SEAT[1]), y.abs());
            let hr = (x.abs() - SCREW[0]).hypot(ay - SCREW[1]);
            if z < 0.05 && hr > 2.8 {
                1
            } else if hr < 5.2 && z < 10.0 {
                3 + u16::from(x > 0.0) + 2 * u16::from(y > 0.0)
            } else if r < 7.2 {
                8
            } else if r < 11.2 {
                if ay < 9.9 {
                    8
                } else if r > 10.8 {
                    7
                } else {
                    15
                }
            } else if z > 9.9 && z < 10.1 {
                2
            } else if z < 9.2 {
                9
            } else if ay > 16.8 {
                10
            } else if ay > 13.6 {
                if y < 0.0 { 11 } else { 12 }
            } else if x < SEAT[0] - (z - SEAT[1]) * 0.3 {
                13
            } else {
                14
            }
        }
        Shape::Wheel => {
            let r = x.hypot(y);
            if r < 4.3 {
                1
            } else if r > 40.0 && (z - 11.0).abs() < 10.9 {
                if y < 0.0 && x.abs() < 9.0 { 5 } else { 2 }
            } else if z > 11.0 {
                3
            } else {
                4
            }
        }
        Shape::Bar => {
            if z > 19.9 {
                if x.abs() < 1.1 { 6 } else { 1 }
            } else if z < 0.1 {
                if (x + 50.0).abs() < 1.1 {
                    4
                } else if (x - 50.0).abs() < 1.1 {
                    5
                } else {
                    2
                }
            } else {
                3
            }
        }
        Shape::Mesh => 0,
    }
}

pub const EXAMPLES: [(&str, &str, Shape); 3] =
    [("bracket", "Pulley bracket", Shape::Bracket), ("wheel", "Robot wheel", Shape::Wheel), ("bar", "Bend bar", Shape::Bar)];

/// Neighbours that differ by less than 30 degrees belong to one round face.
const SMOOTH: f64 = 0.86;
/// More faces than this and a surface is a scan, not a construction.
const MOST_FACES: usize = 4000;

impl Part {
    pub fn example(shape: Shape) -> Result<Self, String> {
        let (id, name, _) = EXAMPLES.iter().find(|e| e.2 == shape).ok_or("not an example")?;
        let (lo, hi, names): (V, V, &[&str]) = match shape {
            Shape::Bracket => ([-46.0, -22.0, 0.0], [46.0, 22.0, 77.5], &BRACKET),
            Shape::Wheel => ([-42.0, -42.0, 0.0], [42.0, 42.0, 25.0], &WHEEL),
            _ => ([-60.0, -10.0, 0.0], [60.0, 10.0, 20.0], &BAR),
        };
        let grid = Grid::around(lo, hi, 0.55);
        let arm = arm();
        let mesh = contour::surface(&grid, &|p| formula(shape, &arm, p), &mut |_| true).ok_or("stopped")?;
        let mut of: Vec<u16> = (0..mesh.triangles.len())
            .map(|t| {
                let [a, b, c] = mesh.corners(t);
                face_of(shape, mul(add(add(a, b), c), 1.0 / 3.0))
            })
            .collect();
        of.iter_mut().for_each(|f| *f = (*f).max(1));
        join_specks(&mesh, &mut of, 8.0, false);
        // The volume of the formula itself, not of its picture.
        const COUNT: usize = 4_000_000;
        let size = sub(hi, lo);
        let hits = (0..COUNT)
            .into_par_iter()
            .with_min_len(8192)
            .filter(|i| formula(shape, &arm, std::array::from_fn(|a| lo[a] + spread(*i, a) * size[a])) < 0.0)
            .count();
        let volume = hits as f64 / COUNT as f64 * size[0] * size[1] * size[2];
        let tree = Tree::new(&mesh);
        let mut faces = measure(&mesh, &of, names.len());
        for (f, n) in faces.iter_mut().zip(names) {
            f.name = n.to_string();
        }
        Ok(Self { source: id.to_string(), name: name.to_string(), shape, tree, of, faces, lo, hi, volume, notes: Vec::new(), mesh })
    }

    /// A surface from a file. It gets repaired where nobody has to guess, and refused where the
    /// inside cannot be told from the outside.
    pub fn from_mesh(source: String, name: String, mut mesh: Mesh) -> Result<Self, String> {
        let mut notes = mesh.repair();
        let faults = mesh.faults();
        if !faults.none() {
            return Err(format!(
                "{name} is not closed: {}. A calculation needs to know what is inside. Repair it in the CAD program or in a slicer first",
                faults.text()
            ));
        }
        let (lo, hi) = mesh.bounds();
        let size = sub(hi, lo);
        let longest = size[0].max(size[1]).max(size[2]);
        if longest < 2.0 {
            notes.push(format!(
                "only {longest:.3} mm long. STL and OBJ files do not name their unit: open it with \"unit cm\", \"unit in\" or \"unit m\" if that is wrong"
            ));
        }
        if longest > 1500.0 {
            notes.push(format!("{longest:.0} mm long. Open it with another unit if that is wrong"));
        }
        let mut tree = Tree::new(&mesh);
        let cut = tree.crossings(&mesh, 200);
        let (_, pieces) = mesh.pieces();
        if !cut.is_empty() {
            tree.tangled = true;
            // Where the boxes around both triangles overlap.
            let [a, b] = cut[0].map(|t| mesh.corners(t as usize));
            let side = |t: &[V; 3], a: usize| (t[0][a].min(t[1][a]).min(t[2][a]), t[0][a].max(t[1][a]).max(t[2][a]));
            let p: V = std::array::from_fn(|i| 0.5 * (side(&a, i).0.max(side(&b, i).0) + side(&a, i).1.min(side(&b, i).1)));
            notes.push(format!("walls run through each other near x {:.1}, y {:.1}, z {:.1} mm. The bodies are treated as one", p[0], p[1], p[2]));
        } else if pieces > 1 {
            notes.push(format!("{pieces} separate surfaces"));
        }
        let volume = if tree.tangled {
            const COUNT: usize = 400_000;
            let hits = (0..COUNT).into_par_iter().filter(|i| tree.turns(std::array::from_fn(|a| lo[a] + spread(*i, a) * size[a])) > 0.5).count();
            hits as f64 / COUNT as f64 * size[0] * size[1] * size[2]
        } else {
            mesh.volume()
        };
        let mut of = faces_of(&mesh);
        let whole: f64 = (0..mesh.triangles.len()).map(|t| len(mesh.normal(t)) / 2.0).sum();
        for _ in 0..3 {
            join_specks(&mesh, &mut of, 1e-3 * whole, true);
        }
        close_ranks(&mut of);
        let count = of.iter().copied().max().unwrap_or(0) as usize;
        let mut faces = measure(&mesh, &of, count);
        for f in &mut faces {
            f.name = match f.kind {
                Kind::Plane => format!("flat, {:.0} mm²", f.area),
                Kind::Hole { radius } => format!("hole Ø {:.1}", 2.0 * radius),
                Kind::Round { radius } => format!("round Ø {:.1}", 2.0 * radius),
                Kind::Curved => format!("curved, {:.0} mm²", f.area),
            };
        }
        Ok(Self { source, name, shape: Shape::Mesh, tree, of, faces, lo, hi, volume, notes, mesh })
    }

    pub fn open(path: &std::path::Path, unit: crate::files::Unit) -> Result<Self, String> {
        let mesh = crate::files::read(path, unit)?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Self::from_mesh(path.to_string_lossy().into_owned(), name, mesh)
    }

    /// Exact distance to the surface, below zero inside.
    #[inline]
    pub fn distance(&self, p: V) -> f64 {
        match self.shape {
            Shape::Mesh => self.tree.distance(p),
            Shape::Wheel => wheel(p),
            Shape::Bar => bar(p),
            Shape::Bracket => {
                static ARM: std::sync::OnceLock<[[f64; 2]; 4]> = std::sync::OnceLock::new();
                bracket(p, ARM.get_or_init(arm))
            }
        }
    }

    /// The first point of the surface along a ray, with the number of its face.
    pub fn hit(&self, from: V, way: V, ok: impl Fn(f64) -> bool) -> Option<(f64, u16)> {
        self.tree.hit(from, way, ok).map(|(d, t)| (d, self.of[t as usize]))
    }

    /// The triangles of some faces as a surface of their own.
    pub fn only(&self, faces: &[u16]) -> Mesh {
        let triangles = self.mesh.triangles.iter().zip(&self.of).filter(|(_, f)| faces.contains(f)).map(|(t, _)| *t).collect();
        Mesh { points: self.mesh.points.clone(), triangles }
    }

    /// Points spread over a face, with outward direction and area. No two are further apart than
    /// about `step`.
    pub fn spots(&self, face: u16, step: f64) -> Vec<(V, V, f64)> {
        let mut out = Vec::new();
        for (t, _) in self.of.iter().enumerate().filter(|(_, f)| **f == face) {
            let n = self.mesh.normal(t);
            let area = len(n) / 2.0;
            let n = unit(n);
            let mut stack = vec![(self.mesh.corners(t), area)];
            while let Some(([a, b, c], area)) = stack.pop() {
                let longest = len(sub(b, a)).max(len(sub(c, b))).max(len(sub(a, c)));
                if longest > step && out.len() + stack.len() < 2_000_000 {
                    // Halve the longest edge.
                    let (a, b, c) = if longest == len(sub(b, a)) {
                        (a, b, c)
                    } else if longest == len(sub(c, b)) {
                        (b, c, a)
                    } else {
                        (c, a, b)
                    };
                    let m = mul(add(a, b), 0.5);
                    stack.push(([a, m, c], area / 2.0));
                    stack.push(([m, b, c], area / 2.0));
                } else {
                    out.push((mul(add(add(a, b), c), 1.0 / 3.0), n, area));
                }
            }
        }
        out
    }
}

fn formula(shape: Shape, arm: &[[f64; 2]; 4], p: V) -> f64 {
    match shape {
        Shape::Bracket => bracket(p, arm),
        Shape::Wheel => wheel(p),
        _ => bar(p),
    }
}

/// The triangles on the other sides of each triangle.
fn neighbours(mesh: &Mesh) -> Vec<Vec<u32>> {
    let n = mesh.triangles.len();
    let mut pairs: HashMap<(u32, u32), u32> = HashMap::with_capacity(n * 3 / 2);
    let mut beside: Vec<Vec<u32>> = vec![Vec::with_capacity(3); n];
    for (t, c) in mesh.triangles.iter().enumerate() {
        for e in 0..3 {
            let (a, b) = (c[e], c[(e + 1) % 3]);
            match pairs.remove(&(a.min(b), a.max(b))) {
                Some(o) => {
                    beside[t].push(o);
                    beside[o as usize].push(t as u32);
                }
                None => {
                    pairs.insert((a.min(b), a.max(b)), t as u32);
                }
            }
        }
    }
    beside
}

/// Numbers without gaps, in the same order.
fn close_ranks(of: &mut [u16]) {
    let mut used: Vec<u16> = of.to_vec();
    used.sort_unstable();
    used.dedup();
    of.iter_mut().for_each(|f| *f = used.partition_point(|u| u < f) as u16 + 1);
}

/// At a rounded edge some triangles land on the wrong side. Islands smaller than `most` mm² go to the
/// face around them, with `smooth` only where the surface goes on without an edge.
fn join_specks(mesh: &Mesh, of: &mut [u16], most: f64, smooth: bool) {
    let normals: Vec<V> = if smooth { (0..of.len()).map(|t| unit(mesh.normal(t))).collect() } else { Vec::new() };
    let beside = neighbours(mesh);
    let mut seen = vec![false; of.len()];
    for start in 0..of.len() {
        if seen[start] {
            continue;
        }
        let face = of[start];
        let mut group = vec![start];
        // The direction of a sliver means nothing.
        let tiny = len(mesh.normal(start)) / 2.0 < 0.01 * most;
        seen[start] = true;
        let mut around: HashMap<u16, usize> = HashMap::new();
        let (mut i, mut area) = (0, 0.0);
        while i < group.len() {
            let t = group[i];
            i += 1;
            area += len(mesh.normal(t)) / 2.0;
            for o in &beside[t] {
                let o = *o as usize;
                if of[o] != face {
                    if !smooth || tiny || dot(normals[t], normals[o]) > SMOOTH {
                        *around.entry(of[o]).or_default() += 1;
                    }
                } else if !seen[o] {
                    seen[o] = true;
                    group.push(o);
                }
            }
        }
        if area < most
            && let Some((face, _)) = around.into_iter().max_by_key(|(f, n)| (*n, *f))
        {
            group.into_iter().for_each(|t| of[t] = face);
        }
    }
}

/// Splits a surface into the faces that a person would name: flat ones, and round ones that turn
/// from triangle to triangle in small steps.
fn faces_of(mesh: &Mesh) -> Vec<u16> {
    let n = mesh.triangles.len();
    let normals: Vec<V> = (0..n).map(|t| mesh.normal(t)).collect();
    let areas: Vec<f64> = normals.iter().map(|v| len(*v) / 2.0).collect();
    let normals: Vec<V> = normals.into_iter().map(unit).collect();
    let beside = neighbours(mesh);
    // First everything that lies in one plane.
    let grow = |start: usize, group: &mut Vec<u32>, taken: &mut [u32], name: u32, ok: &dyn Fn(usize, usize) -> bool| {
        group.clear();
        group.push(start as u32);
        taken[start] = name;
        let mut i = 0;
        while i < group.len() {
            let t = group[i] as usize;
            i += 1;
            for o in &beside[t] {
                if taken[*o as usize] == 0 && ok(t, *o as usize) {
                    taken[*o as usize] = name;
                    group.push(*o);
                }
            }
        }
    };
    let mut flat = vec![0u32; n];
    let mut flat_area = vec![0.0];
    let mut group = Vec::new();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| areas[*b].total_cmp(&areas[*a]));
    for t in &order {
        if flat[*t] == 0 {
            let seed = normals[*t];
            grow(*t, &mut group, &mut flat, flat_area.len() as u32, &|_, o| dot(seed, normals[o]) > 0.99995);
            flat_area.push(group.iter().map(|t| areas[*t as usize]).sum());
        }
    }
    // A flat piece belongs to a round face if its neighbours turn a little and are about as large.
    let mut most: Vec<f64> = vec![0.0; flat_area.len()];
    let mut bends = vec![0u32; flat_area.len()];
    for t in 0..n {
        for o in &beside[t] {
            let (a, b) = (flat[t], flat[*o as usize]);
            if a != b && dot(normals[t], normals[*o as usize]) > SMOOTH {
                bends[a as usize] += 1;
                most[a as usize] = most[a as usize].max(flat_area[b as usize]);
            }
        }
    }
    let round = |t: usize| {
        let f = flat[t] as usize;
        bends[f] >= 2 && flat_area[f] < 3.5 * most[f] || bends[f] >= 1 && flat_area[f] < 0.5 * most[f] && bends[f] >= 2
    };
    let mut face = vec![0u32; n];
    let mut count = 0;
    for t in &order {
        if face[*t] == 0 {
            count += 1;
            let bent = round(*t);
            grow(*t, &mut group, &mut face, count, &|a, o| {
                if bent { round(o) && dot(normals[a], normals[o]) > SMOOTH } else { flat[a] == flat[o] }
            });
        }
    }
    if count as usize > MOST_FACES {
        // A scan or a sculpture: larger patches, by direction.
        let main = |t: usize| {
            let v = normals[t];
            let a = (0..3).max_by(|a, b| v[*a].abs().total_cmp(&v[*b].abs())).unwrap_or(0);
            2 * a + usize::from(v[a] > 0.0)
        };
        return (0..n).map(|t| main(t) as u16 + 1).collect();
    }
    face.into_iter().map(|f| f as u16).collect()
}

fn measure(mesh: &Mesh, of: &[u16], count: usize) -> Vec<Face> {
    #[derive(Clone, Default)]
    struct Sum {
        area: f64,
        centre: V,
        normal: V,
        square: [[f64; 3]; 3],
        flat: f64,
    }
    let mut sums = vec![Sum::default(); count + 1];
    for (t, f) in of.iter().enumerate() {
        let s = &mut sums[*f as usize];
        let [a, b, c] = mesh.corners(t);
        let n = mul(mesh.normal(t), 0.5);
        let area = len(n);
        let u = unit(n);
        s.area += area;
        s.centre = add(s.centre, mul(add(add(a, b), c), area / 3.0));
        s.normal = add(s.normal, n);
        for i in 0..3 {
            for j in 0..3 {
                s.square[i][j] += area * u[i] * u[j];
            }
        }
    }
    let mut faces: Vec<Face> = sums[1..]
        .iter_mut()
        .map(|s| {
            let area = s.area.max(1e-12);
            s.centre = mul(s.centre, 1.0 / area);
            s.normal = mul(s.normal, 1.0 / area);
            s.flat = len(s.normal);
            let axis = quietest(&s.square);
            let kind = if s.flat > 0.999 { Kind::Plane } else { Kind::Curved };
            Face { name: String::new(), kind, area: s.area, centre: s.centre, normal: s.normal, axis }
        })
        .collect();
    // Round faces: all directions at a right angle to one axis, and the same distance to it.
    let mut fits: Vec<[f64; 9]> = vec![[0.0; 9]; count + 1];
    for (t, f) in of.iter().enumerate() {
        let face = &faces[*f as usize - 1];
        if face.kind == Kind::Plane {
            continue;
        }
        let (e1, e2) = (beside(face.axis), cross(face.axis, beside(face.axis)));
        for p in mesh.corners(t) {
            let q = sub(p, face.centre);
            let (x, y, w) = (dot(q, e1), dot(q, e2), len(mesh.normal(t)));
            let r = x * x + y * y;
            let s = &mut fits[*f as usize];
            for (s, v) in s.iter_mut().zip([x * x, x * y, y * y, x, y, 1.0, r * x, r * y, r]) {
                *s += w * v;
            }
        }
    }
    let mut spread = vec![[0.0f64; 3]; count + 1];
    let mut rounds: Vec<Option<(V, f64)>> = vec![None; count + 1];
    for (f, s) in fits.iter().enumerate().skip(1) {
        if s[5] > 0.0
            && let Some([a, b, c]) = solve3([[s[0], s[1], s[3]], [s[1], s[2], s[4]], [s[3], s[4], s[5]]], [s[6], s[7], s[8]])
        {
            let face = &faces[f - 1];
            let (e1, e2) = (beside(face.axis), cross(face.axis, beside(face.axis)));
            let r = (c + (a * a + b * b) / 4.0).max(0.0).sqrt();
            rounds[f] = Some((add(face.centre, add(mul(e1, a / 2.0), mul(e2, b / 2.0))), r));
        }
    }
    for (t, f) in of.iter().enumerate() {
        if let Some((c, r)) = rounds[*f as usize] {
            let axis = faces[*f as usize - 1].axis;
            let n = mesh.normal(t);
            let share = len(n) / (6.0 * faces[*f as usize - 1].area.max(1e-12));
            let n = unit(n);
            for p in mesh.corners(t) {
                let q = sub(p, c);
                let out = sub(q, mul(axis, dot(q, axis)));
                let s = &mut spread[*f as usize];
                s[0] += share * (len(out) - r).abs() / r.max(1e-9);
                s[1] += share * dot(n, axis).abs();
                s[2] += share * dot(out, n);
            }
        }
    }
    for (f, face) in faces.iter_mut().enumerate() {
        if let Some((c, r)) = rounds[f + 1]
            && face.kind != Kind::Plane
            && spread[f + 1][0] < 0.03
            && spread[f + 1][1] < 0.08
        {
            let along = dot(sub(face.centre, c), face.axis);
            // A quarter of a round face still has its middle on the axis.
            face.centre = add(c, mul(face.axis, along));
            face.kind = if spread[f + 1][2] < 0.0 { Kind::Hole { radius: r } } else { Kind::Round { radius: r } };
        }
    }
    faces
}

fn solve3(m: [[f64; 3]; 3], r: V) -> Option<V> {
    let det = dot(m[0], cross(m[1], m[2]));
    let size = m.iter().flatten().fold(0.0f64, |a, v| a.max(v.abs()));
    if det.abs() < 1e-12 * size.powi(3) {
        return None;
    }
    // Symmetric, so rows and columns are the same.
    Some([dot(r, cross(m[1], m[2])) / det, dot(m[0], cross(r, m[2])) / det, dot(m[0], cross(m[1], r)) / det])
}

/// Direction in which a symmetric matrix is smallest, by turning it until it is diagonal (Jacobi).
fn quietest(m: &[[f64; 3]; 3]) -> V {
    let (values, axes) = main_axes(*m);
    let i = (0..3).min_by(|a, b| values[*a].total_cmp(&values[*b])).unwrap_or(2);
    unit([axes[0][i], axes[1][i], axes[2][i]])
}

/// Main values of a symmetric matrix, and their directions as columns.
pub fn main_axes(mut a: [[f64; 3]; 3]) -> (V, [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..12 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-300 {
                continue;
            }
            let t = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = t.signum() / (t.abs() + (t * t + 1.0).sqrt());
            let t = if t == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for k in 0..3 {
                let (x, y) = (a[k][p], a[k][q]);
                (a[k][p], a[k][q]) = (c * x - s * y, s * x + c * y);
            }
            for k in 0..3 {
                let (x, y) = (a[p][k], a[q][k]);
                (a[p][k], a[q][k]) = (c * x - s * y, s * x + c * y);
            }
            for row in &mut v {
                let (x, y) = (row[p], row[q]);
                (row[p], row[q]) = (c * x - s * y, s * x + c * y);
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v)
}

/// Distances that do not change while the lattice is worked on, sampled on a grid: to the surface,
/// to the solid zones and to the faces that carry a skin.
pub struct Space {
    pub grid: Grid,
    /// To the surface, to the solid zones (below zero inside of them), to the skinned faces.
    pub values: Vec<[f32; 3]>,
    /// Some faces are open: the third number differs from the first.
    pub open: bool,
    made_for: (Vec<Keep>, Vec<u16>),
}

/// A face around which everything stays solid, and how thick.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Keep {
    pub face: u16,
    pub thickness: f64,
}

const FAR: f64 = 1e3;

impl Space {
    pub fn new(part: &Part, keeps: &[Keep], open: &[u16]) -> Self {
        let size = sub(part.hi, part.lo);
        let h = (size[0] * size[1] * size[2] / 3.0e6).cbrt().max(0.4);
        let mut grid = Grid::around(part.lo, part.hi, h);
        // Room around the part, for drawing it with a movement.
        grid.lo = sub(grid.lo, [h; 3]);
        grid.n = grid.n.map(|n| n + 2);
        let zones: Vec<(Tree, f64)> = keeps.iter().map(|k| (Tree::new(&part.only(&[k.face])), k.thickness)).filter(|z| !z.0.is_empty()).collect();
        let skinned: Vec<u16> = (1..=part.faces.len() as u16).filter(|f| !open.contains(f)).collect();
        let skin = (!open.is_empty()).then(|| Tree::new(&part.only(&skinned)));
        // Far from the surface a coarse grid is good enough, and much quicker for files.
        let step = if part.shape == Shape::Mesh { 4 } else { 1 };
        let m = grid.n.map(|n| n.div_ceil(step) + 1);
        let coarse: Vec<f32> = if step > 1 {
            (0..m[0] * m[1] * m[2])
                .into_par_iter()
                .map(|e| part.distance(grid.centre(e % m[0] * step, e / m[0] % m[1] * step, e / m[0] / m[1] * step)) as f32)
                .collect()
        } else {
            Vec::new()
        };
        let sure = 4.0 * h * 1.8 + 4.0;
        let values = (0..grid.len())
            .into_par_iter()
            .with_min_len(1024)
            .map(|e| {
                let [i, j, k] = grid.place(e);
                let p = grid.centre(i, j, k);
                let guess = (step > 1).then(|| {
                    let c = |a: usize, b: usize, d: usize| coarse[(i / step + a) + m[0] * ((j / step + b) + m[1] * (k / step + d))] as f64;
                    let t = [i, j, k].map(|v| (v % step) as f64 / step as f64);
                    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
                    mix(
                        mix(mix(c(0, 0, 0), c(1, 0, 0), t[0]), mix(c(0, 1, 0), c(1, 1, 0), t[0]), t[1]),
                        mix(mix(c(0, 0, 1), c(1, 0, 1), t[0]), mix(c(0, 1, 1), c(1, 1, 1), t[0]), t[1]),
                        t[2],
                    )
                });
                let d = match guess {
                    Some(g) if g.abs() > sure => g,
                    _ => part.distance(p),
                };
                let mut keep = FAR;
                for (tree, thick) in &zones {
                    let reach = thick + 3.0 * h;
                    // Outside of the reach the exact number does not matter, only that it is not less.
                    keep = keep.min(tree.nearest(p, reach).map_or(3.0 * h, |n| len(sub(n.point, p)) - thick));
                }
                let s = match &skin {
                    Some(t) if !t.is_empty() => t.nearest(p, 1e6).map_or(-FAR, |n| len(sub(n.point, p)) * if d < 0.0 { -1.0 } else { 1.0 }),
                    Some(_) => -FAR,
                    None => d,
                };
                [d as f32, keep as f32, s as f32]
            })
            .collect();
        Self { grid, values, open: skin.is_some(), made_for: (keeps.to_vec(), open.to_vec()) }
    }

    pub fn same(&self, keeps: &[Keep], open: &[u16]) -> bool {
        self.made_for.0 == keeps && self.made_for.1 == open
    }

    /// Between the samples, held at the border.
    #[inline]
    pub fn at(&self, p: V) -> V {
        let (q, t) = spot(&self.grid, p);
        let [y, z] = [self.grid.n[0], self.grid.n[0] * self.grid.n[1]];
        let v = |i: usize| self.values[q + i];
        std::array::from_fn(|c| {
            let l = |i: usize| v(i)[c] as f64 * (1.0 - t[0]) + v(i + 1)[c] as f64 * t[0];
            (l(0) * (1.0 - t[1]) + l(y) * t[1]) * (1.0 - t[2]) + (l(z) * (1.0 - t[1]) + l(y + z) * t[1]) * t[2]
        })
    }
}

/// The sample before a point and the way to the next one, between the centres of the cubes.
#[inline]
pub fn spot(grid: &Grid, p: V) -> (usize, V) {
    let mut at = [0; 3];
    let mut t = [0.0; 3];
    for a in 0..3 {
        let v = ((p[a] - grid.lo[a]) / grid.h - 0.5).clamp(0.0, (grid.n[a] - 1) as f64);
        at[a] = (v as usize).min(grid.n[a].saturating_sub(2));
        t[a] = v - at[a] as f64;
    }
    (grid.index(at[0], at[1], at[2]), t)
}

/// Any sampled number between the centres of its cubes.
#[inline]
pub fn between(grid: &Grid, values: &[f32], p: V) -> f64 {
    let (q, t) = spot(grid, p);
    let [y, z] = [grid.n[0], grid.n[0] * grid.n[1]];
    let l = |i: usize| values[q + i] as f64 * (1.0 - t[0]) + values[q + i + 1] as f64 * t[0];
    (l(0) * (1.0 - t[1]) + l(y) * t[1]) * (1.0 - t[2]) + (l(z) * (1.0 - t[1]) + l(y + z) * t[1]) * t[2]
}

/// What is wrong with a part, for the window.
pub fn check(mesh: &Mesh) -> Faults {
    mesh.faults()
}

pub type Shared = Arc<Part>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::shapes;
    use std::f64::consts::PI;

    #[test]
    fn examples_are_closed_and_have_their_size() {
        // Volumes of the wheel and the bar by hand, without the round edges.
        for (shape, want, tolerance) in [(Shape::Bracket, 109_100.0, 0.005), (Shape::Bar, 48_000.0, 0.01)] {
            let p = Part::example(shape).unwrap();
            assert!(p.mesh.faults().none());
            assert!((p.volume / want - 1.0).abs() < tolerance, "{} {want}", p.volume);
            assert!((p.mesh.volume() / p.volume - 1.0).abs() < 0.004, "{} {}", p.mesh.volume(), p.volume);
            let (lo, hi) = p.mesh.bounds();
            for a in 0..3 {
                // The soft corner between foot and arm bulges the foot by 0.028 mm.
                assert!((lo[a] - p.lo[a]).abs() < 0.03 && (hi[a] - p.hi[a]).abs() < 0.03, "{lo:?} {hi:?}");
            }
            assert!(p.faces.iter().all(|f| f.area > 1.0), "{:?}", p.faces);
        }
        let p = Part::example(Shape::Bracket).unwrap();
        assert!((p.faces[6].area - 2.0 * PI * 11.0 * 14.0).abs() < 60.0, "{}", p.faces[6].area);
        assert!(matches!(p.faces[6].kind, Kind::Hole { radius } if (radius - 11.0).abs() < 0.1), "{:?}", p.faces[6]);
    }

    /// A block with a hole of 24 sides, as a CAD program would write it.
    fn drilled(sides: usize) -> Mesh {
        let mut m = Mesh::default();
        let (r, s) = (5.0, 15.0);
        let at = |i: usize, z: f64, out: bool| {
            let a = 2.0 * PI * (i % sides) as f64 / sides as f64;
            let (c, n) = (a.cos(), a.sin());
            let f = if out { s / c.abs().max(n.abs()) } else { r };
            [(f * c) as f32, (f * n) as f32, z as f32]
        };
        for i in 0..sides {
            let mut quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| {
                let n = m.points.len() as u32;
                m.points.extend([a, b, c, d]);
                m.triangles.extend([[n, n + 1, n + 2], [n, n + 2, n + 3]]);
            };
            let j = i + 1;
            quad(at(i, 0.0, true), at(j, 0.0, true), at(j, 10.0, true), at(i, 10.0, true));
            quad(at(j, 0.0, false), at(i, 0.0, false), at(i, 10.0, false), at(j, 10.0, false));
            quad(at(i, 10.0, false), at(i, 10.0, true), at(j, 10.0, true), at(j, 10.0, false));
            quad(at(i, 0.0, true), at(i, 0.0, false), at(j, 0.0, false), at(j, 0.0, true));
        }
        m
    }

    #[test]
    fn faces_of_a_drilled_block_are_found() {
        for sides in [16, 24, 48, 96] {
            let p = Part::from_mesh("x".into(), "x".into(), drilled(sides)).unwrap();
            assert_eq!(p.faces.len(), 7, "{sides}: {:?}", p.faces);
            let holes: Vec<&Face> = p.faces.iter().filter(|f| matches!(f.kind, Kind::Hole { .. })).collect();
            assert_eq!(holes.len(), 1);
            let h = holes[0];
            assert!(matches!(h.kind, Kind::Hole { radius } if (radius - 5.0).abs() < 0.15));
            assert!(h.axis[2].abs() > 0.999 && len(sub(h.centre, [0.0, 0.0, 5.0])) < 0.05, "{h:?}");
            assert_eq!(p.faces.iter().filter(|f| f.kind == Kind::Plane).count(), 6);
        }
    }

    #[test]
    fn an_open_surface_is_refused_with_a_reason() {
        let mut m = shapes::ball([0.0; 3], 10.0, 3);
        let gone = m.triangles[0];
        m.triangles.retain(|t| !t.iter().any(|i| gone.contains(i)));
        let e = Part::from_mesh("x".into(), "ball.stl".into(), m).err().unwrap();
        assert!(e.contains("ball.stl is not closed") && e.contains("open edges"), "{e}");
    }

    #[test]
    fn sampled_distances_agree_with_exact_ones() {
        let p = Part::from_mesh("x".into(), "x".into(), drilled(48)).unwrap();
        let hole = p.faces.iter().position(|f| matches!(f.kind, Kind::Hole { .. })).unwrap() as u16 + 1;
        let s = Space::new(&p, &[Keep { face: hole, thickness: 2.0 }], &[]);
        for i in 0..3000 {
            let q = [0.754_877_7, 0.569_840_3, 0.330_1].map(|s| (i as f64 * s).fract() * 28.0 - 14.0);
            let q = [q[0], q[1], (q[2] + 14.0) / 28.0 * 10.0];
            let v = s.at(q);
            assert!((v[0] - p.distance(q)).abs() < 0.25, "{q:?} {v:?} {}", p.distance(q));
            let keep = (q[0].hypot(q[1]) - 5.0).abs() - 2.0;
            // Right on the face the distance has a fold that samples round off. Only the border counts.
            if keep.abs() < 0.8 {
                assert!((v[1] - keep).abs() < 0.1, "{q:?} {v:?} {keep}");
            }
        }
    }
}
