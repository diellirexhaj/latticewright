//! From a result to a picture: which numbers the graphics card gets, where the camera stands, and
//! what lies below the pointer.

use crate::gpu::{Eye, Mode, Scene, Volume};
use crate::shader::{Form, Lay};
use egui::{Pos2, Rect, pos2};
use latticewright_engine::lattice::{Inside, Lattice, Map};
use latticewright_engine::part::{Part, Shape};
use latticewright_engine::study::Fields;
use latticewright_engine::vec3::*;
use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Around and above, in degrees.
    pub az: f64,
    pub el: f64,
    pub dist: f64,
    pub target: V,
    /// Opening angle in degrees.
    pub open: f64,
}

impl Camera {
    pub const fn new(az: f64, el: f64, dist: f64, target: V) -> Self {
        Self { az, el, dist, target, open: 20.0 }
    }

    /// Shows a part of any size from the front.
    pub fn around(part: &Part) -> Self {
        let mid = mul(add(part.lo, part.hi), 0.5);
        match part.shape {
            Shape::Bracket => Self::new(-64.0, 17.0, 292.0, [2.0, 0.0, 35.0]),
            Shape::Wheel => Self::new(-58.0, 42.0, 300.0, [0.0, 0.0, 8.0]),
            Shape::Bar => Self::new(-66.0, 24.0, 330.0, [0.0, 0.0, 8.0]),
            Shape::Mesh => Self::new(-62.0, 24.0, 2.7 * len(sub(part.hi, part.lo)), mid),
        }
    }

    pub fn lens(&self, rect: Rect, fit: f64) -> Lens {
        let (a, e) = (self.az.to_radians(), self.el.to_radians());
        let z = [-e.cos() * a.cos(), -e.cos() * a.sin(), -e.sin()];
        let x = [-a.sin(), a.cos(), 0.0];
        let y = cross(x, z);
        let aspect = rect.width() as f64 / rect.height().max(1.0) as f64;
        let dist = self.dist * (fit / aspect).max(1.0);
        Lens { eye: Eye { at: sub(self.target, mul(z, dist)), x, y, z, tan: (self.open.to_radians() / 2.0).tan() }, rect, dist }
    }

    pub fn turn(&mut self, dx: f32, dy: f32) {
        self.az -= dx as f64 * 0.35;
        self.el = (self.el + dy as f64 * 0.3).clamp(-12.0, 89.0);
    }

    pub fn shift(&mut self, lens: &Lens, dx: f32, dy: f32) {
        let k = lens.dist / lens.scale();
        self.target = add(self.target, add(mul(lens.eye.x, -dx as f64 * k), mul(lens.eye.y, dy as f64 * k)));
    }
}

/// A camera together with the place on the screen that it fills.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    pub eye: Eye,
    pub rect: Rect,
    pub dist: f64,
}

impl Lens {
    /// Points on the screen for one mm at a distance of 1 mm.
    pub fn scale(&self) -> f64 {
        self.rect.height() as f64 / 2.0 / self.eye.tan
    }

    pub fn at(&self, p: V) -> Pos2 {
        let d = sub(p, self.eye.at);
        let k = self.scale() / dot(d, self.eye.z).max(1e-3);
        let c = self.rect.center();
        pos2(c.x + (dot(d, self.eye.x) * k) as f32, c.y - (dot(d, self.eye.y) * k) as f32)
    }

    /// Direction of the look through a point of the screen.
    pub fn way(&self, q: Pos2) -> V {
        let c = self.rect.center();
        let k = 1.0 / self.scale();
        unit(add(self.eye.z, add(mul(self.eye.x, (q.x - c.x) as f64 * k), mul(self.eye.y, (c.y - q.y) as f64 * k))))
    }
}

/// A plane that opens the part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub on: bool,
    pub axis: usize,
    pub at: f64,
    pub flip: bool,
}

impl Cut {
    pub fn for_part(p: &Part) -> Self {
        let mid = mul(add(p.lo, p.hi), 0.5);
        match p.shape {
            Shape::Wheel => Self { on: true, axis: 2, at: 11.0, flip: true },
            Shape::Bracket | Shape::Bar => Self { on: true, axis: 1, at: 0.0, flip: false },
            Shape::Mesh => Self { on: true, axis: 1, at: mid[1], flip: false },
        }
    }

