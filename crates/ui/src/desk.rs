//! Everything the window knows, and the commands that change it. Buttons, menus, keys and the
//! command line all end in `run`.

use crate::gpu::{Gpu, Mode, Quality, Register};
use crate::scene::{Camera, Cut, Hit, Look, Store};
use crate::stage::Stage;
use crate::views::cells::Lab;
use crate::widgets::num;
use crate::work::{Ask, STOPPED, Tell, Worker};
use egui::{Context, Key, Modifiers, Rect, TextureHandle, Ui, pos2, vec2};
use latticewright_engine::cells::CELLS;
use latticewright_engine::lattice::{Inside, Lattice};
use latticewright_engine::part::{EXAMPLES, Part};
use latticewright_engine::session::{COMMANDS, Session, State, commands};
use latticewright_engine::study::Run;
use latticewright_engine::vec3::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Start,
    Model,
    Stress,
    Walls,
    Cells,
    Runs,
    Checks,
}

impl View {
    pub const ALL: [(View, &'static str, &'static str); 7] = [
        (View::Start, "start", "Start"),
        (View::Model, "model", "Model"),
        (View::Stress, "stress", "Stress"),
        (View::Walls, "walls", "Walls"),
        (View::Cells, "cells", "Cell lab"),
        (View::Runs, "runs", "Runs and compare"),
        (View::Checks, "checks", "Checks"),
    ];

    pub fn named(word: &str) -> Option<Self> {
        Self::ALL.iter().find(|v| v.1 == word).map(|v| v.0)
    }

    /// The three views with the large picture of the part.
    pub fn is_work(self) -> bool {
        matches!(self, View::Model | View::Stress | View::Walls)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// What a person asked for.
    Asked,
    Plain,
    Good,
    Care,
    Bad,
}

pub struct Entry {
    pub seconds: u64,
    pub tone: Tone,
    pub text: String,
}

/// A long answer that needs more room than the journal has.
pub struct Sheet {
    pub title: String,
    pub text: String,
}

/// What is known about the walls of a shape, found out once.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    /// Thinnest and thickest wall that is asked for, in mm.
    pub walls: [f64; 2],
    /// Lowest, mean and highest filled share.
    pub density: [f64; 3],
}

impl Facts {
    fn of(l: &Lattice) -> Self {
        if l.inside != Inside::Lattice {
            return Self::default();
        }
        let (mut walls, mut density, mut n) = ([f64::MAX, 0.0f64], [f64::MAX, 0.0, 0.0f64], 0.0);
        for e in 0..l.grid.len() {
            let [i, j, k] = l.grid.place(e);
            let p = l.grid.centre(i, j, k);
            let s = l.space.at(p);
            if s[2] < -l.skin && s[1] > 0.0 && s[0] < 0.0 {
                let (w, d) = (l.wall(p), l.density(p));
                walls = [walls[0].min(w), walls[1].max(w)];
                density = [density[0].min(d), density[1] + d, density[2].max(d)];
                n += 1.0;
            }
        }
        if n == 0.0 {
            return Self::default();
        }
        density[1] /= n;
        Self { walls, density }
    }
}

/// What the right side of the model view is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Lattice,
    Face,
    Material,
}

/// Movement of the part on the screen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Swing {
    pub times: f64,
    pub play: bool,
    pub phase: f64,
}

impl Swing {
    pub fn now(&self) -> f64 {
        if self.play { self.times * (0.5 - 0.5 * (self.phase * std::f64::consts::TAU).cos()) } else { self.times }
    }
}

/// Commands that only change what is on the screen.
pub const LOCAL: &[(&str, &str, &str)] = &[
    ("view", "view model | stress | walls | cells | runs | checks | start", "Another view"),
    ("cut", "cut y 0 | cut flip | cut play | cut off", "Open the part along a plane"),
    ("colour", "colour resin | stress | walls", "What the colours show"),
    ("shape", "shape 20 | shape play | shape 0", "Show the movement, so many times enlarged"),
    ("look", "look -64 17 | look -64 17 292 | look home", "Camera: around, above and distance"),
    ("lab", "lab gyroid schwarz density 22 cell 8", "Two cells side by side"),
    ("edit", "edit lattice | edit material | edit face 7", "What the right side of the model shows"),
    ("quality", "quality auto | low | high", "How fine the 3D pictures are"),
    ("stop", "stop", "End the calculation that is running"),
];

/// What the colours show, as a word of the command line.
pub fn colour_word(m: Mode) -> &'static str {
    match m {
        Mode::Stress => "stress",
        Mode::Walls => "walls",
        _ => "resin",
    }
}

