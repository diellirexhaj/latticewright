//! The three views around the large picture of the part: model, stress and walls.

use crate::bars::narrow;
use crate::chart::{Axis, Bar, chart, dot, line, mark};
use crate::desk::{Desk, Focus, Tone as Said, View};
use crate::gpu::{Mode, Register};
use crate::icons::Icon;
use crate::scene::{Hit, probe};
use crate::stage::{axes, cut_drag, cut_frame, forces, holds, legend, ruler, spots, word};
use crate::theme::*;
use crate::views::{cell_name, one_line, places, runs::source};
use crate::widgets::*;
use egui::{Align, Color32, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use latticewright_engine::cells::CELLS;
use latticewright_engine::homog::inverse;
use latticewright_engine::lattice::{Inside, Map};
use latticewright_engine::part::Kind;
use latticewright_engine::session::{State, digits, short};
use latticewright_engine::study::{Run, Walls};
use latticewright_engine::tables::{Table, law};
use latticewright_engine::vec3::*;

/// Stiffness of a cell when pulled along x, as a share of the solid material.
pub fn pull(cell: usize, density: f64) -> f64 {
    1.0 / inverse(&law(&Table::of(&CELLS[cell]).at(density)))[0][0]
}

/// The curve of `pull` over the density.
pub fn pull_line(cell: usize) -> Vec<[f64; 2]> {
    let t = Table::of(&CELLS[cell]);
    let (a, b) = (t.density[0], t.density.last().copied().unwrap_or(0.65).min(0.62));
    (0..=50).map(|i| a + (b - a) * i as f64 / 50.0).map(|d| [d, pull(cell, d)]).collect()
}

/// What a row of the project does when it is clicked.
enum Go {
    Run(String),
    Faces(Vec<u16>),
    Edit(Focus),
}

struct Leaf {
    level: usize,
    icon: Icon,
    name: String,
    value: String,
    on: bool,
    go: Go,
}

fn axes_word(a: [bool; 3]) -> String {
    if a == [true; 3] { "x y z".into() } else { ["x", "y", "z"].iter().zip(a).filter(|a| a.1).map(|a| *a.0).collect::<Vec<_>>().join(" ") }
}

/// face 8, faces 3–6 or 3–6, 11.
fn list(faces: &[u16]) -> String {
    let mut f = faces.to_vec();
    f.sort_unstable();
    let runs: Vec<String> = f
        .chunk_by(|a, b| b - a <= 1)
        .map(|r| match r {
            [a] => a.to_string(),
            [a, b] => format!("{a}, {b}"),
            [a, .., b] => format!("{a}–{b}"),
            [] => String::new(),
        })
        .collect();
    match (f.len(), runs.len()) {
        (1, _) => format!("face {}", runs[0]),
        (_, 1) => format!("faces {}", runs[0]),
        _ => runs.join(", "),
    }
}

impl Desk {
    pub(crate) fn work_view(&mut self, ui: &mut Ui, room: Rect, host: &mut dyn Register) {
        let small = narrow(ui);
        let (l, r, b) = if small { (232.0, 268.0, 150.0) } else { (272.0, 316.0, 234.0) };
        // A tall window gives some of its height to the results.
        let b = if room.height() > 800.0 { b + 0.2 * (room.height() - 800.0) } else { b };
        let top = Rect::from_min_max(room.min, pos2(room.right(), room.bottom() - b - 1.0));
        let left = Rect::from_min_size(top.min, vec2(l, top.height()));
        let right = Rect::from_min_max(pos2(top.right() - r, top.top()), top.max);
        let middle = Rect::from_min_max(pos2(left.right() + 1.0, top.top()), pos2(right.left() - 1.0, top.bottom()));
        dock(ui, left, "project", |ui| self.project(ui));
        dock(ui, middle, "part", |ui| {
            self.view_bar(ui);
            let place = ui.available_rect_before_wrap();
            self.part_picture(ui, place, host);
        });
        let titles = [View::Model, View::Stress, View::Walls].iter().position(|v| *v == self.view).unwrap_or(0);
        dock(ui, right, ["model side", "stress side", "walls side"][titles], |ui| match self.view {
            View::Stress => self.stress_side(ui),
            View::Walls => self.walls_side(ui),
            _ => self.model_side(ui),
        });
        let j = if small { 330.0 } else { 452.0 };
        let table = Rect::from_min_max(pos2(room.left(), top.bottom() + 1.0), pos2(room.right() - j - 1.0, room.bottom()));
        dock(ui, table, "results", |ui| {
            head(ui, "Runs", if small { "" } else { "coarse: only averaged material, layers not checked" });
            self.runs_table(ui);
        });
        let log = Rect::from_min_max(pos2(room.right() - j, table.top()), room.max);
        dock(ui, log, "journal", |ui| self.log(ui));
    }

    pub(crate) fn log(&mut self, ui: &mut Ui) {
        head(ui, "Journal", "");
        gap(ui, 3.0);
        ScrollArea::vertical().id_salt("journal").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            for e in &self.journal {
                let (sign, ink, words) = match e.tone {
                    Said::Asked => (">", LOW, MID),
                    Said::Plain => ("", LOW, INK),
                    Said::Good => ("ok", MINT, INK),
                    Said::Care => ("!", WARN, INK),
                    Said::Bad => ("!!", BAD, INK),
                };
                let w = ui.available_width() - 92.0;
                let g = ui.painter().layout(e.text.clone(), mono(), words, w);
                let (r, _) = strip(ui, g.size().y.max(13.0) + 4.0, Sense::hover());
                let y = r.top() + 8.5;
                write(ui.painter(), pos2(r.left() + 9.0, y), Align::Min, &format!("{}:{:02}", e.seconds / 60, e.seconds % 60), mono(), LOW);
                write(ui.painter(), pos2(r.left() + 58.0, y), Align::Min, sign, mono(), ink);
                ui.painter().galley(pos2(r.left() + 80.0, r.top() + 2.0), g, words);
            }
        });
    }

    // ---- left

    fn leaves(&self, s: &State) -> Vec<Leaf> {
        let p = &s.plan;
        let mut out = Vec::new();
        let mut add = |level, icon, name: String, value: String, go| out.push(Leaf { level, icon, name, value, on: false, go });
        let name = |f: u16| s.part.faces.get(f as usize - 1).map_or(String::new(), |x| x.name.clone());
        let one = |faces: &[u16], what: &str| if let [f] = faces { format!("{what} {}", name(*f)) } else { format!("{what} {} faces", faces.len()) };
        let file = std::path::Path::new(&s.part.source).file_name().map_or(s.part.name.clone(), |f| f.to_string_lossy().into_owned());
        add(0, Icon::Part, file, format!("{} cm³", num(s.part.volume * 1e-3, 1)), Go::Edit(Focus::Lattice));
        if p.inside != Inside::Solid {
            add(1, Icon::Skin, "Skin".into(), format!("{} mm", num(p.skin, 1)), Go::Edit(Focus::Lattice));
        }
        // Faces with the same treatment stand in one row.
        let mut seen: Vec<f64> = Vec::new();
        for k in &p.keeps {
            if !seen.contains(&k.thickness) {
                seen.push(k.thickness);
                let faces: Vec<u16> = p.keeps.iter().filter(|o| o.thickness == k.thickness).map(|o| o.face).collect();
                add(1, Icon::Keep, one(&faces, "Solid at"), format!("{} mm", num(k.thickness, 1)), Go::Faces(faces));
            }
        }
        if !p.open.is_empty() {
            add(1, Icon::Skin, one(&p.open, "Open at"), list(&p.open), Go::Faces(p.open.clone()));
        }
        if p.inside == Inside::Lattice {
            add(1, Icon::Lattice, cell_name(&p.cell).into(), format!("{} mm", num(p.size, 1)), Go::Edit(Focus::Lattice));
            let [a, b] = self.facts.walls;
            let wall = if b - a < 0.01 { num(a, 2) } else { format!("{} … {}", num(a, 2), num(b, 2)) };
            add(2, Icon::Auto, "Wall".into(), wall, Go::Edit(Focus::Lattice));
            let map = match p.map {
                Map::Box => "box".to_string(),
                Map::Cylinder { count, .. } => format!("cylinder, {count}"),
                Map::Sphere { count, .. } => format!("sphere, {count}"),
            };
            add(2, Icon::Map, "Map".into(), map, Go::Edit(Focus::Lattice));
        }
        let mut seen: Vec<[bool; 3]> = Vec::new();
        for h in &p.holds {
            if !seen.contains(&h.axes) {
                seen.push(h.axes);
                let faces: Vec<u16> = p.holds.iter().filter(|o| o.axes == h.axes).map(|o| o.face).collect();
                let along = if h.axes == [true; 3] { list(&faces) } else { format!("along {}", axes_word(h.axes)) };
                add(0, Icon::Hold, one(&faces, "Held at"), along, Go::Faces(faces));
            }
        }
        if p.holds.is_empty() {
            add(0, Icon::Warn, "Not held yet".into(), "click a face".into(), Go::Edit(Focus::Face));
        }
        for (i, c) in p.cases.iter().enumerate() {
            for f in &c.pushes {
                let case = if p.cases.len() > 1 { format!("Load {}:", i + 1) } else { "Load on".into() };
                add(0, Icon::Load, format!("{case} {}", name(f.face)), format!("{} N", num(len(f.force), 0)), Go::Faces(vec![f.face]));
                add(1, Icon::None, "Direction x, y, z".into(), f.force.map(|v| num(v, 0)).join(" "), Go::Faces(vec![f.face]));
            }
        }
        if p.cases.is_empty() {
            add(0, Icon::Warn, "No force yet".into(), "click a face".into(), Go::Edit(Focus::Face));
        }
        add(0, Icon::Material, p.material_name.clone(), format!("E {} MPa", num(p.material.e, 0)), Go::Edit(Focus::Material));
        add(1, Icon::Layers, "Layers along".into(), format!("{}, nozzle {}", ["x", "y", "z"][p.layers], short(p.nozzle)), Go::Edit(Focus::Material));
        add(0, Icon::Results, "Results".into(), if s.changed { "old".into() } else { String::new() }, Go::Run("runs".into()));
        if let Some(r) = s.run() {
            let mark = if s.changed { Icon::Old } else { Icon::Ok };
            let c = r.worst();
            if let Some(x) = &r.rough {
                add(
                    1,
                    mark,
                    format!("Averaged, {} mm", short(x.h)),
                    format!("{} mm", num(x.movement[c], digits(x.movement[c]))),
                    Go::Run("view stress".into()),
                );
            }
            for x in &r.real {
                add(1, mark, format!("Real, {} mm", short(x.h)), format!("{} mm", num(x.movement[c], digits(x.movement[c]))), Go::Run("view stress".into()));
            }
        }
        for l in &mut out {
            l.on = matches!(&l.go, Go::Faces(f) if f.contains(&self.chosen) && l.icon != Icon::None);
        }
        out
    }

    fn project(&mut self, ui: &mut Ui) {
        let Some(s) = self.state.clone() else {
            head(ui, "Project", "");
            return;
        };
        head(ui, "Project", &s.plan.material_name);
        let leaves = self.leaves(&s);
        let need = leaves.len() as f32 * ROW;
        let tall = need.min(0.62 * ui.available_height());
        let mut hit = None;
        ScrollArea::vertical().id_salt("tree").max_height(tall).auto_shrink([false, false]).show(ui, |ui| {
            for (i, l) in leaves.iter().enumerate() {
                let (r, a) = strip(ui, ROW, Sense::click());
                a.widget_info(|| egui::WidgetInfo::selected(egui::Role::TreeItem, true, l.on, format!("{} {}", l.name, l.value)));
                let p = ui.painter();
                if l.on {
                    p.rect_filled(r, 0.0, CHOSEN);
                } else if a.hovered() || a.has_focus() {
                    p.rect_filled(r, 0.0, HOVER);
                }
                let x = r.left() + 19.0 + 13.0 * l.level as f32;
                let ink = match l.icon {
                    Icon::Ok => MINT,
                    Icon::Warn => WARN,
                    _ => INK,
                };
                crate::icons::draw(p, pos2(x + 6.5, r.center().y), 13.0, 1.4, l.icon, ink);
                let w = write(p, pos2(r.right() - 9.0, r.center().y), Align::Max, &l.value, mono(), if l.on { ON_CHOSEN } else { MID });
                let t = fitted(p, &l.name, text(), r.right() - 17.0 - w - x - 19.0);
                write(p, pos2(x + 19.0, r.center().y), Align::Min, &t, text(), INK);
                if a.clicked() {
                    hit = Some(i);
                }
            }
        });
        if let Some(i) = hit {
            match &leaves[i].go {
                Go::Run(c) => self.run(c),
                Go::Edit(f) => {
                    self.focus = *f;
                    if self.view != View::Model {
                        self.show_view(View::Model);
                    }
                }
                Go::Faces(f) => {
                    // Clicking again goes on to the next one of them.
                    let next = f.iter().position(|x| *x == self.chosen).map_or(0, |i| (i + 1) % f.len());
                    self.choose(f[next]);
                }
            }
        }
        self.cell_list(ui, &s);
    }

    fn cell_list(&mut self, ui: &mut Ui, s: &State) {
        let lattice = s.plan.inside == Inside::Lattice;
        let d = if lattice && self.facts.density[1] > 0.0 { self.facts.density[1] } else { 0.27 };
        head(ui, "Cells", &format!("at {} %", num(100.0 * d, 0)));
        let least = one_line(s.plan.nozzle);
        let cols = [words("", 27.0), words("Cell", 0.0), col("mm", 58.0), col("E ‰", 58.0)];
        let icons = &self.icons;
        let hits = table(
            ui,
            "cells",
            &cols,
            CELLS.len(),
            Way { scroll: true, sorted: None, pick: true },
            |i| if lattice && CELLS[i].id == s.plan.cell { Tone::Chosen } else { Tone::Plain },
            |i, c| {
                let cell = &CELLS[i];
                match c {
                    0 => icons.get(i).map_or(Entry::default(), |t| Entry::picture(t.id())),
                    1 => Entry::new(cell.name).more(if cell.is_sheet() { "" } else { "struts" }),
                    2 => {
                        let w = cell.wall(d) * s.plan.size;
                        Entry::new(num(w, 2)).more(if w < least { "!" } else { "" })
                    }
                    _ => Entry::new(num(1000.0 * pull(i, d), 0)),
                }
            },
        );
        if let Some(i) = hits.row {
            self.run(&format!("lattice {} cell {}", CELLS[i].id, short(s.plan.size)));
        }
    }

    pub fn choose(&mut self, face: u16) {
        self.chosen = if face == self.chosen { 0 } else { face };
        self.focus = if self.chosen > 0 { Focus::Face } else { Focus::Lattice };
        if let Some(f) = self.state.as_ref().and_then(|s| s.part.faces.get((face as usize).wrapping_sub(1))).filter(|_| self.chosen > 0) {
            let t = format!("face {face}, {}", f.name);
            self.say(Said::Plain, t);
        }
    }

    // ---- middle

    fn view_bar(&mut self, ui: &mut Ui) {
        let (r, _) = strip(ui, 27.0, Sense::hover());
        let Some(s) = self.state.clone() else { return };
        let y = r.center().y;
        let mut x = r.left() + 9.0;
        let mut run = None;
        let label = |ui: &Ui, x: &mut f32, t: &str| *x += write(ui.painter(), pos2(*x, y), Align::Min, t, text(), MID) + 7.0;
        // What does not fit is left out, the most dispensable first.
        let wide = |t: &str| galley(ui.painter(), t, text(), MID).size().x;
        let fixed = switch_width(ui, &["Resin", "Stress", "Walls"]) + switch_width(ui, &["Off", "x", "y", "z"]) + wide("Cut") + 262.0;
        let need = [
            fixed + 196.0 + wide("Colour") + wide("Other side") + wide("Movement") + 39.0,
            fixed + 136.0 + wide("Colour") + wide("Other side") + wide("Movement") + 39.0,
            fixed + 136.0 + wide("Other side") + wide("Movement") + 32.0,
            fixed + 136.0 + wide("Colour") + wide("Movement") + 14.0,
            fixed + 136.0 + wide("Movement") + 7.0,
        ];
        let step = need.iter().position(|n| *n <= r.width()).unwrap_or(need.len());
        let line = |ui: &Ui, x: &mut f32| {
            ui.painter().vline(*x + 3.5, y - 7.5..=y + 7.5, Stroke::new(1.0, Color32::from_gray(0x3b)));
            *x += 14.0;
        };
        if ![2, 4, 5].contains(&step) {
            label(ui, &mut x, "Colour");
        }
        let on = [Mode::Resin, Mode::Stress, Mode::Walls].iter().position(|m| *m == self.colour);
        let labels = ["Resin", "Stress", "Walls"];
        if let Some(i) = switch(ui, "Colour", pos2(x, y), None, &labels, on) {
            run = Some(format!("colour {}", labels[i].to_lowercase()));
        }
        x += switch_width(ui, &labels) + 7.0;
        line(ui, &mut x);
        label(ui, &mut x, "Cut");
        let labels = ["Off", "x", "y", "z"];
        if let Some(i) = switch(ui, "Cut", pos2(x, y), None, &labels, Some(if self.cut.on { self.cut.axis + 1 } else { 0 })) {
            run = Some(format!("cut {}", labels[i].to_lowercase()));
        }
        x += switch_width(ui, &labels) + 7.0;
        let a = self.cut.axis;
        let w = if step == 0 { 120.0 } else { 84.0 };
        let mut at = self.cut.at;
        if slider(ui, Rect::from_center_size(pos2(x + w / 2.0, y), vec2(w, 17.0)), "place of the cut", &mut at, s.part.lo[a], s.part.hi[a], 0.1) {
            (self.cut.at, self.cut.on, self.sweep) = (at, true, None);
        }
        x += w + 65.0;
        write(ui.painter(), pos2(x, y), Align::Max, &if self.cut.on { format!("{} mm", num(self.cut.at, 1)) } else { "off".into() }, mono(), INK);
        x += 7.0;
        let play = |on: bool| if on { Icon::Pause } else { Icon::Play };
        if icon_button(ui, Rect::from_min_size(pos2(x, y - 10.0), vec2(28.0, 20.0)), play(self.sweep.is_some()), "move the cut through the part").clicked() {
            run = Some("cut play".into());
        }
        x += 35.0;
        if step < 3 {
            let w = galley(ui.painter(), "Other side", text(), INK).size().x + 18.0;
            if button(ui, Rect::from_min_size(pos2(x, y - 10.0), vec2(w, 20.0)), "Other side", true).clicked() {
                run = Some("cut flip".into());
            }
            x += w + 7.0;
        }
        line(ui, &mut x);
        let largest = self.largest();
        if step < need.len() {
            label(ui, &mut x, "Movement");
        }
        let most = largest.unwrap_or(1.0);
        let w = if step == 0 { 76.0 } else { 52.0 };
        let mut times = self.swing.times.min(most);
        let moved = ui
            .add_enabled_ui(largest.is_some(), |ui| {
                slider(ui, Rect::from_center_size(pos2(x + w / 2.0, y), vec2(w, 17.0)), "movement, enlarged", &mut times, 0.0, most, most / 100.0)
            })
            .inner;
        if moved && largest.is_some() {
            self.swing = crate::desk::Swing { times, ..Default::default() };
        }
        x += w + 7.0;
        let digits = if most < 20.0 && times < 9.95 { 1 } else { 0 };
        x +=
            write(ui.painter(), pos2(x, y), Align::Min, &format!("×{}", num(times, digits)), mono(), if largest.is_some() { INK } else { LOW }).max(26.0) + 7.0;
        if icon_button(ui, Rect::from_min_size(pos2(x, y - 10.0), vec2(28.0, 20.0)), play(self.swing.play), "play the movement").clicked() {
            run = Some("shape play".into());
        }
        if let Some(c) = run {
            self.run(&c);
        }
    }

    fn part_picture(&mut self, ui: &mut Ui, place: Rect, host: &mut dyn Register) {
        let Some(s) = self.state.clone() else {
            ui.painter().rect_filled(place, 0.0, Color32::from_gray(0x28));
            write(ui.painter(), place.center(), Align::Center, "opening", text(), MID);
            return;
        };
        let look = self.look(&s);
        let run = self.result();
        // The handle of the cut goes before turning.
        let (pressed, down, pos) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.latest_pos()));
        let near = |p: Option<Pos2>, h: Option<Pos2>| p.zip(h).is_some_and(|(p, h)| place.contains(p) && (p - h).length() < 13.0);
        if pressed && self.menu.is_none() && near(pos, self.handle) {
            self.grabbed = true;
        }
        let held = self.grabbed;
        let steered = self.work.steer(ui, place, "the part", held);
        let lens = steered.lens;
        if held {
            let d = ui.input(|i| i.pointer.delta());
            let a = self.cut.axis;
            self.cut.at = (self.cut.at + cut_drag(&lens, &self.cut, &s.part, d)).clamp(s.part.lo[a], s.part.hi[a]);
            self.sweep = None;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            self.grabbed = down;
        } else if near(pos, self.handle) && steered.answer.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        let over = pos.filter(|_| steered.answer.hovered() && !steered.answer.dragged() && !held && self.sweep.is_none());
        self.hover = over.and_then(|p| probe(&look, &lens, p));
        if steered.answer.clicked() && !held {
            let face = steered.answer.interact_pointer_pos().and_then(|p| probe(&look, &lens, p)).map_or(0, |h| h.face);
            if face > 0 || self.chosen > 0 {
                self.choose(if face > 0 { face } else { self.chosen });
            }
        }
        let gpu = match &mut self.gpu {
            Ok(g) => g,
            Err(e) => {
                ui.painter().rect_filled(place, 0.0, Color32::from_gray(0x28));
                write(ui.painter(), place.center(), Align::Center, &format!("no 3D picture: {e}"), text(), MID);
                return;
            }
        };
        let scene = self.store.scene(&look, ui.ctx(), gpu.patient);
        self.work.paint(ui, &lens, &scene, gpu, host);
        let p = &ui.painter().with_clip_rect(place);
        self.handle = cut_frame(p, &lens, &self.cut, &s.part);
        let held: Vec<u16> = s.plan.holds.iter().map(|h| h.face).collect();
        holds(p, &lens, &look, &held);
        if let Some(c) = s.plan.cases.get(self.case) {
            let pushes: Vec<(u16, V)> = c.pushes.iter().map(|p| (p.face, p.force)).collect();
            forces(p, &lens, &look, &pushes);
        }
        if self.view == View::Walls
            && let Some(w) = &s.walls
        {
            let places: Vec<V> = w.thinnest(12, s.plan.size).iter().map(|p| p.at).collect();
            spots(p, &lens, &look, &places, self.spot);
        }
        axes(p, &lens);
        ruler(p, &lens, None);
        let mark = self.hover.as_ref().and_then(|h| match look.mode {
            Mode::Stress => h.stress,
            Mode::Walls => h.wall.map(|w| w[0]),
            _ => None,
        });
        legend(p, place, look.mode, look.scale, mark);
        let what = match (&run, self.colour) {
            (Some(r), _) => source(r, look.mode),
            (None, Mode::Stress) => "no stress yet: solve first".into(),
            (None, Mode::Walls) => "wall thickness".into(),
            _ => "resin".into(),
        };
        word(p, place.min + vec2(14.0, 15.0), Align::Min, &what, INK);
        if look.moved != 0.0 || self.swing.play {
            let digits = if self.swing.times < 9.95 { 1 } else { 0 };
            word(p, place.min + vec2(14.0, 36.0), Align::Min, &format!("movement enlarged {} times", num(self.swing.times, digits)), INK);
        }
        if let (Some(h), Some(q)) = (&self.hover, pos) {
            tip(p, place, q, &hint(h, &s));
        }
    }

    // ---- right: model

    fn model_side(&mut self, ui: &mut Ui) {
        let Some(s) = self.state.clone() else {
            head(ui, "Lattice", "");
            return;
        };
        match self.focus {
            Focus::Face => self.face_side(ui, &s),
            Focus::Material => self.material_side(ui, &s),
            Focus::Lattice => self.lattice_side(ui, &s),
        }
    }

    fn lattice_side(&mut self, ui: &mut Ui, s: &State) {
        let p = &s.plan;
        let lattice = p.inside == Inside::Lattice;
        let cell = CELLS.iter().position(|c| c.id == p.cell).unwrap_or(0);
        let title = if lattice { format!("{} lattice", CELLS[cell].name) } else { "Inside".into() };
        head(
            ui,
            &title,
            if !lattice {
                ""
            } else if CELLS[cell].is_sheet() {
                "sheet"
            } else {
                "struts"
            },
        );
        let left = if narrow(ui) { 86.0 } else { 104.0 };
        let mut run = None;
        ScrollArea::vertical().id_salt("lattice side").auto_shrink([false, false]).show(ui, |ui| {
            gap(ui, 4.0);
            let r = field(ui, "Inside", left);
            let at = |r: Rect| pos2(r.left(), r.center().y);
            let words = ["Lattice", "Solid", "Empty"];
            let on = [Inside::Lattice, Inside::Solid, Inside::Empty].iter().position(|i| *i == p.inside);
            if let Some(i) = switch(ui, "Inside", at(r), Some(r.width()), &words, on) {
                run = Some(format!("inside {}", words[i].to_lowercase()));
            }
            let entry = |r: Rect, i: f32| Rect::from_min_size(pos2(r.left() + i * 68.0, r.center().y - 9.5), vec2(62.0, 19.0));
            let unit = |ui: &Ui, r: Rect, i: f32, t: &str| write(ui.painter(), pos2(r.left() + i * 68.0, r.center().y), Align::Min, t, text(), LOW);
            if lattice {
                self.lattice_fields(ui, s, cell, left, &mut run);
            }
            if p.inside != Inside::Solid {
                let r = field(ui, "Skin", left);
                if let Some(v) = number(ui, entry(r, 0.0), "skin", p.skin, 1, 0.1) {
                    run = Some(format!("skin {}", short(v.max(0.0))));
                }
                unit(ui, r, 1.0, "mm, solid");
            }
            gap(ui, 4.0);
            if lattice {
                self.stiffness_chart(ui, cell);
                if !narrow(ui) || ui.available_height() > 330.0 {
                    head(ui, "Walls, measured", "");
                    self.histogram(ui, s, 92.0, false);
                }
            } else {
                note(ui, "Choose a cell in the list on the left to fill the part with a lattice.");
            }
            head(ui, "Result", if s.changed { "changed since then" } else { "" });
            result_table(ui, self.result().as_deref(), true);
        });
        if let Some(c) = run {
            self.run(&c);
        }
    }

    fn lattice_fields(&mut self, ui: &mut Ui, s: &State, cell: usize, left: f32, run: &mut Option<String>) {
        let p = &s.plan;
        let at = |r: Rect| pos2(r.left(), r.center().y);
        let entry = |r: Rect, i: f32| Rect::from_min_size(pos2(r.left() + i * 68.0, r.center().y - 9.5), vec2(62.0, 19.0));
        let unit = |ui: &Ui, r: Rect, i: f32, t: &str| write(ui.painter(), pos2(r.left() + i * 68.0, r.center().y), Align::Min, t, text(), LOW);
        let r = field(ui, "Cell", left);
        let mut pick = cell;
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_center_size(r.center(), vec2(r.width(), 19.0))), |ui| {
            egui::ComboBox::from_id_salt("cell").width(r.width()).height(460.0).selected_text(CELLS[cell].name).show_ui(ui, |ui| {
                for (i, c) in CELLS.iter().enumerate() {
                    let t = if c.is_sheet() { c.name.to_string() } else { format!("{}, struts", c.name) };
                    ui.selectable_value(&mut pick, i, t);
                }
            });
        });
        if pick != cell {
            *run = Some(format!("lattice {} cell {}", CELLS[pick].id, short(p.size)));
        }
        let r = field(ui, "Size", left);
        if let Some(v) = number(ui, entry(r, 0.0), "size", p.size, 2, 0.25) {
            *run = Some(format!("lattice {} cell {}", p.cell, short(v)));
        }
        unit(ui, r, 1.0, "mm");
        let r = field(ui, "Map", left);
        let on = match p.map {
            Map::Box => 0,
            Map::Cylinder { .. } => 1,
            Map::Sphere { .. } => 2,
        };
        if let Some(i) = switch(ui, "Map", at(r), Some(r.width()), &["Box", "Cylinder", "Sphere"], Some(on)).filter(|i| *i != on) {
            *run = Some(["map box", "map cylinder 24", "map sphere 24"][i].into());
        }
        if let Some(c) = self.map_fields(ui, s, left) {
            *run = Some(c);
        }
        let r = field(ui, "Wall", left);
        let on = match p.walls {
            Walls::Even { .. } | Walls::Weight { .. } => 0,
            Walls::Stress { .. } => 1,
            Walls::Auto { .. } => 2,
        };
        let [a, b] = self.facts.walls;
        // From even walls the two limits begin at sensible places.
        let (thin, thick) = match p.walls {
            Walls::Stress { thin, thick, .. } | Walls::Auto { thin, thick, .. } => (thin, thick),
            _ => (1.5 * p.nozzle, (0.225 * p.size).max(2.5 * p.nozzle)),
        };
        if let Some(i) = switch(ui, "Wall", at(r), Some(r.width()), &["Even", "By stress", "Autograde"], Some(on)).filter(|i| *i != on) {
            *run = Some(match i {
                0 => format!("wall {}", short((CELLS[cell].wall(self.facts.density[1]) * p.size * 100.0).round() / 100.0)),
                1 => format!("grade wall by stress {} {}", short(thin), short(thick)),
                _ => format!("autograde weight {}", num(s.grams, 1)),
            });
        }
        if on == 0 {
            let r = field(ui, "Thickness", left);
            if let Some(v) = number(ui, entry(r, 0.0), "wall", 0.5 * (a + b), 2, 0.05) {
                *run = Some(format!("wall {}", short(v)));
            }
            unit(ui, r, 1.0, "mm");
        } else {
            let r = field(ui, "Thin, thick", left);
            let word = |a: f64, b: f64| {
                let (a, b) = (short(a), short(b));
                if on == 1 { format!("grade wall by stress {a} {b}") } else { format!("autograde weight {} walls {a} {b}", num(s.grams, 1)) }
            };
            if let Some(v) = number(ui, entry(r, 0.0), "thinnest wall", thin, 2, 0.05) {
                *run = Some(word(v, thick));
            }
            if let Some(v) = number(ui, entry(r, 1.0), "thickest wall", thick, 2, 0.05) {
                *run = Some(word(thin, v));
            }
            unit(ui, r, 2.0, "mm");
        }
        let r = field(ui, "Weight", left);
        if let Some(v) = number(ui, entry(r, 0.0), "weight", s.grams, 1, 0.5) {
            *run = Some(match on {
                0 => format!("weight {}", short(v)),
                1 => format!("grade wall by stress {} {} weight {}", short(thin), short(thick), short(v)),
                _ => format!("autograde weight {}", short(v)),
            });
        }
        unit(ui, r, 1.0, &format!("g of {}", num(s.part.volume * p.material.density * 1e-3, 1)));
    }

    /// Count, start and axis for cells that go round.
    fn map_fields(&mut self, ui: &mut Ui, s: &State, left: f32) -> Option<String> {
        let (centre, axis, count, start) = match s.plan.map {
            Map::Box => return None,
            Map::Cylinder { centre, axis, count, start } => (centre, Some(axis), count, start),
            Map::Sphere { centre, count, start } => (centre, None, count, start),
        };
        let line = |centre: V, axis: Option<V>, count: f64, start: f64| {
            let kind = if axis.is_some() { "cylinder" } else { "sphere" };
            let along = axis.map_or(String::new(), |a| {
                let i = (0..3).max_by(|i, j| a[*i].abs().total_cmp(&a[*j].abs())).unwrap_or(2);
                format!(" axis {}", ["x", "y", "z"][i])
            });
            format!("map {kind} {} start {}{along} at {} {} {}", count.round(), short(start.max(0.0)), short(centre[0]), short(centre[1]), short(centre[2]))
        };
        let mut out = None;
        let entry = |r: Rect, i: f32| Rect::from_min_size(pos2(r.left() + i * 62.0, r.center().y - 9.5), vec2(57.0, 19.0));
        let r = field(ui, "Around, start", left);
        if let Some(v) = number(ui, entry(r, 0.0), "cells around", count as f64, 0, 1.0) {
            out = Some(line(centre, axis, v, start));
        }
        if let Some(v) = number(ui, entry(r, 1.0), "first cell at", start, 1, 0.5) {
            out = Some(line(centre, axis, count as f64, v));
        }
        write(ui.painter(), pos2(r.left() + 126.0, r.center().y), Align::Min, "mm", text(), LOW);
        if let Some(a) = axis {
            let r = field(ui, "Axis", left);
            let on = (0..3).find(|i| a[*i].abs() > 0.999);
            let round = s.part.faces.get((self.chosen as usize).wrapping_sub(1)).filter(|f| matches!(f.kind, Kind::Hole { .. } | Kind::Round { .. }));
            let own = round.map(|_| format!("Face {}", self.chosen));
            let mut words = vec!["x", "y", "z"];
            words.extend(own.as_deref());
            if let Some(i) = switch(ui, "Axis", pos2(r.left(), r.center().y), Some(r.width()), &words, on) {
                out = Some(match i {
                    3 => format!("map cylinder {count} start {} axis face {}", short(start), self.chosen),
                    i => {
                        let mut a = [0.0; 3];
                        a[i] = 1.0;
                        line(centre, Some(a), count as f64, start)
                    }
                });
            }
        }
        let r = field(ui, "Middle", left);
        for i in 0..3 {
            if let Some(v) = number(ui, entry(r, i as f32), ["middle x", "middle y", "middle z"][i], centre[i], 1, 0.5) {
                let mut c = centre;
                c[i] = v;
                out = Some(line(c, axis, count as f64, start));
            }
        }
        out
    }

    fn stiffness_chart(&mut self, ui: &mut Ui, cell: usize) {
        head(ui, "Stiffness over density", if narrow(ui) { "" } else { "calculated, 48³ cubes" });
        let [lo, mean, hi] = self.facts.density;
        let points = pull_line(cell);
        let top = points.last().map_or(0.35, |p| p[1]).max(0.35);
        let mut c = chart(
            Axis::new(0.0, 0.65, "density %")
                .at(&[0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6])
                .text(|v| num(100.0 * v, 0))
                .hover(|v| format!("{} %", num(100.0 * v, 0))),
            Axis::new(0.0, top, "E, share of the solid").text(|v| num(v, 1)).hover(|v| num(v, 3)),
        );
        c.right = 14.0;
        c.lines.push(line(points, RESIN_LINE).wide(1.75).name("calculated"));
        if mean > 0.0 {
            c.band = Some([lo, hi]);
            // The curve ends at the top right, so the words stand on the left as long as there is room.
            let first = mark(lo, Color32::from_gray(0x5c)).label("in the part");
            c.upright.push(if lo < 0.4 { first } else { first.before() });
            c.upright.push(mark(hi, Color32::from_gray(0x5c)));
            let e = pull(cell, mean);
            c.dots.push(dot(mean, e, MINT).radius(3.2).label(format!("{} at {} %", num(e, 3), num(100.0 * mean, 0)), 11.0, 11.0).bright());
        }
        c.show(ui, 132.0);
    }

    fn histogram(&mut self, ui: &mut Ui, s: &State, height: f32, big: bool) {
        let Some(w) = s.walls.as_ref().filter(|w| !w.places.is_empty()) else {
            let (r, _) = strip(ui, height, Sense::hover());
            let t = if s.plan.inside == Inside::Lattice { "measuring" } else { "no lattice, no walls" };
            write(ui.painter(), r.center(), Align::Center, t, text(), LOW);
            return;
        };
        let line = w.line();
        // Where a wall meets the skin it is as thick as both. Such places are few and go into the last bar.
        let mut all: Vec<f64> = w.places.iter().map(|p| p.wall).collect();
        all.sort_by(f64::total_cmp);
        let most = all[(all.len() - 1) * 99 / 100].max(self.facts.walls[1]);
        let hi = (((most + 0.15) * 5.0).ceil() / 5.0).max(2.0 * line + 0.3);
        let n = if big { 44 } else { 34 };
        let mut bars = vec![0usize; n];
        for p in &w.places {
            bars[((p.wall / hi * n as f64) as usize).min(n - 1)] += 1;
        }
        let share = |c: usize| 100.0 * c as f64 / w.places.len() as f64;
        let top = share(bars.iter().copied().max().unwrap_or(1));
        let mut c = chart(Axis::new(0.0, hi, "mm").hover(|v| num(v, 2)), Axis::new(0.0, 1.18 * top, "share of the walls, %"));
        for (i, b) in bars.iter().enumerate() {
            let (a, e) = (i as f64 / n as f64 * hi, (i + 1) as f64 / n as f64 * hi);
            let middle = 0.5 * (a + e);
            let ink = if middle < line {
                Color32::from_rgb(0xe0, 0x7a, 0x5f)
            } else if middle < 2.0 * line {
                Color32::from_rgb(0x8b, 0x9a, 0x94)
            } else {
                GREEN_LINE
            };
            c.bars.push(Bar {
                lo: a,
                hi: e,
                v: share(*b),
                ink,
                tip: if i + 1 == n {
                    format!("{} mm and more: {} %", num(a, 2), num(share(*b), 1))
                } else {
                    format!("{} to {} mm: {} %", num(a, 2), num(e, 2), num(share(*b), 1))
                },
            });
        }
        c.upright.push(mark(line, WARN).dashed().label("one line").before());
        c.upright.push(mark(2.0 * line, Color32::from_gray(0xc9)).dashed().label("two lines"));
        c.show(ui, height);
    }

    // ---- right: a face

    fn face_side(&mut self, ui: &mut Ui, s: &State) {
        let f = self.chosen;
        let Some(face) = s.part.faces.get((f as usize).wrapping_sub(1)) else {
            let h = head(ui, "Hold and load", "");
            if head_button(ui, h, "Lattice") {
                self.focus = Focus::Lattice;
            }
            note(ui, "Click a face of the part in the picture. Then say here whether it is held or pushed, and whether the material behind it stays solid.");
            head(ui, "Faces", &s.part.faces.len().to_string());
            let hits = table(
                ui,
                "faces",
                &[col("#", 34.0), words("Face", 0.0), col("mm²", 66.0)],
                s.part.faces.len().min(2000),
                Way { scroll: true, sorted: None, pick: true },
                |_| Tone::Plain,
                |i, c| match c {
                    0 => Entry::new((i + 1).to_string()),
                    1 => Entry::new(s.part.faces[i].name.clone()),
                    _ => Entry::mid(num(s.part.faces[i].area, 0)),
                },
            );
            if let Some(i) = hits.row {
                self.choose(i as u16 + 1);
            }
            return;
        };
        let mut run = None;
        let h = head(ui, &format!("Face {f}"), "");
        if head_button(ui, h, "Lattice") {
            self.focus = Focus::Lattice;
        }
        let left = if narrow(ui) { 86.0 } else { 104.0 };
        let entry = |r: Rect, i: f32| Rect::from_min_size(pos2(r.left() + i * 68.0, r.center().y - 9.5), vec2(62.0, 19.0));
        gap(ui, 4.0);
        let kind = match face.kind {
            Kind::Plane => "flat".to_string(),
            Kind::Hole { radius } => format!("hole Ø {} mm", num(2.0 * radius, 1)),
            Kind::Round { radius } => format!("round Ø {} mm", num(2.0 * radius, 1)),
            Kind::Curved => "curved".into(),
        };
        pair(ui, "Name", &face.name, "");
        pair(ui, "Kind", &kind, "");
        pair(ui, "Area", &num(face.area, 1), "mm²");
        pair(ui, "Middle", &face.centre.map(|v| num(v, 1)).join("  "), "mm");
        gap(ui, 4.0);
        head(ui, "Held", "along these axes");
        gap(ui, 4.0);
        let now = s.plan.holds.iter().find(|h| h.face == f).map_or([false; 3], |h| h.axes);
        let r = field(ui, "Held", left);
        if let Some(i) = toggles(ui, "Held", r, &["x", "y", "z", "All"], &[now[0], now[1], now[2], now == [true; 3]]) {
            let mut next = now;
            if i == 3 {
                next = [now != [true; 3]; 3];
            } else {
                next[i] = !next[i];
            }
            let along: String = ["x", "y", "z"].iter().zip(next).filter(|a| a.1).map(|a| format!(" {}", a.0)).collect();
            run = Some(if along.is_empty() { format!("fix face {f} off") } else { format!("fix face {f}{along}") });
        }
        gap(ui, 4.0);
        head(ui, "Pushed", "force in N");
        gap(ui, 4.0);
        let count = s.plan.cases.len().max(1);
        let r = field(ui, "Load case", left);
        let mut names: Vec<String> = (1..=count).map(|i| i.to_string()).collect();
        if count < 8 && self.case < count && s.plan.cases.len() == count {
            names.push("+".into());
        }
        if self.case >= count {
            names.push((count + 1).to_string());
        }
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if let Some(i) = switch(ui, "Load case", pos2(r.left(), r.center().y), None, &refs, Some(self.case)) {
            self.case = i;
        }
        let force = s.plan.cases.get(self.case).and_then(|c| c.pushes.iter().find(|p| p.face == f)).map_or([0.0; 3], |p| p.force);
        for i in 0..3 {
            let r = field(ui, ["Along x", "Along y", "Along z"][i], left);
            if let Some(v) = number(ui, entry(r, 0.0), ["force x", "force y", "force z"][i], force[i], 0, 5.0) {
                let mut next = force;
                next[i] = v;
                let case = if self.case > 0 { format!(" case {}", self.case + 1) } else { String::new() };
                run = Some(if len(next) == 0.0 {
                    format!("load face {f} off")
                } else {
                    format!("load face {f} {} {} {}{case}", short(next[0]), short(next[1]), short(next[2]))
                });
            }
            write(ui.painter(), pos2(r.left() + 68.0, r.center().y), Align::Min, "N", text(), LOW);
        }
        if len(force) > 0.0 {
            pair(ui, "Together", &num(len(force), 0), "N");
        }
        gap(ui, 4.0);
        head(ui, "Material behind it", "");
        gap(ui, 4.0);
        let keep = s.plan.keeps.iter().find(|k| k.face == f).map_or(0.0, |k| k.thickness);
        let r = field(ui, "Solid", left);
        if let Some(v) = number(ui, entry(r, 0.0), "solid behind the face", keep, 1, 0.1) {
            run = Some(if v < 0.1 { format!("keep face {f} off") } else { format!("keep face {f} thickness {}", short(v)) });
        }
        write(ui.painter(), pos2(r.left() + 68.0, r.center().y), Align::Min, "mm, 0 is none", text(), LOW);
        let r = field(ui, "Skin", left);
        let open = s.plan.open.contains(&f);
        if let Some(i) =
            switch(ui, "Skin", pos2(r.left(), r.center().y), Some(r.width()), &["Closed", "Open"], Some(usize::from(open))).filter(|i| (*i == 1) != open)
        {
            run = Some(format!("leave face {f} {}", ["closed", "open"][i]));
        }
        gap(ui, 6.0);
        note(
            ui,
            "The force is spread evenly over the face. An open face has no skin, so powder and resin can get out there. After a change the results are old until you solve again.",
        );
        if let Some(c) = run {
            self.run(&c);
        }
    }

    // ---- right: the material

    fn material_side(&mut self, ui: &mut Ui, s: &State) {
        let mut run = None;
        let h = head(ui, "Material", "");
        if head_button(ui, h, "Lattice") {
            self.focus = Focus::Lattice;
        }
        let left = if narrow(ui) { 120.0 } else { 140.0 };
        let p = &s.plan;
        let m = &p.material;
        let entry = |r: Rect| Rect::from_min_size(pos2(r.left(), r.center().y - 9.5), vec2(70.0, 19.0));
        let unit = |ui: &Ui, r: Rect, t: &str| write(ui.painter(), pos2(r.left() + 76.0, r.center().y), Align::Min, t, text(), LOW);
        gap(ui, 4.0);
        pair(ui, "Name", &p.material_name, "");
        for (name, key, v, digits, step, u) in [
            ("Stiffness", "stiffness", m.e, 0, 10.0, "MPa"),
            ("Strength", "strength", m.strength, 1, 0.5, "MPa"),
            ("Between layers", "layers", m.layers, 1, 0.5, "MPa"),
            ("Density", "density", m.density, 2, 0.01, "g/cm³"),
        ] {
            let r = field(ui, name, left);
            if let Some(v) = number(ui, entry(r), key, v, digits, step) {
                run = Some(format!("material {key} {}", short(v)));
            }
            unit(ui, r, u);
        }
        let r = field(ui, "", left);
        if button(ui, Rect::from_min_size(pos2(r.left(), r.center().y - 10.0), vec2(r.width(), 20.0)), "Back to PETG", true).clicked() {
            run = Some("material PETG".into());
        }
        gap(ui, 4.0);
        head(ui, "Printer", "");
        gap(ui, 4.0);
        let r = field(ui, "Layers stacked along", left);
        if let Some(i) = switch(ui, "Layers", pos2(r.left(), r.center().y), Some(r.width()), &["x", "y", "z"], Some(p.layers)).filter(|i| *i != p.layers) {
            run = Some(format!("layers {}", ["x", "y", "z"][i]));
        }
        let r = field(ui, "Nozzle", left);
        if let Some(v) = number(ui, entry(r), "nozzle", p.nozzle, 2, 0.05) {
            run = Some(format!("check nozzle {}", short(v)));
        }
        unit(ui, r, "mm");
        pair(ui, "One printed line", &num(one_line(p.nozzle), 2), "mm");
        gap(ui, 4.0);
        note(
            ui,
            "The values for PETG come from the data sheet of one maker. Printed parts differ with printer, spool and temperature. The best values are your own: print the bend bar, load it, and change the stiffness until the movement agrees.",
        );
        note(
            ui,
            "Strength is the stress at which the material stays bent. Between layers it is the pull that tears two printed layers apart, and that is much less.",
        );
        if let Some(c) = run {
            self.run(&c);
        }
    }

    // ---- right: stress

    fn stress_side(&mut self, ui: &mut Ui) {
        head(ui, "Averaged against real", "MPa, mm");
        let Some(run) = self.result() else {
            let old = self.state.as_ref().is_some_and(|s| s.current.is_some());
            note(
                ui,
                if old {
                    "The settings have changed since the last result. Solve again, or click a run below to go back to it."
                } else {
                    "Nothing is calculated yet. Press Solve."
                },
            );
            head(ui, "Solver", "");
            self.solver_chart(ui, None, 150.0);
            return;
        };
        let part = self.state.as_ref().map(|s| (s.part.lo[2], s.part.hi[2])).unwrap_or((0.0, 1.0));
        let tall = ui.available_height() > 600.0;
        ScrollArea::vertical().id_salt("stress side").auto_shrink([false, false]).show(ui, |ui| {
            result_table(ui, Some(&run), false);
            head(ui, "Stress over the height", "");
            height_chart(ui, &run, part, if tall { 148.0 } else { 130.0 });
            head(ui, "Finer cubes", "");
            finer_chart(ui, &run, if tall { 130.0 } else { 104.0 });
            head(ui, "Solver", "");
            self.solver_chart(ui, Some(&run), if tall { 112.0 } else { 92.0 });
        });
    }

    fn solver_chart(&mut self, ui: &mut Ui, run: Option<&Run>, height: f32) {
        let live = self.trace.len() > 1;
        let mut lines = Vec::new();
        if live {
            lines.push(line(self.trace.clone(), MINT).wide(1.5).name("now"));
        } else if let Some(r) = run {
            let steps = |t: &[f64]| t.iter().enumerate().map(|(i, v)| [(i + 1) as f64, *v]).collect::<Vec<_>>();
            if let Some(x) = r.rough.as_ref().filter(|x| x.trace.len() > 1) {
                lines.push(line(steps(&x.trace), GREY_LINE).name("averaged").end("averaged"));
            }
            if let Some(x) = r.finest().filter(|x| x.trace.len() > 1) {
                lines.push(line(steps(&x.trace), REAL).name("real").end("real"));
            }
        }
        let last = lines.iter().filter_map(|l| l.points.last()).map(|p| p[0]).fold(10.0, f64::max);
        let mut c = chart(
            Axis::new(0.0, 1.02 * last, "steps").hover(|v| num(v, 0)),
            Axis::new(1e-7, 1.0, if live { "force not yet balanced, running" } else { "force not yet balanced" })
                .log()
                .at(&[1e-6, 1e-4, 1e-2, 1.0])
                .hover(|v| format!("{v:.1e}")),
        );
        c.right = 54.0;
        c.lines = lines;
        c.show(ui, height);
    }

    // ---- right: walls

    fn walls_side(&mut self, ui: &mut Ui) {
        let Some(s) = self.state.clone() else { return };
        let mut run = None;
        let h = head(ui, "Wall thickness, measured", "");
        let edge = h.right() - 9.0;
        let field = Rect::from_min_max(pos2(edge - 52.0, h.center().y - 9.5), pos2(edge, h.center().y + 9.5));
        write(ui.painter(), pos2(field.left() - 6.0, h.center().y), Align::Max, "nozzle", text(), MID);
        if let Some(v) = number(ui, field, "nozzle", s.plan.nozzle, 2, 0.05) {
            run = Some(format!("check nozzle {}", short(v)));
        }
        let tall = ui.available_height() > 560.0;
        ScrollArea::vertical().id_salt("walls side").auto_shrink([false, false]).show(ui, |ui| {
            self.histogram(ui, &s, if tall { 196.0 } else { 132.0 }, true);
            gap(ui, 4.0);
            let Some(w) = s.walls.clone() else {
                note(ui, "The walls are being measured.");
                return;
            };
            self.wall_facts(ui, &s, &w);
            gap(ui, 4.0);
            if w.places.is_empty() {
                return;
            }
            head(ui, "Thinnest places", "click to fly there");
            let places = w.thinnest(12, s.plan.size);
            let fields = self.result().and_then(|r| r.fields.clone());
            let hits = table(
                ui,
                "places",
                &[col("#", 28.0), col("x  y  z", 112.0), col("Wall", 0.0), col("Set", 0.0), col("MPa", 0.0)],
                places.len(),
                Way { scroll: false, sorted: None, pick: true },
                |i| if self.spot == Some(i) { Tone::Chosen } else { Tone::Plain },
                |i, c| {
                    let p = &places[i];
                    match c {
                        0 => Entry::new((i + 1).to_string()),
                        1 => Entry::new(p.at.map(|v| format!("{:>4}", num(v, 0))).join(" ")),
                        2 => Entry::new(num(p.wall, 2)),
                        3 => Entry::low(num(p.wanted, 2)),
                        _ => fields.as_ref().map_or(Entry::low("–"), |f| Entry::new(num(f.stress_at(p.at), 1))),
                    }
                },
            );
            if let Some(i) = hits.row {
                let at = places[i].at;
                self.spot = Some(i);
                self.cut = crate::scene::Cut { on: true, axis: 1, at: at[1], flip: false };
                self.sweep = None;
                self.work.cam.target = at;
                self.work.cam.dist = self.work.cam.dist.min(0.5 * self.work.home.dist);
            }
        });
        if let Some(c) = run {
            self.run(&c);
        }
    }

    fn wall_facts(&mut self, ui: &mut Ui, s: &State, w: &latticewright_engine::walls::Walls) {
        let warn = |b: bool| if b { WARN } else { INK };
        if !w.places.is_empty() {
            let mut all: Vec<f64> = w.places.iter().map(|p| p.wall).collect();
            all.sort_by(f64::total_cmp);
            let mut off: Vec<f64> = w.places.iter().map(|p| 100.0 * p.wall / p.wanted).collect();
            off.sort_by(f64::total_cmp);
            let at = |v: &[f64], q: f64| v[((v.len() - 1) as f64 * q) as usize];
            let (one, two) = (100.0 * w.below(w.line()), 100.0 * w.below(2.0 * w.line()));
            pair(ui, "Walls measured", &count(w.places.len() as f64), "");
            pair_in(ui, "Thinnest", &num(all[0], 2), "mm", warn(all[0] < w.line()));
            pair(ui, "Half of the walls are under", &num(at(&all, 0.5), 2), "mm");
            pair_in(ui, &format!("Under one line, {} mm", num(w.line(), 2)), &num(one, 1), "%", warn(one > 0.5));
            pair(ui, &format!("Under two lines, {} mm", num(2.0 * w.line(), 2)), &num(two, 1), "%");
            pair(ui, "Measured against set, middle", &num(at(&off, 0.5), 1), "%");
            pair(ui, "95 % of them within", &format!("{} to {}", num(at(&off, 0.025), 1), num(at(&off, 0.975), 1)), "%");
            pair(ui, "Lattice that overhangs 45°", &num(100.0 * w.hangs, 0), "%");
        }
        let v: f64 = w.hollows.iter().map(|h| h.volume).sum();
        pair_in(
            ui,
            "Closed hollows",
            &w.hollows.len().to_string(),
            &if v > 0.0 { format!("{} cm³", num(v * 1e-3, 1)) } else { "powder gets out".into() },
            warn(!w.hollows.is_empty()),
        );
        pair_in(ui, "Loose pieces", &w.loose.0.to_string(), &format!("in {} mm cubes", short((w.step * 100.0).round() / 100.0)), warn(w.loose.0 > 0));
        if w.places.is_empty() && s.plan.inside != Inside::Lattice {
            note(ui, "This part has no lattice, so there are no walls to measure.");
        }
        if !w.hollows.is_empty() {
            note(ui, "Closed hollows are fine for a filament printer. For powder or resin, click a face and leave its skin open.");
        }
    }
}