    /// Outward direction and distance of what is left.
    pub fn plane(&self) -> [f64; 4] {
        if !self.on {
            return [0.0, 0.0, 1.0, 1e6];
        }
        // Without the flip everything in front of the plane goes: smaller coordinates.
        let s = if self.flip { 1.0 } else { -1.0 };
        let mut n = [0.0; 4];
        n[self.axis] = s;
        n[3] = s * self.at;
        n
    }

    pub fn gone(&self, p: V) -> f64 {
        let n = self.plane();
        dot([n[0], n[1], n[2]], p) - n[3]
    }
}

/// How a part is shown.
#[derive(Clone)]
pub struct Look {
    pub lattice: Arc<Lattice>,
    pub fields: Option<Arc<Fields>>,
    pub mode: Mode,
    pub scale: [f64; 2],
    /// Walls below this get stripes.
    pub limit: f64,
    pub cut: Cut,
    /// Movement times this.
    pub moved: f64,
    /// The largest `moved` that is coming, so that the plate stays where it is while the part swings.
    pub reach: f64,
    pub chosen: u16,
    pub hover: u16,
    pub up: V,
    pub layer: f64,
    pub floor: bool,
    pub back: Option<[f32; 3]>,
}

impl Look {
    pub fn plain(lattice: Arc<Lattice>) -> Self {
        Self {
            lattice,
            fields: None,
            mode: Mode::Resin,
            scale: [0.0, 1.0],
            limit: 0.0,
            cut: Cut { on: false, axis: 1, at: 0.0, flip: false },
            moved: 0.0,
            reach: 0.0,
            chosen: 0,
            hover: 0,
            up: [0.0, 0.0, 1.0],
            layer: 0.2,
            floor: true,
            back: None,
        }
    }

    /// Where a point of the part at rest is drawn.
    pub fn moved(&self, p: V) -> V {
        match &self.fields {
            Some(f) if self.moved != 0.0 => add(p, mul(f.movement_at(p), self.moved)),
            _ => p,
        }
    }

    /// The point of the part at rest that is drawn at `p`. The same steps as on the card.
    fn at_rest(&self, p: V) -> V {
        let Some(f) = self.fields.as_ref().filter(|_| self.moved != 0.0) else { return p };
        let mut q = p;
        for _ in 0..12 {
            let next = sub(p, mul(f.movement_at(q), self.moved));
            q = add(mul(q, 0.15), mul(next, 0.85));
        }
        q
    }

    /// Where a face is drawn: its middle, carried along by the material around it.
    pub fn face(&self, face: u16) -> V {
        let part = &self.lattice.part;
        let Some(centre) = part.faces.get(face as usize - 1).map(|f| f.centre) else { return [0.0; 3] };
        let Some(f) = self.fields.as_ref().filter(|_| self.moved != 0.0) else { return centre };
        let all: Vec<usize> = (0..part.of.len()).filter(|t| part.of[*t] == face).collect();
        let every = (all.len() / 48).max(1);
        let (mut sum, mut n) = ([0.0; 3], 0.0);
        for t in all.iter().step_by(every) {
            let [a, b, c] = part.mesh.corners(*t);
            sum = add(sum, f.movement_at(mul(add(add(a, b), c), 1.0 / 3.0)));
            n += 1.0;
        }
        add(centre, mul(sum, self.moved / f64::max(n, 1.0)))
    }
}

/// What the pointer points at.
#[derive(Clone, Debug)]
pub struct Hit {
    /// On the part at rest, in mm.
    pub at: V,
    /// Number of the face, or 0 for the inside.
    pub face: u16,
    /// Wall in mm and filled share, if this is a wall of the lattice.
    pub wall: Option<[f64; 2]>,
    pub stress: Option<f64>,
}

/// Follows the look through a point of the screen to the first material.
pub fn probe(look: &Look, lens: &Lens, q: Pos2) -> Option<Hit> {
    let l = &look.lattice;
    let part = &l.part;
    let (from, way) = (lens.eye.at, lens.way(q));
    let motion = look.fields.as_deref().filter(|_| look.moved != 0.0).map(Motion::of);
    let grow = motion.as_ref().map_or(0.0, |m| look.moved * m.most) + 0.5;
    let (mut a, mut b) = (0.0f64, 1e9f64);
    for i in 0..3 {
        let (lo, hi) = ((part.lo[i] - grow - from[i]) / way[i], (part.hi[i] + grow - from[i]) / way[i]);
        a = a.max(lo.min(hi));
        b = b.min(lo.max(hi));
    }
    let slow = 0.85 / (1.0 + motion.as_ref().map_or(0.0, |m| look.moved * m.steep));
    let mut t = a;
    for _ in 0..600 {
        if t > b {
            return None;
        }
        let p = look.at_rest(add(from, mul(way, t)));
        // Inside of the part the lattice is a guide only close to its walls.
        let body = l.quick(p).min(0.11 * l.size.max(1.0) + l.space.at(p)[0].max(0.0));
        let d = body.max(look.cut.gone(p));
        if d < 0.02 {
            return Some(what(look, p));
        }
        t += (d * slow).max(0.02);
    }
    None
}

