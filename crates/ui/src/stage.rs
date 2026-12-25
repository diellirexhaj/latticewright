//! A 3D view: the picture, the camera that is steered with the mouse, and what is drawn on top.

use crate::gpu::{Gpu, Mode, Picture, Register, Scene};
use crate::scene::{Camera, Cut, Lens, Look};
use crate::theme::*;
use crate::widgets::{galley, num, write};
use egui::{Align, Color32, Painter, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use latticewright_engine::part::{Kind, Part};
use latticewright_engine::vec3::*;

pub struct Stage {
    pub pic: Picture,
    pub cam: Camera,
    pub home: Camera,
    /// Width of the room that has to stay visible, as a share of the height.
    pub fit: f64,
    /// How close and how far the camera goes.
    pub near: [f64; 2],
    /// Whether more pictures are coming.
    pub busy: bool,
}

/// What the mouse did in a 3D view.
pub struct Steered {
    pub lens: Lens,
    pub answer: Response,
    pub moved: bool,
}

impl Stage {
    pub fn new(cam: Camera, fit: f64, most: u32) -> Self {
        Self { pic: Picture::new(most), cam, home: cam, fit, near: [cam.dist * 0.13, cam.dist * 3.2], busy: false }
    }

    pub fn put(&mut self, cam: Camera) {
        (self.cam, self.home) = (cam, cam);
        self.near = [cam.dist * 0.13, cam.dist * 3.2];
    }

    /// Turns with the left button, moves with the right or middle one, comes closer with the wheel.
    /// `held`: something else has the mouse.
    pub fn steer(&mut self, ui: &mut Ui, rect: Rect, name: &str, held: bool) -> Steered {
        let answer = ui.interact(rect, ui.scope_id().with(("stage", name)), Sense::click_and_drag());
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name));
        let before = self.cam;
        let lens = self.cam.lens(rect, self.fit);
        if !held && answer.dragged() {
            let d = answer.drag_delta();
            if answer.dragged_by(PointerButton::Primary) {
                self.cam.turn(d.x, d.y);
            } else {
                self.cam.shift(&lens, d.x, d.y);
            }
        }
        if answer.double_clicked() {
            self.cam = self.home;
        }
        if answer.hovered() {
            let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            if wheel != 0.0 || pinch != 1.0 {
                self.cam.dist = (self.cam.dist * (-wheel as f64 * 0.0022).exp() / pinch as f64).clamp(self.near[0], self.near[1]);
            }
        }
        Steered { lens: self.cam.lens(rect, self.fit), answer, moved: before != self.cam }
    }

    /// Goes on with the picture and puts it on the screen.
    pub fn paint(&mut self, ui: &Ui, lens: &Lens, scene: &Scene, gpu: &mut Gpu, host: &mut dyn Register) {
        let k = ui.ctx().pixels_per_point();
        let size = [lens.rect.width() * k, lens.rect.height() * k].map(|v| v.round() as u32);
        self.busy = gpu.draw(&mut self.pic, scene, &lens.eye, size, host);
        if self.busy {
            ui.ctx().request_repaint();
        }
        self.show(ui, lens.rect);
        if self.pic.waiting {
            word(ui.painter(), lens.rect.center(), Align::Center, "the graphics card prepares this shape", MID);
        }
    }

    fn show(&self, ui: &Ui, rect: Rect) {
        match self.pic.id {
            // The card counts from the bottom.
            Some(id) if !self.pic.waiting => {
                ui.painter().image(id, rect, Rect::from_min_max(pos2(0.0, 1.0), pos2(1.0, 0.0)), Color32::WHITE);
            }
            _ => {
                ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(0x28, 0x28, 0x28));
            }
        }
    }
}

const DARK: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);

/// A word on a dark ground.
pub fn word(p: &Painter, at: Pos2, align: Align, t: &str, ink: Color32) -> Rect {
    word_in(p, at, align, t, text(), ink)
}

pub fn word_in(p: &Painter, at: Pos2, align: Align, t: &str, font: egui::FontId, ink: Color32) -> Rect {
    let g = galley(p, t, font, ink);
    let s = g.size();
    let x = match align {
        Align::Min => at.x,
        Align::Center => at.x - s.x / 2.0,
        Align::Max => at.x - s.x,
    };
    let r = Rect::from_min_size(pos2(x, at.y - s.y / 2.0), s).expand2(vec2(5.0, 2.0));
    p.rect_filled(r, 0.0, shade(212));
    p.galley(pos2(x, at.y - s.y / 2.0), g, ink);
    r
}