/// Buttons that can be on or off, each for itself.
fn toggles(ui: &mut Ui, what: &str, r: Rect, labels: &[&str], on: &[bool]) -> Option<usize> {
    let w = (r.width() - 1.0) / labels.len() as f32;
    ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), r.center().y - 10.0), pos2(r.right(), r.center().y + 10.0)), 0.0, G0);
    let mut hit = None;
    for (i, l) in labels.iter().enumerate() {
        let b = Rect::from_min_size(pos2(r.left() + 1.0 + i as f32 * w, r.center().y - 9.0), vec2(w - 1.0, 18.0));
        let a = ui.interact(b, ui.scope_id().with(("toggle", *l)), Sense::click());
        a.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on[i], format!("{what}: {l}")));
        let (fill, ink) = match (on[i], a.hovered()) {
            (true, _) => (LIGHT, ON_LIGHT),
            (_, true) => (G3, INK),
            _ => (G2, MID),
        };
        ui.painter().rect_filled(b, 0.0, fill);
        if a.has_focus() {
            ui.painter().rect_stroke(b, 0.0, Stroke::new(1.0, MINT), StrokeKind::Inside);
        }
        write(ui.painter(), b.center(), Align::Center, l, text(), ink);
        if a.clicked() {
            hit = Some(i);
        }
    }
    hit
}

