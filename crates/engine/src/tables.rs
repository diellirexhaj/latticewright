//! Averaged stiffness of all 20 cells at ten densities, worked out beforehand by this program with
//! `lattice tables`. A test works some of them out again.

use crate::cells::{CELLS, Cell};
use crate::element::{Law, isotropic};
use crate::homog;
use crate::vec3::V;
use std::sync::OnceLock;

/// Poisson's number of the solid. The data sheets of printing materials do not name it, so it is
/// the same assumed one everywhere.
pub const NU: f64 = 0.3;

/// c11, c12, c13, c33, c44, c66 for a solid with E = 1. The third axis may differ from the others.
pub type Six = [f64; 6];

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Table {
    pub id: String,
    /// Cubes per edge of the cell.
    pub cubes: usize,
    pub density: Vec<f64>,
    pub c: Vec<Six>,
}

pub const DENSITIES: [f64; 10] = [0.05, 0.08, 0.12, 0.16, 0.2, 0.25, 0.32, 0.4, 0.5, 0.65];

pub fn law(c: &Six) -> Law {
    let [c11, c12, c13, c33, c44, c66] = *c;
    let mut l = [[0.0; 6]; 6];
    l[0][0] = c11;
    l[1][1] = c11;
    l[2][2] = c33;
    (l[0][1], l[1][0]) = (c12, c12);
    (l[0][2], l[2][0], l[1][2], l[2][1]) = (c13, c13, c13, c13);
    (l[3][3], l[4][4], l[5][5]) = (c44, c44, c66);
    l
}

/// The six numbers of a matrix, averaged over what has to be equal.
pub fn six(c: &Law) -> Six {
    [(c[0][0] + c[1][1]) / 2.0, c[0][1], (c[0][2] + c[1][2]) / 2.0, c[2][2], (c[3][3] + c[4][4]) / 2.0, c[5][5]]
}

pub fn solid() -> Six {
    six(&isotropic(1.0, NU))
}

/// Works out one entry.
pub fn entry(cell: &Cell, density: f64, cubes: usize) -> homog::Averaged {
    homog::average([cubes; 3], &homog::fill(cell, cell.wall(density), cubes), NU, true, 1e-6)
}

pub fn make(cubes: usize, watch: &mut dyn FnMut(&str)) -> Vec<Table> {
    CELLS
        .iter()
        .map(|cell| {
            let mut t = Table { id: cell.id.into(), cubes, density: Vec::new(), c: Vec::new() };
            for d in DENSITIES.iter().filter(|d| **d < cell.densest() - 0.02) {
                let a = entry(cell, *d, cubes);
                t.density.push((a.density * 1e6).round() / 1e6);
                t.c.push(six(&a.c).map(|v| (v * 1e7).round() / 1e7));
            }
            watch(&format!("{:<10} E at 20 % {:.4}", cell.id, homog::inverse(&law(&t.at(0.2)))[2][2].recip()));
            t
        })
        .collect()
}

pub fn all() -> &'static [Table] {
    static T: OnceLock<Vec<Table>> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(include_str!("tables.json")).unwrap_or_default())
}

impl Table {
    pub fn of(cell: &Cell) -> &'static Table {
        &all()[cell.number()]
    }

    fn knot(&self, i: usize) -> (f64, Six) {
        match i {
            // Nearly nothing is nearly not stiff. Never zero, or the calculation would fall apart.
            0 => (0.01, self.c[0].map(|v| v * 0.02)),
            i if i <= self.density.len() => (self.density[i - 1], self.c[i - 1]),
            _ => (1.0, solid()),
        }
    }

    fn between(&self, density: f64) -> ((f64, Six), (f64, Six)) {
        let i = self.density.partition_point(|d| *d < density);
        (self.knot(i), self.knot(i + 1))
    }

    pub fn at(&self, density: f64) -> Six {
        let (a, b) = self.between(density);
        let f = ((density - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
        std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * f)
    }

    /// How fast the stiffness grows with the density.
    pub fn slope(&self, density: f64) -> Six {
        let (a, b) = self.between(density);
        std::array::from_fn(|i| (b.1[i] - a.1[i]) / (b.0 - a.0))
    }
}

/// A stiffness given along three own axes, seen along x, y and z.
pub fn turn(c: &Law, axes: &[V; 3]) -> Law {
    if *axes == [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        return *c;
    }
    // Strains along the own axes from strains along x, y, z. Stresses go back with the transpose.
    const PAIR: [[usize; 2]; 6] = [[0, 0], [1, 1], [2, 2], [1, 2], [2, 0], [0, 1]];
    let t: Law = std::array::from_fn(|i| {
        let [p, q] = PAIR[i];
        let (a, b) = (axes[p], axes[q]);
        std::array::from_fn(|j| {
            let [r, s] = PAIR[j];
            match (i < 3, j < 3) {
                (true, true) => a[r] * a[r],
                (true, false) => a[r] * a[s],
                (false, true) => 2.0 * a[r] * b[r],
                (false, false) => a[r] * b[s] + a[s] * b[r],
            }
        })
    });
    let m: Law = std::array::from_fn(|i| std::array::from_fn(|j| (0..6).map(|k| c[i][k] * t[k][j]).sum()));
    std::array::from_fn(|i| std::array::from_fn(|j| (0..6).map(|k| t[k][i] * m[k][j]).sum()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::find;
    use crate::vec3::{cross, unit};

    #[test]
    fn turning_keeps_a_solid_and_swaps_axes() {
        let a = unit([1.0, 2.0, 3.0]);
        let b = unit(cross(a, [0.0, 0.0, 1.0]));
        let axes = [a, b, cross(a, b)];
        let s = isotropic(1.0, 0.3);
        let t = turn(&s, &axes);
        for i in 0..6 {
            for j in 0..6 {
                assert!((s[i][j] - t[i][j]).abs() < 1e-12);
            }
        }
        let c = law(&[1.0, 0.2, 0.3, 5.0, 0.4, 0.7]);
        let t = turn(&c, &[[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]);
        assert!((t[0][0] - 5.0).abs() < 1e-12 && (t[1][1] - 1.0).abs() < 1e-12 && (t[3][3] - 0.7).abs() < 1e-12 && (t[4][4] - 0.4).abs() < 1e-12);
    }

    #[test]
    fn stored_numbers_come_out_again() {
        assert_eq!(all().len(), 20);
        for (id, d) in [("gyroid", 0.2), ("octet", 0.12), ("bccz", 0.2)] {
            let cell = find(id).unwrap();
            let a = entry(cell, d, 24);
            let t = Table::of(cell);
            let (new, old) = (six(&a.c), t.at(a.density));
            // Half as many cubes per edge as in the table.
            for i in 0..6 {
                assert!((new[i] - old[i]).abs() < 0.12 * old[0], "{id} {new:?} {old:?}");
            }
        }
    }
}