pub struct Desk {
    pub ctx: Context,
    pub worker: Worker,
    pub state: Option<State>,
    pub facts: Facts,
    /// The three examples of the first page.
    pub shelf: [Option<State>; 3],
    examples: Receiver<(usize, State)>,
    pub view: View,
    pub gpu: Result<Gpu, String>,
    pub store: Store,
    pub start: [Stage; 3],

    pub work: Stage,
    pub colour: Mode,
    pub cut: Cut,
    /// The cut runs through the part by itself.
    pub sweep: Option<f64>,
    pub swing: Swing,
    pub chosen: u16,
    pub hover: Option<Hit>,
    pub focus: Focus,
    /// The load case whose forces are shown and changed.
    pub case: usize,
    /// Chosen one of the thinnest places.
    pub spot: Option<usize>,
    /// The handle of the cut has the mouse.
    pub grabbed: bool,
    pub handle: Option<egui::Pos2>,

    pub pair: [usize; 2],
    pub compared: [Stage; 2],
    pub lab: Lab,
    pub sorted: (usize, bool),

    pub journal: Vec<Entry>,
    pub sheet: Option<Sheet>,
    pub menu: Option<usize>,
    pub line: String,
    pub focus_line: bool,
    pub picked: usize,
    pub past: Vec<String>,
    pub back: usize,

    /// What the running job says, its share, and what a solver has left after each step.
    pub now: (String, Option<f64>),
    pub trace: Vec<[f64; 2]>,
    /// The shape whose walls have to be measured, and when.
    due: Option<Instant>,
    measured: Option<(usize, u64, usize)>,
    /// Whether file dialogs may open.
    pub dialogs: bool,
    begun: Instant,
    last: Instant,
    pub icons: Vec<TextureHandle>,
    pub strip: Option<TextureHandle>,
}

impl Desk {
    /// `gl`: the graphics card of the window.
    pub fn new(ctx: &Context, gl: Option<Arc<glow::Context>>) -> Self {
        let (send, examples) = channel();
        for (i, e) in EXAMPLES.iter().enumerate().skip(1) {
            let (send, ctx, id) = (send.clone(), ctx.clone(), e.0);
            std::thread::spawn(move || {
                if let Ok(s) = Session::example(id) {
                    let _ = send.send((i, s.state()));
                    ctx.request_repaint();
                }
            });
        }
        let small = |az, el, dist, target| Stage::new(Camera::new(az, el, dist, target), 1.1, 128);
        let work = Stage::new(Camera::new(-64.0, 17.0, 292.0, [2.0, 0.0, 35.0]), 1.35, 256);
        let pair = || Stage::new(Camera::new(-64.0, 17.0, 292.0, [2.0, 0.0, 35.0]), 1.15, 256);
        let mut desk = Self {
            ctx: ctx.clone(),
            worker: Worker::new(ctx, || Session::example(EXAMPLES[0].0)),
            state: None,
            facts: Facts::default(),
            shelf: [None, None, None],
            examples,
            view: View::Start,
            gpu: gl.ok_or("no graphics card".to_string()).and_then(Gpu::new),
            store: Store::default(),
            start: [small(-62.0, 18.0, 330.0, [2.0, 0.0, 35.0]), small(-56.0, 44.0, 318.0, [0.0, 0.0, 6.0]), small(-58.0, 26.0, 372.0, [0.0, 0.0, 6.0])],
            work,
            colour: Mode::Resin,
            cut: Cut { on: true, axis: 1, at: 0.0, flip: false },
            sweep: None,
            swing: Swing::default(),
            chosen: 0,
            hover: None,
            focus: Focus::Lattice,
            case: 0,
            spot: None,
            grabbed: false,
            handle: None,
            pair: [0, 0],
            compared: [pair(), pair()],
            lab: Lab::new(),
            sorted: (0, true),
            journal: Vec::new(),
            sheet: None,
            menu: None,
            line: String::new(),
            focus_line: false,
            picked: 0,
            past: Vec::new(),
            back: 0,
            now: (String::new(), None),
            trace: Vec::new(),
            due: None,
            measured: None,
            dialogs: true,
            begun: Instant::now(),
            last: Instant::now(),
            icons: crate::views::cells::icons(ctx),
            strip: None,
        };
        desk.say(Tone::Plain, format!("Latticewright {}", env!("CARGO_PKG_VERSION")));
        if let Err(e) = &desk.gpu {
            let e = format!("No 3D pictures: {e}");
            desk.say(Tone::Bad, e);
        }
        desk
    }

