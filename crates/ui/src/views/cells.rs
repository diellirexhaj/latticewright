//! The cell lab: two cells next to each other, how stiff they are in every direction, and which
//! wall gives a wanted stiffness.

use crate::bars::narrow;
use crate::chart::{Axis, chart, dot, line, mark, ticks};
use crate::desk::Desk;
use crate::gpu::{Eye, Mode, Register, Scene};
use crate::scene::Camera;
use crate::shader::Form;
use crate::stage::{Stage, axes, ruler};
use crate::theme::*;
use crate::views::one_line;
use crate::views::work::{pull, pull_line};
use crate::widgets::*;
use egui::{Align, Color32, ColorImage, Context, Pos2, Rect, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};
use latticewright_engine::cells::{CELLS, find};
use latticewright_engine::checks::{bulk, upper_bound};
use latticewright_engine::element::Law;
use latticewright_engine::homog::inverse;
use latticewright_engine::session::{self, short, zener};
use latticewright_engine::tables::{Table, law};
use latticewright_engine::vec3::V;
use std::cell::RefCell;
use std::time::{Duration, Instant};

/// Cubes per edge for the calculation on the side: a second or two.
const CUBES: usize = 32;
const COLOURS: [Color32; 2] = [RESIN_LINE, GREEN_LINE];

pub struct Lab {
    pub cells: [usize; 2],
    pub density: f64,
    pub size: f64,
    /// A, its stiffness as a body, B and its body.
    pub stages: [Stage; 4],
    /// Calculate when nothing has changed for a moment.
    due: RefCell<Option<Instant>>,
    /// What was asked for already. A cell that cannot be calculated is not asked for again.
    asked: RefCell<Vec<(usize, i64)>>,
}

fn steps(density: f64) -> i64 {
    (density * 1000.0).round() as i64
}

impl Lab {
    pub fn new() -> Self {
        let block = || Stage::new(Camera { open: 16.0, ..Camera::new(-58.0, 26.0, 15.4 * 8.0, [0.0, 0.0, 0.92 * 8.0]) }, 0.74, 200);
        let body = || Stage::new(Camera { open: 16.0, ..Camera::new(-58.0, 22.0, 118.0, [0.0, 0.0, 9.0]) }, 0.62, 200);
        Self { cells: [0, 2], density: 0.22, size: 8.0, stages: [block(), body(), block(), body()], due: RefCell::new(None), asked: RefCell::new(Vec::new()) }
    }

    /// `lab gyroid diamond density 22 cell 8`
    pub fn set(&mut self, words: &[&str]) -> Result<(), String> {
        let (mut next, mut i) = (0, 0);
        while i < words.len() {
            let number = words.get(i + 1).and_then(|w| w.trim_end_matches('%').parse::<f64>().ok());
            match words[i].to_lowercase().as_str() {
                "density" => {
                    self.density = number.filter(|v| (8.0..=60.0).contains(v)).ok_or("the density is between 8 and 60 %")? / 100.0;
                    i += 1;
                }
                "cell" => {
                    self.size = number.filter(|v| (2.0..=30.0).contains(v)).ok_or("the cell measures 2 to 30 mm")?;
                    i += 1;
                }
                w => {
                    let c = find(w).ok_or_else(|| format!("there is no cell called {w}"))?;
                    if next > 1 {
                        return Err("two cells fit next to each other".into());
                    }
                    self.cells[next] = c.number();
                    next += 1;
                }
            }
            i += 1;
        }
        Ok(())
    }

    /// The highest density that this cell can have, or the wanted one.
    fn share(&self, i: usize) -> f64 {
        self.density.min(CELLS[self.cells[i]].densest() - 0.02)
    }

    /// The next calculation, if one is missing.
    pub fn wish(&self, labs: &[session::Lab]) -> Option<String> {
        for i in 0..2 {
            let d = self.share(i);
            let key = (self.cells[i], steps(d));
            if self.found(labs, i).is_some() || self.asked.borrow().contains(&key) {
                continue;
            }
            let mut due = self.due.borrow_mut();
            let t = *due.get_or_insert_with(|| Instant::now() + Duration::from_millis(300));
            if t > Instant::now() {
                return None;
            }
            *due = None;
            // Forgotten when something else was looked at in between.
            let mut asked = self.asked.borrow_mut();
            asked.push(key);
            if asked.len() > 2 {
                asked.remove(0);
            }
            return Some(format!("cell {} density {} voxels {CUBES}", CELLS[key.0].id, short(100.0 * d)));
        }
        None
    }

