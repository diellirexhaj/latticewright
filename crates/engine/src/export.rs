//! The finished part as a closed surface, checked before it is written.

use crate::contour::surface;
use crate::lattice::{Inside, Lattice};
use crate::mesh::{Faults, Mesh, Tree};
use crate::part::Shape;
use crate::voxels::Grid;

/// What the check of the finished surface found.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Audit {
    pub triangles: usize,
    pub faults: Faults,
    /// Pairs of triangles that cut through each other.
    pub crossings: usize,
    /// Inside of the triangles, and of the shape the surface was made from, in mm³.
    pub volume: f64,
    pub wanted: f64,
    pub detail: f64,
}

impl Audit {
    pub fn good(&self) -> bool {
        self.faults.none() && self.crossings == 0 && self.off() < MOST_OFF
    }

    /// How far the volume is from the calculated one, as a share.
    pub fn off(&self) -> f64 {
        (self.volume / self.wanted - 1.0).abs()
    }

    pub fn text(&self) -> String {
        format!(
            "{} triangles in steps of {:.2} mm, {}, {}, volume {:.2} cm³, that is {:+.2} % from the calculated one",
            thousands(self.triangles),
            self.detail,
            if self.faults.none() { "closed and all facing outwards".into() } else { self.faults.text() },
            if self.crossings == 0 { "none crosses another".into() } else { format!("{} cross each other", self.crossings) },
            self.volume * 1e-3,
            100.0 * (self.volume / self.wanted - 1.0)
        )
    }
}

/// More than this and the printed part would not weigh what was calculated.
const MOST_OFF: f64 = 0.01;

/// The surface in the detail that the walls need. Where many walls meet the skin, small cells get too
/// much material in the corners. Then it is drawn once more, finer.
pub fn mesh_well(l: &Lattice, watch: &mut dyn FnMut(&str, f64) -> bool) -> Result<(Mesh, Audit), String> {
    let mut step = detail(l.thinnest().unwrap_or(if l.inside == Inside::Empty { l.skin } else { 0.8 }));
    for _ in 0..2 {
        let made = mesh(l, step, watch)?;
        let off = made.1.off();
        if off < MOST_OFF {
            return Ok(made);
        }
        // The error shrinks with the square of the step.
        step *= (0.8 * MOST_OFF / off).sqrt().max(0.4);
    }
    mesh(l, step, watch)
}

/// 1234567 as 1 234 567.
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{2009}');
        }
        out.push(c);
    }
    out
}

/// A step that shows walls of this thickness well without endless triangles.
pub fn detail(thinnest: f64) -> f64 {
    (thinnest / 2.2).clamp(0.12, 0.5)
}

pub fn mesh(l: &Lattice, step: f64, watch: &mut dyn FnMut(&str, f64) -> bool) -> Result<(Mesh, Audit), String> {
    let stopped = || crate::study::STOPPED.to_string();
    let grid = Grid::around(l.part.lo, l.part.hi, step);
    if grid.len() > 1_500_000_000 {
        return Err(format!("a detail of {step} mm is too fine for a part of this size"));
    }
    let mut out;
    // Bodies that run through each other become one.
    if l.space.open || l.part.tree.tangled || l.inside == Inside::Solid && l.part.shape != Shape::Mesh {
        // Skin and lattice meet the outside, so everything is one surface.
        out = surface(&grid, &|p| l.exact(p), &mut |s| watch("draws the surface", s)).ok_or_else(stopped)?;
    } else {
        // The outside stays as it is, triangle by triangle. Only the hollows are drawn.
        out = if l.part.shape == Shape::Mesh {
            l.part.mesh.clone()
        } else {
            surface(&grid, &|p| l.part.distance(p), &mut |s| watch("draws the outside", s * 0.3)).ok_or_else(stopped)?
        };
        if l.inside != Inside::Solid {
            let hollows = surface(&grid, &|p| l.hollow(p), &mut |s| watch("draws the hollows", 0.3 + 0.7 * s)).ok_or_else(stopped)?;
            let first = out.points.len() as u32;
            out.points.extend(hollows.points);
            // Inside out, because the material is on the other side.
            out.triangles.extend(hollows.triangles.iter().map(|t| [t[0] + first, t[2] + first, t[1] + first]));
        }
    }
    if out.triangles.is_empty() {
        return Err("there is no surface".into());
    }
    if !watch("checks the surface", 1.0) {
        return Err(stopped());
    }
    let faults = out.faults();
    let crossings = Tree::new(&out).crossings(&out, 1000).len();
    let wanted = if l.inside == Inside::Solid { l.part.volume } else { l.volume() };
    let audit = Audit { triangles: out.triangles.len(), faults, crossings, volume: out.volume(), wanted, detail: step };
    Ok((out, audit))
}

/// Writes STL or 3MF, by the end of the name. Refuses a surface with faults.
pub fn write(mesh: &Mesh, audit: &Audit, title: &str, path: &std::path::Path) -> Result<u64, String> {
    if !audit.good() {
        return Err(format!("not written, because the surface is not good: {}", audit.text()));
    }
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if kind != "stl" && kind != "3mf" {
        return Err("the name of the file has to end in .3mf or .stl".into());
    }
    let name = path.display();
    let file = std::fs::File::create(path).map_err(|e| format!("cannot write {name}: {e}"))?;
    let mut out = std::io::BufWriter::with_capacity(1 << 18, file);
    if kind == "stl" {
        crate::files::write_stl(mesh, &mut out).map_err(|e| format!("cannot write {name}: {e}"))?;
        std::io::Write::flush(&mut out).map_err(|e| format!("cannot write {name}: {e}"))?;
    } else {
        crate::files::write_3mf(mesh, title, &mut out).map_err(|e| format!("cannot write {name}: {e}"))?;
    }
    drop(out);
    std::fs::metadata(path).map(|m| m.len()).map_err(|e| format!("cannot read {name} again: {e}"))
}

/// Reads the file again and checks it once more, as a slicer would see it.
pub fn read_back(path: &std::path::Path, audit: &Audit) -> Result<(), String> {
    let mut m = crate::files::read(path, crate::files::Unit::File)?;
    let faults = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("stl")) {
        // Points with the same numbers are one point. A larger gap would weld thin walls together.
        m.join();
        m.faults()
    } else {
        m.faults()
    };
    if !faults.none() {
        return Err(format!("the written file is not good: {}", faults.text()));
    }
    let v = m.volume();
    if (v / audit.volume - 1.0).abs() > 1e-4 {
        return Err(format!("the written file has another volume: {:.2} cm³", v * 1e-3));
    }
    Ok(())
}
