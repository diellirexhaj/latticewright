//! One file for each view, and the words that several of them use.

pub mod cells;
pub mod checks;
pub mod runs;
pub mod start;
pub mod work;

use crate::widgets::num;
use latticewright_engine::cells::find;
use latticewright_engine::lattice::Inside;
use latticewright_engine::session::digits;
use latticewright_engine::study::{Guess, Run};

pub fn cell_name(id: &str) -> &'static str {
    find(id).map_or("", |c| c.name)
}

/// Thinnest and thickest wall that was asked for.
pub fn wall_text(r: &Run) -> String {
    let [a, _, b] = r.walls;
    match r.plan.inside {
        Inside::Solid => "solid".into(),
        Inside::Empty => "none".into(),
        Inside::Lattice if b - a < 0.01 => num(r.walls[1], 2),
        Inside::Lattice => format!("{} … {}", num(a, 2), num(b, 2)),
    }
}

/// A number and how far it may be off, with as many digits as make sense.
pub fn with_range(g: &Guess) -> [String; 2] {
    let digits = places(g.range);
    [num(g.value, digits), format!("±{}", num(g.range, digits))]
}

/// Digits after the point, so many that a range or a step in mm has one figure.
pub fn places(range: f64) -> usize {
    (0.95 / range.max(1e-9)).log10().ceil().clamp(2.0, 7.0) as usize
}

/// The best that is known about the movement of a result.
pub fn movement(r: &Run) -> String {
    let c = r.worst();
    match (r.movement(), r.finest(), &r.rough) {
        (Some(g), ..) => with_range(&g).join(" "),
        (None, Some(x), _) => num(x.movement[c], digits(x.movement[c])),
        (None, None, Some(x)) => num(x.movement[c], digits(x.movement[c])),
        _ => "–".into(),
    }
}

/// A thinner wall than one line of the nozzle.
pub fn one_line(nozzle: f64) -> f64 {
    1.125 * nozzle
}