/// What stands next to the pointer.
fn hint(h: &Hit, s: &State) -> [String; 2] {
    let mut what = match (h.wall, h.face) {
        (Some([wall, share]), _) => format!("lattice wall {} mm, density {} %", num(wall, 2), num(100.0 * share, 0)),
        (None, 0) if s.plan.inside == Inside::Solid => "solid material".into(),
        (None, 0) => "skin or solid zone".into(),
        (None, f) => format!("face {f}, {}", s.part.faces.get(f as usize - 1).map_or("", |f| &f.name)),
    };
    if let Some(v) = h.stress {
        what += &format!(", stress {} MPa", num(v, 1));
    }
    let [x, y, z] = h.at.map(|v| num(v, 1));
    [what, format!("x {x}  y {y}  z {z} mm")]
}

fn tip(p: &egui::Painter, place: Rect, at: Pos2, lines: &[String; 2]) {
    let a = galley(p, &lines[0], text(), INK);
    let b = galley(p, &lines[1], mono(), MID);
    let size = vec2(a.size().x.max(b.size().x) + 16.0, 42.0);
    let x = if at.x + 14.0 + size.x > place.right() - 4.0 { at.x - 10.0 - size.x } else { at.x + 14.0 };
    let y = (at.y + 14.0).min(place.bottom() - size.y - 4.0);
    let r = Rect::from_min_size(pos2(x.max(place.left() + 4.0), y), size);
    p.rect_filled(r, 0.0, Color32::from_gray(0x10));
    p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(0x4a)), StrokeKind::Inside);
    p.galley(r.min + vec2(8.0, 4.0), a, INK);
    p.galley(r.min + vec2(8.0, 22.0), b, MID);
}