    pub fn say(&mut self, tone: Tone, text: impl Into<String>) {
        self.journal.push(Entry { seconds: self.begun.elapsed().as_secs(), tone, text: text.into() });
        if self.journal.len() > 500 {
            self.journal.drain(..100);
        }
    }

    /// The result that fits to the settings as they are.
    pub fn result(&self) -> Option<Arc<Run>> {
        let s = self.state.as_ref()?;
        s.run().filter(|_| !s.changed).cloned()
    }

    pub fn number_text(&self) -> String {
        self.state.as_ref().and_then(|s| s.current.filter(|_| !s.changed)).map_or("draft".into(), |n| format!("run {n}"))
    }

    // ---- once for every picture of the window

    pub fn tick(&mut self, ctx: &Context) {
        let step = self.last.elapsed().as_secs_f64().min(0.06);
        self.last = Instant::now();
        while let Ok((i, s)) = self.examples.try_recv() {
            self.shelf[i] = Some(s);
        }
        while let Some(t) = self.worker.news() {
            self.hear(t);
        }
        self.keys(ctx);
        if let Some(t) = self.sweep.as_mut() {
            *t += step / 5.2;
            let share = 0.5 - 0.5 * (*t * std::f64::consts::TAU).cos();
            if let Some(p) = self.state.as_ref().map(|s| s.part.clone()) {
                let a = self.cut.axis;
                // Never quite to the ends, where nothing or everything is left.
                self.cut.at = p.lo[a] + (p.hi[a] - p.lo[a]) * (0.02 + 0.9 * share);
            }
            ctx.request_repaint();
        }
        if self.swing.play {
            self.swing.phase += step / 1.5;
            ctx.request_repaint();
        }
        self.errands();
        self.store.sweep();
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(f) = files.first() {
            self.run(&format!("open {}", quoted(&f.to_string_lossy())));
        }
        if self.worker.busy().is_some() {
            // The clock of the job goes on.
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    /// Small jobs that the window gives itself when nothing else is going on.
    fn errands(&mut self) {
        let Some(s) = &self.state else { return };
        let shape = (Arc::as_ptr(&s.lattice) as usize, s.plan.nozzle.to_bits(), s.plan.layers);
        if s.walls.is_some() {
            self.measured = Some(shape);
        }
        if self.measured != Some(shape) && self.due.is_none() {
            self.due = Some(Instant::now() + Duration::from_millis(500));
        }
        if !self.worker.idle() {
            return;
        }
        if self.view == View::Runs {
            let bare = self.pair.iter().find(|n| s.number(**n).is_some_and(|r| r.lattice.is_none()));
            if let Some(n) = bare {
                return self.worker.ask(Ask::Shape(*n), "", true);
            }
        }
        if self.view == View::Cells
            && let Some(line) = self.lab.wish(&s.labs)
        {
            return self.worker.ask(Ask::Line(line), "", true);
        }
        match self.due {
            Some(t) if t <= Instant::now() => {
                self.due = None;
                self.measured = Some(shape);
                self.worker.ask(Ask::Line("check".into()), "", true);
            }
            Some(t) => self.ctx.request_repaint_after(t - Instant::now()),
            None => {}
        }
    }

    /// Whether nothing is calculated any more and all pictures are as fine as they get.
    pub fn resting(&self) -> bool {
        let drawing = match self.view {
            View::Start => self.start.iter().any(|s| s.busy),
            v if v.is_work() => self.work.busy,
            View::Runs => self.compared.iter().any(|s| s.busy),
            View::Cells => self.lab.stages.iter().any(|s| s.busy),
            _ => false,
        };
        self.state.is_some() && self.shelf.iter().all(Option::is_some) && self.worker.idle() && self.due.is_none() && !self.lab.waits() && !drawing
    }

    fn hear(&mut self, t: Tell) {
        match t {
            Tell::Begin(_) => {
                self.now = (String::new(), None);
                self.trace.clear();
            }
            Tell::Now(t, s) => {
                if self.now.0 != t {
                    self.trace.clear();
                }
                self.now = (t, s);
            }
            Tell::Left(step, left) => {
                // A new system begins from the front.
                if self.trace.last().is_some_and(|l| l[0] >= step as f64) {
                    self.trace.clear();
                }
                self.trace.push([step as f64, left]);
            }
            Tell::Lattice(l) => {
                if let Some(s) = &mut self.state {
                    self.facts = Facts::of(&l);
                    s.lattice = l;
                }
            }
            Tell::State(s) => self.take(*s),
            Tell::Done { id, result, seconds } => {
                let Some(job) = self.worker.done(id) else { return };
                self.now = (String::new(), None);
                match result {
                    Ok(text) if !job.quiet => self.answer(&job.line, &text, seconds),
                    Err(e) if !job.quiet => self.say(if e == STOPPED { Tone::Care } else { Tone::Bad }, e),
                    Err(e) if id == 1 => self.say(Tone::Bad, e),
                    _ => {}
                }
            }
        }
    }

    fn take(&mut self, s: State) {
        let new = self.state.as_ref().is_none_or(|o| !Arc::ptr_eq(&o.part, &s.part));
        if self.state.as_ref().is_none_or(|o| !Arc::ptr_eq(&o.lattice, &s.lattice)) {
            self.facts = Facts::of(&s.lattice);
            self.spot = None;
        }
        if new {
            self.work.put(Camera::around(&s.part));
            self.compared.iter_mut().for_each(|c| c.put(Camera::around(&s.part)));
            (self.cut, self.sweep, self.swing) = (Cut::for_part(&s.part), None, Swing::default());
            (self.chosen, self.hover, self.focus, self.case) = (0, None, Focus::Lattice, 0);
            // A part that nobody holds or pushes yet waits for a click on its faces.
            if s.plan.holds.is_empty() && s.plan.cases.is_empty() {
                (self.focus, self.cut.on) = (Focus::Face, false);
            }
            self.pair = partners(&s);
        }
        if s.number(self.pair[0]).is_none() || s.number(self.pair[1]).is_none() {
            self.pair = partners(&s);
        }
        if self.shelf[0].is_none() {
            self.shelf[0] = Some(s.clone());
        }
        self.case = self.case.min(s.plan.cases.len().saturating_sub(1));
        self.state = Some(s);
    }

    // ---- commands

    pub fn run(&mut self, line: &str) {
        for one in commands(line).into_iter().map(str::to_string).collect::<Vec<_>>() {
            self.say(Tone::Asked, one.clone());
            if let Err(e) = self.one(&one) {
                self.say(Tone::Bad, e);
            }
        }
    }

    fn one(&mut self, line: &str) -> Result<(), String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (name, rest) = (words[0].to_lowercase(), &words[1..]);
        let first = rest.first().map(|w| w.to_lowercase()).unwrap_or_default();
        let number = |i: usize| rest.get(i).and_then(|w| w.replace(',', ".").parse::<f64>().ok()).filter(|v| v.is_finite());
        match name.as_str() {
            "view" => {
                let v = View::named(&first).ok_or("the views are start, model, stress, walls, cells, runs and checks")?;
                self.show_view(v);
            }
            "cut" => self.cut_by(&first, number(1))?,
            "colour" | "color" => {
                self.colour = match first.as_str() {
                    "resin" => Mode::Resin,
                    "stress" => Mode::Stress,
                    "walls" => Mode::Walls,
                    _ => return Err("colours show resin, stress or walls".into()),
                };
            }
            "shape" => {
                let most = self.largest().ok_or("there is no movement to show yet. Solve first")?;
                match first.as_str() {
                    "play" => {
                        if self.swing.times == 0.0 {
                            self.swing.times = (0.4 * most).max(1.0).round();
                        }
                        self.swing.play = !self.swing.play;
                        self.swing.phase = 0.0;
                    }
                    _ => {
                        let v = number(0).filter(|v| *v >= 0.0).ok_or("say how many times larger: shape 20")?;
                        self.swing = Swing { times: v.min(most), ..Swing::default() };
                        if v > most {
                            self.say(Tone::Care, format!("{} times is the most for this part", num(most, 0)));
                        }
                    }
                }
            }
            "look" => match (first.as_str(), number(0), number(1)) {
                ("home", ..) => self.work.cam = self.work.home,
                (_, Some(az), Some(el)) => {
                    let near = self.work.near;
                    let c = &mut self.work.cam;
                    (c.az, c.el) = (az, el.clamp(-12.0, 89.0));
                    if let Some(d) = number(2) {
                        c.dist = d.clamp(near[0], near[1]);
                    }
                }
                _ => return Err("say how far around and above: look -64 17".into()),
            },
            "lab" => {
                self.lab.set(rest)?;
                if self.view != View::Cells {
                    self.show_view(View::Cells);
                }
            }
            "edit" => {
                let focus = match first.as_str() {
                    "lattice" => Focus::Lattice,
                    "material" => Focus::Material,
                    "face" => Focus::Face,
                    _ => return Err("edit lattice, material or a face: edit face 7".into()),
                };
                let faces = self.state.as_ref().map_or(0, |s| s.part.faces.len());
                self.show_view(View::Model);
                if let Some(f) = number(1).filter(|_| focus == Focus::Face) {
                    if f < 1.0 || f > faces as f64 {
                        return Err(format!("there is no face {f}, the part has {faces}"));
                    }
                    self.chosen = 0;
                    self.choose(f as u16);
                }
                self.focus = focus;
            }
            "quality" => {
                let q = match first.as_str() {
                    "auto" => Quality::Auto,
                    "low" => Quality::Low,
                    "high" => Quality::High,
                    _ => return Err("quality is auto, low or high".into()),
                };
                if let Ok(g) = &mut self.gpu {
                    g.quality = q;
                }
                self.say(Tone::Good, format!("quality {first}"));
            }
            "stop" => {
                if !self.worker.stop() {
                    self.say(Tone::Plain, "nothing is running");
                }
            }
            "open" | "save" | "export" | "report" if self.dialogs && (rest.is_empty() || rest == ["project"]) => {
                if let Some(path) = self.ask_for_file(&name, !rest.is_empty()) {
                    let line = format!("{name} {}", quoted(&path.to_string_lossy()));
                    self.say(Tone::Asked, line.clone());
                    self.worker.ask(Ask::Line(line.clone()), &line, false);
                }
            }
            _ => self.worker.ask(Ask::Line(line.into()), line, false),
        }
        Ok(())
    }

    fn ask_for_file(&self, name: &str, project: bool) -> Option<PathBuf> {
        let part = self.state.as_ref().map_or("part".into(), |s| s.part.source.clone());
        let stem = PathBuf::from(&part).file_stem().map_or("part".into(), |s| s.to_string_lossy().into_owned());
        let d = rfd::FileDialog::new();
        match name {
            "open" if project => d.set_title("Open a project").add_filter("Latticewright project", &["lwp"]).pick_file(),
            "open" => d.set_title("Open a part").add_filter("Parts and projects", &["stl", "obj", "3mf", "step", "stp", "lwp"]).pick_file(),
            "save" => match self.state.as_ref().and_then(|s| s.file.clone()) {
                Some(f) => Some(f),
                None => d.set_title("Save the project").add_filter("Latticewright project", &["lwp"]).set_file_name(format!("{stem}.lwp")).save_file(),
            },
            "export" => d
                .set_title("Export the finished part")
                .add_filter("3MF", &["3mf"])
                .add_filter("STL", &["stl"])
                .set_file_name(format!("{stem}-lattice.3mf"))
                .save_file(),
            _ => d.set_title("Save the report").add_filter("Web page", &["html"]).set_file_name(format!("{stem}-proof.html")).save_file(),
        }
    }

    pub fn show_view(&mut self, v: View) {
        self.view = v;
        self.sheet = None;
        self.hover = None;
        match v {
            View::Model => self.colour = Mode::Resin,
            View::Stress => self.colour = Mode::Stress,
            View::Walls | View::Runs => self.colour = Mode::Walls,
            _ => {}
        }
        self.ctx.request_repaint();
    }

    fn cut_by(&mut self, word: &str, at: Option<f64>) -> Result<(), String> {
        let part = self.state.as_ref().map(|s| s.part.clone()).ok_or("there is no part yet")?;
        match word {
            "off" => (self.cut.on, self.sweep) = (false, None),
            "flip" => self.cut.flip = !self.cut.flip,
            "play" => {
                self.cut.on = true;
                let a = self.cut.axis;
                let share = ((self.cut.at - part.lo[a]) / (part.hi[a] - part.lo[a]) - 0.02) / 0.9;
                // Goes on from where the cut is.
                self.sweep = if self.sweep.is_some() { None } else { Some((1.0 - 2.0 * share.clamp(0.0, 1.0)).acos() / std::f64::consts::TAU) };
            }
            "x" | "y" | "z" => {
                let axis = ["x", "y", "z"].iter().position(|a| *a == word).unwrap_or(0);
                if axis != self.cut.axis || !self.cut.on {
                    self.cut.flip = axis == 2;
                    self.cut.at = 0.5 * (part.lo[axis] + part.hi[axis]);
                }
                if let Some(v) = at {
                    self.cut.at = v.clamp(part.lo[axis], part.hi[axis]);
                }
                (self.cut.on, self.cut.axis, self.sweep) = (true, axis, None);
            }
            _ => return Err("cut along x, y or z, or say flip, play or off: cut y 0".into()),
        }
        Ok(())
    }

    /// The most that the movement can be enlarged, if there is one.
    pub fn largest(&mut self) -> Option<f64> {
        let part = self.state.as_ref()?.part.clone();
        let f = self.result()?.fields.clone()?;
        Some(self.store.motion(&f).largest(&part))
    }

    /// Puts an answer of the calculation where it belongs.
    fn answer(&mut self, line: &str, text: &str, seconds: f64) {
        let name = line.split_whitespace().next().unwrap_or("").to_lowercase();
        let lines: Vec<&str> = text.lines().collect();
        match name.as_str() {
            "open" if self.view == View::Start => self.show_view(View::Model),
            "check" if self.view != View::Walls => self.show_view(View::Walls),
            "checks" if self.view != View::Checks => self.show_view(View::Checks),
            "compare" => {
                let n: Vec<usize> = line.split_whitespace().skip(1).filter_map(|w| w.parse().ok()).collect();
                if let [a, b] = n[..] {
                    self.pair = [a, b];
                }
                return self.show_view(View::Runs);
            }
            "cell" => {
                if let Some(c) = self.state.as_ref().and_then(|s| s.labs.last()).map(|l| (l.cell, l.wanted)) {
                    (self.lab.cells[0], self.lab.density) = c;
                }
                self.show_view(View::Cells);
            }
            "help" | "info" | "faces" | "runs" | "cells" | "size" => {
                self.sheet = Some(Sheet { title: line.to_string(), text: text.to_string() });
                return;
            }
            _ => {}
        }
        if name == "checks" || name == "cell" {
            let last = lines.last().filter(|_| name == "checks").or(lines.first()).copied().unwrap_or("");
            return self.say(Tone::Good, last);
        }
        for (i, l) in lines.iter().enumerate().take(9) {
            let (tone, l) = match l.trim_start().split_once(' ') {
                Some(("!", l)) => (Tone::Care, l),
                Some(("·", l)) => (Tone::Plain, l),
                _ if l.contains("It fails") => (Tone::Bad, l.trim()),
                _ => (if i == 0 { Tone::Good } else { Tone::Plain }, l.trim()),
            };
            if !l.is_empty() {
                self.say(tone, l);
            }
        }
        if lines.len() > 9 {
            self.sheet = Some(Sheet { title: line.to_string(), text: text.to_string() });
        }
        if seconds > 5.0 && name != "checks" {
            self.say(Tone::Plain, format!("ready after {}", crate::widgets::time(seconds)));
        }
    }

    fn keys(&mut self, ctx: &Context) {
        let typing = ctx.text_edit_focused();
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::COMMAND, Key::K) {
            self.focus_line = true;
        }
        for (k, line) in [(Key::O, "open"), (Key::S, "save"), (Key::E, "export"), (Key::Z, "undo")] {
            if !(typing && k == Key::Z) && pressed(Modifiers::COMMAND, k) {
                self.run(line);
            }
        }
        for (k, line) in [(Key::F5, "solve averaged"), (Key::F6, "autograde"), (Key::F7, "check"), (Key::F8, "prove")] {
            if pressed(Modifiers::NONE, k) {
                self.run(line);
            }
        }
        if typing {
            return;
        }
        if (self.sheet.is_some() || self.menu.is_some()) && pressed(Modifiers::NONE, Key::Escape) {
            (self.sheet, self.menu) = (None, None);
        }
        for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7].into_iter().enumerate() {
            if pressed(Modifiers::NONE, k) {
                self.show_view(View::ALL[i].0);
            }
        }
        // A button that has the focus is pressed with the same key.
        if self.view.is_work() && ctx.memory(|m| m.focused()).is_none() && pressed(Modifiers::NONE, Key::Space) {
            let _ = self.one("shape play");
        }
    }

    // ---- the window

    pub fn show(&mut self, ui: &mut Ui, host: &mut dyn Register) {
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, crate::theme::G0);
        if let Ok(g) = &mut self.gpu {
            g.begin();
        }
        let (l, r) = (all.left(), all.right());
        let row = |y: f32, h: f32| Rect::from_min_size(pos2(l, y), vec2(r - l, h));
        let mut y = all.top();
        self.menu_bar(ui, row(y, 28.0));
        y += 29.0;
        self.chain(ui, row(y, 46.0));
        y += 47.0;
        self.tabs(ui, row(y, 27.0));
        y += 28.0;
        let bottom = all.bottom() - 21.0 - 1.0 - 25.0 - 1.0;
        let room = Rect::from_min_max(pos2(l, y), pos2(r, bottom));
        match self.view {
            View::Start => self.start_view(ui, room, host),
            View::Model | View::Stress | View::Walls => self.work_view(ui, room, host),
            View::Cells => self.cells_view(ui, room, host),
            View::Runs => self.runs_view(ui, room, host),
            View::Checks => self.checks_view(ui, room),
        }
        self.sheet_over(ui, room);
        self.command_line(ui, row(bottom + 1.0, 25.0));
        self.status(ui, row(bottom + 27.0, 21.0));
        self.menu_open(ui);
        if let Some(e) = self.gpu.as_mut().ok().and_then(|g| g.fault.take()) {
            self.say(Tone::Bad, e);
        }
    }

    /// How the part is shown in the large view.
    pub fn look(&mut self, s: &State) -> Look {
        let run = self.result();
        let fields = run.as_ref().and_then(|r| r.fields.clone());
        let largest = if self.swing.times > 0.0 { self.swing.times } else { 0.0 };
        Look {
            fields: fields.clone(),
            mode: if self.colour == Mode::Stress && fields.is_none() { Mode::Resin } else { self.colour },
            scale: self.scale(run.as_deref().as_slice()),
            limit: if self.colour == Mode::Walls { 1.125 * s.plan.nozzle } else { 0.0 },
            cut: self.cut,
            moved: if fields.is_some() { self.swing.now() } else { 0.0 },
            reach: if fields.is_some() { largest } else { 0.0 },
            chosen: self.chosen,
            hover: self.hover.as_ref().map_or(0, |h| h.face),
            up: s.plan.upright(),
            layer: 0.5 * s.plan.nozzle,
            ..Look::plain(s.lattice.clone())
        }
    }

    /// Ends of the colours for one or more results.
    pub fn scale(&self, runs: &[&Run]) -> [f64; 2] {
        match self.colour {
            Mode::Walls => {
                let all = |a: [f64; 2], r: &&Run| [a[0].min(r.walls[0]), a[1].max(r.walls[2])];
                let some: Vec<&Run> = runs.iter().filter(|r| r.walls[2] > 0.0).copied().collect();
                let [a, b] = if some.is_empty() { self.facts.walls } else { some.iter().fold([f64::MAX, 0.0], all) };
                if b - a > 0.05 { [a, b] } else { [(a - 0.4).max(0.0), a + 0.4] }
            }
            _ => [0.0, runs.iter().map(|r| stress_top(r)).fold(if runs.is_empty() { 1.0 } else { 0.0 }, f64::max)],
        }
    }
}

