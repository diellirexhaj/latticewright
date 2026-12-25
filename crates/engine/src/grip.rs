//! Where a part is held and pushed, on the corners of a grid of cubes.

use crate::mesh::Tree;
use crate::part::{Kind, Part};
use crate::vec3::*;
use crate::voxels::{Body, Field, field};
use rayon::prelude::*;

/// A face that is held, along x, y and z or only some of them.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hold {
    pub face: u16,
    pub axes: [bool; 3],
}

/// A force in N on a face.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Push {
    pub face: u16,
    pub force: V,
}

/// Forces that act at the same time.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Case {
    pub name: String,
    pub pushes: Vec<Push>,
}

impl Case {
    pub fn force(&self) -> V {
        self.pushes.iter().fold([0.0; 3], |s, p| add(s, p.force))
    }
}

/// The part of the load at one corner.
#[derive(Clone, Copy, Debug)]
pub struct Pull {
    pub corner: u32,
    /// Share of the force of its push, and which push.
    pub share: f64,
    pub push: u16,
}

pub struct Grip {
    /// One bit per axis for each corner.
    pub held: Vec<u8>,
    /// For each case.
    pub pulls: Vec<Vec<Pull>>,
    pub forces: Vec<Vec<V>>,
}

/// Corners up to this far from a held face are held with it, in mm: the depth that a screw head or
/// a glued face grips. On coarse cubes it has to be more, or no corner would be close enough.
pub fn depth(h: f64) -> f64 {
    (0.6 * h).max(1.0)
}

impl Grip {
    pub fn new(part: &Part, body: &Body, holds: &[Hold], cases: &[Case]) -> Result<Self, String> {
        if holds.is_empty() {
            return Err("nothing holds the part. Pick a face and hold it".into());
        }
        if cases.iter().all(|c| c.pushes.is_empty()) {
            return Err("nothing pushes the part. Pick a face and give it a force".into());
        }
        let name = |f: u16| part.faces.get(f as usize - 1).map_or_else(|| format!("face {f}"), |x| format!("face {f} ({})", x.name));
        let h = body.grid.h;
        let mut places = vec![[0u16; 3]; body.nn];
        body.each_node(|n, at| places[n] = at.map(|v| v as u16));
        let mut held = vec![0u8; body.nn];
        for hold in holds {
            let bits = (0..3).fold(0, |b, a| b | u8::from(hold.axes[a]) << a);
            if bits == 0 {
                continue;
            }
            let tree = Tree::new(&part.only(&[hold.face]));
            let deep = depth(h);
            let n: usize = held
                .par_chunks_mut(4096)
                .zip(places.par_chunks(4096))
                .map(|(held, places)| {
                    let mut n = 0;
                    for (b, at) in held.iter_mut().zip(places) {
                        let p = body.grid.corner(at[0] as usize, at[1] as usize, at[2] as usize);
                        if tree.nearest(p, deep).is_some() {
                            *b |= bits;
                            n += 1;
                        }
                    }
                    n
                })
                .sum();
            if n == 0 {
                return Err(format!("{} is too small to be held on cubes of {h:.2} mm", name(hold.face)));
            }
        }
        still(body, &places, &held)?;
        let around = body.around();
        let mut pulls = Vec::new();
        for case in cases {
            let mut list = Vec::new();
            for (i, push) in case.pushes.iter().enumerate() {
                if len(push.force) == 0.0 {
                    continue;
                }
                let shares = spread(part, body, &around, &held, push);
                if shares.is_empty() {
                    return Err(format!("{} cannot be pushed: all of it is held, or there is no material behind it", name(push.face)));
                }
                list.extend(shares.into_iter().map(|(corner, share)| Pull { corner, share, push: i as u16 }));
            }
            pulls.push(list);
        }
        Ok(Self { held, pulls, forces: cases.iter().map(|c| c.pushes.iter().map(|p| p.force).collect()).collect() })
    }