fn double(p: &Painter, points: &[Pos2], width: f32, ink: Color32) {
    p.add(Shape::line(points.to_vec(), Stroke::new(width + 2.5, DARK)));
    p.add(Shape::line(points.to_vec(), Stroke::new(width, ink)));
}

/// A small cross that tells where x, y and z go.
pub fn axes(p: &Painter, lens: &Lens) {
    let o = lens.rect.left_bottom() + vec2(30.0, -34.0);
    for (i, n) in ["x", "y", "z"].into_iter().enumerate() {
        let e = vec2(lens.eye.x[i] as f32, -lens.eye.y[i] as f32) * 21.0;
        let back = lens.eye.z[i] > 0.02;
        p.line_segment([o, o + e], Stroke::new(1.5, Color32::from_gray(if back { 0x7a } else { 0xe0 })));
        write(p, o + e * 1.42, Align::Center, n, mono(), Color32::from_gray(if back { 0x9a } else { 0xf0 }));
    }
}

/// A length to compare with. `left`: distance from the left border instead of the right one.
pub fn ruler(p: &Painter, lens: &Lens, left: Option<f32>) {
    let k = (lens.scale() / lens.dist) as f32;
    let all = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0f32];
    let l = all.into_iter().rfind(|l| l * k < 118.0).unwrap_or(0.01);
    let w = l * k;
    let x = left.map_or(lens.rect.right() - w - 18.0, |l| lens.rect.left() + l);
    let y = lens.rect.bottom() - 18.0;
    double(p, &[pos2(x, y - 4.0), pos2(x, y), pos2(x + w, y), pos2(x + w, y - 4.0)], 1.5, INK);
    write(p, pos2(x + w / 2.0, y - 11.0), Align::Center, &format!("{} mm", crate::chart::plain(l as f64)), mono(), INK);
}

/// The scale of the colours, with a mark at the value below the pointer.
pub fn legend(p: &Painter, rect: Rect, mode: Mode, scale: [f64; 2], mark: Option<f64>) {
    let (steps, title, unit) = match mode {
        Mode::Stress => (&STRESS, "stress", "MPa"),
        Mode::Walls => (&WALLS, "wall", "mm"),
        _ => return,
    };
    let h = (rect.height() - 170.0).min(190.0);
    if h < 60.0 {
        return;
    }
    let (x, y) = (rect.right() - 26.0, rect.top() + 46.0);
    let more = if mode == Mode::Stress { 58.0 } else { 42.0 };
    p.rect_filled(
        Rect::from_min_size(pos2(rect.right() - 92.0, rect.top() + 12.0), vec2(84.0, h + more)),
        0.0,
        Color32::from_rgba_unmultiplied(24, 24, 24, 209),
    );
    write(p, pos2(x + 10.0, y - 22.0), Align::Max, title, text(), INK);
    write(p, pos2(rect.right() - 84.0, y - 22.0), Align::Min, unit, text(), Color32::from_gray(0x9c));
    for i in 0..h as i32 {
        let t = 1.0 - i as f64 / h as f64;
        p.rect_filled(Rect::from_min_size(pos2(x, y + i as f32), vec2(10.0, 1.5)), 0.0, ramp(steps, t));
    }
    let digits = match (mode, scale[1]) {
        (Mode::Walls, _) => 2,
        (_, m) if m < 1.0 => 2,
        (_, m) if m < 10.0 => 1,
        _ => 0,
    };
    for i in 0..=4 {
        let t = i as f32 / 4.0;
        let v = y + h * (1.0 - t);
        p.hline(x - 4.0..=x, v, Stroke::new(1.0, Color32::from_gray(0x9c)));
        write(p, pos2(x - 7.0, v), Align::Max, &num(scale[0] + (scale[1] - scale[0]) * t as f64, digits), mono(), INK);
    }
    if mode == Mode::Stress {
        write(p, pos2(x + 10.0, y + h + 13.0), Align::Max, "and more", text(), Color32::from_gray(0x9c));
    }
    if let Some(v) = mark {
        let t = ((v - scale[0]) / (scale[1] - scale[0])).clamp(0.0, 1.0) as f32;
        let v = y + h * (1.0 - t);
        p.add(Shape::convex_polygon(vec![pos2(x + 11.0, v), pos2(x + 17.0, v - 4.0), pos2(x + 17.0, v + 4.0)], MINT, Stroke::NONE));
    }
}

