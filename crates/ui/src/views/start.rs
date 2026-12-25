//! The first page: open something, see what is possible, know the limits.

use crate::desk::{Desk, View};
use crate::gpu::Register;
use crate::scene::{Cut, Look};
use crate::theme::*;
use crate::views::{cell_name, movement, wall_text};
use crate::widgets::*;
use egui::{Align, Rect, Ui, pos2, vec2};
use latticewright_engine::lattice::Map;
use latticewright_engine::part::EXAMPLES;
use latticewright_engine::session::{State, short};
use latticewright_engine::vec3::*;

const WAY: [&str; 6] = [
    "Open a part. Say how thick the skin is",
    "Click where it is held and pushed",
    "Choose a cell. Autograde sets the walls",
    "Prove it on the real lattice, read the ±",
    "Check the walls against your nozzle",
    "Export 3MF or STL",
];

const FIRST: [&str; 6] = ["open example bracket", "lattice diamond cell 8", "autograde weight 62", "prove", "cut y 4", "export bracket.3mf"];

const KEYS: [(&str, &str); 10] = [
    ("Turn", "drag"),
    ("Move", "right drag"),
    ("Closer", "wheel"),
    ("Back to the start", "double click"),
    ("Move the cut", "drag its square"),
    ("Choose a face", "click"),
    ("Views", "1 to 7"),
    ("Solve, autograde, check, prove", "F5 F6 F7 F8"),
    ("Play the movement", "Space"),
    ("Command line", "Ctrl K"),
];

/// Room around the pictures in the strip of cells, as shares of one field.
const FIELD: [f32; 2] = [10.0, 2.0];

impl Desk {
    pub(crate) fn start_view(&mut self, ui: &mut Ui, room: Rect, host: &mut dyn Register) {
        let left = Rect::from_min_size(room.min, vec2(300.0, room.height()));
        self.start_left(ui, left);
        let right = Rect::from_min_max(pos2(left.right() + 1.0, room.top()), room.max);
        let low = (0.25 * room.height()).clamp(150.0, 232.0);
        let w = (right.width() - 2.0) / 3.0;
        for i in 0..3 {
            let r = Rect::from_min_size(pos2(right.left() + i as f32 * (w + 1.0), right.top()), vec2(w, right.height() - low - 1.0));
            self.example(ui, r, i, host);
        }
        let strip = Rect::from_min_max(pos2(right.left(), right.bottom() - low), right.max);
        self.cell_strip(ui, strip);
    }

    fn start_left(&mut self, ui: &mut Ui, rect: Rect) {
        let mut run = None;
        dock(ui, rect, "start", |ui| {
            head(ui, "Open", "or drop a file here");
            gap(ui, 9.0);
            for (label, command) in [("Part: STL, OBJ, 3MF, STEP", "open"), ("Project: .lwp", "open project")] {
                let (r, _) = strip(ui, 26.0, egui::Sense::hover());
                if wide_button(ui, r.shrink2(vec2(9.0, 0.0)), label).clicked() {
                    run = Some(command.to_string());
                }
                gap(ui, 5.0);
            }
            gap(ui, 4.0);
            head(ui, "The way through", "");
            gap(ui, 4.0);
            for (i, t) in WAY.iter().enumerate() {
                let (r, _) = strip(ui, 20.0, egui::Sense::hover());
                write(ui.painter(), pos2(r.left() + 9.0, r.center().y), Align::Min, &(i + 1).to_string(), mono(), LOW);
                write(ui.painter(), pos2(r.left() + 25.0, r.center().y), Align::Min, t, text(), MID);
            }
            gap(ui, 6.0);
            let tall = rect.height() > 700.0;
            if tall {
                head(ui, "Commands to start with", "click to run");
                gap(ui, 4.0);
                for c in FIRST {
                    let (r, a) = strip(ui, 20.0, egui::Sense::click());
                    named(&a, c);
                    if a.hovered() {
                        ui.painter().rect_filled(r, 0.0, HOVER);
                    }
                    write(ui.painter(), pos2(r.left() + 9.0, r.center().y), Align::Min, c, mono(), INK);
                    if a.clicked() {
                        run = Some(c.to_string());
                    }
                }
                gap(ui, 6.0);
            }
            head(ui, "Limits of the calculation", "");
            note(
                ui,
                "Linear and static, for the loads you set and no others. No fatigue, buckling, impact or creep. Printed parts vary: print the bend bar, load it, compare. Not for parts that protect people.",
            );
            let fit = ((ui.available_height() - 30.0) / 20.0).max(0.0) as usize;
            if fit > 3 {
                head(ui, "Mouse and keys", "");
                gap(ui, 4.0);
                for (a, b) in KEYS.into_iter().take(fit) {
                    pair(ui, a, b, "");
                }
            }
        });
        if let Some(c) = run {
            self.run(&c);
        }
    }