fn moved(v: Option<f64>) -> usize {
    v.map_or(3, digits)
}

/// The averaged material next to the real lattice.
fn result_table(ui: &mut Ui, run: Option<&Run>, short_one: bool) {
    let Some(r) = run else {
        note(ui, "Not calculated with these settings yet. Solve gives a first answer in seconds, Prove calculates the real walls.");
        return;
    };
    let c = r.worst();
    let (a, f) = (r.rough.as_ref(), r.finest());
    let m = &r.plan.material;
    let dash = || Entry::low("–");
    let number = |v: Option<f64>, digits: usize| v.map_or(dash(), |v| Entry::new(num(v, digits)));
    let real = match (r.movement(), f) {
        (Some(g), _) => {
            let [v, d] = crate::views::with_range(&g);
            Entry::new(v).more(d)
        }
        (None, Some(x)) => Entry::new(num(x.movement[c], digits(x.movement[c]))),
        _ => Entry::low("not solved"),
    };
    let safe = r.safety();
    let ink = |e: Entry, v: Option<f64>| match v {
        Some(v) if v < 1.0 => e.ink(BAD),
        Some(v) if v < 1.5 => e.ink(WARN),
        _ => e,
    };
    let rest = f.map(|x| len(add(x.support.get(c).copied().unwrap_or([0.0; 3]), r.plan.cases.get(c).map_or([0.0; 3], |k| k.force()))));
    let mut rows: Vec<(&str, &str, Entry, Entry, bool)> =
        vec![("Movement", "mm", number(a.map(|x| x.movement[c]), moved(a.map(|x| x.movement[c]))), real, true)];
    if !short_one {
        rows.push(("at the finest cubes", "mm", Entry::default(), number(f.map(|x| x.movement[c]), moved(f.map(|x| x.movement[c]))), false));
    }
    rows.push(("Highest stress", "MPa", number(a.map(|x| x.nearly_all), 1), number(f.map(|x| x.stresses.nearly_all), 1), false));
    if !short_one {
        rows.push(("99 % are under", "MPa", number(a.map(|x| x.most), 1), number(f.map(|x| x.stresses.most), 1), false));
        rows.push(("Single peak", "MPa", number(a.map(|x| x.peak), 1), number(f.map(|x| x.stresses.peak), 1), false));
    }
    rows.push(("Pull on layers", "MPa", Entry::default(), number(f.map(|x| x.pulls.nearly_all), 1), false));
    rows.push(("Safety, wall", "", number(a.map(|x| m.strength / x.nearly_all), 1), ink(number(safe.map(|s| s.bending), 1), safe.map(|s| s.bending)), false));
    rows.push(("Safety, layers", "", Entry::default(), ink(number(safe.map(|s| s.layers), 1), safe.map(|s| s.layers)), true));
    if !short_one {
        rows.push(("Force not carried", "N", Entry::default(), number(rest, 3), false));
        rows.push(("Cubes", "", number(a.map(|_| 0.0), 0), Entry::default(), false));
        if let Some(l) = rows.last_mut() {
            l.2 = a.map_or(dash(), |x| Entry::new(count(x.cubes as f64)));
            l.3 = f.map_or(dash(), |x| Entry::new(count(x.cubes as f64)));
        }
        rows.push(("Edge of a cube", "mm", a.map_or(dash(), |x| Entry::new(short(x.h))), f.map_or(dash(), |x| Entry::new(short(x.h))), false));
        rows.push(("Steps of the solver", "", number(a.map(|x| x.trace.len() as f64), 0), number(f.map(|x| x.trace.len() as f64), 0), false));
        rows.push(("Time", "", a.map_or(dash(), |x| Entry::new(time(x.seconds))), f.map_or(dash(), |x| Entry::new(time(x.seconds))), false));
    }
    let (w, v) = if narrow(ui) { (62.0, 88.0) } else { (74.0, 100.0) };
    table(
        ui,
        "result",
        &[words("", 0.0), col("Averaged", w), col("Real lattice", v)],
        rows.len(),
        Way::default(),
        |i| if rows[i].4 { Tone::Raised } else { Tone::Plain },
        |i, c| match c {
            0 => Entry::mid(rows[i].0).more(rows[i].1),
            1 => rows[i].2.clone(),
            _ => rows[i].3.clone(),
        },
    );
}