fn arrow_head(p: &Painter, tip: Pos2, way: Vec2, long: f32, wide: f32, ink: Color32) {
    let side = vec2(-way.y, way.x) * wide;
    p.add(Shape::convex_polygon(vec![tip, tip - way * long + side, tip - way * long - side], ink, Stroke::NONE));
}

fn arrow(p: &Painter, from: Pos2, to: Pos2) {
    let u = (to - from).normalized();
    for (extra, ink) in [(1.8, DARK), (0.0, Color32::from_gray(0xf4))] {
        p.line_segment([from, to - u * 8.0], Stroke::new(2.5 + extra * 1.7, ink));
        arrow_head(p, to + u * extra, u, 12.0 + 2.0 * extra, 5.0 + extra, ink);
    }
}

/// The frame of the cut plane. Returns the place of its handle, which can be dragged.
pub fn cut_frame(p: &Painter, lens: &Lens, cut: &Cut, part: &Part) -> Option<Pos2> {
    if !cut.on {
        return None;
    }
    let (r, handle) = corners(cut, part);
    let mut points: Vec<Pos2> = r.iter().map(|v| lens.at(*v)).collect();
    points.push(points[0]);
    p.add(Shape::line(points, Stroke::new(1.0, MINT.gamma_multiply(0.55))));
    let h = lens.at(handle);
    let mut on = handle;
    on[cut.axis] += 8.0;
    let e = (lens.at(on) - h).normalized() * 15.0;
    p.line_segment([h - e, h + e], Stroke::new(5.0, DARK));
    p.line_segment([h - e, h + e], Stroke::new(2.0, MINT));
    for s in [1.0, -1.0] {
        let u = e / 15.0 * s;
        arrow_head(p, h + e * s + u * 5.0, u, 5.0, 4.5, MINT);
    }
    p.rect_filled(Rect::from_center_size(h, vec2(10.0, 10.0)), 0.0, DARK);
    p.rect_filled(Rect::from_center_size(h, vec2(7.0, 7.0)), 0.0, MINT);
    let t = format!("cut {} {} mm", ["x", "y", "z"][cut.axis], num(cut.at, 1));
    word(p, h + vec2(16.0, -13.0), Align::Min, &t, INK);
    Some(h)
}

/// The four corners of the cut plane, a little larger than the part, and the one with the handle.
fn corners(cut: &Cut, part: &Part) -> ([V; 4], V) {
    let (a, b, c) = (cut.axis, (cut.axis + 1) % 3, (cut.axis + 2) % 3);
    let m = 0.04 * len(sub(part.hi, part.lo));
    let at = |u: f64, v: f64| {
        let mut q = [0.0; 3];
        (q[a], q[b], q[c]) = (cut.at, u, v);
        q
    };
    // The plate below the part is not cut.
    let low = |i: usize| if i == 2 { part.lo[2] } else { part.lo[i] - m };
    let (b0, b1, c0, c1) = (low(b), part.hi[b] + m, low(c), part.hi[c] + m);
    let r = [at(b0, c0), at(b1, c0), at(b1, c1), at(b0, c1)];
    let handle = match a {
        0 => at(part.hi[1] + m, part.hi[2] + m),
        1 => at(part.hi[2] + m, part.hi[0] + m),
        _ => r[2],
    };
    (r, handle)
}

/// How far the cut moves when its handle is dragged by `d` on the screen.
pub fn cut_drag(lens: &Lens, cut: &Cut, part: &Part, d: Vec2) -> f64 {
    let (_, h) = corners(cut, part);
    let mut on = h;
    on[cut.axis] += 1.0;
    let u = lens.at(on) - lens.at(h);
    (d.dot(u) / (u.length_sq() + 1e-6)) as f64
}