    fn found<'a>(&self, labs: &'a [session::Lab], i: usize) -> Option<&'a session::Lab> {
        labs.iter().find(|l| l.cell == self.cells[i] && steps(l.wanted) == steps(self.share(i)))
    }

    /// Whether a calculation is about to start.
    pub fn waits(&self) -> bool {
        self.due.borrow().is_some()
    }

    fn touched(&self) {
        *self.due.borrow_mut() = Some(Instant::now() + Duration::from_millis(300));
    }
}

impl Default for Lab {
    fn default() -> Self {
        Self::new()
    }
}

/// Stiffness when pulled along a direction.
pub fn along(s: &Law, n: V) -> f64 {
    let m = [n[0] * n[0], n[1] * n[1], n[2] * n[2], n[1] * n[2], n[2] * n[0], n[0] * n[1]];
    1.0 / (0..6).map(|i| (0..6).map(|j| m[i] * s[i][j] * m[j]).sum::<f64>()).sum::<f64>()
}

const R2: f64 = std::f64::consts::FRAC_1_SQRT_2;
const R3: f64 = 0.577_350_269_189_625_8;

/// Weakest and stiffest direction. For these cells they lie along edges, faces or corners.
fn ends(s: &Law) -> [f64; 2] {
    let all = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [R2, R2, 0.0], [R2, 0.0, R2], [R3, R3, R3]].map(|n| along(s, n));
    [all.iter().copied().fold(f64::MAX, f64::min), all.iter().copied().fold(0.0, f64::max)]
}

/// The filled share that gives a stiffness, if there is one.
fn share_for(cell: usize, e: f64) -> Option<f64> {
    let t = Table::of(&CELLS[cell]);
    let (mut a, mut b) = (t.density[0], *t.density.last()?);
    if pull(cell, a) > e || pull(cell, b) < e {
        return None;
    }
    for _ in 0..40 {
        let m = 0.5 * (a + b);
        if pull(cell, m) < e { a = m } else { b = m }
    }
    Some(a)
}

/// Everything about one of the two cells at its density.
struct Side {
    cell: usize,
    share: f64,
    /// Wall in mm.
    wall: f64,
    c: [f64; 6],
    s: Law,
    ends: [f64; 2],
}

impl Desk {
    pub(crate) fn cells_view(&mut self, ui: &mut Ui, room: Rect, host: &mut dyn Register) {
        let small = narrow(ui);
        let (l, r) = if small { (300.0, 268.0) } else { (372.0, 316.0) };
        let e = self.state.as_ref().map_or(1500.0, |s| s.plan.material.e);
        let least = one_line(self.state.as_ref().map_or(0.4, |s| s.plan.nozzle));
        let side = |i: usize| {
            let (cell, share) = (self.lab.cells[i], self.lab.share(i));
            let c = Table::of(&CELLS[cell]).at(share);
            let s = inverse(&law(&c));
            Side { cell, share, wall: CELLS[cell].wall(share) * self.lab.size, c, s, ends: ends(&s) }
        };
        let two = [side(0), side(1)];
        let left = Rect::from_min_size(room.min, vec2(l, room.height()));
        dock(ui, left, "lab list", |ui| self.lab_list(ui, least));
        let right = Rect::from_min_max(pos2(room.right() - r, room.top()), room.max);
        dock(ui, right, "lab numbers", |ui| self.lab_numbers(ui, &two, e, least));
        let middle = Rect::from_min_max(pos2(left.right() + 1.0, room.top()), pos2(right.left() - 1.0, room.bottom()));
        let h = (middle.height() - 1.0) / 2.0;
        let w = (middle.width() - 3.0) / 4.0;
        for i in 0..4 {
            let r = Rect::from_min_size(pos2(middle.left() + i as f32 * (w + 1.0), middle.top()), vec2(w, h));
            self.lab_picture(ui, r, i, &two, host);
        }
        let low = Rect::from_min_max(pos2(middle.left(), middle.top() + h + 1.0), middle.max);
        let w = (low.width() - 2.0) / 4.0;
        let part = |x: f32, n: f32| Rect::from_min_size(pos2(low.left() + x * w + if x > 0.0 { x - 1.0 } else { 0.0 }, low.top()), vec2(n * w, low.height()));
        dock(ui, part(0.0, 2.0), "lab stiffness", |ui| {
            head(ui, "Stiffness over density", if small { "" } else { "ringed: calculated now" });
            self.lab_chart(ui, &two);
        });
        dock(ui, part(2.0, 1.0), "lab direction", |ui| {
            head(ui, "Direction", "");
            let tall = ui.available_height() > 250.0;
            let h = ui.available_height() - if tall { 86.0 } else { 0.0 };
            polar(ui, h, &two);
            if tall {
                let ways = [("edge", [1.0, 0.0, 0.0]), ("face", [R2, 0.0, R2]), ("corner", [R3, R3, R3])];
                table(
                    ui,
                    "ways",
                    &[words("E ‰ to", 0.0), col("A", 0.0), col("B", 0.0)],
                    3,
                    Way::default(),
                    |_| Tone::Plain,
                    |i, c| match c {
                        0 => Entry::mid(ways[i].0),
                        c => Entry::new(num(1000.0 * along(&two[c - 1].s, ways[i].1), 0)),
                    },
                );
            }
        });
        dock(ui, part(3.0, 1.0), "lab evenness", |ui| {
            head(ui, "Evenness", "");
            self.evenness(ui, &two);
        });
    }

