//! Small signs, drawn with lines on a square of 16.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Ok,
    Old,
    No,
    Warn,
    None,
    Part,
    Skin,
    Keep,
    Lattice,
    Hold,
    Load,
    Material,
    Layers,
    Results,
    Solve,
    Auto,
    Export,
    Play,
    Pause,
    Map,
}

/// Lines: M and L with points, C with three points for a curve, O with middle and radius for a
/// circle, Z closes.
const fn path(i: Icon) -> &'static str {
    match i {
        Icon::Ok => "M3 8.5 L6.2 11.5 L13 4.5",
        Icon::Old => "O8 8 5.2 M8 5 L8 8.2 L10 9.4",
        Icon::No => "M4 4 L12 12 M12 4 L4 12",
        Icon::Warn => "M8 2.6 L14 13 L2 13 Z M8 6.6 L8 9.6 M8 11.2 L8 11.5",
        Icon::None => "M4 8 L12 8",
        Icon::Part => "M2 13 L2 9 L6 9 L8 3 L11 3 L13 9 L13 13 Z",
        Icon::Skin => "M2.5 2.5 L13.5 2.5 L13.5 13.5 L2.5 13.5 Z M5.5 5.5 L10.5 5.5 L10.5 10.5 L5.5 10.5 Z",
        Icon::Keep => "O8 8 5.5 O8 8 2.3",
        Icon::Lattice => "M2 5 C4 2 6 8 8 5 C10 2 12 8 14 5 M2 11 C4 8 6 14 8 11 C10 8 12 14 14 11",
        Icon::Hold => "M8 3 L8 8 M4 8 L12 8 M4 8 L2 11 M8 8 L6 11 M12 8 L10 11",
        Icon::Load => "M2 8 L12 8 M9 5 L12 8 L9 11",
        Icon::Material => "M2 11 L8 14 L14 11 M2 8 L8 11 L14 8 M8 2 L2 5 L8 8 L14 5 Z",
        Icon::Layers => "M5 2 L11 2 L11 7 L8 10 L5 7 Z M2 14 L14 14",
        Icon::Results => "M2 3 L2 13 L14 13 M4.5 11 L7.5 7 L10 9 L13.5 4",
        Icon::Solve | Icon::Play => "M4.5 3 L12.5 8 L4.5 13 Z",
        Icon::Auto => "M2 13 L5 13 L5 9 L2 9 Z M6.5 13 L9.5 13 L9.5 6 L6.5 6 Z M11 13 L14 13 L14 3 L11 3 Z",
        Icon::Export => "M8 2 L8 10 M5 7 L8 10 L11 7 M2 13.5 L14 13.5",
        Icon::Pause => "M5 3 L5 13 M11 3 L11 13",
        Icon::Map => "M2 8 L14 8 M5 5 L2 8 L5 11 M11 5 L14 8 L11 11",
    }
}

pub fn draw(p: &Painter, middle: Pos2, size: f32, width: f32, icon: Icon, color: Color32) {
    let k = size / 16.0;
    let at = |x: f32, y: f32| pos2(middle.x + (x - 8.0) * k, middle.y + (y - 8.0) * k);
    let stroke = Stroke::new(width * k.max(0.7), color);
    let text = path(icon);
    let mut line: Vec<Pos2> = Vec::new();
    let mut words = text.split_whitespace().peekable();
    let number = |w: Option<&str>| w.and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0);
    let flush = |line: &mut Vec<Pos2>, closed: bool| {
        if line.len() > 1 {
            let points = std::mem::take(line);
            p.add(if closed { Shape::closed_line(points, stroke) } else { Shape::line(points, stroke) });
        }
        line.clear();
    };
    while let Some(w) = words.next() {
        let (kind, first) = w.split_at(1);
        match kind {
            "M" | "L" => {
                if kind == "M" {
                    flush(&mut line, false);
                }
                let x = number(Some(first));
                line.push(at(x, number(words.next())));
            }
            "O" => {
                flush(&mut line, false);
                let x = number(Some(first));
                let y = number(words.next());
                p.circle_stroke(at(x, y), number(words.next()) * k, stroke);
            }
            "C" => {
                let mut v = [0.0; 6];
                v[0] = number(Some(first));
                for v in &mut v[1..] {
                    *v = number(words.next());
                }
                let (a, b, c, d) = (line.last().copied().unwrap_or(middle), at(v[0], v[1]), at(v[2], v[3]), at(v[4], v[5]));
                for i in 1..=8 {
                    let t = i as f32 / 8.0;
                    let s = 1.0 - t;
                    let mix = |a: f32, b: f32, c: f32, d: f32| s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d;
                    line.push(pos2(mix(a.x, b.x, c.x, d.x), mix(a.y, b.y, c.y, d.y)));
                }
            }
            _ => flush(&mut line, true),
        }
    }
    flush(&mut line, false);
}

/// The sign of the program: a frame with two waves.
pub fn mark(p: &Painter, r: Rect) {
    let k = r.width() / 17.0;
    let at = |x: f32, y: f32| pos2(r.left() + x * k, r.top() + y * k);
    p.rect_stroke(Rect::from_min_max(at(0.8, 0.8), at(16.2, 16.2)), 0.0, Stroke::new(1.6 * k, Color32::from_gray(228)), egui::StrokeKind::Middle);
    for y in [6.2, 11.4] {
        let wave = (0..=24).map(|i| {
            let t = i as f32 / 24.0;
            at(1.0 + 15.0 * t, y - 1.5 * (t * 2.0 * std::f32::consts::TAU).sin())
        });
        p.add(Shape::line(wave.collect(), Stroke::new(1.6 * k, crate::theme::MINT)));
    }
}
