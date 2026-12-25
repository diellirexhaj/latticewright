//! All results in a table, and two of them side by side.

use crate::bars::narrow;
use crate::chart::{Axis, chart, dot, line};
use crate::desk::{Desk, View};
use crate::gpu::{Mode, Register};
use crate::scene::Look;
use crate::stage::{axes, legend, ruler, word};
use crate::theme::*;
use crate::views::{cell_name, places, wall_text, with_range};
use crate::widgets::*;
use egui::{Align, Color32, Rect, Ui, pos2, vec2};
use latticewright_engine::lattice::Inside;
use latticewright_engine::session::{digits, short};
use latticewright_engine::study::{Real, Run};
use latticewright_engine::vec3::len;
use std::sync::Arc;

const COLS: [Col; 15] = [
    col("#", 30.0),
    words("Run", 104.0),
    words("Cell", 92.0),
    col("Size", 46.0),
    col("Wall mm", 92.0),
    col("Weight g", 66.0),
    col("Saved", 54.0),
    col("Averaged mm", 92.0),
    col("Real mm", 62.0),
    col("±", 44.0),
    col("Stress MPa", 80.0),
    col("Layers MPa", 82.0),
    col("Safety", 86.0),
    col("Voxels", 66.0),
    col("Time", 70.0),
];
/// Left out one after the other when the window gets smaller.
const LESS: [usize; 6] = [3, 13, 6, 14, 11, 9];

fn averaged(r: &Run) -> Option<f64> {
    r.rough.as_ref().map(|x| x.movement[r.worst()])
}

/// Movement on the real walls: the estimate, or the only size there is.
fn real(r: &Run) -> Option<f64> {
    r.movement().map(|g| g.value).or(r.finest().map(|x| x.movement[r.worst()]))
}

fn seconds(r: &Run) -> f64 {
    r.real.iter().map(|x| x.seconds).sum::<f64>() + if r.real.is_empty() { r.rough.as_ref().map_or(0.0, |x| x.seconds) } else { 0.0 }
}

fn sort_key(r: &Run, col: usize) -> f64 {
    let f = r.finest();
    match col {
        0 => r.number as f64,
        3 => {
            if r.plan.inside == Inside::Lattice {
                r.plan.size
            } else {
                0.0
            }
        }
        4 => r.walls[0],
        5 => r.grams,
        6 => 1.0 - r.grams / r.solid_grams,
        7 => averaged(r).unwrap_or(f64::MAX),
        8 => real(r).unwrap_or(f64::MAX),
        9 => r.movement().map_or(f64::MAX, |g| g.range),
        10 => f.map_or(0.0, |x| x.stresses.nearly_all),
        11 => f.map_or(0.0, |x| x.pulls.nearly_all),
        12 => r.safety().map_or(0.0, |s| s.least()),
        13 => f.map_or(0.0, |x| x.cubes as f64),
        _ => seconds(r),
    }
}

fn entry(r: &Run, col: usize, most: [f64; 2], mark: &str) -> Entry {
    let f = r.finest();
    let lattice = r.plan.inside == Inside::Lattice;
    let none = || Entry::low("–");
    match col {
        0 => Entry::new(format!("{}{mark}", r.number)),
        1 => Entry::new(r.title()),
        2 => Entry::new(if lattice { cell_name(&r.plan.cell) } else { "–" }),
        3 => {
            if lattice {
                Entry::new(num(r.plan.size, 1))
            } else {
                none()
            }
        }
        4 => Entry::new(wall_text(r)),
        5 => Entry::new(num(r.grams, 1)).bar(52.0 * r.grams / most[0]),
        6 => Entry::new(format!("{} %", num(100.0 * (1.0 - r.grams / r.solid_grams), 0))),
        7 => averaged(r).map_or(none(), |v| Entry::new(num(v, digits(v))).bar(70.0 * v / most[1])),
        8 => real(r).map_or(Entry::low("coarse"), |v| Entry::new(r.movement().map_or(num(v, digits(v)), |g| with_range(&g)[0].clone()))),
        9 => r.movement().map_or(none(), |g| Entry::new(with_range(&g)[1].trim_start_matches('±'))),
        10 => match (f, &r.rough) {
            (Some(x), _) => Entry::new(num(x.stresses.nearly_all, 1)),
            (None, Some(x)) => Entry::low(num(x.nearly_all, 1)),
            _ => none(),
        },
        11 => f.map_or(none(), |x| Entry::new(num(x.pulls.nearly_all, 1))),
        12 => match (r.safety(), &r.rough) {
            (Some(s), _) => Entry::new(factor(s.least())).more(if s.layers < s.bending { "layers" } else { "wall" }),
            (None, Some(x)) => Entry::low(factor(r.plan.material.strength / x.nearly_all)).more("coarse"),
            _ => none(),
        },
        13 => match (f, &r.rough) {
            (Some(x), _) => Entry::new(count(x.cubes as f64)),
            (None, Some(x)) => Entry::low(count(x.cubes as f64)),
            _ => none(),
        },
        _ => Entry::new(time(seconds(r)).replace(" min", "")),
    }
}