fn height_chart(ui: &mut Ui, r: &Run, (lo, hi): (f64, f64), height: f32) {
    let points = |s: &[f64], bottom: f64| s.iter().enumerate().map(|(i, v)| [bottom + 2.0 * i as f64 + 1.0, *v]).filter(|p| p[1] > 0.0).collect::<Vec<_>>();
    let a = r.rough.as_ref().map(|x| points(&x.slices, x.bottom)).unwrap_or_default();
    let f = r.finest().map(|x| points(&x.slices, x.bottom)).unwrap_or_default();
    let top = a.iter().chain(&f).map(|p| p[1]).fold(1.0, f64::max);
    let mut c = chart(Axis::new(lo, hi, "height z in mm").hover(|v| num(v, 0)), Axis::new(0.0, 1.08 * top, "stress, 99 % of each slice, MPa"));
    c.key = Vec::new();
    if !f.is_empty() {
        c.key.push((REAL, "real lattice", false));
    }
    c.key.push((GREY_LINE, "averaged", false));
    c.lines.push(line(a, GREY_LINE).name("averaged"));
    c.lines.push(line(f, REAL).wide(1.75).name("real lattice"));
    c.show(ui, height);
}

/// Movement over the size of the cubes, and where it goes.
fn finer_chart(ui: &mut Ui, r: &Run, height: f32) {
    let c = r.worst();
    let averaged = r.rough.as_ref().map(|x| x.movement[c]);
    let real: Vec<[f64; 2]> = r.real.iter().map(|x| [x.h, x.movement[c]]).collect();
    if real.is_empty() {
        note(ui, "Press Prove. It calculates the real walls in two sizes of cubes, and the way from one to the other says how far off the result still is.");
        return;
    }
    let g = r.movement();
    let all: Vec<f64> = averaged.into_iter().chain(real.iter().map(|p| p[1])).chain(g.iter().flat_map(|g| [g.value - g.range, g.value + g.range])).collect();
    let (lo, hi) = all.iter().fold((f64::MAX, f64::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
    let d = ((hi - lo) * 0.3).max(0.02 * hi);
    let wide = 1.12 * real.iter().map(|p| p[0]).fold(0.0, f64::max);
    let few = places(0.5 * (hi - lo));
    let mut k = chart(
        Axis::new(0.0, wide, "edge of a cube, mm"),
        Axis::new(lo - d, hi + d, "movement at the load, mm").text(move |v| num(v, few)).hover(|v| num(v, digits(v))),
    );
    k.right = 14.0;
    if let Some(a) = averaged {
        k.level.push(mark(a, GREY_LINE).label("averaged").before());
    }
    if let (Some(g), Some(fine)) = (g, r.finest()) {
        let (h, v) = (fine.h, fine.movement[c]);
        k.lines.push(line((0..=24).map(|i| i as f64 / 24.0 * wide).map(|x| [x, g.value - (g.value - v) * (x / h).powf(1.25)]).collect(), REAL).dashed());
        k.lines.push(line(vec![[0.004 * wide, g.value - g.range], [0.004 * wide, g.value + g.range]], REAL).wide(1.5));
        k.dots.push(dot(0.0, g.value, Color32::from_gray(0x28)).radius(3.2).ring(REAL).label(crate::views::with_range(&g).join(" "), 12.0, -1.0).bright());
    }
    for p in &real {
        k.dots.push(dot(p[0], p[1], REAL).radius(3.2).label(num(p[1], 3), -14.0, 11.0));
    }
    k.show(ui, height);
}