    fn lab_list(&mut self, ui: &mut Ui, least: f64) {
        let small = narrow(ui);
        head(ui, "Cells", "click: A, shift click: B");
        gap(ui, 4.0);
        let row = |ui: &mut Ui, name: &str, v: &mut f64, lo: f64, hi: f64, step: f64, t: &dyn Fn(f64) -> String| {
            let r = field(ui, name, if small { 86.0 } else { 104.0 });
            let moved = slider(ui, Rect::from_min_max(pos2(r.left(), r.center().y - 8.5), pos2(r.right() - 58.0, r.center().y + 8.5)), name, v, lo, hi, step);
            write(ui.painter(), pos2(r.right(), r.center().y), Align::Max, &t(*v), mono(), INK);
            moved
        };
        let mut percent = 100.0 * self.lab.density;
        if row(ui, "Density", &mut percent, 8.0, 60.0, 1.0, &|v| format!("{} %", num(v, 0))) {
            self.lab.density = percent.round() / 100.0;
            self.lab.touched();
        }
        let mut size = self.lab.size;
        if row(ui, "Cell size", &mut size, 4.0, 20.0, 0.5, &|v| format!("{} mm", num(v, 1))) {
            // The camera keeps its distance in cells.
            let k = size / self.lab.size;
            for i in [0, 2] {
                let s = &mut self.lab.stages[i];
                for c in [&mut s.cam, &mut s.home] {
                    c.dist *= k;
                    c.target = c.target.map(|v| v * k);
                }
                s.near = s.near.map(|v| v * k);
            }
            self.lab.size = size;
        }
        gap(ui, 4.0);
        let d = self.lab.density;
        let numbers: Vec<([f64; 6], f64, f64)> = CELLS
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let d = d.min(c.densest() - 0.02);
                (Table::of(c).at(d), pull(i, d), c.wall(d) * self.lab.size)
            })
            .collect();
        let w: [f32; 4] = if small { [44.0, 38.0, 38.0, 42.0] } else { [56.0, 54.0, 54.0, 54.0] };
        let cols = [words("", 28.0), words("Cell", 0.0), col("mm", w[0]), col("E ‰", w[1]), col("G ‰", w[2]), col("Zener", w[3])];
        let chart_height = if small { 0.0 } else { (ui.available_height() - 20.0 * ROW - 80.0).clamp(110.0, 260.0) };
        let list =
            Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ui.available_height() - 34.0 - if small { 0.0 } else { chart_height + 22.0 }));
        let [a, b] = self.lab.cells;
        let icons = &self.icons;
        let hits = dock(ui, list, "lab cells", |ui| {
            table(
                ui,
                "lab cells",
                &cols,
                CELLS.len(),
                Way { scroll: true, sorted: None, pick: true },
                |i| {
                    if i == a {
                        Tone::Chosen
                    } else if i == b {
                        Tone::Raised
                    } else {
                        Tone::Plain
                    }
                },
                |i, c| {
                    let (k, e, wall) = &numbers[i];
                    match c {
                        0 => icons.get(i).map_or(Entry::default(), |t| Entry::picture(t.id())),
                        1 => {
                            let kind = if small || CELLS[i].is_sheet() || CELLS[i].name.len() > 12 { "" } else { "struts" };
                            let mark = if i == a {
                                " A"
                            } else if i == b {
                                " B"
                            } else {
                                ""
                            };
                            Entry::new(CELLS[i].name).more(format!("{kind}{mark}"))
                        }
                        2 => Entry::new(num(*wall, 2)).more(if *wall < least { "!" } else { "" }),
                        3 => Entry::new(num(1000.0 * e, 0)),
                        4 => Entry::new(num(1000.0 * k[4], 0)),
                        _ => Entry::new(num(zener(k), 2)),
                    }
                },
            )
        });
        ui.advance_cursor_after_rect(list);
        if let Some(i) = hits.row {
            let other = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            self.lab.cells[usize::from(other)] = i;
            self.lab.touched();
        }
        if !small {
            head(ui, "Pull against shear", "light: sheets, grey: struts");
            let top = |f: &dyn Fn(usize) -> f64| (0..CELLS.len()).map(f).fold(0.0, f64::max);
            let (mx, my) = (1100.0 * top(&|i| numbers[i].1), 1180.0 * top(&|i| numbers[i].0[4]));
            let mut c = chart(Axis::new(0.0, mx, "E ‰, pull").hover(|v| num(v, 0)), Axis::new(0.0, my, "G ‰, shear"));
            c.right = 14.0;
            let end = mx.min(2.6 * my);
            c.lines.push(line(vec![[0.0, 0.0], [end, end / 2.6]], Color32::from_gray(0x5e)).dashed().name("even in all directions"));
            for (i, (k, e, _)) in numbers.iter().enumerate() {
                let ink = if i == a {
                    COLOURS[0]
                } else if i == b {
                    COLOURS[1]
                } else if CELLS[i].is_sheet() {
                    Color32::from_rgb(0xb9, 0xb3, 0xa7)
                } else {
                    Color32::from_gray(0x7d)
                };
                let d = dot(1000.0 * e, 1000.0 * k[4], ink).tip(format!("{}, E {}, G {} ‰", CELLS[i].name, num(1000.0 * e, 0), num(1000.0 * k[4], 0)));
                c.dots.push(if i == a {
                    d.ring(MINT).label("A", 7.0, 0.0).bright()
                } else if i == b {
                    d.ring(MINT).label("B", 7.0, 0.0).bright()
                } else {
                    d
                });
            }
            if let Some(i) = c.show(ui, chart_height) {
                self.lab.cells[0] = i;
                self.lab.touched();
            }
        }
        let (r, _) = strip(ui, 30.0, Sense::hover());
        ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, LINE));
        let x = r.left() + 9.0 + write(ui.painter(), pos2(r.left() + 9.0, r.center().y), Align::Min, "!", mono(), WARN) + 6.0;
        let t = format!("under one line of the nozzle, {} mm{}", num(least, 2), if small { "" } else { ". ‰ of the solid" });
        write(ui.painter(), pos2(x, r.center().y), Align::Min, &fitted(ui.painter(), &t, text(), r.right() - x - 6.0), text(), MID);
    }

    fn lab_picture(&mut self, ui: &mut Ui, rect: Rect, i: usize, two: &[Side; 2], host: &mut dyn Register) {
        let s = &two[i / 2];
        let small = narrow(ui);
        dock(ui, rect, ["cell A", "body A", "cell B", "body B"][i], |ui| {
            let body = i % 2 == 1;
            let h = if body {
                head(ui, "stiffness", &format!("{} to {} ‰", num(1000.0 * s.ends[0], 0), num(1000.0 * s.ends[1], 0)))
            } else {
                let h = head(ui, "", &if small { String::new() } else { format!("wall {} mm", num(s.wall, 2)) });
                let x = h.left() + 9.0;
                let w = write(ui.painter(), pos2(x, h.center().y), Align::Min, ["A", "B"][i / 2], medium(), INK);
                write(ui.painter(), pos2(x + w + 8.0, h.center().y), Align::Min, CELLS[s.cell].name, medium(), INK);
                h
            };
            let place = Rect::from_min_max(pos2(rect.left(), h.bottom()), rect.max);
            let scene = if body { body_scene(two, i / 2) } else { block_scene(s.cell, self.lab.size, s.wall) };
            let Ok(gpu) = &mut self.gpu else {
                ui.painter().rect_filled(place, 0.0, Color32::from_gray(0x28));
                return;
            };
            let stage = &mut self.lab.stages[i];
            let steered = stage.steer(ui, place, ["cell A", "stiffness of A", "cell B", "stiffness of B"][i], false);
            stage.paint(ui, &steered.lens, &scene, gpu, host);
            let cam = stage.cam;
            if steered.moved {
                self.lab.stages[(i + 2) % 4].cam = cam;
            }
            let p = &ui.painter().with_clip_rect(place);
            axes(p, &steered.lens);
            if !body {
                ruler(p, &steered.lens, None);
            }
        });
    }

    fn lab_chart(&mut self, ui: &mut Ui, two: &[Side; 2]) {
        let h = ui.available_height();
        let within = |l: Vec<[f64; 2]>| l.into_iter().filter(|p| p[0] <= 0.6 && p[1] <= 0.42).collect::<Vec<_>>();
        let mut c = chart(
            Axis::new(0.0, 0.6, "density %").text(|v| num(100.0 * v, 0)).hover(|v| format!("{} %", num(100.0 * v, 0))),
            Axis::new(0.0, 0.42, "E, share of the solid").at(&[0.0, 0.1, 0.2, 0.3, 0.4]).text(|v| num(v, 1)).hover(|v| num(v, 3)),
        );
        c.right = if narrow(ui) { 84.0 } else { 112.0 };
        let bound = (1..=31).map(|i| 0.02 * i as f64).map(|d| [d, upper_bound(d)[1]]).collect();
        c.lines.push(line(within(bound), Color32::from_gray(0x5e)).dashed().name("upper bound").end("upper bound"));
        for i in [1, 0] {
            let name = CELLS[two[i].cell].name;
            c.lines.push(
                line(within(pull_line(two[i].cell)), COLOURS[i]).wide(if i == 0 { 2.0 } else { 1.75 }).name(name).end(format!("{} {name}", ["A", "B"][i])),
            );
        }
        c.upright.push(mark(self.lab.density, Color32::from_gray(0x6a)));
        let labs = self.state.as_ref().map(|s| s.labs.clone()).unwrap_or_default();
        for i in 0..2 {
            if let Some(l) = self.lab.found(&labs, i) {
                c.dots.push(dot(l.result.density, l.result.pull()[0], COLOURS[i]).ring(MINT));
            }
        }
        c.show(ui, h);
    }

    fn evenness(&mut self, ui: &mut Ui, two: &[Side; 2]) {
        let h = ui.available_height();
        let curve = |i: usize| {
            let t = Table::of(&CELLS[two[i].cell]);
            let end = t.density.last().copied().unwrap_or(0.6).min(0.6);
            (0..=52).map(|i| 0.08 + (end - 0.08) * i as f64 / 52.0).map(|d| [d, zener(&t.at(d))]).collect::<Vec<_>>()
        };
        let curves = [curve(0), curve(1)];
        let top = (1.1 * curves.iter().flatten().map(|p| p[1]).fold(1.0, f64::max)).clamp(1.5, 6.0);
        let mut c = chart(
            Axis::new(0.0, 0.6, "density %").text(|v| num(100.0 * v, 0)).hover(|v| format!("{} %", num(100.0 * v, 0))),
            Axis::new(0.0, top, "Zener, 1 = even").hover(|v| num(v, 2)),
        );
        c.right = 16.0;
        c.level.push(mark(1.0, Color32::from_gray(0x8d)));
        let [a, b] = curves;
        c.lines.push(line(b, COLOURS[1]).wide(1.75).name("B"));
        c.lines.push(line(a, COLOURS[0]).wide(2.0).name("A"));
        c.upright.push(mark(self.lab.density, Color32::from_gray(0x6a)));
        c.show(ui, h);
    }

    fn lab_numbers(&mut self, ui: &mut Ui, two: &[Side; 2], e: f64, least: f64) {
        let small = narrow(ui);
        let h = head(ui, "A and B", "");
        if head_button(ui, h, "Use A in the part") {
            self.run(&format!("lattice {} cell {}", CELLS[two[0].cell].id, short(self.lab.size)));
        }
        let mpa = |v: f64| num(v * e, 0);
        let bound = |s: &Side| 100.0 * bulk(&s.c) / upper_bound(s.share)[0];
        let rows: Vec<(&str, &str, [String; 2])> = [
            ("Density", "%", two.each_ref().map(|s| num(100.0 * s.share, 0))),
            ("Wall or strut", "mm", two.each_ref().map(|s| num(s.wall, 2))),
            ("E along an edge", "MPa", two.each_ref().map(|s| mpa(1.0 / s.s[0][0]))),
            ("E, weakest direction", "MPa", two.each_ref().map(|s| mpa(s.ends[0]))),
            ("E, stiffest direction", "MPa", two.each_ref().map(|s| mpa(s.ends[1]))),
            ("G", "MPa", two.each_ref().map(|s| mpa(s.c[4]))),
            ("Poisson", "", two.each_ref().map(|s| num(-s.s[0][1] / s.s[0][0], 2))),
            ("Zener", "", two.each_ref().map(|s| num(zener(&s.c), 2))),
            ("Bulk, of its bound", "%", two.each_ref().map(|s| num(bound(s), 0))),
            ("Stiffness per weight", "", two.each_ref().map(|s| num(1.0 / s.s[0][0] / s.share, 3))),
        ]
        .into();
        let w = if small { 54.0 } else { 78.0 };
        ScrollArea::vertical().id_salt("lab numbers").auto_shrink([false, false]).show(ui, |ui| {
            table(
                ui,
                "a and b",
                &[words("", 0.0), col("A", w), col("B", w)],
                rows.len(),
                Way::default(),
                |_| Tone::Plain,
                |i, c| match c {
                    0 => Entry::mid(rows[i].0).more(rows[i].1),
                    c => Entry::new(rows[i].2[c - 1].clone()),
                },
            );
            head(ui, "Stiffness matrix of A", "MPa");
            let m = law(&two[0].c);
            let names = [col("xx", 0.0), col("yy", 0.0), col("zz", 0.0), col("yz", 0.0), col("zx", 0.0), col("xy", 0.0)];
            table(ui, "matrix", &names, 6, Way::default(), |_| Tone::Plain, |i, j| if m[i][j] == 0.0 { Entry::low("0") } else { Entry::new(mpa(m[i][j])) });
            head(ui, "Calculated now", if small { "" } else { "six pulls and shears each" });
            self.lab_solver(ui, two);
            head(ui, "Density and wall for a stiffness", "");
            let wanted = [25.0, 50.0, 100.0, 150.0, 200.0, 300.0, 400.0];
            let found = wanted.map(|v| [0, 1].map(|i| share_for(two[i].cell, v / e)));
            let cols = [words("E wanted", 0.0), col("A %", 46.0), col("A mm", 58.0), col("B %", 46.0), col("B mm", 58.0)];
            table(
                ui,
                "wanted",
                &cols,
                wanted.len(),
                Way::default(),
                |_| Tone::Plain,
                |r, c| {
                    if c == 0 {
                        return Entry::new(num(wanted[r], 0)).more("MPa");
                    }
                    let i = (c - 1) / 2;
                    match found[r][i] {
                        None => Entry::low("–"),
                        Some(d) if c % 2 == 1 => Entry::new(num(100.0 * d, 0)),
                        Some(d) => {
                            let w = CELLS[two[i].cell].wall(d) * self.lab.size;
                            Entry::new(num(w, 2)).more(if w < least { "!" } else { "" })
                        }
                    }
                },
            );
        });
    }

    /// Both cells calculated on this computer, next to the stored numbers.
    fn lab_solver(&mut self, ui: &mut Ui, two: &[Side; 2]) {
        let labs = self.state.as_ref().map(|s| s.labs.clone()).unwrap_or_default();
        let found = [0, 1].map(|i| self.lab.found(&labs, i));
        let last = found.iter().flatten().map(|l| l.result.trace.len()).max().unwrap_or(20).max(12) as f64;
        let mut c = chart(
            Axis::new(0.0, 1.03 * last, "steps").hover(|v| num(v, 0)),
            Axis::new(1e-7, 1.0, "force not yet balanced").log().at(&[1e-6, 1e-4, 1e-2, 1.0]).hover(|v| format!("{v:.1e}")),
        );
        for i in [1, 0] {
            if let Some(l) = found[i] {
                c.lines.push(line(l.result.trace.iter().enumerate().map(|(i, v)| [(i + 1) as f64, *v]).collect(), COLOURS[i]).name(["A pull", "B pull"][i]));
            }
        }
        c.show(ui, if narrow(ui) { 90.0 } else { 118.0 });
        for i in 0..2 {
            let name = ["A", "B"][i];
            match found[i] {
                Some(l) => pair(ui, &format!("{name} now, {} cubes", l.cubes), &format!("{} ‰", num(1000.0 * l.result.pull()[0], 1)), &time(l.seconds)),
                None => pair_in(ui, &format!("{name} now, {CUBES} cubes"), "running", "", LOW),
            }
            let d = found[i].map_or(two[i].share, |l| l.result.density);
            pair(ui, &format!("{name} stored, 48 cubes"), &format!("{} ‰", num(1000.0 * pull(two[i].cell, d), 1)), "");
        }
        gap(ui, 6.0);
    }
}