impl Desk {
    pub(crate) fn runs_table(&mut self, ui: &mut Ui) {
        let Some(s) = self.state.clone() else { return };
        let mut show: Vec<usize> = (0..COLS.len()).collect();
        for c in LESS {
            if show.iter().map(|c| COLS[*c].width).sum::<f32>() <= ui.available_width() {
                break;
            }
            show.retain(|s| *s != c);
        }
        let cols: Vec<Col> = show.iter().map(|c| COLS[*c].clone()).collect();
        let (by, up) = self.sorted;
        let mut runs: Vec<&Arc<Run>> = s.runs.iter().collect();
        runs.sort_by(|a, b| {
            let o = match by {
                1 => a.title().cmp(&b.title()),
                2 => a.plan.cell.cmp(&b.plan.cell),
                _ => sort_key(a, by).total_cmp(&sort_key(b, by)),
            };
            if up { o } else { o.reverse() }
        });
        let most = [runs.iter().map(|r| r.grams).fold(1e-9, f64::max), runs.iter().filter_map(|r| averaged(r)).fold(1e-9, f64::max)];
        // Settings that nobody has calculated yet stand below the results.
        let draft = s.changed || s.current.is_none();
        let compare = self.view == View::Runs;
        let pair = self.pair;
        let mark = |n: usize| match (compare, n) {
            (true, n) if n == pair[0] => " A",
            (true, n) if n == pair[1] => " B",
            _ => "",
        };
        let rows = runs.len() + usize::from(draft);
        let way = Way { scroll: true, sorted: show.iter().position(|c| *c == by), pick: true };
        let hits = table(
            ui,
            "runs",
            &cols,
            rows,
            way,
            |i| match runs.get(i) {
                Some(r) if compare && pair.contains(&r.number) => Tone::Chosen,
                Some(r) if !compare && !draft && s.current == Some(r.number) => Tone::Chosen,
                None if !compare => Tone::Chosen,
                _ => Tone::Plain,
            },
            |i, c| match runs.get(i) {
                Some(r) => entry(r, show[c], most, mark(r.number)),
                None => match show[c] {
                    0 => Entry::new("*"),
                    1 => Entry::new("Draft"),
                    2 if s.plan.inside == Inside::Lattice => Entry::new(cell_name(&s.plan.cell)),
                    3 if s.plan.inside == Inside::Lattice => Entry::new(num(s.plan.size, 1)),
                    4 if self.facts.walls[1] > 0.0 => {
                        let [a, b] = self.facts.walls;
                        Entry::new(if b - a < 0.01 { num(a, 2) } else { format!("{} … {}", num(a, 2), num(b, 2)) })
                    }
                    5 => Entry::new(num(s.grams, 1)).bar(52.0 * s.grams / most[0]),
                    7 => Entry::low("not solved"),
                    _ => Entry::low("–"),
                },
            },
        );
        if let Some(h) = hits.head {
            let c = show[h];
            self.sorted = if by == c { (c, !up) } else { (c, true) };
        }
        if let Some(r) = hits.row.and_then(|i| runs.get(i)) {
            let n = r.number;
            if !compare {
                self.run(&format!("run {n}"));
            } else if ui.input(|i| i.modifiers.shift || i.modifiers.command) {
                self.pair[0] = n;
            } else {
                self.pair[1] = n;
            }
        }
    }