/// Arrows for the forces of a case.
pub fn forces(p: &Painter, lens: &Lens, look: &Look, pushes: &[(u16, V)]) {
    let part = &look.lattice.part;
    let long = 0.19 * len(sub(part.hi, part.lo));
    for (face, force) in pushes {
        let size = len(*force);
        let Some(f) = part.faces.get(*face as usize - 1) else { continue };
        if size == 0.0 {
            continue;
        }
        let way = unit(*force);
        let shift = sub(look.face(*face), f.centre);
        // Where the line of the force leaves the part, seen from outside.
        let far = 2.0 * len(sub(part.hi, part.lo));
        let edge = |way: V| part.hit(add(f.centre, mul(way, far)), mul(way, -1.0), |_| true).map(|h| add(f.centre, mul(way, far - h.0)));
        let into = f.kind == Kind::Plane && dot(f.normal, way) < -0.3 || matches!(f.kind, Kind::Round { .. } | Kind::Curved) && dot(f.normal, way) < -0.3;
        let gap = 0.012 * far;
        let (from, to) = if into {
            let tip = sub(edge(mul(way, -1.0)).unwrap_or(f.centre), mul(way, gap));
            (sub(tip, mul(way, long)), tip)
        } else {
            let start = add(edge(way).unwrap_or(f.centre), mul(way, gap));
            (start, add(start, mul(way, long)))
        };
        let (a, b) = (lens.at(add(from, shift)), lens.at(add(to, shift)));
        if (b - a).length() < 6.0 {
            continue;
        }
        arrow(p, a, b);
        let t = format!("{} N", num(size, if size < 10.0 { 1 } else { 0 }));
        let (at, out) = if into { (a, (a - b).normalized()) } else { (b, (b - a).normalized()) };
        let align = if out.x < -0.5 { Align::Max } else { Align::Min };
        word(p, at + vec2(if align == Align::Max { -12.0 } else { 12.0 }, out.y * 4.0), align, &t, INK);
    }
}

/// A triangle on a line for every held face.
pub fn holds(p: &Painter, lens: &Lens, look: &Look, faces: &[u16]) {
    let mut last = None;
    for f in faces {
        let Some(face) = look.lattice.part.faces.get(*f as usize - 1) else { continue };
        if look.cut.gone(face.centre) > 1.0 {
            continue;
        }
        let q = lens.at(look.face(*f));
        for (ink, w) in [(DARK, 4.0), (Color32::from_gray(0xf4), 1.5)] {
            p.add(Shape::closed_line(vec![q, q + vec2(-7.0, 11.0), q + vec2(7.0, 11.0)], Stroke::new(w, ink)));
            p.line_segment([q + vec2(-9.0, 14.0), q + vec2(9.0, 14.0)], Stroke::new(w, ink));
        }
        last = Some(q);
    }
    if let Some(q) = last.filter(|_| lens.rect.width() > 620.0) {
        word(p, q + vec2(16.0, 9.0), Align::Min, "held", INK);
    }
}

/// Small numbered squares at the thinnest places that lie at the cut.
pub fn spots(p: &Painter, lens: &Lens, look: &Look, places: &[V], chosen: Option<usize>) {
    for (i, at) in places.iter().enumerate() {
        let near = look.cut.on && (-2.5..0.6).contains(&look.cut.gone(*at));
        if !near && chosen != Some(i) {
            continue;
        }
        let q = lens.at(look.moved(*at));
        if !lens.rect.contains(q) {
            continue;
        }
        let ink = if chosen == Some(i) { MINT } else { Color32::from_gray(0xf4) };
        let r = Rect::from_center_size(q, vec2(9.0, 9.0));
        p.rect_stroke(r, 0.0, Stroke::new(4.0, DARK), egui::StrokeKind::Middle);
        p.rect_stroke(r, 0.0, Stroke::new(1.5, ink), egui::StrokeKind::Middle);
        word(p, q + vec2(12.0, -7.0), Align::Min, &(i + 1).to_string(), ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use latticewright_engine::part::Shape;

    #[test]
    fn the_cut_follows_its_handle() {
        let part = Part::example(Shape::Bar).unwrap();
        let lens = Camera::around(&part).lens(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0)), 1.35);
        for axis in 0..3 {
            let cut = Cut { on: true, axis, at: 5.0, flip: false };
            let (_, h) = corners(&cut, &part);
            let mut on = h;
            on[axis] += 3.0;
            let d = cut_drag(&lens, &cut, &part, lens.at(on) - lens.at(h));
            assert!((d - 3.0).abs() < 0.15, "{axis} {d}");
        }
    }
}
