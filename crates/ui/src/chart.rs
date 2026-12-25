//! One chart for everything: one axis on each side, a quiet grid and names at the ends of the lines.

use crate::theme::*;
use crate::widgets::{galley, num, write};
use egui::{Align, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

type Text<'a> = Box<dyn Fn(f64) -> String + 'a>;

pub struct Axis<'a> {
    pub lo: f64,
    pub hi: f64,
    pub name: &'a str,
    ticks: Option<Vec<f64>>,
    text: Option<Text<'a>>,
    /// For the number below the pointer.
    hover: Option<Text<'a>>,
    log: bool,
    pub grid: bool,
}

impl<'a> Axis<'a> {
    pub fn new(lo: f64, hi: f64, name: &'a str) -> Self {
        Self { lo, hi, name, ticks: None, text: None, hover: None, log: false, grid: true }
    }
    pub fn at(mut self, ticks: &[f64]) -> Self {
        self.ticks = Some(ticks.to_vec());
        self
    }
    pub fn text(mut self, f: impl Fn(f64) -> String + 'a) -> Self {
        self.text = Some(Box::new(f));
        self
    }
    pub fn hover(mut self, f: impl Fn(f64) -> String + 'a) -> Self {
        self.hover = Some(Box::new(f));
        self
    }
    pub fn log(mut self) -> Self {
        self.log = true;
        self
    }
    pub fn bare(mut self) -> Self {
        self.grid = false;
        self
    }
    fn scale(&self, v: f64) -> f64 {
        if self.log { (v.max(1e-30).log10() - self.lo.log10()) / (self.hi.log10() - self.lo.log10()) } else { (v - self.lo) / (self.hi - self.lo) }
    }
}

pub struct Line {
    pub points: Vec<[f64; 2]>,
    pub ink: Color32,
    width: f32,
    dash: bool,
    /// For the numbers below the pointer.
    name: String,
    /// At the end of the line.
    end: String,
}

pub fn line(points: Vec<[f64; 2]>, ink: Color32) -> Line {
    Line { points, ink, width: 1.25, dash: false, name: String::new(), end: String::new() }
}

impl Line {
    pub fn wide(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    pub fn dashed(mut self) -> Self {
        self.dash = true;
        self
    }
    pub fn name(mut self, n: impl Into<String>) -> Self {
        self.name = n.into();
        self
    }
    pub fn end(mut self, n: impl Into<String>) -> Self {
        self.end = n.into();
        self
    }
}

pub struct Dot {
    at: [f64; 2],
    radius: f32,
    ink: Color32,
    ring: Option<Color32>,
    label: String,
    label_ink: Color32,
    shift: [f32; 2],
    align: Align,
    /// Shown when the pointer is close. Dots with it can be clicked.
    tip: String,
}

pub fn dot(x: f64, y: f64, ink: Color32) -> Dot {
    Dot { at: [x, y], radius: 3.0, ink, ring: None, label: String::new(), label_ink: MID, shift: [7.0, 0.0], align: Align::Min, tip: String::new() }
}

impl Dot {
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    pub fn ring(mut self, c: Color32) -> Self {
        self.ring = Some(c);
        self
    }
    pub fn label(mut self, t: impl Into<String>, x: f32, y: f32) -> Self {
        self.label = t.into();
        self.shift = [x, y];
        self
    }
    pub fn bright(mut self) -> Self {
        self.label_ink = INK;
        self
    }
    pub fn right(mut self) -> Self {
        self.align = Align::Max;
        self
    }
    pub fn tip(mut self, t: impl Into<String>) -> Self {
        self.tip = t.into();
        self
    }
}

pub struct Mark {
    at: f64,
    ink: Color32,
    dash: bool,
    label: String,
    before: bool,
}

pub fn mark(at: f64, ink: Color32) -> Mark {
    Mark { at, ink, dash: false, label: String::new(), before: false }
}

impl Mark {
    pub fn dashed(mut self) -> Self {
        self.dash = true;
        self
    }
    pub fn label(mut self, t: impl Into<String>) -> Self {
        self.label = t.into();
        self
    }
    /// The label ends at the mark, or at the right border.
    pub fn before(mut self) -> Self {
        self.before = true;
        self
    }
}

pub struct Bar {
    pub lo: f64,
    pub hi: f64,
    pub v: f64,
    pub ink: Color32,
    pub tip: String,
}

pub struct Chart<'a> {
    pub x: Axis<'a>,
    pub y: Axis<'a>,
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub lines: Vec<Line>,
    pub dots: Vec<Dot>,
    pub bars: Vec<Bar>,
    /// Upright and level marks.
    pub upright: Vec<Mark>,
    pub level: Vec<Mark>,
    /// A range along x that is a little lighter.
    pub band: Option<[f64; 2]>,
    /// Labels of dots look for a place of their own.
    pub apart: bool,
    /// Colours and names in a line below the chart, and whether the line is dashed.
    pub key: Vec<(Color32, &'a str, bool)>,
}

pub fn chart<'a>(x: Axis<'a>, y: Axis<'a>) -> Chart<'a> {
    Chart {
        x,
        y,
        left: 38.0,
        right: 12.0,
        bottom: 19.0,
        lines: vec![],
        dots: vec![],
        bars: vec![],
        upright: vec![],
        level: vec![],
        band: None,
        apart: false,
        key: vec![],
    }
}

/// Round numbers between two ends.
pub fn ticks(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    if hi <= lo || !(hi - lo).is_finite() || n == 0 {
        return Vec::new();
    }
    let s = (hi - lo) / n as f64;
    let p = 10f64.powf(s.log10().floor());
    let step = p * match s / p {
        q if q < 1.5 => 1.0,
        q if q < 3.0 => 2.0,
        q if q < 7.0 => 5.0,
        _ => 10.0,
    };
    let first = (lo / step - 1e-9).ceil() as i64;
    (first..first + 200).map(|i| i as f64 * step).take_while(|v| *v <= hi + step * 1e-6).collect()
}

/// As few digits as the number needs.
pub fn plain(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.replace('-', "−") }
}