    pub(crate) fn runs_view(&mut self, ui: &mut Ui, room: Rect, host: &mut dyn Register) {
        let small = narrow(ui);
        let (wide, low) = if small { (300.0, 214.0) } else { (372.0, 236.0) };
        let low = if room.height() > 800.0 { low + 0.2 * (room.height() - 800.0) } else { low };
        let right = Rect::from_min_max(pos2(room.right() - wide, room.top()), room.max);
        let left = Rect::from_min_max(room.min, pos2(right.left() - 1.0, room.bottom() - low - 1.0));
        let w = (left.width() - 1.0) / 2.0;
        for i in 0..2 {
            let r = Rect::from_min_size(pos2(left.left() + i as f32 * (w + 1.0), left.top()), vec2(w, left.height()));
            self.side(ui, r, i, host);
        }
        dock(ui, right, "difference", |ui| self.difference(ui, small));
        let bottom = Rect::from_min_max(pos2(room.left(), left.bottom() + 1.0), pos2(right.left() - 1.0, room.bottom()));
        dock(ui, bottom, "all runs", |ui| {
            head(ui, "Runs", if small { "click: B, shift: A" } else { "click: B, shift click: A" });
            self.runs_table(ui);
        });
    }

    /// One of the two parts that are compared. Both turn together.
    fn side(&mut self, ui: &mut Ui, rect: Rect, i: usize, host: &mut dyn Register) {
        let run = self.state.as_ref().and_then(|s| s.number(self.pair[i])).cloned();
        let nozzle = self.state.as_ref().map_or(0.4, |s| s.plan.nozzle);
        // Both get the same colours, otherwise the pictures could not be compared.
        let scale = {
            let both: Vec<&Run> = self.pair.iter().filter_map(|n| self.state.as_ref()?.number(*n)).map(|r| &**r).collect();
            self.scale(&both)
        };
        let mut colour = None;
        dock(ui, rect, ["A", "B"][i], |ui| {
            let h = head(ui, "", "");
            let labels = ["Resin", "Stress", "Walls"];
            let room = if i == 0 { rect.width() - switch_width(ui, &labels) - 16.0 } else { rect.width() - 18.0 };
            let name = run.as_ref().map_or("no result".into(), |r| {
                let cell = if r.plan.inside == Inside::Lattice { format!(", {}", cell_name(&r.plan.cell)) } else { String::new() };
                format!("run {}, {}{cell}", r.number, r.title())
            });
            let y = h.center().y;
            let x = h.left() + 9.0 + write(ui.painter(), pos2(h.left() + 9.0, y), Align::Min, ["A", "B"][i], medium(), INK) + 8.0;
            let name = fitted(ui.painter(), &name, medium(), room - 24.0);
            write(ui.painter(), pos2(x, y), Align::Min, &name, medium(), INK);
            if i == 0 {
                let on = match self.colour {
                    Mode::Stress => 1,
                    Mode::Walls => 2,
                    _ => 0,
                };
                let left = pos2(h.right() - switch_width(ui, &labels), y);
                colour = switch(ui, "Colour", left, None, &labels, Some(on)).map(|c| ["resin", "stress", "walls"][c]);
            }
            let place = Rect::from_min_max(pos2(rect.left(), h.bottom()), rect.max);
            let lattice = run.as_ref().and_then(|r| r.lattice.clone());
            let (Some(run), Some(lattice), Ok(gpu)) = (&run, lattice, &mut self.gpu) else {
                ui.painter().rect_filled(place, 0.0, Color32::from_gray(0x28));
                write(ui.painter(), place.center(), Align::Center, if run.is_some() { "putting the walls in their places" } else { "" }, text(), MID);
                return;
            };
            let mode = if self.colour == Mode::Stress && run.fields.is_none() { Mode::Resin } else { self.colour };
            let look = Look {
                fields: run.fields.clone(),
                mode,
                scale,
                limit: if mode == Mode::Walls { super::one_line(nozzle) } else { 0.0 },
                cut: self.cut,
                up: run.plan.upright(),
                layer: 0.5 * run.plan.nozzle,
                ..Look::plain(lattice)
            };
            let stage = &mut self.compared[i];
            let steered = stage.steer(ui, place, ["part A", "part B"][i], false);
            let scene = self.store.scene(&look, ui.ctx(), gpu.patient);
            stage.paint(ui, &steered.lens, &scene, gpu, host);
            let cam = stage.cam;
            if steered.moved {
                self.compared[1 - i].cam = cam;
            }
            let p = &ui.painter().with_clip_rect(place);
            axes(p, &steered.lens);
            if i == 1 {
                legend(p, place, mode, scale, None)
            } else {
                ruler(p, &steered.lens, Some(74.0))
            }
            word(p, place.min + vec2(14.0, 15.0), Align::Min, &source(run, mode), INK);
        });
        if let Some(c) = colour {
            self.run(&format!("colour {c}"));
        }
    }