/// Stiffness over the direction, in the plane of x and z.
fn polar(ui: &mut Ui, height: f32, two: &[Side; 2]) {
    let (r, a) = strip(ui, height, Sense::hover());
    let p = &ui.painter().with_clip_rect(r);
    write(p, pos2(r.left() + 8.0, r.top() + 9.0), Align::Min, "E by direction, plane x z", text(), MID);
    let o = pos2(r.center().x, r.center().y + 9.0);
    let radius = (r.width() / 2.0 - 22.0).min(r.height() / 2.0 - 24.0);
    if radius < 20.0 {
        return;
    }
    let most = two.iter().map(|s| s.ends[1]).fold(1e-9, f64::max);
    let grey = |v: u8| Color32::from_gray(v);
    let rings: Vec<f64> = ticks(0.0, most, 3).into_iter().filter(|v| *v > 0.0 && *v <= most * 1.001).collect();
    for v in &rings {
        p.circle_stroke(o, radius * (v / most) as f32, Stroke::new(1.0, grey(0x33)));
    }
    p.hline(o.x - radius - 8.0..=o.x + radius + 8.0, o.y, Stroke::new(1.0, grey(0x3c)));
    p.vline(o.x, o.y - radius - 4.0..=o.y + radius + 4.0, Stroke::new(1.0, grey(0x3c)));
    write(p, pos2(o.x + radius + 11.0, o.y), Align::Min, "x", mono(), MID);
    write(p, pos2(o.x, o.y - radius - 11.0), Align::Center, "z", mono(), MID);
    let at = |s: &Side, t: f64| -> Pos2 {
        let k = radius * (along(&s.s, [t.cos(), 0.0, t.sin()]) / most) as f32;
        pos2(o.x + k * t.cos() as f32, o.y - k * t.sin() as f32)
    };
    for i in [1, 0] {
        let points = (0..=120).map(|k| at(&two[i], k as f64 / 120.0 * std::f64::consts::TAU)).collect();
        p.line(points, Stroke::new(if i == 0 { 2.0 } else { 1.75 }, COLOURS[i]));
    }
    for v in &rings {
        write(p, pos2(o.x + 3.0, o.y - radius * (v / most) as f32 - 6.0), Align::Min, &format!("{} ‰", num(1000.0 * v, 0)), mono(), LOW);
    }
    if let Some(q) = a.hover_pos().filter(|q| (*q - o).length() < radius + 12.0 && (*q - o).length() > 6.0) {
        let t = ((o.y - q.y) as f64).atan2((q.x - o.x) as f64);
        let n = [t.cos(), 0.0, t.sin()];
        p.line_segment([o, pos2(o.x + radius * t.cos() as f32, o.y - radius * t.sin() as f32)], Stroke::new(1.0, grey(0x6a)));
        let words = format!("{}°  A {}  B {} ‰", num(t.to_degrees(), 0), num(1000.0 * along(&two[0].s, n), 0), num(1000.0 * along(&two[1].s, n), 0));
        write(p, pos2(r.right() - 8.0, r.bottom() - 9.0), Align::Max, &words, mono(), INK);
    }
}

