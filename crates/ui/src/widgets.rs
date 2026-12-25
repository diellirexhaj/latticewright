//! Rows, tables, switches and number fields, all drawn the same way.

use crate::icons::{self, Icon};
use crate::theme::*;
use egui::{
    Align, Align2, Color32, CursorIcon, FontId, Galley, Id, Layout, Painter, Pos2, Rect, Response, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder, WidgetInfo,
    pos2, vec2,
};
use std::sync::Arc;

pub fn galley(p: &Painter, text: &str, font: FontId, color: Color32) -> Arc<Galley> {
    p.layout_no_wrap(text.to_string(), font, color)
}

/// Text with its middle at the height of `at`. Returns its width.
pub fn write(p: &Painter, at: Pos2, align: Align, text: &str, font: FontId, color: Color32) -> f32 {
    let a = match align {
        Align::Min => Align2::LEFT_CENTER,
        Align::Center => Align2::CENTER_CENTER,
        Align::Max => Align2::RIGHT_CENTER,
    };
    p.text(at, a, text, font, color).width()
}

/// The start of a text that has to fit into a width, with "…" where it was cut.
pub fn fitted(p: &Painter, text: &str, font: FontId, width: f32) -> String {
    if galley(p, text, font.clone(), INK).size().x <= width {
        return text.to_string();
    }
    let all: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, all.len());
    while lo + 1 < hi {
        let m = (lo + hi) / 2;
        let t: String = all[..m].iter().chain(&['…']).collect();
        if galley(p, &t, font.clone(), INK).size().x <= width { lo = m } else { hi = m }
    }
    all[..lo].iter().chain(&['…']).collect()
}

/// A value and its unit in a quieter grey, ending at `right`.
pub fn value(p: &Painter, right: Pos2, text: &str, unit: &str, color: Color32) -> f32 {
    let mut x = right.x;
    if !unit.is_empty() {
        x -= write(p, pos2(x, right.y), Align::Max, unit, mono(), LOW) + 6.0;
    }
    x -= write(p, pos2(x, right.y), Align::Max, text, mono(), color);
    right.x - x
}

/// A panel at a place of the window.
pub fn dock<R>(ui: &mut Ui, rect: Rect, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.painter().rect_filled(rect, 0.0, G1);
    let mut child = ui.new_child(UiBuilder::new().id_salt(name).max_rect(rect).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child)
}

pub fn strip(ui: &mut Ui, height: f32, sense: Sense) -> (Rect, Response) {
    ui.allocate_exact_size(vec2(ui.available_width(), height), sense)
}

/// The title line of a panel. Returns its rectangle for things on the right.
pub fn head(ui: &mut Ui, title: &str, right: &str) -> Rect {
    let (r, _) = strip(ui, 22.0, Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 0.0, G2);
    let w = write(p, pos2(r.left() + 9.0, r.center().y), Align::Min, title, medium(), INK);
    if !right.is_empty() {
        let room = r.width() - w - 34.0;
        if room > 30.0 {
            let t = fitted(p, right, mono(), room);
            write(p, pos2(r.right() - 9.0, r.center().y), Align::Max, &t, mono(), LOW);
        }
    }
    r
}

pub fn named(a: &Response, label: &str) {
    a.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
}

/// A flat button. `on` fills it.
pub fn button(ui: &mut Ui, rect: Rect, label: &str, on: bool) -> Response {
    let a = blank_button(ui, rect, label, on);
    write(ui.painter(), rect.center(), Align::Center, label, text(), INK);
    a
}

/// A button as wide as a column, with its words on the left.
pub fn wide_button(ui: &mut Ui, rect: Rect, label: &str) -> Response {
    let a = blank_button(ui, rect, label, true);
    write(ui.painter(), pos2(rect.left() + 9.0, rect.center().y), Align::Min, label, text(), INK);
    a
}

fn blank_button(ui: &mut Ui, rect: Rect, label: &str, on: bool) -> Response {
    let a = ui.interact(rect, ui.scope_id().with(("button", label, rect.left() as i32, rect.top() as i32)), Sense::click());
    named(&a, label);
    let fill = if a.hovered() || a.has_focus() {
        G4
    } else if on {
        G3
    } else {
        G2
    };
    let p = ui.painter();
    p.rect_filled(rect, 0.0, fill);
    if a.has_focus() {
        p.rect_stroke(rect, 0.0, Stroke::new(1.0, MINT), egui::StrokeKind::Inside);
    }
    a
}