    /// Forces at all corners for one case.
    pub fn load(&self, case: usize) -> Field<f64> {
        let mut f = field(self.held.len());
        for p in &self.pulls[case] {
            for a in 0..3 {
                f[a][p.corner as usize] += p.share * self.forces[case][p.push as usize][a];
            }
        }
        // What presses straight into a support never reaches the part.
        for (a, f) in f.iter_mut().enumerate() {
            f.iter_mut().zip(&self.held).filter(|(_, h)| **h >> a & 1 == 1).for_each(|(f, _)| *f = 0.0);
        }
        f
    }

    /// How far the pushed faces move along their forces, in mm.
    pub fn movement(&self, case: usize, u: &Field<f64>) -> f64 {
        let total: f64 = self.forces[case].iter().map(|f| len(*f)).sum();
        self.pulls[case].iter().map(|p| p.share * (0..3).map(|a| u[a][p.corner as usize] * self.forces[case][p.push as usize][a]).sum::<f64>()).sum::<f64>()
            / total.max(1e-300)
    }
}

/// How the force of a push is shared out between the corners of the cubes.
fn spread(part: &Part, body: &Body, around: &[f32], held: &[u8], push: &Push) -> Vec<(u32, f64)> {
    let grid = &body.grid;
    let way = unit(push.force);
    let flat = part.faces.get(push.face as usize - 1).is_some_and(|f| f.kind == Kind::Plane);
    let spots = part.spots(push.face, 0.45 * grid.h);
    // A shaft in a hole presses only on one side, the more the straighter it pushes.
    let press = |n: V| if flat { 1.0 } else { -dot(n, way) };
    let all: f64 = spots.iter().map(|s| s.2).sum();
    let pressed: f64 = spots.iter().map(|s| s.2 * press(s.1).max(0.0)).sum();
    // Along the axis of a hole nothing presses. Then the force goes in all around, as with glue.
    let glued = pressed < 0.02 * all;
    let mut sum = std::collections::BTreeMap::<u32, f64>::new();
    let mut total = 0.0;
    for (p, n, area) in &spots {
        let w = if glued { *area } else { area * press(*n).max(0.0) };
        if w <= 0.0 {
            continue;
        }
        // The cube right behind the surface.
        for back in [0.3, 0.8, 1.3, 1.8] {
            let q = sub(*p, mul(*n, back * grid.h));
            let at: V = std::array::from_fn(|a| (q[a] - grid.lo[a]) / grid.h);
            if (0..3).any(|a| at[a] < 0.0 || at[a] >= grid.n[a] as f64) {
                continue;
            }
            let c = at.map(|v| v as usize);
            let corners: [Option<usize>; 8] = std::array::from_fn(|m| body.node([c[0] + (m & 1), c[1] + (m >> 1 & 1), c[2] + (m >> 2)]));
            let mut any = false;
            for (m, corner) in corners.iter().enumerate() {
                let Some(corner) = corner else { continue };
                let near: f64 = (0..3)
                    .map(|a| {
                        let t = at[a] - c[a] as f64;
                        if m >> a & 1 == 1 { t } else { 1.0 - t }
                    })
                    .product();
                // A corner with next to no material around it cannot take a force.
                let holds = (around[*corner] as f64 / 2.0).min(1.0);
                if holds > 0.2 && held[*corner] != 7 {
                    *sum.entry(*corner as u32).or_default() += w * near * holds;
                    total += w * near * holds;
                    any = true;
                }
            }
            if any {
                break;
            }
        }
    }
    sum.into_iter().map(|(c, w)| (c, w / total)).filter(|s| s.1 > 0.0).collect()
}

