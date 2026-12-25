//! Pictures of a result, small enough for a project file: stress in 255 steps and movements in
//! 65 000, squeezed and written as text.

use crate::picture::base64;
use crate::study::Fields;
use crate::voxels::Grid;
use std::io::{Read, Write};
use std::sync::Arc;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Packed {
    pub grid: Grid,
    /// Highest stress in MPa. Finer steps at the low end, because that is where most of the material is.
    pub top: f32,
    pub stress: String,
    pub corners: Grid,
    /// Largest movement along an axis in mm.
    pub far: f32,
    pub movement: String,
}

fn squeeze(bytes: &[u8]) -> String {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(7));
    // Writing into memory cannot fail.
    let _ = e.write_all(bytes);
    base64(&e.finish().unwrap_or_default())
}

/// Not more than this many bytes come out of a text in a file, whatever it says.
const LARGEST: u64 = 400_000_000;

fn widen(text: &str, length: Option<usize>) -> Option<Vec<u8>> {
    let mut raw = Vec::with_capacity(text.len() * 3 / 4);
    for c in text.as_bytes().chunks(4) {
        let mut v = 0u32;
        let mut n = 0;
        for b in c {
            let d = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => continue,
            };
            v = v << 6 | d as u32;
            n += 1;
        }
        v <<= 6 * (4 - n);
        raw.extend(&v.to_be_bytes()[1..][..(n * 6 / 8) as usize]);
    }
    let mut out = Vec::new();
    // One byte more than expected shows a file that is not ours, without reading all of it.
    let most = length.map_or(LARGEST, |l| l as u64 + 1);
    flate2::read::DeflateDecoder::new(raw.as_slice()).take(most).read_to_end(&mut out).ok()?;
    length.is_none_or(|l| l == out.len()).then_some(out)
}

/// Lists of small whole numbers in a project file.
pub mod numbers {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(v: &[u16], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&super::squeeze(&v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u16>, D::Error> {
        let b = super::widen(&String::deserialize(d)?, None).filter(|b| b.len() % 2 == 0).ok_or_else(|| D::Error::custom("the walls are not readable"))?;
        Ok(b.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect())
    }
}

/// No more places than this for the stress.
const MOST: f64 = 6e5;

impl Packed {
    pub fn new(f: &Fields) -> Self {
        let step = ((f.grid.len() as f64 / MOST).cbrt().ceil() as usize).max(1);
        let grid = Grid { n: f.grid.n.map(|n| n.div_ceil(step)), h: f.grid.h * step as f64, lo: f.grid.lo };
        let mut stress = vec![0f32; grid.len()];
        for (e, v) in f.stress.iter().enumerate() {
            let [i, j, k] = f.grid.place(e);
            let q = grid.index(i / step, j / step, k / step);
            stress[q] = stress[q].max(*v);
        }
        let top = stress.iter().copied().fold(1e-6, f32::max);
        let far = f.movement.iter().flatten().map(|v| v.abs()).fold(1e-9, f32::max);
        let small: Vec<u8> = stress.iter().map(|v| ((v / top).max(0.0).sqrt() * 255.0).round() as u8).collect();
        let ways: Vec<u8> = (0..3).flat_map(|a| f.movement.iter().flat_map(move |u| ((u[a] / far * 32767.0).round() as i16).to_le_bytes())).collect();
        Self { grid, top, stress: squeeze(&small), corners: f.corners.clone(), far, movement: squeeze(&ways) }
    }

    /// `None` if the numbers do not fit together.
    pub fn open(&self) -> Option<Arc<Fields>> {
        let fits = |g: &Grid| g.h > 0.0 && g.n.iter().all(|n| (2..=4096).contains(n)) && g.len() < 50_000_000;
        if !fits(&self.grid) || !fits(&self.corners) {
            return None;
        }
        let stress = widen(&self.stress, Some(self.grid.len()))?.iter().map(|v| (*v as f32 / 255.0).powi(2) * self.top).collect();
        let n = self.corners.len();
        let ways = widen(&self.movement, Some(6 * n))?;
        let at = |i: usize| i16::from_le_bytes([ways[2 * i], ways[2 * i + 1]]) as f32 / 32767.0 * self.far;
        let movement = (0..n).map(|i| [at(i), at(n + i), at(2 * n + i)]).collect();
        Some(Arc::new(Fields { grid: self.grid.clone(), stress, corners: self.corners.clone(), movement }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_come_back() {
        #[derive(serde::Serialize, serde::Deserialize)]
        struct A(#[serde(with = "super::numbers")] Vec<u16>);
        let v: Vec<u16> = (0..5000).map(|i| (i * 37 % 65_536) as u16).collect();
        let t = serde_json::to_string(&A(v.clone())).unwrap();
        assert_eq!(serde_json::from_str::<A>(&t).unwrap().0, v);
        assert!(serde_json::from_str::<A>("\"AAAA\"").is_err());
    }

    #[test]
    fn comes_back_nearly_the_same() {
        let grid = Grid { n: [31, 17, 23], h: 0.5, lo: [1.0, 2.0, 3.0] };
        let corners = Grid { n: [9, 5, 7], h: 2.0, lo: [1.0, 2.0, 3.0] };
        let f = Fields {
            stress: (0..grid.len()).map(|i| (i % 97) as f32 * 0.3).collect(),
            movement: (0..corners.len()).map(|i| [(i as f32 * 0.7).sin(), 0.0, -0.01 * i as f32]).collect(),
            grid,
            corners,
        };
        let p = Packed::new(&f);
        let g = p.open().unwrap();
        assert!(f.stress.iter().zip(&g.stress).all(|(a, b)| (a - b).abs() < 0.008 * 28.8));
        assert!(f.movement.iter().flatten().zip(g.movement.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-3));
        assert!(Packed { movement: p.stress.clone(), ..p.clone() }.open().is_none());
        assert!(Packed { corners: Grid { n: [1, 5, 7], h: 2.0, lo: [0.0; 3] }, ..p }.open().is_none());
    }
}