/// A button at the right end of a title line.
pub fn head_button(ui: &mut Ui, head: Rect, label: &str) -> bool {
    head_button_for(ui, head, label, label)
}

/// The same with a longer name for screen readers, where several buttons have the same words.
pub fn head_button_for(ui: &mut Ui, head: Rect, label: &str, name: &str) -> bool {
    let w = galley(ui.painter(), label, text(), INK).size().x + 16.0;
    let r = Rect::from_min_max(pos2(head.right() - w, head.top()), head.max);
    let a = blank_button(ui, r, name, true);
    write(ui.painter(), r.center(), Align::Center, label, text(), INK);
    a.clicked()
}

pub fn icon_button(ui: &mut Ui, rect: Rect, icon: Icon, name: &str) -> Response {
    let a = ui.interact(rect, ui.scope_id().with(("icon", name)), Sense::click());
    named(&a, name);
    let p = ui.painter();
    p.rect_filled(rect, 0.0, if a.hovered() { G4 } else { G3 });
    icons::draw(p, rect.center(), 11.0, 1.8, icon, INK);
    a
}

/// Width that a row of switches needs.
pub fn switch_width(ui: &Ui, labels: &[&str]) -> f32 {
    labels.iter().map(|l| galley(ui.painter(), l, text(), INK).size().x + 16.0).sum::<f32>() + labels.len() as f32 + 1.0
}

/// Switches of which one is on. Stretched to `width` if that is given. `what` they are about is for
/// screen readers.
pub fn switch(ui: &mut Ui, what: &str, left: Pos2, width: Option<f32>, labels: &[&str], on: Option<usize>) -> Option<usize> {
    let need = switch_width(ui, labels);
    let more = width.map_or(0.0, |w| (w - need) / labels.len() as f32);
    let mut x = left.x + 1.0;
    let mut hit = None;
    ui.painter().rect_filled(Rect::from_min_size(pos2(left.x, left.y - 10.0), vec2(width.unwrap_or(need), 20.0)), 0.0, G0);
    for (i, l) in labels.iter().enumerate() {
        let w = galley(ui.painter(), l, text(), INK).size().x + 16.0 + more;
        let r = Rect::from_min_size(pos2(x, left.y - 9.0), vec2(w, 18.0));
        let a = ui.interact(r, ui.scope_id().with(("switch", l, i, left.x as i32)), Sense::click());
        a.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on == Some(i), format!("{what}: {l}")));
        let (fill, ink) = if on == Some(i) {
            (LIGHT, ON_LIGHT)
        } else if a.hovered() {
            (G3, INK)
        } else {
            (G2, MID)
        };
        let p = ui.painter();
        p.rect_filled(r, 0.0, fill);
        if a.has_focus() {
            p.rect_stroke(r, 0.0, Stroke::new(1.0, MINT), egui::StrokeKind::Inside);
        }
        write(p, r.center(), Align::Center, l, text(), ink);
        if a.clicked() {
            hit = Some(i);
        }
        x += w + 1.0;
    }
    hit
}

/// A slider. True while it is moved.
pub fn slider(ui: &mut Ui, rect: Rect, name: &str, value: &mut f64, lo: f64, hi: f64, step: f64) -> bool {
    let a = ui.interact(rect, ui.scope_id().with(("slider", name)), Sense::click_and_drag());
    let old = *value;
    if let Some(p) = a.interact_pointer_pos().filter(|_| a.is_pointer_button_down_on() || a.dragged()) {
        let t = ((p.x - rect.left() - 3.5) / (rect.width() - 7.0)).clamp(0.0, 1.0) as f64;
        *value = ((lo + t * (hi - lo)) / step).round() * step;
    }
    if a.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(a.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let (l, r) = ui.input(|i| (i.num_presses(egui::Key::ArrowLeft), i.num_presses(egui::Key::ArrowRight)));
        *value += (r as f64 - l as f64) * step;
    }
    *value = value.clamp(lo, hi);
    a.widget_info(|| WidgetInfo::slider(true, *value, name));
    let p = ui.painter();
    let y = rect.center().y;
    p.rect_filled(Rect::from_min_max(pos2(rect.left(), y - 1.0), pos2(rect.right(), y + 1.0)), 0.0, Color32::from_gray(0x5a));
    let t = if hi > lo { ((*value - lo) / (hi - lo)) as f32 } else { 0.0 };
    let x = rect.left() + 3.5 + t * (rect.width() - 7.0);
    let ink = if a.hovered() || a.dragged() || a.has_focus() { MINT } else { Color32::from_gray(0xd6) };
    p.rect_filled(Rect::from_center_size(pos2(x, y), vec2(7.0, 15.0)), 0.0, ink);
    *value != old
}

