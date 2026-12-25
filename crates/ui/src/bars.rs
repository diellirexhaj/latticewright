//! What stays around every view: menus, the way from the part to the file, tabs, the command line
//! and the line at the bottom.

use crate::desk::{Desk, Sheet, View, suggestions};
use crate::icons::{self, Icon};
use crate::theme::*;
use crate::views::{cell_name, movement, wall_text, with_range};
use crate::widgets::*;
use egui::{Align, Color32, Id, Key, Modifiers, Order, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use latticewright_engine::lattice::Inside;
use latticewright_engine::part::{EXAMPLES, Shape};
use latticewright_engine::vec3::len;

/// Label, what stands on the right, and the command. `None` is a line between groups.
type Item = Option<(String, String, String)>;

const MENUS: [&str; 6] = ["File", "Part", "Lattice", "Solve", "View", "Help"];

fn item(label: &str, hint: &str, command: &str) -> Item {
    Some((label.into(), hint.into(), command.into()))
}

/// An entry whose command stands on its right.
fn plain(label: &str, command: &str) -> Item {
    item(label, command, command)
}

/// The width below which a view leaves out what is not needed.
pub fn narrow(ui: &Ui) -> bool {
    ui.ctx().content_rect().width() < 1400.0
}

impl Desk {
    fn items(&self, menu: usize) -> Vec<Item> {
        let plan = self.state.as_ref().map(|s| &s.plan);
        let grams = self.state.as_ref().map_or(0.0, |s| s.grams);
        let size = plan.map_or("8".into(), |p| latticewright_engine::session::short(p.size));
        match menu {
            0 => {
                let mut v = vec![item("Open a part", "Ctrl O", "open"), plain("Open a project", "open project"), None];
                v.extend(EXAMPLES.iter().map(|e| plain(e.1, &format!("open example {}", e.0))));
                v.extend([
                    None,
                    item("Save the project", "Ctrl S", "save"),
                    item("Export 3MF or STL", "Ctrl E", "export"),
                    plain("Report of the proof", "report"),
                    None,
                    item("Start page", "1", "view start"),
                ]);
                v
            }
            1 => {
                let mut v = vec![plain("Skin 1.2 mm", "skin 1.2"), plain("Skin 2 mm", "skin 2"), None];
                v.extend([plain("Filled with a lattice", "inside lattice"), plain("Solid", "inside solid"), plain("Empty", "inside empty"), None]);
                v.extend(["x", "y", "z"].map(|a| plain(&format!("Layers stacked along {a}"), &format!("layers {a}"))));
                v.extend([None, plain("Material", "edit material"), plain("All faces", "faces"), plain("Everything about this part", "info")]);
                if let Some(s) = self.state.as_ref().filter(|s| s.part.shape == Shape::Mesh && s.plan.part.contains(['/', '\\', '.'])) {
                    v.push(None);
                    v.extend([("mm", "mm"), ("cm", "cm"), ("inches", "inch"), ("m", "m")].map(|(t, u)| {
                        item(&format!("The file is in {t}"), &format!("open ... unit {u}"), &format!("open {} unit {u}", crate::desk::quoted(&s.plan.part)))
                    }));
                }
                v
            }
            2 => {
                let mut v: Vec<Item> =
                    ["gyroid", "diamond", "schwarz", "octet"].iter().map(|c| plain(cell_name(c), &format!("lattice {c} cell {size}"))).collect();
                v.extend([
                    None,
                    plain("Straight cells", "map box"),
                    plain("Cells around an axis", "map cylinder 24"),
                    plain("Cells around a point", "map sphere 24"),
                    None,
                    plain("Even walls", "wall 0.8"),
                    plain("Walls by stress", "grade wall by stress 0.6 1.8"),
                    item("Stiffest walls for this weight", "F6", &format!("autograde weight {grams:.1}")),
                    None,
                    item("Take back the last change", "Ctrl Z", "undo"),
                ]);
                v
            }
            3 => vec![
                item("Averaged material", "F5", "solve averaged"),
                item("Prove on the real lattice", "F8", "prove"),
                plain("Prove with finer cubes", "prove fine"),
                plain("How large that gets", "size"),
                None,
                item("Stiffest walls for this weight", "F6", &format!("autograde weight {grams:.1}")),
                item("Check the walls", "F7", "check"),
                None,
                plain("Checks with known answers", "checks"),
                None,
                plain("Stop", "stop"),
            ],
            4 => {
                let mut v: Vec<Item> = View::ALL.iter().enumerate().map(|(i, v)| item(v.2, &(i + 1).to_string(), &format!("view {}", v.1))).collect();
                v.extend([
                    None,
                    plain("Cut from the other side", "cut flip"),
                    plain("Move the cut through the part", "cut play"),
                    item("Play the movement", "Space", "shape play"),
                    plain("Camera back to the start", "look home"),
                    None,
                    plain("Pictures as fine as the card allows", "quality auto"),
                    plain("Quick pictures for small cards", "quality low"),
                    plain("Full pictures, always", "quality high"),
                ]);
                v
            }
            _ => vec![plain("All commands", "help"), plain("All results", "runs"), plain("All cells", "cells"), None, item("Command line", "Ctrl K", "")],
        }
    }

    fn menu_places(ui: &Ui, bar: Rect) -> [Rect; 6] {
        let mut x = bar.left() + 33.0;
        MENUS.map(|m| {
            let w = galley(ui.painter(), m, text(), INK).size().x + 18.0;
            x += w;
            Rect::from_min_size(pos2(x - w, bar.top()), vec2(w, bar.height()))
        })
    }

    pub(crate) fn menu_bar(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, G1);
        icons::mark(ui.painter(), Rect::from_min_size(pos2(rect.left() + 9.0, rect.center().y - 8.5), vec2(17.0, 17.0)));
        for (i, r) in Self::menu_places(ui, rect).into_iter().enumerate() {
            let a = ui.interact(r, ui.scope_id().with(("menu", i)), Sense::click());
            named(&a, &format!("{} menu", MENUS[i]));
            if a.clicked() {
                self.menu = if self.menu == Some(i) { None } else { Some(i) };
            } else if a.hovered() && self.menu.is_some() {
                self.menu = Some(i);
            }
            if a.hovered() || self.menu == Some(i) || a.has_focus() {
                ui.painter().rect_filled(r, 0.0, G3);
            }
            write(ui.painter(), r.center(), Align::Center, MENUS[i], text(), INK);
        }
        if let Some(s) = &self.state {
            let more = if s.changed { ", changed" } else { "" };
            let file = s.file.as_ref().and_then(|f| f.file_name()).map_or(String::new(), |f| format!("  {}", f.to_string_lossy()));
            let p = ui.painter();
            let name = fitted(p, &s.part.name, medium(), 320.0);
            let g = galley(p, &name, medium(), INK);
            let x = rect.center().x - g.size().x / 2.0;
            let w = g.size().x;
            p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, INK);
            write(p, pos2(x + w, rect.center().y), Align::Min, &format!("{more}{file}"), text(), MID);
        }
    }

    /// The open menu, on top of everything else.
    pub(crate) fn menu_open(&mut self, ui: &mut Ui) {
        let Some(m) = self.menu else { return };
        let screen = ui.max_rect();
        let bar = Rect::from_min_size(screen.min, vec2(screen.width(), 28.0));
        let place = Self::menu_places(ui, bar)[m];
        let items = self.items(m);
        let p = ui.painter();
        let widest = items.iter().flatten().map(|i| galley(p, &i.0, text(), INK).size().x + galley(p, &i.1, mono(), INK).size().x).fold(0.0, f32::max);
        let size = vec2((widest + 50.0).max(252.0), items.iter().map(|i| if i.is_some() { 22.0 } else { 9.0 }).sum::<f32>() + 8.0);
        let mut run = None;
        let all = Rect::from_min_size(place.left_bottom(), size);
        egui::Area::new(Id::unique("open menu")).order(Order::Foreground).fixed_pos(all.min).show(ui.ctx(), |ui| {
            let (all, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().rect_filled(all, 0.0, POPUP);
            ui.painter().rect_stroke(all, 0.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
            let mut y = all.top() + 4.0;
            for (i, e) in items.iter().enumerate() {
                let Some((label, hint, command)) = e else {
                    ui.painter().hline(all.x_range(), y + 4.5, Stroke::new(1.0, Color32::from_gray(0x41)));
                    y += 9.0;
                    continue;
                };
                let r = Rect::from_min_size(pos2(all.left() + 1.0, y), vec2(all.width() - 2.0, 22.0));
                y += 22.0;
                let a = ui.interact(r, ui.scope_id().with(i), Sense::click());
                named(&a, label);
                if a.hovered() || a.has_focus() {
                    ui.painter().rect_filled(r, 0.0, G4);
                }
                write(ui.painter(), pos2(r.left() + 11.0, r.center().y), Align::Min, label, text(), INK);
                write(ui.painter(), pos2(r.right() - 11.0, r.center().y), Align::Max, hint, mono(), LOW);
                if a.clicked() {
                    run = Some(command.clone());
                }
            }
        });
        let gone = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !all.contains(p) && !bar.contains(p)));
        if gone {
            self.menu = None;
        }
        if let Some(c) = run {
            self.menu = None;
            if c.is_empty() { self.focus_line = true } else { self.run(&c) }
        }
    }

    /// The way from the part to the file, with what each step has given so far.
    pub(crate) fn chain(&mut self, ui: &mut Ui, rect: Rect) {
        let small = narrow(ui);
        let wide = if small { 68.0 } else { 74.0 };
        ui.painter().rect_filled(rect, 0.0, G1);
        let steps = self.steps();
        let room = rect.width() - 3.0 * (wide + 1.0);
        let w = room / steps.len() as f32;
        let mut go = None;
        for (i, s) in steps.iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w, rect.height()));
            let a = ui.interact(r, ui.scope_id().with(("step", i)), Sense::click());
            a.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{}: {}, {}", s.name, format!("{} {}", s.value, s.unit).trim(), s.state)));
            let p = &ui.painter().with_clip_rect(r);
            if a.hovered() || a.has_focus() {
                p.rect_filled(r, 0.0, Color32::from_gray(0x24));
            }
            let left = r.left() + if small { 12.0 } else { 16.0 };
            let (y0, y1) = (r.top() + 14.0, r.top() + 31.0);
            let end = left + write(p, pos2(left, y0), Align::Min, s.name, text(), MID);
            // The word goes when there is no room for it, the sign stays.
            let word = galley(p, &s.state, text(), MID).size().x;
            let fits = !small && r.right() - 13.0 - word - 26.0 > end;
            sign(p, pos2(r.right() - 13.0, y0), s.icon.0, if fits { &s.state } else { "" }, s.icon.1);
            let x = left + write(p, pos2(left, y1), Align::Min, &s.value, mono(), INK);
            if !s.unit.is_empty() {
                write(p, pos2(x + 6.0, y1), Align::Min, s.unit, mono(), LOW);
            }
            let e = r.right() - 9.0;
            p.line(vec![pos2(e, r.top()), pos2(e + 8.0, r.center().y), pos2(e, r.bottom())], Stroke::new(1.0, Color32::from_gray(0x3c)));
            if a.clicked() {
                go = Some(s.go.clone());
            }
        }
        let averaged = self.result().is_some_and(|r| r.rough.is_some());
        let solve = if averaged { ("Prove", Icon::Solve, "prove") } else { ("Solve", Icon::Solve, "solve averaged") };
        for (i, (label, icon, command)) in [solve, ("Autograde", Icon::Auto, "autograde"), ("Export", Icon::Export, "export")].into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.left() + room + 1.0 + i as f32 * (wide + 1.0), rect.top()), vec2(wide, rect.height()));
            ui.painter().rect_filled(Rect::from_min_max(r.min - vec2(1.0, 0.0), r.max), 0.0, G0);
            let a = ui.interact(r, ui.scope_id().with(("go", i)), Sense::click());
            named(&a, label);
            let main = i == 1;
            let fill = match (main, a.hovered() || a.has_focus()) {
                (true, false) => CHOSEN,
                (true, true) => Color32::from_rgb(0x2f, 0x5a, 0x4b),
                (false, false) => G2,
                (false, true) => G4,
            };
            let ink = if main { Color32::from_rgb(0xd8, 0xf7, 0xea) } else { INK };
            ui.painter().rect_filled(r, 0.0, fill);
            icons::draw(ui.painter(), pos2(r.center().x, r.top() + 14.0), 14.0, 1.4, icon, ink);
            write(ui.painter(), pos2(r.center().x, r.top() + 32.0), Align::Center, label, text(), ink);
            if a.clicked() {
                go = Some(command.to_string());
            }
        }
        if let Some(c) = go {
            self.run(&c);
        }
    }

    fn steps(&self) -> Vec<Step> {
        let Some(s) = &self.state else {
            return ["Part", "Skin", "Lattice", "Hold and load", "Averaged", "Real lattice", "Walls", "Export"]
                .map(|n| step(n, "", "", Icon::None, "", "view model"))
                .to_vec();
        };
        let p = &s.plan;
        let run = self.result();
        let lattice = p.inside == Inside::Lattice;
        let part = if s.part.notes.is_empty() { (Icon::Ok, "read") } else { (Icon::Warn, "repaired") };
        let force: f64 = p.cases.first().map_or(0.0, |c| c.pushes.iter().map(|f| len(f.force)).sum());
        let set = !p.holds.is_empty() && force > 0.0;
        let rough = run.as_ref().and_then(|r| r.rough.as_ref().map(|x| x.movement[r.worst()]));
        let real = run.as_ref().and_then(|r| r.finest().map(|x| (r.movement(), x.movement[r.worst()])));
        let old = s.run().is_some() && s.changed;
        let missing = if old { (Icon::Old, "old") } else { (Icon::Old, "open") };
        let thin = s.walls.as_ref().filter(|w| !w.places.is_empty()).map(|w| (w.places.iter().map(|p| p.wall).fold(f64::MAX, f64::min), w.below(w.line())));
        vec![
            step("Part", &num(s.part.volume * 1e-3, 1), "cm³", part.0, part.1, "edit lattice"),
            match p.inside {
                Inside::Solid => step("Skin", "solid", "", Icon::Ok, "done", "edit lattice"),
                _ => step("Skin", &num(p.skin, 1), "mm", Icon::Ok, "done", "edit lattice"),
            },
            if lattice {
                step("Lattice", &format!("{} {}", cell_name(&p.cell), latticewright_engine::session::short(p.size)), "mm", Icon::Ok, "done", "view cells")
            } else {
                step("Lattice", "none", "", Icon::None, "none", "view cells")
            },
            match (set, p.cases.len()) {
                (false, _) if p.holds.is_empty() => step("Hold and load", "not held", "", Icon::Warn, "missing", "edit face"),
                (false, _) => step("Hold and load", "no force", "", Icon::Warn, "missing", "edit face"),
                (true, 1) => step("Hold and load", &num(force, 0), "N", Icon::Ok, "done", "edit face"),
                (true, n) => step("Hold and load", &format!("{n} cases"), "", Icon::Ok, "done", "edit face"),
            },
            match rough {
                Some(v) => step("Averaged", &num(v, latticewright_engine::session::digits(v)), "mm", Icon::Ok, "solved", "view stress"),
                None => step("Averaged", "not solved", "", missing.0, missing.1, "view stress"),
            },
            match &real {
                Some((Some(g), _)) => step("Real lattice", &with_range(g).join(" "), "mm", Icon::Ok, "solved", "view stress"),
                Some((None, v)) => step("Real lattice", &num(*v, latticewright_engine::session::digits(*v)), "mm", Icon::Warn, "one size", "view stress"),
                None => step("Real lattice", "not solved", "", missing.0, missing.1, "view stress"),
            },
            match thin {
                _ if !lattice => step("Walls", "–", "", Icon::None, "none", "view walls"),
                Some((t, below)) if below > 0.005 => step("Walls", &format!("from {}", num(t, 2)), "mm", Icon::Warn, "too thin", "view walls"),
                Some((t, _)) => step("Walls", &format!("from {}", num(t, 2)), "mm", Icon::Ok, "printable", "view walls"),
                None => step("Walls", "…", "", Icon::Old, "open", "view walls"),
            },
            step("Export", "3MF, STL", "", Icon::None, "open", "export"),
        ]
    }

    pub(crate) fn tabs(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, G1);
        let mut x = rect.left();
        for (v, _, name) in View::ALL {
            let w = galley(ui.painter(), name, text(), INK).size().x + 30.0;
            let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
            x += w + 1.0;
            let a = ui.interact(r, ui.scope_id().with(("tab", name)), Sense::click());
            let on = self.view == v;
            a.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
            let p = ui.painter();
            if on || a.hovered() || a.has_focus() {
                p.rect_filled(r, 0.0, if on { Color32::from_gray(0x2b) } else { G2 });
            }
            if on {
                p.rect_filled(Rect::from_min_size(r.min, vec2(w, 2.0)), 0.0, MINT);
            }
            p.vline(r.right() + 0.5, r.y_range(), Stroke::new(1.0, G0));
            write(p, r.center(), Align::Center, name, text(), if on || a.hovered() { INK } else { MID });
            if a.clicked() {
                self.show_view(v);
            }
        }
        let mut right = rect.right() - 10.0;
        let y = rect.center().y;
        let small = narrow(ui);
        let busy = self.worker.busy().map(|j| (j.line.clone(), j.since));
        if let Some((line, since)) = busy {
            let w = 42.0;
            if button(ui, Rect::from_min_size(pos2(right - w, rect.top() + 3.0), vec2(w, 21.0)), "Stop", true).clicked() {
                self.run("stop");
            }
            right -= w + 10.0;
            let mut t = if self.now.0.is_empty() { line } else { self.now.0.clone() };
            if let Some(s) = self.now.1 {
                t += &format!(", {} %", num(100.0 * s, 0));
            }
            if let Some([step, left]) = self.trace.last() {
                t += &format!(", step {step}, rest {left:.1e}");
            }
            if let Some(s) = since.map(|s| s.elapsed().as_secs_f64()).filter(|s| *s > 1.0) {
                t += &format!(", {}", time(s.floor()));
            }
            let t = fitted(ui.painter(), &t, mono(), right - x - 20.0);
            write(ui.painter(), pos2(right, y), Align::Max, &t, mono(), MINT);
            return;
        }
        if let Some(s) = self.state.as_ref().filter(|_| !small) {
            let p = &s.plan;
            let t = match self.result() {
                Some(r) if r.plan.inside == Inside::Lattice => {
                    format!("run {}, {}, {} {} mm, wall {} mm", r.number, r.title().to_lowercase(), cell_name(&p.cell), num(p.size, 1), wall_text(&r))
                }
                Some(r) => format!("run {}, {}", r.number, r.title().to_lowercase()),
                None => format!("not calculated yet, {}", latticewright_engine::session::walls_text(&p.walls)),
            };
            let t = fitted(ui.painter(), &t, mono(), right - x - 20.0);
            write(ui.painter(), pos2(right, y), Align::Max, &t, mono(), MID);
        }
    }

    pub(crate) fn command_line(&mut self, ui: &mut Ui, rect: Rect) {
        let id = Id::unique("command line");
        ui.painter().rect_filled(rect, 0.0, G1);
        write(ui.painter(), pos2(rect.left() + 9.0, rect.center().y), Align::Min, ">", mono(), MINT);
        if std::mem::take(&mut self.focus_line) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        let list = if focused { suggestions(&self.line, self.state.as_ref()) } else { Vec::new() };
        self.picked = self.picked.min(list.len().saturating_sub(1));
        let mut end = false;
        if focused {
            // Taken before the field sees them.
            let key = |ui: &Ui, k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
            let (up, down, tab) = (key(ui, Key::ArrowUp), key(ui, Key::ArrowDown), key(ui, Key::Tab));
            let choice = self.back == self.past.len() && list.len() > 1;
            if choice && (up || down) {
                self.picked = (self.picked + if down { 1 } else { list.len() - 1 }) % list.len();
            } else if up && self.back > 0 {
                self.back -= 1;
                self.line = self.past[self.back].clone();
                end = true;
            } else if down && self.back < self.past.len() {
                self.back += 1;
                self.line = self.past.get(self.back).cloned().unwrap_or_default();
                end = true;
            }
            if tab && let Some(s) = list.get(self.picked).filter(|s| !s.0.is_empty()) {
                self.line = s.0.clone();
                self.picked = 0;
                end = true;
            }
        }
        let hint = "Tab completes    Ctrl K here    1 to 7 views    Space plays the movement";
        let hints = if narrow(ui) { 0.0 } else { write(ui.painter(), pos2(rect.right() - 9.0, rect.center().y), Align::Max, hint, mono(), LOW) + 20.0 };
        let area = Rect::from_min_max(pos2(rect.left() + 24.0, rect.top()), pos2(rect.right() - hints - 9.0, rect.bottom()));
        let field = egui::TextEdit::singleline(&mut self.line)
            .id(id)
            .font(mono())
            .hint_text("type a command, or help")
            .desired_width(area.width())
            .align(egui::Align2::LEFT_CENTER)
            .lock_focus(true)
            .frame(egui::Frame::NONE);
        let answer = ui.scope_builder(UiBuilder::new().max_rect(area), |ui| ui.add_sized(area.size(), field)).inner;
        if end && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
            let c = egui::text::CCursor::new(self.line.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(c)));
            state.store(ui.ctx(), id);
        }
        if answer.changed() {
            self.picked = 0;
            self.back = self.past.len();
        }
        // Escape takes the focus away before the field hears of it.
        if answer.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.line.clear();
            self.back = self.past.len();
        }
        if answer.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.line.trim().is_empty() {
            let line = std::mem::take(&mut self.line);
            self.past.retain(|p| *p != line);
            self.past.push(line.clone());
            self.back = self.past.len();
            self.run(line.trim());
            ui.memory_mut(|m| m.request_focus(id));
        }
        self.suggest(ui, rect, &list, id);
    }

    fn suggest(&mut self, ui: &mut Ui, rect: Rect, list: &[(String, String, String)], id: Id) {
        if list.is_empty() || self.back < self.past.len() {
            return;
        }
        let size = vec2(rect.width().min(860.0), list.len() as f32 * 21.0 + 8.0);
        let mut take = None;
        egui::Area::new(Id::unique("suggestions")).order(Order::Foreground).fixed_pos(pos2(rect.left(), rect.top() - size.y)).show(ui.ctx(), |ui| {
            let (all, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().rect_filled(all, 0.0, Color32::from_gray(0x23));
            ui.painter().rect_stroke(all, 0.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
            for (i, (put, usage, what)) in list.iter().enumerate() {
                let r = Rect::from_min_size(pos2(all.left() + 1.0, all.top() + 4.0 + 21.0 * i as f32), vec2(all.width() - 2.0, 21.0));
                let a = ui.interact(r, ui.scope_id().with(i), Sense::click());
                if i == self.picked || a.hovered() {
                    ui.painter().rect_filled(r, 0.0, if i == self.picked { CHOSEN } else { HOVER });
                }
                let p = ui.painter();
                let usage = fitted(p, usage, mono(), 470.0);
                write(p, pos2(r.left() + 10.0, r.center().y), Align::Min, &usage, mono(), INK);
                let what = fitted(p, what, text(), r.width() - 510.0);
                write(p, pos2(r.left() + 495.0, r.center().y), Align::Min, &what, text(), MID);
                // Before the field loses the focus.
                if a.is_pointer_button_down_on() && !put.is_empty() {
                    take = Some(put.clone());
                }
            }
        });
        if let Some(t) = take {
            self.line = t;
            self.picked = 0;
            ui.memory_mut(|m| m.request_focus(id));
        }
    }

    pub(crate) fn status(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, G1);
        let mut words = Vec::new();
        if let Some(s) = &self.state {
            let run = self.result();
            let grams = run.as_ref().map_or(s.grams, |r| r.grams);
            let solid = s.part.volume * s.plan.material.density * 1e-3;
            words.push(format!("{} g, {} % lighter", num(grams, 1), num(100.0 * (1.0 - grams / solid), 0)));
            match &run {
                Some(r) => {
                    words.push(r.safety().map_or("safety not known yet".into(), |s| {
                        format!("safety {} {}", factor(s.least()), if s.layers < s.bending { "layers" } else { "wall" })
                    }));
                    words.push(format!("movement {} mm", movement(r)));
                }
                None => words.push("not calculated yet".into()),
            }
            if let Some(w) = s.walls.as_ref().filter(|w| !w.places.is_empty()) {
                words.push(format!("thinnest wall {} mm", num(w.places.iter().map(|p| p.wall).fold(f64::MAX, f64::min), 2)));
            }
        }
        if let Ok(g) = &self.gpu {
            words.push(g.card.clone());
            let pic = match self.view {
                View::Start => Some(&self.start[0].pic),
                v if v.is_work() => Some(&self.work.pic),
                View::Runs => Some(&self.compared[0].pic),
                View::Cells => Some(&self.lab.stages[0].pic),
                _ => None,
            };
            if let Some(p) = pic {
                words.push(format!("picture {} of {}", p.done.min(p.most), p.most));
            }
        }
        let mut x = rect.left();
        for w in words {
            let long = write(ui.painter(), pos2(x + 10.0, rect.center().y), Align::Min, &w, mono(), MID);
            x += long + 20.0;
            ui.painter().vline(x + 0.5, rect.y_range(), Stroke::new(1.0, LINE));
            if x > rect.right() - 200.0 {
                break;
            }
        }
        if let Some(s) = self.state.as_ref().filter(|_| x < rect.right() - 210.0) {
            let t = format!("{} faces, {} mm", s.part.faces.len(), crate::desk::size_text(&s.part));
            write(ui.painter(), pos2(rect.right() - 10.0, rect.center().y), Align::Max, &t, mono(), LOW);
        }
    }

    /// A long answer, above the command line.
    pub(crate) fn sheet_over(&mut self, ui: &mut Ui, room: Rect) {
        let Some(Sheet { title, text }) = &self.sheet else { return };
        let lines = text.lines().count();
        let h = (lines as f32 * 16.0 + 22.0 + 16.0).min(room.height() - 20.0);
        let w = room.width().min(1010.0);
        let r = Rect::from_min_max(pos2(room.left(), room.bottom() - h), pos2(room.left() + w, room.bottom()));
        let mut close = false;
        let (title, words) = (title.clone(), text.clone());
        egui::Area::new(Id::unique("sheet")).order(Order::Foreground).fixed_pos(r.min).show(ui.ctx(), |ui| {
            ui.set_min_size(r.size());
            ui.set_max_size(r.size());
            ui.painter().rect_filled(r, 0.0, Color32::from_gray(0x23));
            let head = head(ui, &title, "");
            close = head_button(ui, head, "Close");
            write(ui.painter(), pos2(head.right() - 66.0, head.center().y), Align::Max, "Esc", mono(), LOW);
            ScrollArea::both().id_salt("sheet text").auto_shrink([false, false]).max_height(h - 24.0).show(ui, |ui| {
                gap(ui, 6.0);
                for l in words.lines() {
                    let g = galley(ui.painter(), l, mono(), if l.starts_with('!') { WARN } else { INK });
                    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 16.0), Sense::hover());
                    ui.painter().galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, INK);
                }
            });
            ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
        });
        if close {
            self.sheet = None;
        }
    }
}

/// One step of the way through.
#[derive(Clone)]
struct Step {
    name: &'static str,
    value: String,
    unit: &'static str,
    icon: (Icon, Color32),
    state: String,
    go: String,
}

fn step(name: &'static str, value: &str, unit: &'static str, icon: Icon, state: &str, go: &str) -> Step {
    let ink = match icon {
        Icon::Ok => MINT,
        Icon::Warn => WARN,
        _ => LOW,
    };
    Step { name, value: value.into(), unit, icon: (icon, ink), state: state.into(), go: go.into() }
}