/// Whether the held corners stop all six ways to slide and turn as a whole.
fn still(body: &Body, places: &[[u16; 3]], held: &[u8]) -> Result<(), String> {
    let g = &body.grid;
    let middle = g.corner(g.n[0] / 2, g.n[1] / 2, g.n[2] / 2);
    let size = g.h * g.n.iter().copied().max().unwrap_or(1) as f64;
    let mut m = [[0.0f64; 6]; 6];
    let mut n = 0.0;
    for (at, h) in places.iter().zip(held).filter(|(_, h)| **h > 0) {
        let p = mul(sub(g.corner(at[0] as usize, at[1] as usize, at[2] as usize), middle), 2.0 / size);
        for a in (0..3).filter(|a| h >> a & 1 == 1) {
            // Movement along `a` for slides along x, y, z and turns around x, y, z.
            let turn = |axis: usize| {
                let mut w = [0.0; 3];
                w[axis] = 1.0;
                cross(w, p)[a]
            };
            let row = [f64::from(a == 0), f64::from(a == 1), f64::from(a == 2), turn(0), turn(1), turn(2)];
            for i in 0..6 {
                for j in 0..6 {
                    m[i][j] += row[i] * row[j];
                }
            }
            n += 1.0;
        }
    }
    // Elimination with the largest pivot. A free way leaves nothing behind.
    let mut left: Vec<usize> = (0..6).collect();
    while !left.is_empty() {
        let i = left.iter().copied().max_by(|a, b| m[*a][*a].total_cmp(&m[*b][*b])).unwrap_or(0);
        if m[i][i] < 1e-7 * n {
            let what = ["slide along x", "slide along y", "slide along z", "turn around x", "turn around y", "turn around z"][i];
            return Err(format!("the part can still {what}. Hold another face, or hold this one along more axes"));
        }
        left.retain(|q| *q != i);
        for a in &left {
            let f = m[*a][i] / m[i][i];
            for b in 0..6 {
                m[*a][b] -= f * m[i][b];
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::part::Shape;
    use crate::voxels::{FULL, Grid};

    fn body(part: &Part, h: f64) -> Body {
        let grid = Grid::around(part.lo, part.hi, h);
        let fill: Vec<u8> = (0..grid.len())
            .map(|e| {
                let [i, j, k] = grid.place(e);
                ((0.5 - part.distance(grid.centre(i, j, k)) / h).clamp(0.0, 1.0) * FULL as f64) as u8
            })
            .collect();
        Body::new(grid, &fill, false)
    }

    #[test]
    fn forces_add_up_and_sit_where_they_should() {
        let part = Part::example(Shape::Bracket).unwrap();
        let body = body(&part, 1.0);
        let holds: Vec<Hold> = (3..=6).map(|face| Hold { face, axes: [true; 3] }).collect();
        let case = Case { name: "".into(), pushes: vec![Push { face: 7, force: [800.0, 0.0, 0.0] }] };
        let g = Grip::new(&part, &body, &holds, &[case]).unwrap();
        let f = g.load(0);
        assert!((f[0].iter().sum::<f64>() - 800.0).abs() < 1e-6);
        let mut middle = [0.0; 3];
        body.each_node(|n, at| middle = add(middle, mul(body.grid.corner(at[0], at[1], at[2]), f[0][n] / 800.0)));
        // Pressure like a cosine: the middle of the force lies at 11 mm * pi / 4 in front of the axis.
        assert!((middle[0] - (8.0 + 11.0 * std::f64::consts::PI / 4.0)).abs() < 1.0, "{middle:?}");
        assert!(middle[1].abs() < 0.05 && (middle[2] - 62.0).abs() < 0.2, "{middle:?}");
    }

    #[test]
    fn a_part_that_can_still_move_is_refused() {
        let part = Part::example(Shape::Bar).unwrap();
        let body = body(&part, 1.0);
        let push = Case { name: "".into(), pushes: vec![Push { face: 6, force: [0.0, 0.0, -600.0] }] };
        let grip = |holds: &[Hold]| Grip::new(&part, &body, holds, std::slice::from_ref(&push)).map(|_| ());
        let (l, r) = (4, 5);
        assert!(grip(&[Hold { face: l, axes: [true; 3] }, Hold { face: r, axes: [false, true, true] }]).is_ok());
        let e = grip(&[Hold { face: l, axes: [false, true, true] }, Hold { face: r, axes: [false, true, true] }]).unwrap_err();
        assert!(e.contains("slide along x"), "{e}");
        assert!(grip(&[]).unwrap_err().contains("nothing holds"));
    }
}