fn power(v: f64) -> String {
    format!("1e{}", v.log10().round() as i64).replace('-', "−")
}

fn boxed(ui: &Ui, at: Pos2, align: Align, t: &str) {
    let p = ui.painter();
    let g = galley(p, t, mono(), INK);
    let w = g.size().x;
    let x = if align == Align::Max { at.x - w - 5.0 } else { at.x + 5.0 };
    let r = Rect::from_min_size(pos2(x - 5.0, at.y - 9.0), vec2(w + 10.0, 18.0));
    p.rect_filled(r, 0.0, Color32::from_gray(0x10));
    p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(0x4a)), egui::StrokeKind::Inside);
    p.galley(pos2(x, at.y - g.size().y / 2.0), g, INK);
}

impl Chart<'_> {
    /// Draws into the next `height` points. Gives the number of the dot that was clicked.
    pub fn show(self, ui: &mut Ui, height: f32) -> Option<usize> {
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        self.show_at(ui, all)
    }

    pub fn show_at(mut self, ui: &mut Ui, all: Rect) -> Option<usize> {
        if all.width() < 60.0 || all.height() < 40.0 {
            return None;
        }
        let a = ui.interact(all, ui.scope_id().with((self.x.name, self.y.name, all.left() as i32, all.top() as i32)), Sense::click());
        if !self.key.is_empty() {
            self.bottom = self.bottom.max(34.0);
        }
        let plot = Rect::from_min_max(pos2(all.left() + self.left, all.top() + 20.0), pos2(all.right() - self.right, all.bottom() - self.bottom));
        let p = ui.painter().with_clip_rect(all.intersect(ui.clip_rect()));
        let sx = |v: f64| plot.left() + self.x.scale(v) as f32 * plot.width();
        let sy = |v: f64| plot.bottom() - self.y.scale(v) as f32 * plot.height();
        self.ground(&p, all, plot, &sx, &sy);
        let inner = p.with_clip_rect(plot.expand2(vec2(2.0, 4.0)).intersect(p.clip_rect()));
        for b in &self.bars {
            let (x0, x1) = (sx(b.lo), sx(b.hi));
            inner.rect_filled(Rect::from_min_max(pos2(x0 + 0.5, sy(b.v)), pos2((x1 - 0.5).max(x0 + 1.5), plot.bottom())), 0.0, b.ink);
        }
        for l in &self.lines {
            let points: Vec<Pos2> = l.points.iter().map(|q| pos2(sx(q[0]), sy(q[1]))).collect();
            let s = Stroke::new(l.width, l.ink);
            if l.dash {
                inner.extend(Shape::dashed_line(&points, s, 4.0, 3.0));
            } else if points.len() > 1 {
                inner.add(Shape::line(points, s));
            }
        }
        // Names that would run into each other or out of the chart go to the other side or a line down.
        let mut taken: Vec<Rect> = Vec::new();
        for m in &self.upright {
            let x = sx(m.at).round() + 0.5;
            let ends = [pos2(x, plot.top()), pos2(x, plot.bottom())];
            if m.dash {
                p.extend(Shape::dashed_line(&ends, Stroke::new(1.0, m.ink), 3.0, 2.0));
            } else {
                p.line_segment(ends, Stroke::new(1.0, m.ink));
            }
            if !m.label.is_empty() {
                let ink = if m.ink == WARN { WARN } else { MID };
                let w = galley(&p, &m.label, text(), ink).size().x;
                let left = if m.before && x - 4.0 - w > plot.left() { x - 4.0 - w } else { x + 4.0 };
                let mut r = Rect::from_min_size(pos2(left, plot.top() - 2.0), vec2(w, 14.0));
                while taken.iter().any(|t| t.expand(2.0).intersects(r)) {
                    r = r.translate(vec2(0.0, 14.0));
                }
                write(&p, r.left_center(), Align::Min, &m.label, text(), ink);
                taken.push(r);
            }
        }
        for m in &self.level {
            let y = sy(m.at).round() + 0.5;
            p.extend(Shape::dashed_line(&[pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0, m.ink), 4.0, 3.0));
            if !m.label.is_empty() {
                let (x, al) = if m.before { (plot.right() - 3.0, Align::Max) } else { (plot.left() + 4.0, Align::Min) };
                write(&p, pos2(x, y - 7.0), al, &m.label, text(), m.ink);
            }
        }
        self.ends(&p, plot, &sx, &sy);
        for d in &self.dots {
            let q = pos2(sx(d.at[0]), sy(d.at[1]));
            p.circle_filled(q, d.radius, d.ink);
            if let Some(c) = d.ring {
                p.circle_stroke(q, d.radius + 3.0, Stroke::new(1.5, c));
            }
            if !d.label.is_empty() && !self.apart {
                let g = galley(&p, &d.label, text(), d.label_ink);
                let w = g.size().x;
                let x = if d.align == Align::Max { q.x + d.shift[0] - w } else { q.x + d.shift[0] };
                let x = x.clamp(all.left() + 2.0, (all.right() - w - 2.0).max(all.left() + 2.0));
                let at = pos2(x, q.y + d.shift[1] - g.size().y / 2.0);
                p.rect_filled(Rect::from_min_size(at, g.size()).expand2(vec2(2.0, 0.0)), 0.0, G1.gamma_multiply(0.8));
                p.galley(at, g, d.label_ink);
            }
        }
        if self.apart {
            self.labels(&p, all, &sx, &sy);
        }
        let mut x = all.left() + 8.0;
        for (ink, name, dash) in &self.key {
            let y = all.bottom() - 8.0;
            let ends = [pos2(x, y), pos2(x + 16.0, y)];
            if *dash {
                p.extend(Shape::dashed_line(&ends, Stroke::new(2.0, *ink), 4.0, 3.0));
            } else {
                p.line_segment(ends, Stroke::new(2.0, *ink));
            }
            x += 21.0 + write(&p, pos2(x + 21.0, y), Align::Min, name, text(), MID) + 12.0;
        }
        let at = a.hover_pos().filter(|q| plot.expand(3.0).contains(*q))?;
        if self.dots.iter().any(|d| !d.tip.is_empty()) {
            let near = |d: &Dot| pos2(sx(d.at[0]), sy(d.at[1])).distance(at);
            let (i, d) = self.dots.iter().enumerate().filter(|d| !d.1.tip.is_empty()).min_by(|a, b| near(a.1).total_cmp(&near(b.1)))?;
            if near(d) > 24.0 {
                return None;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let q = pos2(sx(d.at[0]), sy(d.at[1]));
            let (dx, al) = if q.x > all.center().x { (-8.0, Align::Max) } else { (8.0, Align::Min) };
            boxed(ui, pos2(q.x + dx, (q.y - 16.0).max(all.top() + 10.0)), al, &d.tip);
            return a.clicked().then_some(i);
        }
        self.numbers(ui, all, plot, at);
        None
    }

    /// Writes each label where it hides no dot and no other label, the bright ones first.
    fn labels(&self, p: &egui::Painter, all: Rect, sx: &dyn Fn(f64) -> f32, sy: &dyn Fn(f64) -> f32) {
        let mut taken: Vec<Rect> = self
            .dots
            .iter()
            .map(|d| Rect::from_center_size(pos2(sx(d.at[0]), sy(d.at[1])), Vec2::splat(2.0 * d.radius + if d.ring.is_some() { 6.0 } else { 0.0 })))
            .collect();
        let mut order: Vec<&Dot> = self.dots.iter().filter(|d| !d.label.is_empty()).collect();
        order.sort_by_key(|d| d.label_ink != INK);
        for d in order {
            let q = pos2(sx(d.at[0]), sy(d.at[1]));
            let g = galley(p, &d.label, text(), d.label_ink);
            let (w, h) = (g.size().x, g.size().y);
            let far = d.radius + if d.ring.is_some() { 7.0 } else { 5.0 };
            let places = [
                (far, -h / 2.0),
                (-far - w, -h / 2.0),
                (far, 2.0),
                (far, -h - 2.0),
                (-far - w, 2.0),
                (-far - w, -h - 2.0),
                (-w / 2.0, far),
                (-w / 2.0, -far - h),
                (far + 12.0, -h / 2.0),
                (-far - w - 12.0, -h / 2.0),
            ];
            let places = places.map(|(x, y)| Rect::from_min_size(pos2(q.x + x, q.y + y), vec2(w, h)));
            let hidden = |r: &Rect| {
                taken.iter().map(|t| t.intersect(*r)).filter(|i| i.is_positive()).map(|i| i.area()).sum::<f32>() + if all.contains_rect(*r) { 0.0 } else { 1e4 }
            };
            let Some(r) = places.into_iter().min_by(|a, b| hidden(a).total_cmp(&hidden(b))) else { continue };
            p.rect_filled(r.expand2(vec2(2.0, 0.0)), 0.0, G1.gamma_multiply(0.6));
            p.galley(r.min, g, d.label_ink);
            taken.push(r);
        }
    }

    fn ground(&self, p: &egui::Painter, all: Rect, plot: Rect, sx: &dyn Fn(f64) -> f32, sy: &dyn Fn(f64) -> f32) {
        let grey = Color32::from_gray(0x8d);
        let yt = self.y.ticks.clone().unwrap_or_else(|| {
            if self.y.log {
                let n = (self.y.hi / self.y.lo).log10().round() as i32;
                let every = (n / 3).max(1);
                (0..=n).filter(|i| i % every == 0).map(|i| self.y.lo * 10f64.powi(i)).collect()
            } else {
                ticks(self.y.lo, self.y.hi, ((plot.height() / 38.0).round() as usize).max(2))
            }
        });
        let xt = self.x.ticks.clone().unwrap_or_else(|| ticks(self.x.lo, self.x.hi, ((plot.width() / 62.0).round() as usize).max(2)));
        for v in yt {
            let y = sy(v).round() + 0.5;
            p.hline(plot.x_range(), y, Stroke::new(1.0, Color32::from_gray(if v == 0.0 { 0x4a } else { 0x2e })));
            let t = self.y.text.as_ref().map_or_else(|| if self.y.log { power(v) } else { plain(v) }, |f| f(v));
            write(p, pos2(plot.left() - 5.0, y), Align::Max, &t, mono(), grey);
        }
        for v in xt {
            let x = sx(v).round() + 0.5;
            if self.x.grid {
                p.vline(x, plot.y_range(), Stroke::new(1.0, Color32::from_gray(0x29)));
            }
            let t = self.x.text.as_ref().map_or_else(|| plain(v), |f| f(v));
            write(p, pos2(x, plot.bottom() + 10.0), Align::Center, &t, mono(), grey);
        }
        p.hline(plot.x_range(), plot.bottom() + 0.5, Stroke::new(1.0, Color32::from_gray(0x4a)));
        let w = write(p, pos2(all.left() + 8.0, all.top() + 9.0), Align::Min, self.y.name, text(), MID);
        let g = galley(p, self.x.name, text(), grey);
        if w + g.size().x + 20.0 < all.width() - self.right - 8.0 {
            p.galley(pos2(plot.right() - g.size().x, all.top() + 9.0 - g.size().y / 2.0), g, grey);
        }
        if let Some([lo, hi]) = self.band {
            p.rect_filled(Rect::from_x_y_ranges(sx(lo)..=sx(hi), plot.y_range()), 0.0, Color32::from_white_alpha(14));
        }
    }

    /// Names at the ends move apart when they would lie on top of each other.
    fn ends(&self, p: &egui::Painter, plot: Rect, sx: &dyn Fn(f64) -> f32, sy: &dyn Fn(f64) -> f32) {
        let mut used: Vec<f32> = Vec::new();
        for l in self.lines.iter().filter(|l| !l.end.is_empty()) {
            let Some(q) = l.points.last() else { continue };
            let mut y = sy(q[1]).clamp(plot.top() + 4.0, plot.bottom() - 4.0);
            let free = |v: f32| v > plot.top() - 4.0 && v < plot.bottom() + 2.0 && !used.iter().any(|u| (u - v).abs() < 13.0);
            if !free(y)
                && let Some(v) = (1..40).flat_map(|k| [y + 3.0 * k as f32, y - 3.0 * k as f32]).find(|v| free(*v))
            {
                y = v;
            }
            used.push(y);
            let grey = l.ink.r() == l.ink.g() && l.ink.g() == l.ink.b() && l.ink.r() < 0x9c;
            write(p, pos2(sx(q[0]).min(plot.right()) + 5.0, y), Align::Min, &l.end, text(), if grey { Color32::from_gray(0x9c) } else { l.ink });
        }
    }

    /// The numbers of all lines below the pointer.
    fn numbers(&self, ui: &Ui, all: Rect, plot: Rect, at: Pos2) {
        let v = self.x.lo + (at.x - plot.left()) as f64 / plot.width() as f64 * (self.x.hi - self.x.lo);
        ui.painter().vline(at.x.round() + 0.5, plot.y_range(), Stroke::new(1.0, Color32::from_gray(0x77)));
        let mut out: Vec<String> = Vec::new();
        for l in self.lines.iter().filter(|l| !l.name.is_empty()) {
            if let Some(q) = l.points.iter().min_by(|a, b| (a[0] - v).abs().total_cmp(&(b[0] - v).abs()))
                && (q[0] - v).abs() < (self.x.hi - self.x.lo) / 12.0
            {
                let f = |a: &Axis, v: f64| a.hover.as_ref().map_or_else(|| num(v, 3), |f| f(v));
                out.push(format!("{}  {}, {}", l.name, f(&self.x, q[0]), f(&self.y, q[1])));
            }
        }
        out.extend(self.bars.iter().filter(|b| v >= b.lo && v < b.hi && !b.tip.is_empty()).map(|b| b.tip.clone()));
        let (dx, al) = if at.x > all.center().x { (-9.0, Align::Max) } else { (9.0, Align::Min) };
        for (i, t) in out.iter().take(6).enumerate() {
            boxed(ui, pos2(at.x + dx, plot.top() + 8.0 + 18.0 * i as f32), al, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_of_an_axis_are_round() {
        assert_eq!(ticks(0.0, 1.0, 5).iter().map(|v| plain(*v)).collect::<Vec<_>>(), ["0", "0.2", "0.4", "0.6", "0.8", "1"]);
        assert!(ticks(5.0, 5.0, 4).is_empty());
        assert_eq!(plain(-3.0), "−3");
        assert_eq!(power(1e-6), "1e−6");
    }
}
