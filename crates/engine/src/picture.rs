//! A picture of the finished part without a graphics card, for reports.

use crate::lattice::Lattice;
use crate::study::Fields;
use crate::vec3::*;
use rayon::prelude::*;

/// Colours of stress, from the colour of resin over orange to dark red. The same as in the window.
const HEAT: [[f64; 3]; 6] =
    [[0.902, 0.875, 0.820], [0.941, 0.749, 0.557], [0.910, 0.522, 0.310], [0.800, 0.259, 0.212], [0.561, 0.114, 0.220], [0.263, 0.047, 0.173]];

pub fn heat(t: f64) -> [f64; 3] {
    let f = t.clamp(0.0, 1.0) * 5.0;
    let i = (f as usize).min(4);
    std::array::from_fn(|c| HEAT[i][c] + (HEAT[i + 1][c] - HEAT[i][c]) * (f - i as f64))
}

pub struct Shot<'a> {
    pub width: usize,
    pub height: usize,
    /// Cut away everything in front of the middle along this axis.
    pub cut: Option<usize>,
    /// Stress colours up to this many MPa.
    pub stress: Option<(&'a Fields, f64)>,
}

/// Three bytes per point, from the top left.
pub fn draw(l: &Lattice, shot: &Shot) -> Vec<u8> {
    let (lo, hi) = (l.part.lo, l.part.hi);
    let middle = mul(add(lo, hi), 0.5);
    let size = len(sub(hi, lo));
    // From the front, the right and above, so that the cut side is seen.
    let eye_way = unit([0.55, -1.0, 0.55]);
    let away = size * 2.6;
    let eye = add(middle, mul(eye_way, away));
    let forward = mul(eye_way, -1.0);
    let right = unit(cross(forward, [0.0, 0.0, 1.0]));
    let up = cross(right, forward);
    let lamp = unit([0.2, -0.75, 1.1]);
    let zoom = size * 0.53;
    let field = |p: V| -> f64 {
        let cut = match shot.cut {
            // The side that looks at the eye goes.
            Some(a) => (p[a] - middle[a]) * eye_way[a].signum(),
            None => -1e9,
        };
        l.quick(p).max(cut)
    };
    let march = |from: V, way: V, most: f64| -> Option<f64> {
        let mut t = 0.0;
        for _ in 0..260 {
            let d = field(add(from, mul(way, t)));
            if d < 0.02 {
                return Some(t);
            }
            // Distances to walls are only a guide, so never the whole way.
            t += (d * 0.8).clamp(0.03, 6.0);
            if t > most {
                break;
            }
        }
        None
    };
    let ground = [0.105, 0.108, 0.114];
    let (w, h) = (shot.width as f64, shot.height as f64);
    let mut out = vec![0u8; shot.width * shot.height * 3];
    out.par_chunks_mut(shot.width * 3).enumerate().for_each(|(y, row)| {
        for x in 0..shot.width {
            let mut sum = [0.0; 3];
            for s in 0..4 {
                let (a, b) = ((x as f64 + [0.125, 0.625, 0.375, 0.875][s]) / w * 2.0 - 1.0, 1.0 - (y as f64 + [0.125, 0.375, 0.625, 0.875][s]) / h * 2.0);
                let scale = zoom / (w / h).min(1.0);
                let from = add(eye, add(mul(right, a * scale * w / h), mul(up, b * scale)));
                // Only the box around the part can hold anything.
                let (mut near, mut far) = (0.0f64, 1e9f64);
                for c in 0..3 {
                    let (u, v) = ((lo[c] - 0.5 - from[c]) / forward[c], (hi[c] + 0.5 - from[c]) / forward[c]);
                    near = near.max(u.min(v));
                    far = far.min(u.max(v));
                }
                let c = if near < far
                    && let Some(t) = march(add(from, mul(forward, near)), forward, far - near)
                {
                    let p = add(from, mul(forward, near + t));
                    let e = 0.05;
                    let n = unit(std::array::from_fn(|c| {
                        let (mut a, mut b) = (p, p);
                        a[c] += e;
                        b[c] -= e;
                        field(a) - field(b)
                    }));
                    let light = dot(n, lamp).max(0.0);
                    let light = if light > 0.0 && march(add(p, mul(n, 0.15)), lamp, size).is_some() { light * 0.25 } else { light };
                    // Deep holes are darker: how far away is the next wall along the normal?
                    let open = (1..=4).map(|i| (field(add(p, mul(n, i as f64 * 0.9))) / (i as f64 * 0.9)).clamp(0.0, 1.0)).sum::<f64>() / 4.0;
                    let base = match shot.stress {
                        Some((f, top)) => heat((f.stress_at(p) / top).sqrt()),
                        None => [0.86, 0.66, 0.42],
                    };
                    let k = 0.95 * light + (0.16 + 0.34 * open) * (0.75 + 0.25 * n[2]);
                    base.map(|v| v * k)
                } else {
                    ground
                };
                (0..3).for_each(|i| sum[i] += c[i] / 4.0);
            }
            for i in 0..3 {
                row[3 * x + i] = (sum[i].clamp(0.0, 1.0).powf(1.0 / 1.9) * 255.0).round() as u8;
            }
        }
    });
    out
}

/// A PNG file of bytes in red, green and blue.
pub fn png(width: usize, height: usize, rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, width as u32, height as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Balanced);
    let done = e.write_header().and_then(|mut w| w.write_image_data(rgb));
    if done.is_err() {
        out.clear();
    }
    out
}

pub fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for c in bytes.chunks(3) {
        let v = (c[0] as u32) << 16 | (c.get(1).copied().unwrap_or(0) as u32) << 8 | c.get(2).copied().unwrap_or(0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { A[(v >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_of_known_words() {
        for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(super::base64(a.as_bytes()), b);
        }
    }
}