fn what(look: &Look, p: V) -> Hit {
    let l = &look.lattice;
    let part = &l.part;
    let [d, keep, skin] = l.space.at(p);
    let outside = look.cut.gone(p) < -0.1 && part.distance(p) > -0.12 * l.space.grid.h.max(1.0);
    let face = if outside { part.tree.nearest(p, 3.0).map_or(0, |n| part.of[n.triangle as usize]) } else { 0 };
    let inner = face == 0 && l.inside == Inside::Lattice && d < 0.0 && keep > 0.0 && skin < -l.skin;
    Hit { at: p, face, wall: inner.then(|| [l.wall(p), l.density(p)]), stress: look.fields.as_ref().map(|f| f.stress_at(p)) }
}

/// What drawing has to know about a movement.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    /// Largest movement in mm.
    pub most: f64,
    /// How far something moves down.
    pub down: f64,
    /// Largest change of the movement per mm.
    pub steep: f64,
}

impl Motion {
    pub fn of(f: &Fields) -> Self {
        let g = &f.corners;
        let (mut most, mut down, mut steep) = (0f32, 0f32, 0f32);
        for (e, m) in f.movement.iter().enumerate() {
            most = most.max(m[0] * m[0] + m[1] * m[1] + m[2] * m[2]);
            down = down.max(-m[2]);
            let at = g.place(e);
            for (a, step) in [1, g.n[0], g.n[0] * g.n[1]].into_iter().enumerate() {
                if at[a] + 1 < g.n[a] {
                    let o = f.movement[e + step];
                    let d = (0..3).map(|c| (o[c] - m[c]).powi(2)).sum::<f32>();
                    steep = steep.max(d);
                }
            }
        }
        // The three slopes together are at most as steep as this.
        Self { most: (most as f64).sqrt(), down: down as f64, steep: (3.0 * steep as f64).sqrt() / g.h }
    }

    /// Enlargement at which the part moves by about a fifth of its size, in round steps.
    pub fn largest(&self, part: &Part) -> f64 {
        let want = 0.22 * len(sub(part.hi, part.lo)) / self.most.max(1e-9);
        let p = 10f64.powf(want.log10().floor());
        (p * [1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0].into_iter().rfind(|s| s * p <= want * 1.001).unwrap_or(1.0)).clamp(1.0, 1e6)
    }
}

struct Kept {
    /// Keeps the source alive, so that its address stays taken.
    _source: Arc<dyn Any + Send + Sync>,
    volume: Arc<Volume>,
    used: Instant,
}

type Face = (usize, u16);

/// Pictures of all grids for the card, made once and kept while they are in use.
#[derive(Default)]
pub struct Store {
    kept: HashMap<(usize, u8), Kept>,
    motions: HashMap<usize, (Arc<Fields>, Motion)>,
    faces: HashMap<Face, Option<Arc<Volume>>>,
    ready: Option<(Sender<(Face, Arc<Volume>)>, Receiver<(Face, Arc<Volume>)>)>,
    /// The part of `faces`.
    part: Option<Arc<Part>>,
}

impl Store {
    fn keep<T: Any + Send + Sync>(&mut self, source: &Arc<T>, kind: u8, make: impl FnOnce(&T) -> Arc<Volume>) -> Arc<Volume> {
        let k = self.kept.entry((Arc::as_ptr(source) as usize, kind)).or_insert_with(|| Kept {
            _source: source.clone(),
            volume: make(source),
            used: Instant::now(),
        });
        k.used = Instant::now();
        k.volume.clone()
    }

    /// Forgets what nobody has looked at for a while.
    pub fn sweep(&mut self) {
        self.kept.retain(|_, k| k.used.elapsed() < Duration::from_secs(15));
        self.motions.retain(|_, m| Arc::strong_count(&m.0) > 1);
    }

    pub fn motion(&mut self, f: &Arc<Fields>) -> Motion {
        self.motions.entry(Arc::as_ptr(f) as usize).or_insert_with(|| (f.clone(), Motion::of(f))).1
    }

