//! The stiffness of one cube with eight corners.
//!
//! Corner `n` sits at x = n & 1, y = n >> 1 & 1, z = n >> 2 & 1. The 24 movements of an element are
//! ordered corner by corner: x0 y0 z0 x1 y1 z1 and so on.
//!
//! A plain cube with eight corners is far too stiff when it is bent, and a thin wall that is only
//! two or three cubes thick does nothing but bend. So every cube gets nine movements of its own
//! inside (1 - s², one for each direction and axis, after Wilson 1973 and Taylor 1976). They are
//! solved for on the spot and never leave the element, so the big calculation stays the same size.

pub type Matrix = [[f64; 24]; 24];
/// Stiffness of a material: stresses xx yy zz yz zx xy from strains, shear strains counted twice.
pub type Law = [[f64; 6]; 6];

pub const GAUSS: [f64; 2] = [0.5 - 0.288_675_134_594_812_9, 0.5 + 0.288_675_134_594_812_9];

/// The same in every direction.
pub fn isotropic(e: f64, nu: f64) -> Law {
    let l = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
    let m = e / (2.0 * (1.0 + nu));
    cubic(l + 2.0 * m, l, m)
}

/// The same along all three axes.
pub fn cubic(c11: f64, c12: f64, c44: f64) -> Law {
    let mut c = [[0.0; 6]; 6];
    for i in 0..3 {
        for j in 0..3 {
            c[i][j] = if i == j { c11 } else { c12 };
        }
        c[i + 3][i + 3] = c44;
    }
    c
}

/// Strains in a unit cube at a point (0 to 1) for each of the 24 movements of the corners.
pub fn strains(at: [f64; 3]) -> [[f64; 24]; 6] {
    let mut b = [[0.0; 24]; 6];
    for n in 0..8 {
        let up = [n & 1 == 1, n >> 1 & 1 == 1, n >> 2 & 1 == 1];
        let share = |a: usize| if up[a] { at[a] } else { 1.0 - at[a] };
        let slope = |a: usize| if up[a] { 1.0 } else { -1.0 };
        let d = [slope(0) * share(1) * share(2), share(0) * slope(1) * share(2), share(0) * share(1) * slope(2)];
        put(&mut b, 3 * n, d);
    }
    b
}

/// Strains of the nine movements inside.
pub fn inner_strains(at: [f64; 3]) -> [[f64; 9]; 6] {
    let mut b = [[0.0; 9]; 6];
    for m in 0..3 {
        let mut d = [0.0; 3];
        // 1 - s² with s from -1 to 1 across the cube.
        d[m] = -4.0 * (2.0 * at[m] - 1.0);
        put(&mut b, 3 * m, d);
    }
    b
}

fn put<const N: usize>(b: &mut [[f64; N]; 6], i: usize, d: [f64; 3]) {
    b[0][i] = d[0];
    b[1][i + 1] = d[1];
    b[2][i + 2] = d[2];
    b[3][i + 1] = d[2];
    b[3][i + 2] = d[1];
    b[4][i] = d[2];
    b[4][i + 2] = d[0];
    b[5][i] = d[1];
    b[5][i + 1] = d[0];
}

/// Adds left' C right for one point.
fn add<const N: usize, const M: usize>(k: &mut [[f64; M]; N], left: &[[f64; N]; 6], c: &Law, right: &[[f64; M]; 6], weight: f64) {
    let mut cr = [[0.0; M]; 6];
    for i in 0..6 {
        for j in 0..6 {
            if c[i][j] != 0.0 {
                for m in 0..M {
                    cr[i][m] += c[i][j] * right[j][m];
                }
            }
        }
    }
    for i in 0..6 {
        for n in 0..N {
            if left[i][n] != 0.0 {
                let f = weight * left[i][n];
                for m in 0..M {
                    k[n][m] += f * cr[i][m];
                }
            }
        }
    }
}

/// How the movements inside follow the corners: a = -T u.
pub type Inner = [[f64; 24]; 9];

/// Stiffness of a cube of edge 1. For another edge h multiply by h.
pub fn stiffness(c: &Law, inner: bool) -> (Matrix, Inner) {
    let mut kuu = [[0.0; 24]; 24];
    let mut kau = [[0.0; 24]; 9];
    let mut kaa = [[0.0; 9]; 9];
    for z in GAUSS {
        for y in GAUSS {
            for x in GAUSS {
                let b = strains([x, y, z]);
                add(&mut kuu, &b, c, &b, 0.125);
                let g = inner_strains([x, y, z]);
                add(&mut kau, &g, c, &b, 0.125);
                add(&mut kaa, &g, c, &g, 0.125);
            }
        }
    }
    if !inner {
        return (kuu, [[0.0; 24]; 9]);
    }
    let t = solve_many(kaa, kau);
    for i in 0..24 {
        for j in 0..24 {
            for a in 0..9 {
                kuu[i][j] -= kau[a][i] * t[a][j];
            }
        }
    }
    // Rounding leaves the two halves a little different.
    for i in 0..24 {
        for j in 0..i {
            let m = 0.5 * (kuu[i][j] + kuu[j][i]);
            (kuu[i][j], kuu[j][i]) = (m, m);
        }
    }
    (kuu, t)
}