/// Two by two by two cells on a plate.
pub fn block_scene(cell: usize, size: f64, wall: f64) -> Scene {
    Scene {
        form: Form::Block,
        cell: Some(cell),
        size,
        wall,
        block: 2.0 * size,
        lo: [-size - 0.1, -size - 0.1, -0.1],
        hi: [size + 0.1, size + 0.1, 2.0 * size + 0.1],
        floor: Some(0.0),
        ..Scene::default()
    }
}

/// How stiff a cell is in every direction: the further out, the stiffer. Both on the same scale.
fn body_scene(two: &[Side; 2], i: usize) -> Scene {
    let s = &two[i].s;
    let most = two.iter().map(|s| s.ends[1]).fold(1e-9, f64::max);
    let r = 10.0;
    Scene {
        form: Form::Body,
        cell: None,
        block: r,
        stiffness: [s[0][0], s[2][2], 2.0 * s[0][1] + s[5][5], 2.0 * s[0][2] + s[3][3]].map(|v| v * most),
        mode: Mode::Body,
        lo: [-r - 0.2, -r - 0.2, -0.2],
        hi: [r + 0.2, r + 0.2, 2.0 * r + 0.2],
        floor: Some(0.0),
        ..Scene::default()
    }
}

/// Small pictures of all cells for lists: a cut through the sheets, a shadow of the struts.
pub fn icons(ctx: &Context) -> Vec<TextureHandle> {
    const N: usize = 34;
    CELLS
        .iter()
        .map(|c| {
            // Struts lie over each other in the picture, thin ones stay readable.
            let wall = c.wall(0.26_f64.min(c.densest() - 0.02)) * if c.is_sheet() { 1.0 } else { 0.42 };
            let depths: Vec<f64> = if c.is_sheet() { vec![0.13] } else { (0..14).map(|i| (i as f64 + 0.5) / 14.0).collect() };
            let mut pixels = Vec::with_capacity(N * N);
            for y in 0..N {
                for x in 0..N {
                    let u = [(x as f64 + 0.5) / N as f64 * 1.15 - 0.075, (y as f64 + 0.5) / N as f64 * 1.15 - 0.075];
                    let d = depths.iter().map(|z| c.distance([u[0].rem_euclid(1.0), u[1].rem_euclid(1.0), *z], wall)).fold(f64::MAX, f64::min);
                    let share = (0.5 - d * N as f64 / 1.15).clamp(0.0, 1.0);
                    pixels.push(Color32::from_rgba_unmultiplied(0xe6, 0xdf, 0xd1, (255.0 * share) as u8));
                }
            }
            ctx.load_texture(c.id, ColorImage::new([N, N], pixels), TextureOptions::LINEAR)
        })
        .collect()
}