    /// A face as a body that the card can ask for its distance. Made on the side; until it is ready
    /// the face is not marked.
    fn face(&mut self, part: &Arc<Part>, face: u16, ctx: &egui::Context, wait: bool) -> Option<Arc<Volume>> {
        if face == 0 || face as usize > part.faces.len() {
            return None;
        }
        if self.part.as_ref().is_none_or(|p| !Arc::ptr_eq(p, part)) {
            self.faces.clear();
            self.part = Some(part.clone());
        }
        let key = (Arc::as_ptr(part) as usize, face);
        let (send, get) = self.ready.get_or_insert_with(channel);
        while let Ok((k, v)) = get.try_recv() {
            if let Some(slot) = self.faces.get_mut(&k) {
                *slot = Some(v);
            }
        }
        if wait && self.faces.get(&key).is_none_or(|v| v.is_none()) {
            self.faces.insert(key, Some(halo(part, face)));
        }
        if let Some(v) = self.faces.get(&key) {
            return v.clone();
        }
        self.faces.insert(key, None);
        let (part, send, ctx) = (part.clone(), send.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = send.send((key, halo(&part, face)));
            ctx.request_repaint();
        });
        None
    }

    pub fn scene(&mut self, look: &Look, ctx: &egui::Context, wait: bool) -> Scene {
        let l = &look.lattice;
        let part = &l.part;
        let mut s = Scene {
            form: match part.shape {
                Shape::Bracket => Form::Bracket,
                Shape::Wheel => Form::Wheel,
                Shape::Bar => Form::Bar,
                Shape::Mesh => Form::Mesh,
            },
            cell: (l.inside == Inside::Lattice).then(|| l.cell.number()),
            size: l.size,
            // A solid part is a skin that is thicker than the part.
            skin: if l.inside == Inside::Solid { 1e5 } else { l.skin },
            open: l.space.open,
            cut: look.cut.plane(),
            mode: look.mode,
            scale: look.scale,
            limit: look.limit,
            up: look.up,
            layer: look.layer,
            ..Scene::default()
        };
        if let Some(b) = look.back {
            s.back = b;
        }
        match l.map {
            Map::Box => {}
            Map::Cylinder { centre, axis, count, start } => {
                (s.lay, s.middle, s.axis, s.east, s.count, s.start) = (Lay::Cylinder, centre, axis, beside(axis), count as f64, start);
            }
            Map::Sphere { centre, count, start } => (s.lay, s.middle, s.count, s.start) = (Lay::Sphere, centre, count as f64, start),
        }
        s.space = Some(self.keep(&l.space, 0, |p| Volume::three(p.grid.n, p.grid.h, p.grid.lo, &p.values)));
        let grid = l.grid.clone();
        s.walls = Some(self.keep(&l.walls, 1, |w| Volume::one(grid.n, grid.h, grid.lo, w)));
        if part.shape == Shape::Mesh {
            s.fine = 0.6 * l.space.grid.h;
        }
        let mut grow = 0.3;
        let mut floor = part.lo[2];
        if let Some(f) = &look.fields {
            if look.mode == Mode::Stress {
                s.stress = Some(self.keep(f, 2, |f| Volume::one(f.grid.n, f.grid.h, f.grid.lo, &f.stress)));
            }
            if look.moved != 0.0 || look.reach != 0.0 {
                let m = self.motion(f);
                floor -= look.reach.max(look.moved) * m.down;
                if look.moved != 0.0 {
                    s.movement = Some(self.keep(f, 3, |f| Volume::three(f.corners.n, f.corners.h, f.corners.lo, &f.movement)));
                    s.moved = look.moved;
                    s.step = 0.78 / (1.0 + look.moved * m.steep);
                    grow += look.moved * m.most;
                }
            }
        }
        s.lo = sub(part.lo, [grow; 3]);
        s.hi = add(part.hi, [grow; 3]);
        s.floor = look.floor.then_some(floor);
        s.chosen = self.face(part, look.chosen, ctx, wait);
        s.hover = if look.hover == look.chosen { None } else { self.face(part, look.hover, ctx, wait) };
        s
    }
}