/// A number that can be typed, or changed by dragging. Gives the new number once, when it is final.
pub fn number(ui: &mut Ui, rect: Rect, name: &str, value: f64, digits: usize, step: f64) -> Option<f64> {
    let id = ui.scope_id().with(("number", name));
    let mut v = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(value);
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    let s = child.style_mut();
    s.drag_value_text_style = egui::TextStyle::Monospace;
    s.spacing.button_padding = vec2(6.0, 1.0);
    for (w, edge) in
        [(&mut s.visuals.widgets.inactive, LINE), (&mut s.visuals.widgets.hovered, Color32::from_gray(0x55)), (&mut s.visuals.widgets.active, MINT)]
    {
        w.weak_bg_fill = G0;
        w.bg_fill = G0;
        w.bg_stroke = Stroke::new(1.0, edge);
    }
    let field = egui::DragValue::new(&mut v).speed(step * 0.25).fixed_decimals(digits).update_while_editing(false);
    let a = child.add_sized(rect.size(), field).on_hover_cursor(CursorIcon::ResizeHorizontal);
    if a.dragged() {
        v = (v / step).round() * step;
    }
    if a.drag_stopped() || a.lost_focus() || a.changed() && !a.dragged() {
        ui.data_mut(|d| d.remove::<f64>(id));
        let v = (v * 1e4).round() / 1e4;
        return ((v - value).abs() > 0.5 * 10f64.powi(-(digits as i32))).then_some(v);
    }
    if a.dragged() || a.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, v));
    }
    None
}

/// Name on the left, value and unit on the right.
pub fn pair(ui: &mut Ui, name: &str, text: &str, unit: &str) {
    pair_in(ui, name, text, unit, INK);
}

pub fn pair_in(ui: &mut Ui, name: &str, words: &str, unit: &str, ink: Color32) {
    let (r, _) = strip(ui, 20.0, Sense::hover());
    let p = ui.painter();
    let w = value(p, pos2(r.right() - 9.0, r.center().y), words, unit, ink);
    let name = fitted(p, name, text(), r.width() - w - 26.0);
    write(p, pos2(r.left() + 9.0, r.center().y), Align::Min, &name, text(), MID);
}

/// A few lines of running text.
pub fn note(ui: &mut Ui, words: &str) {
    note_in(ui, words, MID);
}

pub fn note_in(ui: &mut Ui, words: &str, ink: Color32) {
    let width = ui.available_width();
    let g = ui.painter().layout(words.to_string(), text(), ink, width - 18.0);
    let (r, _) = strip(ui, g.size().y + 10.0, Sense::hover());
    ui.painter().galley(pos2(r.left() + 9.0, r.top() + 4.0), g, ink);
}

/// A row with a name on the left and room for something that can be used on the right.
pub fn field(ui: &mut Ui, name: &str, left: f32) -> Rect {
    let (r, _) = strip(ui, 23.0, Sense::hover());
    write(ui.painter(), pos2(r.left() + 9.0, r.center().y), Align::Min, name, text(), MID);
    Rect::from_min_max(pos2(r.left() + left, r.top()), pos2(r.right() - 9.0, r.bottom()))
}

/// Empty room.
pub fn gap(ui: &mut Ui, height: f32) {
    strip(ui, height, Sense::hover());
}

/// A sign and a word in its colour.
pub fn sign(p: &Painter, right: Pos2, icon: Icon, word: &str, ink: Color32) {
    let w = if word.is_empty() { 0.0 } else { write(p, right, Align::Max, word, text(), ink) + 4.0 };
    icons::draw(p, pos2(right.x - w - 5.0, right.y), 11.0, 1.8, icon, ink);
}

#[derive(Clone)]
pub struct Col {
    pub title: &'static str,
    pub width: f32,
    /// Texts stand on the left, numbers on the right.
    pub left: bool,
}

pub const fn col(title: &'static str, width: f32) -> Col {
    Col { title, width, left: false }
}
pub const fn words(title: &'static str, width: f32) -> Col {
    Col { title, width, left: true }
}