    fn difference(&mut self, ui: &mut Ui, small: bool) {
        let get = |i: usize| self.state.as_ref().and_then(|s| s.number(self.pair[i])).cloned();
        let (a, b) = (get(0), get(1));
        let fair = a.as_ref().zip(b.as_ref()).is_none_or(|(a, b)| a.plan.same_loads(&b.plan));
        head(ui, "Difference", if fair { "A is 100 %" } else { "other forces or supports" });
        let (Some(a), Some(b)) = (a, b) else {
            note(ui, "Two results are needed. Click one in the table below for B, with shift for A.");
            return;
        };
        let mut rows = rows(&a, &b);
        if !fair {
            rows.iter_mut().for_each(|r| r.less = None);
        }
        // Without room for the word, the change itself takes its colour.
        let mut cols = vec![words("", 0.0), col("A", 62.0), col("B", 62.0), col("B to A", 58.0), words("", 52.0)];
        if small {
            cols = vec![words("", 0.0), col("A", 48.0), col("B", 48.0), col("B to A", 54.0)];
        }
        table(
            ui,
            "difference",
            &cols,
            rows.len(),
            Way::default(),
            |i| if rows[i].strong { Tone::Raised } else { Tone::Plain },
            |i, c| {
                let r = &rows[i];
                let change = r.change();
                match c {
                    0 if r.title => Entry::low(r.name),
                    0 => Entry::mid(r.name).more(r.unit),
                    _ if r.title => Entry::default(),
                    1 => Entry::new(r.a.map_or("–".into(), |v| num(v, r.digits))),
                    2 => Entry::new(r.b.map_or("–".into(), |v| num(v, r.digits))),
                    3 => {
                        let e = Entry::new(change.map_or("–".into(), |d| format!("{}{} %", if d > 0.5 { "+" } else { "" }, num(d, 0))));
                        let better = change.zip(r.less).is_some_and(|(d, less)| d.abs() >= 0.5 && (d < 0.0) == less);
                        if small && better { e.ink(MINT) } else { e }
                    }
                    _ => match (change, r.less) {
                        (Some(d), Some(less)) if d.abs() >= 0.5 => {
                            if (d < 0.0) == less {
                                Entry::new("better").ink(MINT)
                            } else {
                                Entry::low("worse")
                            }
                        }
                        _ => Entry::default(),
                    },
                }
            },
        );
        let left = ui.available_height();
        let charts = if small || left < 330.0 { 1.0 } else { 2.0 };
        let each = (left - 22.0 * charts) / charts;
        if charts > 1.0 {
            head(ui, "How much is above a stress", "real lattice");
            above(ui, &a, &b, each);
        }
        if each > 90.0 {
            let left_out = self.state.as_ref().is_some_and(|s| s.runs.iter().any(|r| !r.plan.same_loads(&a.plan)));
            head(ui, "Weight against movement", if left_out { "only runs loaded like A" } else { "click a point: B" });
            self.front(ui, each, &a);
        }
    }