/// For points close to the surface: how far they are from a face, less the way to the surface. That
/// is nothing on the face and grows beyond its border. In steps of the grid.
fn halo(part: &Part, face: u16) -> Arc<Volume> {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let only = part.only(&[face]);
    for t in 0..only.triangles.len() {
        for c in only.corners(t) {
            for a in 0..3 {
                lo[a] = lo[a].min(c[a]);
                hi[a] = hi[a].max(c[a]);
            }
        }
    }
    let tree = latticewright_engine::mesh::Tree::new(&only);
    let longest = (0..3).map(|a| hi[a] - lo[a]).fold(0.0, f64::max);
    let h = (longest / 72.0).max(1e-3);
    lo = sub(lo, [2.0 * h; 3]);
    let n: [usize; 3] = std::array::from_fn(|a| ((hi[a] - lo[a]) / h).ceil() as usize + 3);
    let mut data = vec![9.0f32; n[0] * n[1] * n[2]];
    // From triangle to triangle, because most of the box is far away from the surface.
    let mut near = vec![false; data.len()];
    for t in 0..part.mesh.triangles.len() {
        let c = part.mesh.corners(t);
        let range: [[usize; 2]; 3] = std::array::from_fn(|a| {
            let (x, y) = (c[0][a].min(c[1][a]).min(c[2][a]), c[0][a].max(c[1][a]).max(c[2][a]));
            let f = |v: f64| ((v - lo[a]) / h - 0.5).clamp(0.0, n[a] as f64) as usize;
            [f(x - 1.0 * h), f(y + 2.0 * h).min(n[a])]
        });
        for k in range[2][0]..range[2][1] {
            for j in range[1][0]..range[1][1] {
                for i in range[0][0]..range[0][1] {
                    near[i + n[0] * (j + n[1] * k)] = true;
                }
            }
        }
    }
    for (e, d) in data.iter_mut().enumerate().filter(|(e, _)| near[*e]) {
        let p = std::array::from_fn(|a| lo[a] + h * ([e % n[0], e / n[0] % n[1], e / n[0] / n[1]][a] as f64 + 0.5));
        let to = tree.nearest(p, 6.0 * h).map_or(9.0 * h, |q| len(sub(q.point, p)));
        let any = part.tree.nearest(p, 6.0 * h).map_or(0.0, |q| len(sub(q.point, p)));
        *d = ((to - any) / h).min(9.0) as f32;
    }
    Volume::one(n, h, lo, &data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use latticewright_engine::session::Session;

    fn bracket() -> (Arc<Lattice>, Lens) {
        let s = Session::new().unwrap().state();
        let lens = Camera::around(&s.part).lens(Rect::from_min_size(pos2(100.0, 50.0), egui::vec2(900.0, 600.0)), 1.35);
        (s.lattice, lens)
    }

    #[test]
    fn the_look_goes_through_the_point_it_came_from() {
        let lens = Camera::new(-64.0, 17.0, 292.0, [2.0, 0.0, 35.0]).lens(Rect::from_min_size(pos2(10.0, 20.0), egui::vec2(800.0, 500.0)), 1.0);
        for p in [[0.0, 0.0, 0.0], [30.0, -20.0, 60.0], [2.0, 0.0, 35.0]] {
            let way = lens.way(lens.at(p));
            let to = unit(sub(p, lens.eye.at));
            assert!(len(sub(way, to)) < 1e-5, "{way:?} {to:?}");
        }
        assert!((lens.at([2.0, 0.0, 35.0]) - lens.rect.center()).length() < 1e-3);
    }

    #[test]
    fn the_pointer_finds_faces_and_walls() {
        let (l, lens) = bracket();
        let mut look = Look::plain(l);
        // The front of the foot.
        let hit = probe(&look, &lens, lens.at([20.0, -22.0, 5.0])).unwrap();
        assert!(hit.face == 9 && hit.wall.is_none(), "{hit:?}");
        assert!(probe(&look, &lens, pos2(110.0, 60.0)).is_none());
        look.cut = Cut { on: true, axis: 1, at: 0.0, flip: false };
        // On the cut through the arm there are walls and holes.
        let mut walls = 0;
        for i in 0..20 {
            let p = [2.0, 0.0, 16.0 + i as f64];
            if let Some(h) = probe(&look, &lens, lens.at(p))
                && let Some([w, d]) = h.wall
            {
                assert!((w - 0.8).abs() < 0.01 && d > 0.2 && d < 0.4 && h.at[1] > -0.1, "{h:?}");
                walls += 1;
            }
        }
        assert!(walls > 12, "{walls}");
    }

    #[test]
    fn a_face_is_marked_up_to_its_border() {
        let part = Part::example(Shape::Bar).unwrap();
        let v = halo(&part, 1);
        assert!(v.n.iter().all(|n| *n > 3));
    }
}