/// What stands in a cell of a table.
#[derive(Default, Clone)]
pub struct Entry {
    pub text: String,
    /// In a quieter grey behind the text.
    pub more: String,
    pub ink: Option<Color32>,
    pub icon: Option<(Icon, Color32)>,
    /// Length of a bar below the number.
    pub bar: f32,
    /// A small picture instead of a text.
    pub picture: Option<egui::TextureId>,
}

impl Entry {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }
    pub fn low(text: impl Into<String>) -> Self {
        Self::new(text).ink(LOW)
    }
    pub fn mid(text: impl Into<String>) -> Self {
        Self::new(text).ink(MID)
    }
    pub fn picture(t: egui::TextureId) -> Self {
        Self { picture: Some(t), ..Self::default() }
    }
    pub fn more(mut self, more: impl Into<String>) -> Self {
        self.more = more.into();
        self
    }
    pub fn ink(mut self, ink: Color32) -> Self {
        self.ink = Some(ink);
        self
    }
    pub fn icon(mut self, icon: Icon, ink: Color32) -> Self {
        self.icon = Some((icon, ink));
        self
    }
    pub fn bar(mut self, length: f64) -> Self {
        self.bar = length as f32;
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Plain,
    Raised,
    Chosen,
}

#[derive(Default)]
pub struct Hits {
    pub row: Option<usize>,
    pub hover: Option<usize>,
    pub head: Option<usize>,
}

/// How a table behaves.
#[derive(Clone, Copy, Default)]
pub struct Way {
    pub scroll: bool,
    /// The column that gives the order. Titles can be clicked then.
    pub sorted: Option<usize>,
    /// Rows light up below the pointer and can be clicked.
    pub pick: bool,
}

/// A table. Columns without a width share what is left.
pub fn table(ui: &mut Ui, name: &str, cols: &[Col], rows: usize, way: Way, tone: impl Fn(usize) -> Tone, entry: impl Fn(usize, usize) -> Entry) -> Hits {
    let mut hits = Hits::default();
    let fixed: f32 = cols.iter().map(|c| c.width).sum();
    let open = cols.iter().filter(|c| c.width == 0.0).count();
    let full = ui.available_width();
    let wide = |c: &Col| match (c.width, open) {
        (0.0, n) => ((full - fixed) / n as f32).max(20.0),
        (w, 0) => w * full / fixed,
        (w, _) => w,
    };
    if cols.iter().any(|c| !c.title.is_empty()) {
        let (r, _) = strip(ui, ROW, Sense::hover());
        let mut x = r.left();
        for (i, c) in cols.iter().enumerate() {
            let w = wide(c);
            let cell = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
            let mut ink = if way.sorted == Some(i) { INK } else { LOW };
            if way.sorted.is_some() {
                let a = ui.interact(cell, ui.scope_id().with((name, "head", i)), Sense::click());
                named(&a, c.title);
                if a.hovered() {
                    ink = INK;
                }
                if a.clicked() {
                    hits.head = Some(i);
                }
            }
            let at = if c.left { (pos2(x + 7.0, r.center().y), Align::Min) } else { (pos2(x + w - 7.0, r.center().y), Align::Max) };
            write(&ui.painter().with_clip_rect(cell.intersect(ui.clip_rect())), at.0, at.1, c.title, text(), ink);
            x += w;
        }
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
    }
    // A row that has just been chosen comes into view.
    let memory = Id::unique((name, "chosen rows"));
    let chosen: Vec<usize> = if way.scroll { (0..rows).filter(|r| tone(*r) == Tone::Chosen).collect() } else { Vec::new() };
    let before: Vec<usize> = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(memory), chosen.clone()));
    let new = chosen.into_iter().rev().find(|r| !before.contains(r));
    let mut body = |ui: &mut Ui| {
        for row in 0..rows {
            let (r, a) = strip(ui, ROW, if way.pick { Sense::click() } else { Sense::hover() });
            if new == Some(row) {
                ui.scroll_to_rect(r, None);
            }
            if !ui.is_rect_visible(r) {
                continue;
            }
            let t = tone(row);
            let fill = match t {
                Tone::Chosen => Some(CHOSEN),
                _ if way.pick && a.hovered() => Some(HOVER),
                Tone::Raised => Some(Color32::from_gray(0x2b)),
                Tone::Plain => None,
            };
            if let Some(f) = fill {
                ui.painter().rect_filled(r, 0.0, f);
            }
            if a.has_focus() {
                ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, MINT), egui::StrokeKind::Inside);
            }
            if a.hovered() {
                hits.hover = Some(row);
            }
            if a.clicked() {
                hits.row = Some(row);
            }
            let mut x = r.left();
            let mut label = String::new();
            for (i, c) in cols.iter().enumerate() {
                let w = wide(c);
                let cell = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
                x += w;
                let e = entry(row, i);
                if !e.text.is_empty() {
                    label += &e.text;
                    label.push(' ');
                }
                cell_of(&ui.painter().with_clip_rect(cell.intersect(ui.clip_rect())), cell, c, &e, t);
            }
            if way.pick {
                a.widget_info(|| WidgetInfo::selected(Role::Row, true, t == Tone::Chosen, label.trim()));
            }
        }
    };
    if way.scroll {
        ScrollArea::vertical().id_salt(name).auto_shrink([false, false]).show(ui, body);
    } else {
        body(ui);
    }
    hits
}