    /// Every result as a point: light and stiff is down on the left.
    fn front(&mut self, ui: &mut Ui, height: f32, like: &Run) {
        let Some(s) = self.state.clone() else { return };
        let runs: Vec<&Arc<Run>> = s
            .runs
            .iter()
            .filter(|r| averaged(r).is_some() && r.plan.same_loads(&like.plan) && (r.plan.inside == Inside::Lattice || self.pair.contains(&r.number)))
            .collect();
        if runs.is_empty() {
            return;
        }
        let at = |r: &Run| [r.grams, averaged(r).unwrap_or(0.0)];
        let mut best: Vec<[f64; 2]> = runs.iter().map(|r| at(r)).collect();
        let all = best.clone();
        best.retain(|p| all.iter().all(|q| q == p || q[0] > p[0] || q[1] > p[1]));
        best.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let ends = |v: &[f64], lo: f64, hi: f64| {
            let (a, b) = v.iter().fold((f64::MAX, f64::MIN), |m, x| (m.0.min(*x), m.1.max(*x)));
            // Results that are nearly the same should look nearly the same.
            let least = 0.05 * b.abs().max(1e-3);
            let (a, b) = if b - a < least { (0.5 * (a + b - least), 0.5 * (a + b + least)) } else { (a, b) };
            ((a - lo * (b - a)).max(0.0), b + hi * (b - a))
        };
        let guesses: Vec<(f64, f64, f64, usize)> = runs.iter().filter_map(|r| r.movement().map(|g| (r.grams, g.value, g.range, r.number))).collect();
        let xs: Vec<f64> = all.iter().map(|p| p[0]).collect();
        let ys: Vec<f64> = all.iter().map(|p| p[1]).chain(guesses.iter().flat_map(|g| [g.1 - g.2, g.1 + g.2])).collect();
        let ((x0, x1), (y0, y1)) = (ends(&xs, 0.15, 0.18), ends(&ys, 0.12, 0.2));
        let few = if y1 - y0 < 1.0 { places(0.5 * (y1 - y0)) } else { 1 };
        let mut c = chart(Axis::new(x0, x1, "weight g"), Axis::new(y0, y1, "movement mm").text(move |v| num(v, few)));
        (c.right, c.apart) = (16.0, true);
        c.lines.push(line(best, GREEN_LINE).dashed().name("best"));
        for (x, v, d, _) in &guesses {
            c.lines.push(line(vec![[*x, v - d], [*x, v + d]], REAL).wide(1.5));
        }
        for r in &runs {
            let [x, y] = at(r);
            let k = self.pair.iter().position(|n| *n == r.number);
            let label = format!("{}{}", r.number, ["", " A", " B"][k.map_or(0, |k| k + 1)]);
            let tip = format!(
                "run {}, {}{}",
                r.number,
                r.title(),
                if r.plan.inside == Inside::Lattice { format!(", {}", cell_name(&r.plan.cell)) } else { String::new() }
            );
            let d = dot(x, y, Color32::from_rgb(0xd0, 0xc9, 0xbb)).radius(3.5).label(label, 9.0, 0.0).tip(tip);
            c.dots.push(if k.is_some() { d.ring(MINT).bright() } else { d });
        }
        for (x, v, d, n) in &guesses {
            c.dots.push(dot(*x, *v, REAL).radius(2.5).tip(format!("run {n}, real lattice {} ±{} mm", num(*v, digits(*v)), num(*d, digits(*v)))));
        }
        c.key = vec![(Color32::from_rgb(0xd0, 0xc9, 0xbb), "averaged", false), (REAL, "real lattice, ±", false), (GREEN_LINE, "best", true)];
        if let Some(i) = c.show(ui, height) {
            self.pair[1] = runs.get(i).map_or_else(|| guesses[i - runs.len()].3, |r| r.number);
        }
    }
}

/// What the colours of a result come from.
pub fn source(r: &Run, mode: Mode) -> String {
    match (mode, r.finest()) {
        (Mode::Stress, Some(x)) => format!("stress in the real lattice, {} mm cubes", short(x.h)),
        (Mode::Stress, None) => format!("stress in averaged material, {} mm", r.rough.as_ref().map_or("2".into(), |x| short(x.h))),
        (Mode::Walls, _) => "wall thickness".into(),
        _ => "resin".into(),
    }
}

struct Row {
    name: &'static str,
    unit: &'static str,
    a: Option<f64>,
    b: Option<f64>,
    digits: usize,
    /// Whether less is better.
    less: Option<bool>,
    strong: bool,
    title: bool,
}

impl Row {
    /// B against A in percent.
    fn change(&self) -> Option<f64> {
        self.a.zip(self.b).filter(|(a, _)| a.abs() > 1e-12).map(|(a, b)| 100.0 * (b / a - 1.0))
    }
}