    fn example(&mut self, ui: &mut Ui, rect: Rect, i: usize, host: &mut dyn Register) {
        let state = self.shelf[i].clone();
        let rows = state.as_ref().map(facts);
        let count = if rect.height() < 480.0 { 6 } else { 8 };
        let mut open = false;
        dock(ui, rect, EXAMPLES[i].0, |ui| {
            let h = head(ui, EXAMPLES[i].1, "");
            open = head_button_for(ui, h, "Open", &format!("Open {}", EXAMPLES[i].1));
            let low = 20.0 * count as f32 + 11.0;
            let room = Rect::from_min_max(pos2(rect.left(), h.bottom()), pos2(rect.right(), rect.bottom() - low));
            match (&state, &mut self.gpu) {
                (Some(s), Ok(gpu)) => {
                    let look = Look { cut: Cut::for_part(&s.part), ..Look::plain(s.run().and_then(|r| r.lattice.clone()).unwrap_or(s.lattice.clone())) };
                    let stage = &mut self.start[i];
                    let steered = stage.steer(ui, room, EXAMPLES[i].0, false);
                    if steered.answer.double_clicked() {
                        open = true;
                    }
                    let scene = self.store.scene(&look, ui.ctx(), gpu.patient);
                    stage.paint(ui, &steered.lens, &scene, gpu, host);
                }
                _ => {
                    ui.painter().rect_filled(room, 0.0, egui::Color32::from_gray(0x28));
                    let t = if state.is_none() { "opening the stored results" } else { "" };
                    write(ui.painter(), room.center(), Align::Center, t, text(), MID);
                }
            }
            ui.advance_cursor_after_rect(room);
            gap(ui, 5.0);
            for (name, value, unit) in rows.iter().flatten().take(count) {
                pair(ui, name, value, unit);
            }
        });
        if open {
            self.view = View::Start;
            self.run(&format!("open example {}", EXAMPLES[i].0));
        }
    }

    /// All 20 cells in a picture that this program has drawn before.
    fn cell_strip(&mut self, ui: &mut Ui, rect: Rect) {
        let texture =
            self.strip.get_or_insert_with(|| ui.ctx().load_texture("cells", crate::views::cells::strip_picture(), egui::TextureOptions::LINEAR)).clone();
        let mut open = None;
        dock(ui, rect, "strip", |ui| {
            head(ui, "20 cells", "blocks of 2 × 2 × 2, all at 22 % density: 9 sheets, then 11 strut cells");
            let room = Rect::from_min_max(pos2(rect.left(), rect.top() + 22.0), rect.max);
            let (w, h) = (room.width() / 10.0, room.height() / 2.0);
            for (i, c) in latticewright_engine::cells::CELLS.iter().enumerate() {
                let r = Rect::from_min_size(pos2(room.left() + (i % 10) as f32 * w, room.top() + (i / 10) as f32 * h), vec2(w, h));
                let a = ui.interact(r, ui.scope_id().with(c.id), egui::Sense::click());
                named(&a, c.name);
                let p = ui.painter();
                if a.hovered() {
                    p.rect_filled(r, 0.0, HOVER);
                }
                let side = (h - 20.0).min(w) - FIELD[1];
                let place = Rect::from_center_size(pos2(r.center().x, r.top() + side / 2.0 + 1.0), vec2(side, side));
                let uv = Rect::from_min_size(pos2((i % 5) as f32 / 5.0, (i / 5) as f32 / 4.0), vec2(0.2, 0.25));
                p.image(texture.id(), place, uv, egui::Color32::WHITE);
                let font = egui::FontId::new(if w < 105.0 { 11.0 } else { text().size }, text().family);
                write(p, pos2(r.center().x, r.bottom() - FIELD[0]), Align::Center, c.name, font, egui::Color32::from_gray(0xc4));
                if a.clicked() {
                    open = Some(i);
                }
            }
        });
        if let Some(i) = open {
            self.lab.cells[0] = i;
            self.show_view(View::Cells);
        }
    }
}

/// What is known about an example with its stored results.
fn facts(s: &State) -> Vec<(&'static str, String, String)> {
    let p = &s.part;
    let size = sub(p.hi, p.lo);
    let force: f64 = s.plan.cases.first().map_or(0.0, |c| c.pushes.iter().map(|f| len(f.force)).sum());
    let mut out = vec![("Size", size.map(|v| num(v, 0)).join(" × "), "mm".into()), ("Load", num(force, 0), "N".into())];
    let Some(r) = s.run() else {
        out.push(("Lattice", "not calculated yet".into(), String::new()));
        return out;
    };
    let laid = match r.plan.map {
        Map::Box => "in rows".to_string(),
        Map::Cylinder { count, .. } | Map::Sphere { count, .. } => format!("{count} around"),
    };
    out.push(("Lattice", format!("{} {} mm, {laid}", cell_name(&r.plan.cell), short(r.plan.size)), String::new()));
    out.push(("Wall", wall_text(r).replace('…', "to"), "mm".into()));
    out.push(("Weight", format!("{} to {}", num(r.solid_grams, 1), num(r.grams, 1)), "g".into()));
    out.push((if r.real.is_empty() { "Movement, averaged" } else { "Movement, real lattice" }, movement(r), "mm".into()));
    let even = s.runs.iter().find(|e| latticewright_engine::study::is_twin(e, r));
    let gain = even.and_then(|e| {
        // On equal cubes, because both estimates have an error of their own.
        let (a, b) = (r.finest().map(|x| x.movement[r.worst()]), e.finest().map(|x| x.movement[r.worst()]));
        let coarse = |r: &latticewright_engine::study::Run| r.rough.as_ref().map(|x| x.movement[r.worst()]);
        a.zip(b).or(coarse(r).zip(coarse(e)))
    });
    if let Some((a, b)) = gain {
        out.push(("Against even walls", format!("{} %", num(100.0 * (a / b - 1.0), 0)), "movement, this load".into()));
    }
    if let Some(s) = r.safety() {
        out.push(("Safety", num(s.least(), 1), if s.layers < s.bending { "in the layers".into() } else { "in the wall".into() }));
    }
    out
}