fn cell_of(p: &Painter, cell: Rect, c: &Col, e: &Entry, t: Tone) {
    let y = cell.center().y;
    if let Some(t) = e.picture {
        p.image(t, Rect::from_center_size(pos2(cell.left() + 15.0, y), vec2(15.0, 15.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    let low = if t == Tone::Chosen { Color32::from_rgb(0xa9, 0xd6, 0xc3) } else { LOW };
    let ink = match e.ink {
        Some(LOW) => low,
        Some(MID) if t == Tone::Chosen => ON_CHOSEN,
        Some(c) => c,
        None => INK,
    };
    if c.left {
        let mut x = cell.left() + 7.0;
        if let Some((icon, ink)) = e.icon {
            icons::draw(p, pos2(x + 5.0, y), 11.0, 1.8, icon, ink);
            x += 14.0;
        }
        let shown = fitted(p, &e.text, text(), cell.right() - 4.0 - x);
        x += write(p, pos2(x, y), Align::Min, &shown, text(), ink);
        if !e.more.is_empty() && shown == e.text {
            let more = fitted(p, &e.more, text(), cell.right() - 6.0 - x);
            // Half a unit says nothing.
            if more == e.more || e.more.chars().count() > 8 {
                write(p, pos2(x + 3.0, y), Align::Min, &more, text(), low);
            }
        }
        return;
    }
    let mut x = cell.right() - 7.0;
    if e.more == "!" {
        write(p, pos2(x, y), Align::Min, "!", mono(), WARN);
    } else if !e.more.is_empty() {
        x -= write(p, pos2(x, y), Align::Max, &e.more, mono(), low) + 6.0;
    }
    write(p, pos2(x, y), Align::Max, &e.text, mono(), ink);
    if e.bar > 0.0 {
        let c = MINT;
        p.rect_filled(Rect::from_min_size(pos2(cell.left() + 7.0, cell.bottom() - 4.0), vec2(e.bar.min(cell.width() - 14.0), 2.0)), 0.0, c);
    }
}

/// A safety factor. Above ten nobody needs the second digit.
pub fn factor(v: f64) -> String {
    num(v, if v < 10.0 { 2 } else { 1 })
}

/// A number with a fixed count of digits and a real minus sign.
pub fn num(v: f64, digits: usize) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    let s = format!("{v:.digits$}");
    match s.strip_prefix('-') {
        Some(p) if p.chars().all(|c| c == '0' || c == '.') => p.to_string(),
        Some(p) => format!("−{p}"),
        None => s,
    }
}

/// Large counts in thousands and millions.
pub fn count(v: f64) -> String {
    match v {
        v if v >= 1e6 => format!("{} M", num(v / 1e6, 2)),
        v if v >= 1e4 => format!("{} k", num(v / 1e3, 0)),
        v if v >= 1e3 => format!("{} k", num(v / 1e3, 1)),
        v => num(v, 0),
    }
}

pub fn time(seconds: f64) -> String {
    match seconds {
        s if s >= 60.0 => format!("{}:{:02} min", s as u64 / 60, s as u64 % 60),
        s if s >= 1.0 => format!("{} s", num(s, 1)),
        s => format!("{} ms", num(s * 1e3, 0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        assert_eq!(num(-0.004, 2), "0.00");
        assert_eq!(num(-1.5, 1), "−1.5");
        assert_eq!(num(f64::NAN, 1), "–");
        assert_eq!(count(198_765.0), "199 k");
        assert_eq!(count(1_995_528.0), "2.00 M");
        assert_eq!(time(98.4), "1:38 min");
        assert_eq!(time(0.74), "740 ms");
    }
}