fn rows(a: &Run, b: &Run) -> Vec<Row> {
    let row = |name, unit, f: &dyn Fn(&Run) -> Option<f64>, digits, less, strong| Row { name, unit, a: f(a), b: f(b), digits, less, strong, title: false };
    let title = |name| Row { name, unit: "", a: None, b: None, digits: 0, less: None, strong: false, title: true };
    // Only the same size of cubes is a fair comparison. If there is none, each run gives its best.
    let common = a.real.iter().map(|x| x.h).filter(|h| b.real.iter().any(|y| y.h == *h)).fold(f64::MAX, f64::min);
    let at = move |r: &Run, f: fn(&Real) -> f64| r.real.iter().find(|x| x.h == common).or(r.finest()).map(f);
    let force = |r: &Run| r.plan.cases.get(r.worst()).map_or(0.0, |c| len(c.pushes.iter().fold([0.0; 3], |s, p| latticewright_engine::vec3::add(s, p.force))));
    // As many digits as the error allows.
    let sure = [a, b].iter().filter_map(|r| r.movement()).map(|g| places(g.range)).max().unwrap_or(3);
    let rough = [a, b].iter().filter_map(|r| averaged(r)).map(digits).max().unwrap_or(3);
    vec![
        row("Weight", "g", &|r| Some(r.grams), 1, Some(true), true),
        title("Movement at the load"),
        row("averaged material", "mm", &averaged, rough, Some(true), false),
        row("real lattice", "mm", &real, sure, Some(true), true),
        row("error of that", "± mm", &|r| r.movement().map(|g| g.range), sure, None, false),
        row("stiffness per g", "N/mm", &|r| real(r).map(|v| force(r) / v / r.grams), 1, Some(false), false),
        title("Stress, real lattice"),
        row("highest, 99.9 %", "MPa", &|r| at(r, |x| x.stresses.nearly_all), 1, Some(true), true),
        row("99 % are under", "MPa", &|r| at(r, |x| x.stresses.most), 1, Some(true), false),
        row("middle value", "MPa", &|r| at(r, |x| x.stresses.half), 1, None, false),
        row("pull on layers", "MPa", &|r| at(r, |x| x.pulls.nearly_all), 1, Some(true), false),
        row("safety", "", &|r| r.safety().map(|s| s.least()), 2, Some(false), true),
        title("Calculation"),
        row("voxels", "thousand", &|r| at(r, |x| x.cubes as f64 * 1e-3), 0, None, false),
        row("steps", "", &|r| at(r, |x| x.trace.len() as f64), 0, None, false),
        row("time", "s", &|r| at(r, |x| x.seconds), 0, None, false),
    ]
}

/// Share of the material above each stress, for two results.
fn above(ui: &mut Ui, a: &Run, b: &Run, height: f32) {
    let curve = |r: &Run| {
        r.finest().map(|x| {
            let n = x.above.len().max(1) as f64;
            x.above.iter().enumerate().map(|(i, v)| [i as f64 / n * x.above_top, 100.0 * v]).filter(|p| p[1] > 0.09).collect::<Vec<_>>()
        })
    };
    let (ca, cb) = (curve(a), curve(b));
    let top = [&ca, &cb].into_iter().flatten().filter_map(|c| c.last()).map(|p| p[0]).fold(5.0, f64::max) * 1.02;
    let name = if ca.is_some() || cb.is_some() { "share above it, %" } else { "neither run has a proof on the real lattice" };
    let mut c = chart(
        Axis::new(0.0, top, "stress MPa").hover(|v| num(v, 1)),
        Axis::new(0.1, 100.0, name).log().at(&[0.1, 1.0, 10.0, 100.0]).text(crate::chart::plain).hover(|v| format!("{} %", num(v, 1))),
    );
    c.right = 24.0;
    if let Some(p) = ca {
        c.lines.push(line(p, Color32::from_rgb(0xa9, 0xa5, 0x9b)).wide(1.75).name("A").end("A"));
    }
    if let Some(p) = cb {
        c.lines.push(line(p, REAL).wide(1.75).name("B").end("B"));
    }
    c.show(ui, height);
}