/// Round number above nearly all of the stress.
pub fn stress_top(r: &Run) -> f64 {
    let v = r.finest().map(|x| x.stresses.nearly_all).or(r.rough.as_ref().map(|x| x.nearly_all)).unwrap_or(1.0);
    let p = 10f64.powf(v.max(1e-6).log10().floor());
    [1.0, 1.2, 1.4, 1.6, 1.8, 2.0, 2.4, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0].into_iter().map(|s| s * p).find(|s| *s >= v * 0.999).unwrap_or(v)
}

/// Even walls and the best other run, to begin a comparison with.
fn partners(s: &State) -> [usize; 2] {
    let lattice = |r: &&Arc<Run>| r.plan.inside == Inside::Lattice;
    let even = s.runs.iter().filter(lattice).find(|r| r.title() == "Even wall").or(s.runs.first());
    let best = s.runs.iter().filter(lattice).find(|r| r.title() == "Autograde").or(s.runs.last());
    [even.map_or(0, |r| r.number), best.map_or(0, |r| r.number)]
}

/// Names with spaces need quotation marks on the command line.
pub fn quoted(path: &str) -> String {
    if path.contains(char::is_whitespace) || path.contains(';') { format!("\"{path}\"") } else { path.to_string() }
}

/// What can follow in the command line: what is put in, and what it means.
pub fn suggestions(line: &str, state: Option<&State>) -> Vec<(String, String, String)> {
    let line = line.trim_start();
    if line.is_empty() {
        return Vec::new();
    }
    let all = || COMMANDS.iter().chain(LOCAL.iter()).map(|c| (c.0, c.1, c.2));
    let Some((name, rest)) = line.split_once(' ') else {
        return all().filter(|c| c.0.starts_with(&line.to_lowercase())).take(12).map(|c| (format!("{} ", c.0), c.1.into(), c.2.into())).collect();
    };
    let Some(c) = all().find(|c| c.0 == name.to_lowercase()) else { return Vec::new() };
    let runs =
        || state.map_or(Vec::new(), |s| s.runs.iter().map(|r| (r.number.to_string(), format!("{}, {} g", r.title(), num(r.grams, 1)))).collect::<Vec<_>>());
    let last = rest.rsplit(' ').next().unwrap_or("").to_lowercase();
    let before = &line[..line.len() - last.len()];
    let next: Vec<(String, String)> = match (c.0, rest.split_whitespace().count() + usize::from(rest.ends_with(' ') || rest.is_empty())) {
        ("lattice" | "cell", 1) | ("lab", 1 | 2) => {
            CELLS.iter().map(|c| (c.id.to_string(), format!("{}, {}", c.name, if c.is_sheet() { "sheet" } else { "struts" }))).collect()
        }
        ("run" | "drop", 1) | ("compare", 1 | 2) => runs(),
        ("view", 1) => View::ALL.iter().map(|v| (v.1.to_string(), v.2.to_string())).collect(),
        ("open", 1) => EXAMPLES.iter().map(|e| (e.0.to_string(), e.1.to_string())).collect(),
        ("open", 2) if rest.starts_with("example") => EXAMPLES.iter().map(|e| (e.0.to_string(), format!("{}, with stored results", e.1))).collect(),
        ("help", 1) => COMMANDS.iter().map(|c| (c.0.to_string(), c.2.to_string())).collect(),
        ("checks", _) => latticewright_engine::checks::ALL.iter().map(|c| (c.to_string(), String::new())).collect(),
        ("solve", 1) => [("averaged", "Averaged material, quick"), ("lattice", "The real walls")].map(|v| (v.0.into(), v.1.into())).to_vec(),
        ("map", 1) => [("box", "In rows"), ("cylinder", "Around an axis"), ("sphere", "Around a point")].map(|v| (v.0.into(), v.1.into())).to_vec(),
        ("colour", 1) => ["resin", "stress", "walls"].map(|v| (v.into(), String::new())).to_vec(),
        ("inside", 1) => ["lattice", "solid", "empty"].map(|v| (v.into(), String::new())).to_vec(),
        ("cut", 1) => ["x", "y", "z", "flip", "play", "off"].map(|v| (v.into(), String::new())).to_vec(),
        ("quality", 1) => ["auto", "low", "high"].map(|v| (v.into(), String::new())).to_vec(),
        ("keep" | "leave" | "fix" | "load", _)
            if rest.trim_end().eq_ignore_ascii_case("face")
                || rest.to_lowercase().starts_with("face ") && rest.split_whitespace().count() <= 2 && !rest.ends_with("  ") =>
        {
            state.map_or(Vec::new(), |s| s.part.faces.iter().enumerate().map(|(i, f)| ((i + 1).to_string(), f.name.clone())).collect())
        }
        ("keep" | "leave" | "fix" | "load", 1) => vec![("face".into(), "and its number, or click it in the picture".into())],
        _ => Vec::new(),
    };
    let found: Vec<_> = next
        .into_iter()
        .filter(|n| n.0.starts_with(&last) && n.0 != last)
        .take(12)
        .map(|(w, m)| (format!("{before}{w} "), format!("{before}{w}"), m))
        .collect();
    if found.is_empty() { vec![(String::new(), c.1.into(), c.2.into())] } else { found }
}

/// The part and its size in a few words.
pub fn size_text(p: &Part) -> String {
    let s = sub(p.hi, p.lo);
    let digits = if len(s) < 20.0 { 1 } else { 0 };
    format!("{} × {} × {}", num(s[0], digits), num(s[1], digits), num(s[2], digits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_knows_what_follows() {
        let first = |l: &str| suggestions(l, None).first().cloned().unwrap_or_default();
        assert_eq!(first("la").0, "lattice ");
        assert_eq!(first("lattice gy").0, "lattice gyroid ");
        assert_eq!(first("lab gyroid sch").0, "lab gyroid schwarz ");
        assert_eq!(first("view st").0, "view start ");
        assert_eq!(first("open example wh").0, "open example wheel ");
        // Nothing to put in, but how the command is written.
        assert!(first("wall ").0.is_empty() && first("wall ").1.starts_with("wall"));
        assert!(suggestions("nonsense x", None).is_empty());
    }

    #[test]
    fn names_with_spaces_stay_one_word() {
        assert_eq!(quoted("a.stl"), "a.stl");
        assert_eq!(quoted("my part.stl"), "\"my part.stl\"");
    }
}