/// Five columns and four rows of cells, drawn by this program with `--cells`.
pub fn strip_picture() -> ColorImage {
    let read = || -> Option<ColorImage> {
        let mut r = png::Decoder::new(std::io::Cursor::new(include_bytes!("../../assets/cells.png"))).read_info().ok()?;
        let mut data = vec![0; r.output_buffer_size()?];
        let info = r.next_frame(&mut data).ok()?;
        let size = [info.width as usize, info.height as usize];
        (info.color_type == png::ColorType::Rgb).then(|| ColorImage::from_rgb(size, &data[..size[0] * size[1] * 3]))
    };
    read().unwrap_or_else(|| ColorImage::filled([1, 1], G1))
}

/// The camera for one cell in the picture above.
pub fn strip_eye() -> Eye {
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0));
    Camera { open: 15.0, ..Camera::new(-58.0, 24.0, 100.0, [0.0, 0.0, 8.0]) }.lens(rect, 1.0).eye
}

#[cfg(test)]
mod tests {
    use super::*;
    use latticewright_engine::tables::solid;

    #[test]
    fn a_solid_is_even_and_its_stiffness_is_one() {
        let s = inverse(&law(&solid()));
        for n in [[1.0, 0.0, 0.0], [R2, 0.0, R2], [R3, R3, R3]] {
            assert!((along(&s, n) - 1.0).abs() < 1e-9, "{n:?}");
        }
        assert!((zener(&solid()) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_share_is_found_for_a_stiffness() {
        for cell in [0, 2, 15] {
            let d = share_for(cell, 0.1).unwrap();
            assert!((pull(cell, d) - 0.1).abs() < 1e-6, "{cell} {d}");
        }
        assert!(share_for(0, 0.95).is_none());
    }

    #[test]
    fn the_lab_takes_its_words() {
        let mut l = Lab::new();
        l.set(&["octet", "kelvin", "density", "30", "cell", "10"]).unwrap();
        assert_eq!((CELLS[l.cells[0]].id, CELLS[l.cells[1]].id, l.density, l.size), ("octet", "kelvin", 0.3, 10.0));
        assert!(l.set(&["density", "95"]).is_err() && l.set(&["nothing"]).is_err());
    }
}
