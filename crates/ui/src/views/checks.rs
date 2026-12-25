//! Calculations with a known answer, and how the results get better with finer cubes.

use crate::bars::narrow;
use crate::chart::{Axis, chart, dot, line, mark};
use crate::desk::Desk;
use crate::icons::Icon;
use crate::theme::*;
use crate::views::{cell_name, places};
use crate::widgets::*;
use egui::{Color32, Rect, Ui, pos2, vec2};
use latticewright_engine::cells::CELLS;
use latticewright_engine::checks::{Check, FINER, Rule, bulk, stored, upper_bound};
use latticewright_engine::session::{digits, short};
use latticewright_engine::study::{Run, towards_zero};
use latticewright_engine::tables::Table;
use std::sync::Arc;

fn plain(v: f64) -> String {
    match v.abs() {
        0.0 => "0".into(),
        a if a < 1e-3 => format!("{v:.0e}").replace('-', "−"),
        a if a >= 100.0 => num(v, 1),
        _ => num(v, 4),
    }
}

impl Desk {
    pub(crate) fn checks_view(&mut self, ui: &mut Ui, room: Rect) {
        let small = narrow(ui);
        let wide = if small { 360.0 } else { 470.0 };
        let left = Rect::from_min_max(room.min, pos2(room.right() - wide - 1.0, room.bottom()));
        let now = self.state.as_ref().map(|s| s.checks.clone()).unwrap_or_default();
        // What was calculated here takes the place of what is stored.
        let list: Vec<(Check, bool)> = stored().iter().map(|s| now.iter().find(|c| c.id == s.id).map_or((s.clone(), false), |c| (c.clone(), true))).collect();
        let outside: Vec<&Check> = list.iter().map(|c| &c.0).filter(|c| !c.holds()).collect();
        let fresh = list.iter().filter(|c| c.1).count();
        let mut run = None;
        dock(ui, left, "checks", |ui| {
            let h = head(ui, "Checks against known answers", "");
            if head_button(ui, h, "Run again here") {
                run = Some("checks".to_string());
            }
            let when = if fresh == list.len() {
                "all calculated here".into()
            } else if fresh > 0 {
                format!("{fresh} calculated here, the others stored")
            } else {
                "stored, from the computer of the author".to_string()
            };
            write(
                ui.painter(),
                pos2(h.right() - 112.0, h.center().y),
                egui::Align::Max,
                &format!("{} inside, {} outside, {when}", list.len() - outside.len(), outside.len()),
                mono(),
                LOW,
            );
            let w = if small { [184.0, 0.0, 0.0, 62.0, 66.0, 66.0, 60.0, 74.0, 0.0, 62.0] } else { [206.0, 0.0, 0.0, 70.0, 74.0, 70.0, 66.0, 78.0, 0.0, 64.0] };
            // The size of the calculation is also in the words that appear under the mouse.
            let room = left.width() - w.iter().sum::<f32>();
            let size = if room > 520.0 { (0.25 * room).min(170.0) } else { 0.0 };
            let what = 0.56 * (room - size);
            let mut cols = vec![
                words("Check", w[0]),
                words("What is compared", what),
                words("Known from", room - size - what),
                col("Known", w[3]),
                col("Ours", w[4]),
                col("Off by", w[5]),
                col("Allowed", w[6]),
                words("Result", w[7]),
                words("Size", size),
                col("Time", w[9]),
            ];
            if size == 0.0 {
                cols.remove(8);
            }
            let hits = table(
                ui,
                "checks",
                &cols,
                list.len(),
                Way { scroll: false, sorted: None, pick: true },
                |i| if list[i].0.holds() { Tone::Plain } else { Tone::Raised },
                |i, c| {
                    let (k, here) = &list[i];
                    match if c == 8 && size == 0.0 { 9 } else { c } {
                        0 => Entry::new(k.name.clone()),
                        1 => Entry::mid(k.what.clone()),
                        2 => Entry::low(k.source.clone()),
                        3 => Entry::new(if k.rule == Rule::Below { format!("< {}", short(k.known)) } else { plain(k.known) }),
                        4 => Entry::new(plain(k.ours)),
                        5 if k.known == 0.0 || k.rule == Rule::Below => Entry::low("–"),
                        5 => Entry::new(format!("{}{} %", if k.off() >= 0.0 { "+" } else { "" }, num(100.0 * k.off(), 2))),
                        6 => Entry::low(match k.rule {
                            Rule::Within(t) if k.known == 0.0 => format!("{t:.0e}").replace('-', "−"),
                            Rule::Within(t) => format!("{} %", short(100.0 * t)),
                            Rule::Below => short(k.known),
                        }),
                        7 if k.holds() => Entry::new("inside").icon(Icon::Ok, MINT),
                        7 => Entry::new("outside").icon(Icon::No, BAD),
                        8 => Entry::low(k.size.clone()),
                        _ => {
                            if *here {
                                Entry::new(time(k.seconds))
                            } else {
                                Entry::low(time(k.seconds))
                            }
                        }
                    }
                },
            );
            if let Some(i) = hits.row {
                run = Some(format!("checks {}", list[i].0.id));
            }
            if let Some(k) = hits.hover.map(|i| &list[i].0) {
                egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique("check"), egui::PopupAnchor::Pointer).gap(14.0).show(|ui| {
                    egui::Frame::NONE.inner_margin(7.0).show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.label(egui::RichText::new(format!("{}: {}", k.name, k.what)).color(INK));
                        ui.label(format!("Known from: {}", k.source));
                        ui.label(format!("Calculated with: {}", k.size));
                        ui.label("Click to calculate it again here.");
                    });
                });
            }
            if !outside.is_empty() {
                head(ui, "Outside", "");
                for k in &outside {
                    note_in(ui, &format!("{}: {} instead of {}. {}", k.name, plain(k.ours), plain(k.known), k.size), WARN);
                }
            }
            head(ui, "What the numbers mean", "");
            note(
                ui,
                "Stress at the rim of a hole changes faster than cubes can follow, so peaks come out a little too low. That is why safety is read from the stress that 99.9 % of the material stay under, with the ± of two sizes of cubes added to it.",
            );
            head(ui, "Not checked yet", "");
            note(
                ui,
                "Nothing was printed, loaded and broken to compare with these numbers. A single cell was calculated a second time with separate code, a whole part was not. Buckling of thin walls, fatigue, impact and creep are not calculated at all.",
            );
            let room = ui.available_rect_before_wrap();
            let log = if room.height() > 400.0 { 150.0 } else { 118.0 };
            if room.height() > log + 22.0 + 140.0 {
                let charts = Rect::from_min_max(room.min, pos2(room.right(), room.bottom() - log - 22.0));
                ui.painter().rect_filled(charts, 0.0, G0);
                let w = (charts.width() - 1.0) / 2.0;
                dock(ui, Rect::from_min_size(charts.min, vec2(w, charts.height())), "bound", bound_chart);
                dock(ui, Rect::from_min_max(pos2(charts.left() + w + 1.0, charts.top()), charts.max), "finer", |ui| self.finer_runs(ui));
                ui.advance_cursor_after_rect(charts);
            }
            self.log(ui);
        });
        let h = (room.height() - 1.0) / 2.0;
        let right = |i: f32| Rect::from_min_size(pos2(left.right() + 1.0, room.top() + i * (h + 1.0)), vec2(wide, h));
        dock(ui, right(0.0), "one cell", one_cell);
        dock(ui, right(1.0), "ratio", |ui| self.ratio(ui));
        if let Some(c) = run {
            self.run(&c);
        }
    }

    fn proven(&self) -> Vec<Arc<Run>> {
        self.state.as_ref().map(|s| s.runs.iter().filter(|r| r.real.len() > 1 && r.rough.is_some()).take(9).cloned().collect()).unwrap_or_default()
    }

    /// Movement over the size of the cubes for every proven result.
    fn finer_runs(&mut self, ui: &mut Ui) {
        head(ui, "Finer cubes, whole part", "ring: estimate at zero");
        let runs = self.proven();
        if runs.is_empty() {
            note(ui, "Prove a result first, then its two sizes of cubes are shown here.");
            return;
        }
        let ink = [Color32::from_rgb(0xa9, 0xa5, 0x9b), REAL, GREEN_LINE];
        let (mut ys, mut wide) = (Vec::new(), 0.0f64);
        for r in &runs {
            if let Some(g) = r.movement() {
                ys.extend([g.value - g.range, g.value + g.range]);
            }
            ys.extend(r.real.iter().map(|x| x.movement[r.worst()]));
            wide = r.real.iter().map(|x| x.h).fold(wide, f64::max);
        }
        let (lo, hi) = ys.iter().fold((f64::MAX, f64::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
        let d = 0.08 * (hi - lo).max(0.05 * hi);
        let few = places(0.5 * (hi - lo));
        let mut c = chart(
            Axis::new(0.0, 1.05 * wide, "edge of a cube, mm"),
            Axis::new(lo - d, hi + d, "movement at the load, mm").text(move |v| num(v, few)).hover(|v| num(v, digits(v))),
        );
        c.right = 96.0;
        for (i, r) in runs.iter().enumerate() {
            let (Some(g), Some(f), w) = (r.movement(), r.finest(), r.worst()) else { continue };
            let k = ink[i % 3];
            let curve = (0..=24).map(|i| i as f64 / 24.0 * wide).map(|x| [x, g.value - (g.value - f.movement[w]) * (x / f.h).powf(1.25)]).collect();
            c.lines.push(line(curve, k).dashed().name(format!("run {}", r.number)).end(format!("{} {}", r.number, cell_name(&r.plan.cell))));
            for x in &r.real {
                c.dots.push(dot(x.h, x.movement[w], k));
            }
            c.dots.push(dot(0.0, g.value, Color32::from_gray(0x28)).ring(k));
        }
        let h = ui.available_height();
        c.show(ui, h);
    }

    /// How far the averaged answer is from the real walls.
    fn ratio(&mut self, ui: &mut Ui) {
        let small = narrow(ui);
        head(ui, "Real lattice against averaged material", if small { "" } else { "bars: ±" });
        let runs = self.proven();
        if runs.is_empty() {
            note(ui, "Prove a result first. Then this shows how far the quick answer was from the real walls.");
            return;
        }
        let rows: Vec<(usize, Vec<(f64, f64)>, f64, f64)> = runs
            .iter()
            .filter_map(|r| {
                let (c, g) = (r.worst(), r.movement()?);
                let a = r.rough.as_ref()?.movement[c];
                Some((r.number, r.real.iter().map(|x| (x.h, x.movement[c] / a)).collect(), g.value / a, g.range / a))
            })
            .collect();
        let all: Vec<f64> = rows.iter().flat_map(|r| r.1.iter().map(|p| p.1).chain([r.2 - r.3, r.2 + r.3])).chain([1.0]).collect();
        let (lo, hi) = all.iter().fold((f64::MAX, f64::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
        let names: Vec<usize> = rows.iter().map(|r| r.0).collect();
        let places: Vec<f64> = (0..rows.len()).map(|i| i as f64 + 0.8).collect();
        let mut c = chart(
            Axis::new(0.0, rows.len() as f64 + 0.6, "")
                .bare()
                .at(&places)
                .text(move |v| names.get((v - 0.8).round() as usize).map_or(String::new(), |n| format!("run {n}"))),
            Axis::new(lo - 0.03, hi + 0.03, "movement of the real lattice, averaged = 1").text(|v| num(v, 2)),
        );
        c.right = 14.0;
        c.level.push(mark(1.0, GREY_LINE));
        let few = rows.len() < 6 && !small;
        for (i, (_, real, v, d)) in rows.iter().enumerate() {
            let x = places[i];
            c.lines.push(line(vec![[x, v - d], [x, v + d]], REAL).wide(1.5));
            for (h, y) in real {
                let t = if few { format!("{} at {} mm", num(*y, 2), short(*h)) } else { num(*y, 2) };
                c.dots.push(dot(x, *y, Color32::from_gray(0x8d)).radius(2.5).label(t, 8.0, 0.0));
            }
            let t = if few { format!("{} estimate", num(*v, 2)) } else { num(*v, 2) };
            c.dots.push(dot(x, *v, REAL).radius(3.5).label(t, 8.0, 0.0).bright());
        }
        let h = ui.available_height();
        c.show(ui, h);
    }
}

/// All cells against the stiffest mixture that nature allows.
fn bound_chart(ui: &mut Ui) {
    head(ui, "Cells against the upper bound", "20 cells, pressure from all sides");
    let curves: Vec<(usize, Vec<[f64; 2]>)> = CELLS
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let t = Table::of(c);
            (i, t.density.iter().zip(&t.c).map(|(d, c)| [100.0 * d, bulk(c) / upper_bound(*d)[0]]).filter(|p| p[0] <= 66.0).collect())
        })
        .collect();
    let mut c = chart(
        Axis::new(5.0, 66.0, "density %").hover(|v| num(v, 0)),
        Axis::new(0.0, 1.08, "share of the bound").at(&[0.0, 0.2, 0.4, 0.6, 0.8, 1.0]).text(|v| num(v, 1)).hover(|v| num(v, 3)),
    );
    c.right = 96.0;
    c.level.push(mark(1.0, Color32::from_gray(0xc9)));
    // A few have their names, all others are grey.
    let named = ["gyroid", "iwp", "octet", "kelvin", "neovius", "bcc"];
    for loud in [false, true] {
        for (i, p) in curves.iter().filter(|p| named.contains(&CELLS[p.0].id) == loud) {
            let cell = &CELLS[*i];
            let l = if loud {
                line(p.clone(), if cell.is_sheet() { RESIN_LINE } else { GREEN_LINE }).wide(1.5).end(cell.name)
            } else {
                line(p.clone(), Color32::from_gray(0x50)).wide(1.0)
            };
            c.lines.push(l.name(cell.name));
        }
    }
    let h = ui.available_height();
    c.show(ui, h);
}

/// Stiffness of one cell with more and more cubes, and the estimate from each two of them.
fn one_cell(ui: &mut Ui) {
    head(ui, "Finer cubes, one cell", "gyroid, 20 % filled");
    let last = FINER.last().copied().unwrap_or((96, 0.0));
    let g = |a: (usize, f64), b: (usize, f64)| towards_zero((1.0 / a.0 as f64, a.1), (1.0 / b.0 as f64, b.1));
    let guesses: Vec<(f64, f64, f64)> = FINER.windows(2).map(|w| (w[1].0 as f64, g(w[0], w[1]).value, g(w[0], w[1]).range)).collect();
    let all: Vec<f64> = FINER.iter().map(|p| p.1).chain(guesses.iter().flat_map(|g| [g.1 - g.2, g.1 + g.2])).collect();
    let (lo, hi) = all.iter().fold((f64::MAX, f64::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
    let d = 0.12 * (hi - lo);
    let mut c = chart(
        Axis::new(0.0, 1.08 * last.0 as f64, "cubes along the cell").hover(|v| num(v, 0)),
        Axis::new(lo - d, hi + d, "E, share of the solid").text(|v| num(v, 3)).hover(|v| num(v, 4)),
    );
    c.left = 44.0;
    c.right = 34.0;
    c.lines.push(line(FINER.iter().map(|p| [p.0 as f64, p.1]).collect(), RESIN_LINE).wide(1.75).name("calculated"));
    let small = narrow(ui);
    for (i, p) in FINER.iter().enumerate() {
        let d = dot(p.0 as f64, p.1, RESIN_LINE).tip(format!("{}³ cubes: {}", p.0, num(p.1, 4)));
        // Close to each other there is only room for every second word.
        c.dots.push(if small && i % 2 == 1 { d } else { d.label(num(p.1, 4), 5.0, -11.0) });
    }
    for (n, v, r) in &guesses {
        c.lines.push(line(vec![[*n, v - r], [*n, v + r]], REAL).wide(1.5));
        c.dots.push(dot(*n, *v, REAL).tip(format!("estimate {} ±{}", num(*v, 4), num(*r, 4))));
    }
    c.key = vec![(RESIN_LINE, "calculated", false), (REAL, "estimate from it and the one before, ±", false)];
    let h = ui.available_height();
    c.show(ui, h);
}