/// Solves A X = B by elimination with pivots.
fn solve_many<const N: usize, const M: usize>(mut a: [[f64; N]; N], mut b: [[f64; M]; N]) -> [[f64; M]; N] {
    for c in 0..N {
        let p = (c..N).max_by(|i, j| a[*i][c].abs().total_cmp(&a[*j][c].abs())).unwrap_or(c);
        a.swap(c, p);
        b.swap(c, p);
        let d = 1.0 / a[c][c];
        a[c].iter_mut().for_each(|v| *v *= d);
        b[c].iter_mut().for_each(|v| *v *= d);
        for r in 0..N {
            if r != c && a[r][c] != 0.0 {
                let f = a[r][c];
                for k in 0..N {
                    a[r][k] -= f * a[c][k];
                }
                for k in 0..M {
                    b[r][k] -= f * b[c][k];
                }
            }
        }
    }
    b
}

/// The matrix in the basis of the eight sign patterns of the corners.
///
/// A material that looks the same in a mirror along each axis couples only patterns of the same
/// kind, so the 576 numbers shrink to eight blocks of 3 x 3. Block `c` holds the movement along x
/// with pattern c ^ 1, along y with c ^ 2 and along z with c ^ 4.
pub type Blocks = [[[f64; 3]; 3]; 8];

pub fn blocks(k: &Matrix) -> Blocks {
    let sign = |m: usize, n: usize| if (m & n).count_ones() % 2 == 1 { -1.0 } else { 1.0 };
    let mut out = [[[0.0; 3]; 3]; 8];
    for (c, block) in out.iter_mut().enumerate() {
        for p in 0..3 {
            for q in 0..3 {
                let (a, b) = (c ^ (1 << p), c ^ (1 << q));
                let mut s = 0.0;
                for m in 0..8 {
                    for n in 0..8 {
                        s += sign(a, m) * k[3 * m + p][3 * n + q] * sign(b, n);
                    }
                }
                block[p][q] = if s.abs() < 1e-13 * k[0][0].abs() * 64.0 { 0.0 } else { s / 64.0 };
            }
        }
    }
    out
}

/// The way back to the full matrix.
pub fn from_blocks(b: &Blocks) -> Matrix {
    let sign = |m: usize, n: usize| if (m & n).count_ones() % 2 == 1 { -1.0 } else { 1.0 };
    let mut k = [[0.0; 24]; 24];
    for (c, block) in b.iter().enumerate() {
        for p in 0..3 {
            for q in 0..3 {
                for m in 0..8 {
                    for n in 0..8 {
                        k[3 * m + p][3 * n + q] += sign(c ^ (1 << p), m) * block[p][q] * sign(c ^ (1 << q), n);
                    }
                }
            }
        }
    }
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_and_turning_costs_nothing() {
        for inner in [false, true] {
            let (k, _) = stiffness(&isotropic(1.0, 0.3), inner);
            for way in 0..6 {
                let u: Vec<f64> = (0..24)
                    .map(|i| {
                        let (n, a) = (i / 3, i % 3);
                        let p = [(n & 1) as f64, (n >> 1 & 1) as f64, (n >> 2 & 1) as f64];
                        match way {
                            0..3 => f64::from(a == way),
                            _ => {
                                let (b, c) = ((way + 1) % 3, (way + 2) % 3);
                                if a == b {
                                    -p[c]
                                } else if a == c {
                                    p[b]
                                } else {
                                    0.0
                                }
                            }
                        }
                    })
                    .collect();
                for row in &k {
                    let f: f64 = row.iter().zip(&u).map(|(a, b)| a * b).sum();
                    assert!(f.abs() < 1e-13, "{inner} {way} {f}");
                }
            }
        }
    }

    #[test]
    fn blocks_hold_the_whole_matrix() {
        let (k, _) = stiffness(&cubic(3.0, 1.1, 0.7), true);
        let b = blocks(&k);
        let u: Vec<f64> = (0..24).map(|i| ((i * 37 % 17) as f64 * 0.3).sin()).collect();
        let sign = |m: usize, n: usize| if (m & n).count_ones() % 2 == 1 { -1.0 } else { 1.0 };
        let mut hat = [[0.0; 8]; 3];
        for p in 0..3 {
            for m in 0..8 {
                hat[p][m] = (0..8).map(|n| sign(m, n) * u[3 * n + p]).sum();
            }
        }
        let mut out = [[0.0; 8]; 3];
        for c in 0..8 {
            for p in 0..3 {
                out[p][c ^ (1 << p)] = (0..3).map(|q| b[c][p][q] * hat[q][c ^ (1 << q)]).sum();
            }
        }
        for n in 0..8 {
            for p in 0..3 {
                let f: f64 = (0..8).map(|m| sign(m, n) * out[p][m]).sum();
                let g: f64 = (0..24).map(|j| k[3 * n + p][j] * u[j]).sum();
                assert!((f - g).abs() < 1e-12, "{f} {g}");
            }
        }
    }

    /// One cube, bent. The plain cube is 40 % too stiff at this shape, the better one is exact.
    #[test]
    fn bending_is_exact_with_movements_inside() {
        // Poisson 0: x stretches with z, and z does not mind.
        let c = isotropic(1.0, 0.0);
        let bend: Vec<f64> = (0..24)
            .map(|i| {
                let (n, a) = (i / 3, i % 3);
                let (x, z) = ((n & 1) as f64 * 2.0 - 1.0, (n >> 2) as f64 * 2.0 - 1.0);
                if a == 0 { x * z / 4.0 } else { 0.0 }
            })
            .collect();
        let energy = |k: &Matrix| (0..24).map(|i| (0..24).map(|j| bend[i] * k[i][j] * bend[j]).sum::<f64>()).sum::<f64>();
        // Strain is z, from -1/2 to 1/2: the integral of z² over the cube.
        let exact = 1.0 / 12.0;
        assert!((energy(&stiffness(&c, true).0) / exact - 1.0).abs() < 1e-12);
        assert!((energy(&stiffness(&c, false).0) / exact - 1.5).abs() < 1e-12);
    }
}
