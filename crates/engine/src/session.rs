//! One line of text in, work done, an answer out. The window and the command line program both
//! talk to this and to nothing else, so everything can be started from both.

use crate::cells::{CELLS, find};
use crate::checks::{self, Check};
use crate::export::{self, thousands};
use crate::files::{Unit, unit};
use crate::grip::{Case, Hold, Push};
use crate::homog;
use crate::lattice::{Inside, Lattice, Map};
use crate::pack::Packed;
use crate::part::{EXAMPLES, Keep, Kind, Part, Shape};
use crate::study::{self, Ground, News, PACE, PETG, Plan, Run, Walls, free_memory, measure};
use crate::tables::{NU, Table, law};
use crate::vec3::*;
use crate::walls;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What a running command tells the outside. Saying false stops it.
pub enum Event<'a> {
    /// What is being done, and which share of it is done if that is known.
    Now(&'a str, Option<f64>),
    /// Step of a solver and what is left of the load.
    Left(usize, f64),
    /// New walls while grading.
    Lattice(Arc<Lattice>),
    /// Something in the state has changed and is worth drawing.
    State(State),
}
pub type Tell<'a> = &'a mut dyn FnMut(Event) -> bool;

/// Everything there is to show. Cheap to copy.
#[derive(Clone)]
pub struct State {
    pub part: Arc<Part>,
    pub plan: Plan,
    pub runs: Vec<Arc<Run>>,
    /// Number of the run that is shown. `None` before the first one.
    pub current: Option<usize>,
    /// The run on show was made with other settings than the ones in the plan.
    pub changed: bool,
    /// The shape for the plan as it is now.
    pub lattice: Arc<Lattice>,
    pub grams: f64,
    pub walls: Option<Arc<walls::Walls>>,
    pub checks: Arc<Vec<Check>>,
    /// Cells that were calculated here, the last one of each kind.
    pub labs: Arc<Vec<Lab>>,
    pub file: Option<PathBuf>,
}

impl State {
    pub fn run(&self) -> Option<&Arc<Run>> {
        self.runs.iter().find(|r| Some(r.number) == self.current)
    }

    pub fn number(&self, n: usize) -> Option<&Arc<Run>> {
        self.runs.iter().find(|r| r.number == n)
    }
}

/// A cell that was calculated on demand.
#[derive(Clone, Debug)]
pub struct Lab {
    pub cell: usize,
    pub wanted: f64,
    pub cubes: usize,
    pub seconds: f64,
    pub result: homog::Averaged,
}

pub struct Session {
    state: State,
    ground: Arc<Ground>,
    old: Vec<Plan>,
    next: usize,
    /// Cubes per second of the last calculation on this computer.
    pace: f64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct File {
    latticewright: u32,
    plan: Plan,
    current: Option<usize>,
    runs: Vec<Run>,
}

/// The examples with results that this program has calculated before.
const STORED: [(&str, &str); 3] =
    [("bracket", include_str!("../stored/bracket.lwp")), ("wheel", include_str!("../stored/wheel.lwp")), ("bar", include_str!("../stored/bar.lwp"))];

/// Usage and meaning of every command, in the order of the work.
pub const COMMANDS: &[(&str, &str, &str)] = &[
    (
        "open",
        "open bracket | open example bracket | open part.stl unit cm | open work.lwp",
        "An example alone or with stored results, an STL, OBJ, 3MF or STEP file, or a project",
    ),
    ("info", "info", "The part, the settings and the last result"),
    ("faces", "faces", "All faces with number, kind and size"),
    ("skin", "skin 1.2", "Solid skin in mm"),
    ("keep", "keep face 7 thickness 2.4 | keep face 7 off", "Solid material behind a face"),
    ("leave", "leave face 2 open | leave face 2 closed", "A face without a skin, so that powder or resin gets out"),
    ("inside", "inside lattice | inside solid | inside empty", "What fills the space between the skin"),
    ("lattice", "lattice gyroid cell 8", "Kind of cell and its size in mm"),
    ("map", "map box | map cylinder 24 axis z at 0 0 0 | map sphere 20", "Cells in rows, around an axis or around a point"),
    ("wall", "wall 0.8", "The same wall everywhere, in mm"),
    ("weight", "weight 62", "The same wall everywhere, so thick that the part weighs this many g"),
    ("grade", "grade wall by stress 0.6 1.8 | ... weight 62", "Thicker walls where the stress is"),
    ("autograde", "autograde weight 62 walls 0.6 1.8", "The stiffest walls for a weight"),
    ("fix", "fix face 3 | fix face 5 y z | fix face 3 off", "Hold a face, along all axes or some"),
    ("load", "load face 7 800 0 0 | ... case 2 | load off", "A force in N along x, y and z on a face"),
    ("material", "material PETG | material stiffness 1500 strength 47 layers 18 density 1.27", "Values of the printed material in MPa and g/cm³"),
    ("layers", "layers z", "Direction in which the layers are stacked"),
    ("solve", "solve averaged | solve lattice voxel 0.5", "The quick calculation, or the one on the real walls"),
    ("size", "size voxel 0.4", "How large a calculation on the real walls gets, without doing it"),
    ("prove", "prove | prove voxel 0.4 | prove alone", "The real walls in two sizes of cubes, and even walls of the same weight next to them"),
    ("check", "check nozzle 0.4", "Thin walls, overhang, closed hollows, loose pieces"),
    ("runs", "runs", "All results so far"),
    ("run", "run 5", "Go back to a result and its settings"),
    ("drop", "drop 5", "Forget a result"),
    ("compare", "compare 3 5", "Two results side by side"),
    ("cell", "cell gyroid density 20 voxels 48", "Calculate the stiffness of a cell now"),
    ("cells", "cells density 20", "All 20 cells at one filled share"),
    ("checks", "checks | checks hole", "Calculations with a known answer"),
    ("export", "export bracket.3mf | export bracket.stl detail 0.3", "The finished part, checked before it is written"),
    ("report", "report bracket.html", "The proof as a page to read and print"),
    ("save", "save bracket.lwp", "The project with all results"),
    ("undo", "undo", "Take back the last change of the settings"),
    ("help", "help | help prove", "This list"),
];

type Answer = Result<String, String>;

struct Words<'a> {
    all: Vec<&'a str>,
    at: usize,
}

impl<'a> Words<'a> {
    fn next(&mut self) -> Option<&'a str> {
        self.at += 1;
        self.all.get(self.at - 1).copied()
    }

    /// Takes the next word if it is this one.
    fn take(&mut self, word: &str) -> bool {
        let yes = self.all.get(self.at).is_some_and(|w| w.eq_ignore_ascii_case(word));
        self.at += usize::from(yes);
        yes
    }

    fn number(&mut self, what: &str) -> Result<f64, String> {
        let w = self.next().ok_or_else(|| format!("{what} is missing"))?;
        let v: f64 = w
            .trim_end_matches("mm")
            .trim_end_matches(['g', 'N', '%'])
            .replace(',', ".")
            .parse()
            .map_err(|_| format!("{what} has to be a number, not \"{w}\""))?;
        if v.is_finite() { Ok(v) } else { Err(format!("{what} has to be a number, not \"{w}\"")) }
    }

    fn within(&mut self, what: &str, lo: f64, hi: f64) -> Result<f64, String> {
        let v = self.number(what)?;
        if v < lo || v > hi { Err(format!("{what} has to be between {lo} and {hi}")) } else { Ok(v) }
    }

    fn end(&mut self) -> Result<(), String> {
        self.next().map_or(Ok(()), |w| Err(format!("\"{w}\" is one word too many")))
    }

    fn done(&self) -> bool {
        self.at >= self.all.len()
    }
}

/// Cuts a line at every ";" that does not stand in quotation marks. Notes behind "#" are left out.
pub fn commands(line: &str) -> Vec<&str> {
    let (mut out, mut start, mut quoted) = (Vec::new(), 0, false);
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&line[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&line[start..]);
    out.into_iter().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect()
}

/// A line into words. Names of files with spaces stand in quotation marks.
fn words(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line.trim();
    while !rest.is_empty() {
        let (word, after) = match rest.strip_prefix('"') {
            Some(r) => r.split_once('"').unwrap_or((r, "")),
            None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
        };
        out.push(word);
        rest = after.trim_start();
    }
    out
}

/// A number without useless zeros.
pub fn short(v: f64) -> String {
    // Without a minus in front of nothing.
    let s = format!("{:.3}", if v.abs() < 5e-4 { 0.0 } else { v });
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Digits after the point for a movement in mm: three, or more so that small ones keep three figures.
pub fn digits(v: f64) -> usize {
    if v == 0.0 || !v.is_finite() { 3 } else { (2.0 - v.abs().log10().floor()).clamp(3.0, 7.0) as usize }
}

/// A movement in mm.
pub fn fine(v: f64) -> String {
    format!("{v:.*}", digits(v))
}

/// "12 % less" or "3 % more", for a change of 0.88 or 1.03.
pub fn change(times: f64) -> String {
    format!("{:.0} % {}", 100.0 * (times - 1.0).abs(), if times > 1.0 { "more" } else { "less" })
}

impl Session {
    pub fn new() -> Result<Self, String> {
        Self::with(Part::example(Shape::Bracket)?)
    }

    fn with(part: Part) -> Result<Self, String> {
        let part = Arc::new(part);
        let plan = Plan::new(&part);
        let ground = Arc::new(Ground::new(&part, &plan, None)?);
        let (lattice, grams) = draft(&ground, &plan, None)?;
        let state = State {
            part,
            plan,
            runs: Vec::new(),
            current: None,
            changed: false,
            lattice,
            grams,
            walls: None,
            checks: Arc::default(),
            labs: Arc::default(),
            file: None,
        };
        Ok(Self { state, ground, old: Vec::new(), next: 1, pace: PACE })
    }

    pub fn state(&self) -> State {
        self.state.clone()
    }

    /// Does what a line says. Several commands may stand in one line, with ";" between them.
    pub fn line(&mut self, line: &str, tell: Tell) -> Answer {
        let mut out = Vec::new();
        for one in commands(line) {
            out.push(self.command(one, tell)?);
        }
        Ok(out.join("\n"))
    }

    fn command(&mut self, line: &str, tell: Tell) -> Answer {
        let all = words(line);
        let Some(name) = all.first().map(|w| w.to_lowercase()) else { return Ok(String::new()) };
        let mut w = Words { all, at: 1 };
        match name.as_str() {
            "open" => self.open(&mut w, tell),
            "info" => Ok(self.info()),
            "faces" => Ok(self.faces()),
            "solve" => self.solve(&mut w, tell),
            "size" => self.size(&mut w),
            "prove" => self.prove(&mut w, tell),
            "check" => self.check(&mut w, tell),
            "runs" => Ok(self.runs()),
            "run" => self.go_back(&mut w),
            "drop" => self.drop(&mut w),
            "compare" => self.compare(&mut w),
            "cell" => self.cell(&mut w, tell),
            "cells" => cells(&mut w),
            "checks" => self.checks(&mut w, tell),
            "export" => self.export(&mut w, tell),
            "report" => self.report(&mut w, tell),
            "save" => self.save(&mut w),
            "undo" => self.undo(tell),
            "help" => help(&mut w),
            _ => self.change(&name, &mut w, tell),
        }
    }

    /// Commands that change the plan.
    fn change(&mut self, name: &str, w: &mut Words, tell: Tell) -> Answer {
        let mut plan = self.state.plan.clone();
        let faces = self.state.part.faces.len() as u16;
        let face = |w: &mut Words| -> Result<u16, String> {
            w.take("face");
            let f = w.number("the number of the face")?;
            if f < 1.0 || f > faces as f64 { Err(format!("there is no face {f}, the part has {faces}. \"faces\" lists them")) } else { Ok(f as u16) }
        };
        let label = |f: u16| self.state.part.faces[f as usize - 1].name.clone();
        let mut solve = false;
        let text = match name {
            "skin" => {
                plan.skin = w.within("the skin", 0.0, 50.0)?;
                format!("skin {} mm", short(plan.skin))
            }
            "keep" => {
                let f = face(w)?;
                plan.keeps.retain(|k| k.face != f);
                if w.take("off") {
                    format!("face {f}, {}: nothing solid behind it", label(f))
                } else {
                    w.take("thickness");
                    let t = if w.done() { 2.0 } else { w.within("the thickness", 0.1, 100.0)? };
                    plan.keeps.push(Keep { face: f, thickness: t });
                    format!("face {f}, {}: {} mm solid behind it", label(f), short(t))
                }
            }
            "leave" => {
                let f = face(w)?;
                plan.open.retain(|o| *o != f);
                if w.take("closed") {
                    format!("face {f}, {}: closed", label(f))
                } else if w.take("open") {
                    plan.open.push(f);
                    format!("face {f}, {}: open, without a skin", label(f))
                } else {
                    return Err("say whether the face is open or closed: leave face 2 open".into());
                }
            }
            "inside" => {
                plan.inside = match w.next().map(str::to_lowercase).as_deref() {
                    Some("lattice") => Inside::Lattice,
                    Some("solid") => Inside::Solid,
                    Some("empty") => Inside::Empty,
                    _ => return Err("inside is lattice, solid or empty".into()),
                };
                solve = true;
                plan.title()
            }
            "lattice" => {
                let id = w.next().ok_or("name a cell: lattice gyroid cell 8")?;
                let cell = find(id)
                    .ok_or_else(|| format!("there is no cell called {id}. The cells are {}", CELLS.iter().map(|c| c.id).collect::<Vec<_>>().join(", ")))?;
                plan.cell = cell.id.into();
                plan.inside = Inside::Lattice;
                w.take("cell");
                if !w.done() {
                    let most = (0..3).map(|a| self.state.part.hi[a] - self.state.part.lo[a]).fold(0.0, f64::max);
                    plan.size = w.within("the size of a cell", 1.0, most.max(2.0))?;
                }
                format!("{} in cells of {} mm", cell.name, short(plan.size))
            }
            "map" => {
                plan.map = self.map(w)?;
                map_text(&plan.map)
            }
            "wall" => {
                plan.walls = Walls::Even { wall: w.within("the wall", 0.05, 0.5 * plan.size)? };
                walls_text(&plan.walls)
            }
            "weight" => {
                plan.walls = Walls::Weight { grams: w.within("the weight", 0.01, 1e7)? };
                solve = true;
                walls_text(&plan.walls)
            }
            "grade" => {
                w.take("wall");
                w.take("by");
                if !w.take("stress") {
                    return Err("walls can follow the stress: grade wall by stress 0.6 1.8".into());
                }
                let (thin, thick) = thin_thick(w, &plan)?;
                let grams = if w.take("weight") { Some(w.within("the weight", 0.01, 1e7)?) } else { None };
                plan.walls = Walls::Stress { thin, thick, grams };
                solve = true;
                walls_text(&plan.walls)
            }
            "autograde" => {
                w.take("weight");
                let now = match plan.walls {
                    Walls::Auto { grams, .. } | Walls::Weight { grams } => grams,
                    _ => self.state.grams,
                };
                let grams = if w.done() { now } else { w.within("the weight", 0.01, 1e7)? };
                let (thin, thick) = if w.take("walls") {
                    thin_thick(w, &plan)?
                } else if let Walls::Auto { thin, thick, .. } = plan.walls {
                    (thin, thick)
                } else {
                    // One and a half lines of the nozzle up to about a quarter of a cell.
                    (1.5 * plan.nozzle, (0.225 * plan.size).max(2.5 * plan.nozzle))
                };
                plan.walls = Walls::Auto { thin, thick, grams };
                plan.inside = Inside::Lattice;
                solve = true;
                walls_text(&plan.walls)
            }
            "fix" => {
                let f = face(w)?;
                plan.holds.retain(|h| h.face != f);
                if w.take("off") {
                    format!("face {f}, {}: free", label(f))
                } else {
                    let mut axes = [false; 3];
                    while let Some(a) = w.next() {
                        match a.to_lowercase().as_str() {
                            "x" => axes[0] = true,
                            "y" => axes[1] = true,
                            "z" => axes[2] = true,
                            _ => return Err(format!("\"{a}\" is not an axis. Say x, y or z")),
                        }
                    }
                    if axes == [false; 3] {
                        axes = [true; 3];
                    }
                    plan.holds.push(Hold { face: f, axes });
                    format!("face {f}, {}: held{}", label(f), axes_text(axes))
                }
            }
            "load" => {
                if w.take("off") {
                    plan.cases.clear();
                    "no forces".into()
                } else {
                    let f = face(w)?;
                    if w.take("off") {
                        plan.cases.iter_mut().for_each(|c| c.pushes.retain(|p| p.face != f));
                        plan.cases.retain(|c| !c.pushes.is_empty());
                        format!("face {f}, {}: not pushed", label(f))
                    } else {
                        let force = [w.number("the force along x")?, w.number("the force along y")?, w.number("the force along z")?];
                        if len(force) == 0.0 {
                            return Err("the force is zero. \"load face 7 off\" removes it".into());
                        }
                        let n = if w.take("case") { w.within("the number of the case", 1.0, 8.0)? as usize } else { 1 };
                        if n > plan.cases.len() + 1 {
                            return Err(format!("the next free case is {}", plan.cases.len() + 1));
                        }
                        if n > plan.cases.len() {
                            plan.cases.push(Case { name: n.to_string(), pushes: Vec::new() });
                        }
                        let pushes = &mut plan.cases[n - 1].pushes;
                        pushes.retain(|p| p.face != f);
                        pushes.push(Push { face: f, force });
                        format!("face {f}, {}: {} N{}", label(f), short(len(force)), if n > 1 { format!(", case {n}") } else { String::new() })
                    }
                }
            }
            "material" => {
                if w.take("PETG") {
                    plan.material = PETG;
                    plan.material_name = "PETG".into();
                } else if w.done() {
                    return Ok(material_text(&plan));
                } else {
                    while let Some(k) = w.next() {
                        let m = &mut plan.material;
                        match k.to_lowercase().as_str() {
                            "stiffness" | "e" => m.e = w.within("the stiffness in MPa", 1.0, 1e6)?,
                            "strength" => m.strength = w.within("the strength in MPa", 0.1, 1e5)?,
                            "layers" => m.layers = w.within("the strength between layers in MPa", 0.1, 1e5)?,
                            "density" => m.density = w.within("the density in g/cm³", 0.01, 30.0)?,
                            "name" => {
                                plan.material_name = w.next().ok_or("the name is missing")?.into();
                                continue;
                            }
                            _ => return Err(format!("\"{k}\" is not known. Say stiffness, strength, layers, density or name")),
                        }
                        if plan.material_name == "PETG" {
                            plan.material_name = "own values".into();
                        }
                    }
                }
                material_text(&plan)
            }
            "layers" => {
                plan.layers = match w.next().map(str::to_lowercase).as_deref() {
                    Some("x") => 0,
                    Some("y") => 1,
                    Some("z") => 2,
                    _ => return Err("the layers are stacked along x, y or z".into()),
                };
                format!("layers stacked along {}", ["x", "y", "z"][plan.layers])
            }
            "nozzle" => {
                plan.nozzle = w.within("the nozzle", 0.05, 5.0)?;
                format!("nozzle {} mm", short(plan.nozzle))
            }
            _ => {
                let near = COMMANDS.iter().map(|c| c.0).filter(|c| c.starts_with(name.get(..2).unwrap_or(name))).collect::<Vec<_>>();
                return Err(if near.is_empty() {
                    format!("\"{name}\" is not a command. \"help\" lists them")
                } else {
                    format!("\"{name}\" is not a command. Did you mean {}?", near.join(" or "))
                });
            }
        };
        w.end()?;
        let (before, taken) = (self.state.plan.clone(), self.old.len());
        self.set(plan, tell)?;
        if !solve {
            return Ok(text);
        }
        match self.averaged(tell) {
            Ok(more) => Ok(format!("{text}\n{more}")),
            Err(e) => {
                // Settings that cannot work do not stay.
                if e != study::STOPPED {
                    self.set(before, &mut |_| true)?;
                    self.old.truncate(taken);
                }
                Err(e)
            }
        }
    }

    /// Takes over new settings and shapes the part after them.
    fn set(&mut self, plan: Plan, tell: Tell) -> Result<(), String> {
        if plan == self.state.plan {
            return Ok(());
        }
        let shape = |p: &Plan| (p.skin.to_bits(), format!("{:?}{:?}{:?}", p.keeps, p.open, p.map), p.size.to_bits());
        if shape(&plan) != shape(&self.state.plan) {
            tell(Event::Now("measures the part", None));
            self.ground = Arc::new(Ground::new(&self.state.part, &plan, Some(&self.ground))?);
        }
        // What was calculated once with these settings comes back.
        let fit = self.state.runs.iter().rev().find(|r| r.plan.same(&plan) && r.rough.is_some()).map(|r| r.number);
        let (lattice, grams) = match fit {
            Some(n) => {
                self.shape(n)?;
                let r = self.state.number(n).ok_or("no result")?;
                (r.lattice.clone().ok_or("no walls")?, r.grams)
            }
            None => draft(&self.ground, &plan, self.state.run().map(|r| &**r))?,
        };
        // The check of the walls only depends on these.
        if !Arc::ptr_eq(&lattice, &self.state.lattice) || plan.nozzle != self.state.plan.nozzle || plan.layers != self.state.plan.layers {
            self.state.walls = None;
        }
        self.old.push(std::mem::replace(&mut self.state.plan, plan));
        if self.old.len() > 100 {
            self.old.remove(0);
        }
        self.state.current = fit.or(self.state.current);
        self.state.lattice = lattice;
        self.state.grams = grams;
        self.state.changed = self.state.run().is_some_and(|r| !r.plan.same(&self.state.plan));
        Ok(())
    }

    fn undo(&mut self, tell: Tell) -> Answer {
        let plan = self.old.pop().ok_or("there is nothing to take back")?;
        let keep = self.old.clone();
        self.set(plan, tell)?;
        self.old = keep;
        Ok(format!("taken back: {}, {}", self.state.plan.title(), walls_text(&self.state.plan.walls)))
    }

    fn map(&self, w: &mut Words) -> Result<Map, String> {
        let kind = w.next().map(str::to_lowercase).unwrap_or_default();
        if kind == "box" {
            return Ok(Map::Box);
        }
        if kind != "cylinder" && kind != "sphere" {
            return Err("cells lie in a box, a cylinder or a sphere".into());
        }
        let part = &self.state.part;
        let mut centre = mul(add(part.lo, part.hi), 0.5);
        let mut axis = [0.0, 0.0, 1.0];
        if part.shape == Shape::Bracket {
            (centre, axis) = ([crate::part::SEAT[0], 0.0, crate::part::SEAT[1]], [0.0, 1.0, 0.0]);
        }
        let (mut count, mut start) = (24.0, 2.0);
        if w.all.get(w.at).is_some_and(|w| w.parse::<f64>().is_ok()) {
            count = w.within("the number of cells", 3.0, 400.0)?;
        }
        while let Some(k) = w.next() {
            match k.to_lowercase().as_str() {
                "axis" => {
                    axis = match w.next().map(str::to_lowercase).as_deref() {
                        Some("x") => [1.0, 0.0, 0.0],
                        Some("y") => [0.0, 1.0, 0.0],
                        Some("z") => [0.0, 0.0, 1.0],
                        Some("face") => {
                            let f = w.number("the number of the face")? as usize;
                            let f = part.faces.get(f.wrapping_sub(1)).ok_or("there is no such face")?;
                            if !matches!(f.kind, Kind::Hole { .. } | Kind::Round { .. }) {
                                return Err("only a round face has an axis".into());
                            }
                            centre = f.centre;
                            f.axis
                        }
                        _ => return Err("the axis is x, y, z or a round face: map cylinder 24 axis face 7".into()),
                    }
                }
                "at" => centre = [w.number("x")?, w.number("y")?, w.number("z")?],
                "start" => start = w.within("the start", -1000.0, 1000.0)?,
                _ => return Err(format!("\"{k}\" is not known here. Say axis, at or start")),
            }
        }
        let count = count as usize;
        Ok(if kind == "sphere" { Map::Sphere { centre, count, start } } else { Map::Cylinder { centre, axis, count, start } })
    }

    fn open(&mut self, w: &mut Words, tell: Tell) -> Answer {
        let name = w.next().ok_or("name an example or a file: open bracket, open part.stl")?.to_string();
        if name.eq_ignore_ascii_case("example") {
            let id = w.next().ok_or("name the example: open example bracket")?.to_lowercase();
            w.end()?;
            tell(Event::Now("opens the example", None));
            let (id, text) = STORED.iter().find(|s| s.0 == id).ok_or("the examples are bracket, wheel and bar")?;
            return self.open_text(text, Path::new(id), None);
        }
        let mut size = None;
        if w.take("unit") {
            let u = w.next().ok_or("the unit is missing")?;
            size = Some(unit(&u.to_lowercase()).ok_or_else(|| format!("\"{u}\" is not a unit. Say mm, cm, m, in or ft"))?);
        }
        w.end()?;
        tell(Event::Now("opens the part", None));
        if name.to_lowercase().ends_with(".lwp") {
            return self.open_project(Path::new(&name));
        }
        let checks = self.state.checks.clone();
        let labs = self.state.labs.clone();
        *self = Self { pace: self.pace, ..Self::with(open_part(&name, size)?)? };
        self.state.plan.unit = size;
        self.state.checks = checks;
        self.state.labs = labs;
        Ok(self.part_text())
    }

    fn open_project(&mut self, path: &Path) -> Answer {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        self.open_text(&text, path, Some(path.to_path_buf()))
    }

    /// An example with the results that this program has stored in itself.
    pub fn example(id: &str) -> Result<Self, String> {
        let mut s = Self::with(Part::example(EXAMPLES.iter().find(|e| e.0 == id).ok_or("no such example")?.2)?)?;
        s.line(&format!("open example {id}"), &mut |_| true)?;
        Ok(s)
    }

    fn open_text(&mut self, text: &str, path: &Path, file: Option<PathBuf>) -> Answer {
        let shown = path.display();
        let f: File = serde_json::from_str(text).map_err(|e| format!("{shown} is not a project of this program: {e}"))?;
        // Parts are named from the folder of the project.
        let mut source = f.plan.part.clone();
        if !EXAMPLES.iter().any(|e| e.0 == source)
            && let Some(p) = path.parent().map(|d| d.join(&source)).filter(|p| p.exists())
        {
            source = p.to_string_lossy().into_owned();
        }
        let part = Arc::new(open_part(&source, f.plan.unit)?);
        let mut plan = f.plan;
        plan.part = part.source.clone();
        let ground = Arc::new(Ground::new(&part, &plan, None)?);
        let mut runs: Vec<Arc<Run>> = Vec::new();
        for mut r in f.runs {
            r.plan.part = part.source.clone();
            // Only the run on show is shaped now, the others when they are asked for.
            if Some(r.number) == f.current {
                let g = Ground::new(&part, &r.plan, Some(&ground))?;
                study::reopen(&g, &mut r)?;
            }
            runs.push(Arc::new(r));
        }
        let current = runs.iter().find(|r| Some(r.number) == f.current);
        let (lattice, grams) = draft(&ground, &plan, current.map(|r| &**r))?;
        let changed = current.is_some_and(|r| !r.plan.same(&plan));
        self.next = runs.iter().map(|r| r.number).max().unwrap_or(0) + 1;
        self.old.clear();
        self.ground = ground;
        self.state = State {
            part,
            plan,
            current: current.map(|r| r.number),
            runs,
            changed,
            lattice,
            grams,
            walls: None,
            checks: self.state.checks.clone(),
            labs: self.state.labs.clone(),
            file,
        };
        Ok(format!("{}\n{} results", self.part_text(), self.state.runs.len()))
    }

    fn save(&mut self, w: &mut Words) -> Answer {
        let path = match w.next() {
            Some(p) if p.to_lowercase().ends_with(".lwp") => PathBuf::from(p),
            Some(p) => PathBuf::from(format!("{p}.lwp")),
            None => self.state.file.clone().ok_or("name the file: save work.lwp")?,
        };
        w.end()?;
        // A part next to the project is stored by its name alone, so both can move together.
        let near = |source: &str| {
            let p = Path::new(source);
            match (p.file_name(), std::path::absolute(p), std::path::absolute(&path)) {
                (Some(n), Ok(a), Ok(b)) if p.exists() && a.parent() == b.parent() => n.to_string_lossy().into_owned(),
                _ => source.to_string(),
            }
        };
        let mut plan = self.state.plan.clone();
        plan.part = near(&plan.part);
        let runs = self
            .state
            .runs
            .iter()
            .map(|r| {
                let mut r = (**r).clone();
                r.plan.part = plan.part.clone();
                r.packed = r.packed.take().or_else(|| r.fields.as_deref().map(Packed::new));
                r
            })
            .collect();
        let f = File { latticewright: 1, plan, current: self.state.current, runs };
        let text = serde_json::to_string(&f).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        let answer = format!("saved {}", path.display());
        self.state.file = Some(path);
        Ok(answer)
    }

    /// The run that fits to the settings, or a new one.
    fn averaged(&mut self, tell: Tell) -> Answer {
        if let Some(r) = self.state.run().filter(|r| !self.state.changed && r.rough.is_some() && r.lattice.is_some()) {
            return Ok(rough_text(r));
        }
        let number = self.next;
        let run = study::rough(&self.ground, &self.state.plan, number, &mut |n| match n {
            News::Now(t, s) => tell(Event::Now(t, s)),
            News::Left(s, l) => tell(Event::Left(s, l)),
            News::Graded(l, ..) => tell(Event::Lattice(Arc::new(l.clone()))),
        })?;
        self.next += 1;
        self.show(run);
        tell(Event::State(self.state()));
        self.state.run().map(|r| rough_text(r)).ok_or("no result".into())
    }

    fn show(&mut self, run: Run) {
        self.state.current = Some(run.number);
        self.state.changed = !run.plan.same(&self.state.plan);
        if let Some(l) = run.lattice.as_ref().filter(|l| !Arc::ptr_eq(l, &self.state.lattice)) {
            self.state.lattice = l.clone();
            self.state.walls = None;
        }
        self.state.grams = run.grams;
        self.put(run);
    }

    fn put(&mut self, run: Run) {
        let run = Arc::new(run);
        match self.state.runs.iter_mut().find(|r| r.number == run.number) {
            Some(r) => *r = run,
            None => self.state.runs.push(run),
        }
    }

    /// Solves on the real walls of a run.
    fn on_walls(&mut self, number: usize, h: f64, tell: Tell) -> Result<(), String> {
        let mut run = self.state.number(number).map(|r| (**r).clone()).ok_or("there is no such run")?;
        let ground = Ground::new(&self.state.part, &run.plan, Some(&self.ground))?;
        study::real(&ground, &mut run, h, &mut |n| match n {
            News::Now(t, s) => tell(Event::Now(t, s)),
            News::Left(s, l) => tell(Event::Left(s, l)),
            News::Graded(..) => true,
        })?;
        if let Some(r) = run.real.iter().find(|r| r.h == h)
            && r.cubes > 50_000
        {
            self.pace = r.cubes as f64 * run.plan.cases.len() as f64 / r.seconds.max(0.01);
        }
        self.put(run);
        tell(Event::State(self.state()));
        Ok(())
    }

    /// A run for the settings as they are now, with an averaged result.
    fn fitting(&mut self, tell: Tell) -> Result<usize, String> {
        match self.state.run() {
            Some(r) if !self.state.changed && r.rough.is_some() && r.lattice.is_some() => Ok(r.number),
            _ => {
                self.averaged(tell)?;
                self.state.current.ok_or("no result".into())
            }
        }
    }

    fn solve(&mut self, w: &mut Words, tell: Tell) -> Answer {
        if w.done() || w.take("averaged") {
            w.end()?;
            return self.averaged(tell);
        }
        if !w.take("lattice") {
            return Err("say what to solve: solve averaged, or solve lattice voxel 0.5".into());
        }
        w.take("voxel");
        let n = self.fitting(tell)?;
        let h = if w.done() { self.sizes(n, 250_000.0)?[1] } else { w.within("the size of the cubes", 0.02, 20.0)? };
        w.end()?;
        self.on_walls(n, h, tell)?;
        let r = self.state.number(n).ok_or("no result")?;
        r.real.iter().find(|r| r.h == h).map(|x| real_text(r, x)).ok_or("no result".into())
    }

    fn sizes(&self, number: usize, target: f64) -> Result<[f64; 2], String> {
        let r = self.state.number(number).ok_or("no result")?;
        let l = r.lattice.as_ref().ok_or("no walls")?;
        let cases = r.plan.cases.len().max(1) as f64;
        // Never plan for more than half of the free memory.
        let most = free_memory() as f64 * 0.5 / crate::proof::bytes(1.0);
        Ok(study::sizes(l, if r.walls[0] > 0.0 { r.walls[0] } else { r.plan.skin.max(0.4) }, (target / cases.sqrt()).min(most)))
    }

    fn size(&mut self, w: &mut Words) -> Answer {
        w.take("voxel");
        let h = if w.done() { None } else { Some(w.within("the size of the cubes", 0.02, 20.0)?) };
        w.end()?;
        let l = self.state.lattice.clone();
        let least = self.state.run().map_or(0.8, |r| if r.walls[0] > 0.0 { r.walls[0] } else { 0.8 });
        let list = match h {
            Some(h) => vec![h],
            None => [250_000.0, 1_000_000.0, 4_000_000.0].iter().map(|t| study::sizes(&l, least, *t)[1]).collect(),
        };
        let free = free_memory() as f64;
        let mut out = Vec::new();
        for h in list {
            let s = measure(&l, h, self.state.plan.cases.len().max(1), self.pace);
            out.push(format!(
                "cubes of {:.3} mm: about {} cubes, {:.2} GB of memory{}, about {:.0} s",
                h,
                thousands(s.cubes as usize),
                s.bytes / 1e9,
                if s.bytes > 0.85 * free { ", more than is free" } else { "" },
                s.seconds.max(1.0)
            ));
        }
        out.push(format!("{:.1} GB of memory are free", free / 1e9));
        Ok(out.join("\n"))
    }

    fn prove(&mut self, w: &mut Words, tell: Tell) -> Answer {
        let (mut alone, mut h, mut target) = (false, None, 250_000.0);
        while let Some(k) = w.next() {
            match k.to_lowercase().as_str() {
                "alone" => alone = true,
                "quick" => target = 60_000.0,
                "fine" => target = 1_500_000.0,
                "voxel" => h = Some(w.within("the size of the cubes", 0.02, 20.0)?),
                _ => return Err(format!("\"{k}\" is not known here. Say quick, fine, voxel or alone")),
            }
        }
        let n = self.fitting(tell)?;
        let [big, small] = match h {
            Some(h) => [1.5 * h, h],
            None => self.sizes(n, target)?,
        };
        // Refuse before the first of the four calculations, not after it.
        let run = self.state.number(n).ok_or("no result")?.clone();
        let need = measure(run.lattice.as_ref().ok_or("no walls")?, small, run.plan.cases.len(), self.pace);
        let free = free_memory() as f64;
        if need.bytes > 0.85 * free {
            return Err(format!("cubes of {small:.3} mm need about {:.1} GB of memory, {:.1} GB are free. Take larger cubes", need.bytes / 1e9, free / 1e9));
        }
        let even = matches!(run.plan.walls, Walls::Even { .. } | Walls::Weight { .. }) || run.plan.inside != Inside::Lattice;
        let mut twin = None;
        if !alone && !even {
            let plan = study::twin(&run);
            // Only once: the same walls may be there from an earlier proof.
            let found = self.state.runs.iter().find(|r| study::is_twin(r, &run)).map(|r| r.number);
            twin = Some(match found {
                Some(t) => {
                    self.shape(t)?;
                    t
                }
                None => {
                    let number = self.next;
                    let ground = Ground::new(&self.state.part, &plan, Some(&self.ground))?;
                    let t = study::rough(&ground, &plan, number, &mut |n| match n {
                        News::Now(t, s) => tell(Event::Now(&format!("even walls to compare: {t}"), s)),
                        News::Left(s, l) => tell(Event::Left(s, l)),
                        News::Graded(..) => true,
                    })?;
                    self.next += 1;
                    self.put(t);
                    number
                }
            });
        }
        for number in twin.into_iter().chain([n]) {
            for h in [big, small] {
                if self.state.number(number).is_some_and(|r| r.real.iter().any(|x| x.h == h)) {
                    continue;
                }
                self.on_walls(number, h, tell)?;
            }
        }
        let r = self.state.number(n).ok_or("no result")?;
        let mut out = proof_text(r);
        if let Some(t) = twin.and_then(|t| self.state.number(t)) {
            out += &format!("\n{}", against(r, t));
        }
        Ok(out)
    }

    fn check(&mut self, w: &mut Words, tell: Tell) -> Answer {
        if w.take("nozzle") {
            self.state.plan.nozzle = w.within("the nozzle", 0.05, 5.0)?;
        }
        w.end()?;
        tell(Event::Now("measures the walls", None));
        let p = &self.state.plan;
        let r = walls::check(&self.state.lattice, p.upright(), p.nozzle);
        let mut out: Vec<String> = r.verdict().into_iter().map(|(care, t)| format!("{} {t}", if care { "!" } else { "·" })).collect();
        if !r.places.is_empty() {
            out.push(format!(
                "· {} walls measured, {:.2} mm on average, {:.0} % within 5 % of the plan",
                thousands(r.places.len()),
                r.mean(),
                100.0 * r.true_to_plan()
            ));
            out.push("  thinnest places:".into());
            for t in r.thinnest(5, p.size) {
                out.push(format!("  {:.2} mm at x {:.1}, y {:.1}, z {:.1}", t.wall, t.at[0], t.at[1], t.at[2]));
            }
        }
        self.state.walls = Some(Arc::new(r));
        Ok(out.join("\n"))
    }

    fn runs(&self) -> String {
        if self.state.runs.is_empty() {
            return "no results yet. \"solve averaged\" makes the first one".into();
        }
        let mut out = vec![format!(
            "{:>3}  {:<15} {:<15} {:>5}  {:>9} {:>9}  {:>9}  {:>15}  {:>7}",
            "", "walls", "cell", "mm", "weight", "wall", "averaged", "real walls", "safety"
        )];
        for r in &self.state.runs {
            let c = r.worst();
            let lattice = r.plan.inside == Inside::Lattice;
            out.push(format!(
                "{}{:>2}  {:<15} {:<15} {:>5}  {:>7.1} g {:>9}  {:>6.3} mm  {:>15}  {:>7}",
                if Some(r.number) == self.state.current { "*" } else { " " },
                r.number,
                r.title(),
                if lattice { r.plan.cell().map_or("", |c| c.name) } else { "" },
                if lattice { short(r.plan.size) } else { String::new() },
                r.grams,
                if r.walls[2] == 0.0 {
                    String::new()
                } else if r.walls[2] - r.walls[0] < 0.01 {
                    format!("{:.2}", r.walls[1])
                } else {
                    format!("{:.2}–{:.2}", r.walls[0], r.walls[2])
                },
                r.rough.as_ref().map_or(0.0, |x| x.movement[c]),
                r.movement().map_or_else(
                    || r.finest().map_or(String::new(), |x| format!("{} mm", fine(x.movement[c]))),
                    |g| format!("{:.2$} ± {:.2$} mm", g.value, g.range, digits(g.value))
                ),
                r.safety().map_or(String::new(), |s| format!("{:.1}", s.least())),
            ));
        }
        out.join("\n")
    }

    fn numbered(&self, w: &mut Words) -> Result<Arc<Run>, String> {
        let n = w.number("the number of the run")? as usize;
        self.state.number(n).cloned().ok_or_else(|| format!("there is no run {n}"))
    }

    /// Makes sure that a run has its walls, for looking at it next to another one.
    pub fn shape(&mut self, number: usize) -> Result<(), String> {
        let run = self.state.number(number).ok_or_else(|| format!("there is no run {number}"))?;
        if run.lattice.is_none() {
            let mut run = (**run).clone();
            let ground = Ground::new(&self.state.part, &run.plan, Some(&self.ground))?;
            study::reopen(&ground, &mut run)?;
            self.put(run);
        }
        Ok(())
    }

    fn go_back(&mut self, w: &mut Words) -> Answer {
        let mut run = (*self.numbered(w)?).clone();
        w.end()?;
        let ground = Arc::new(Ground::new(&self.state.part, &run.plan, Some(&self.ground))?);
        if run.lattice.is_none() {
            study::reopen(&ground, &mut run)?;
        }
        self.ground = ground;
        let old = std::mem::replace(&mut self.state.plan, run.plan.clone());
        if old != self.state.plan {
            self.old.push(old);
        }
        let text = format!("run {}: {}, {:.1} g", run.number, run.title(), run.grams);
        self.show(run);
        Ok(text)
    }

    fn drop(&mut self, w: &mut Words) -> Answer {
        let n = self.numbered(w)?.number;
        w.end()?;
        self.state.runs.retain(|r| r.number != n);
        if self.state.current == Some(n) {
            self.state.current = None;
            self.state.changed = false;
        }
        Ok(format!("run {n} is gone"))
    }

    fn compare(&mut self, w: &mut Words) -> Answer {
        let (a, b) = (self.numbered(w)?, self.numbered(w)?);
        w.end()?;
        let mut out: Vec<String> = difference(&a, &b)
            .iter()
            .map(|l| format!("{:<26} {:>18} {:>18}  {:>8}", l.what, l.a, l.b, l.change.map_or(String::new(), |c| format!("{:+.1} %", 100.0 * c))))
            .collect();
        if !a.plan.same_loads(&b.plan) {
            out.push("these two have other forces or supports, so this does not say which part is better".into());
        }
        Ok(out.join("\n"))
    }

    fn cell(&mut self, w: &mut Words, tell: Tell) -> Answer {
        let id = w.next().ok_or("name a cell: cell gyroid density 20")?;
        let cell = find(id).ok_or_else(|| format!("there is no cell called {id}"))?;
        let (mut d, mut n) = (0.2, 48);
        while let Some(k) = w.next() {
            match k.to_lowercase().as_str() {
                "density" => d = w.within("the density in %", 2.0, 80.0)? / 100.0,
                "voxels" => n = w.within("the number of cubes per edge", 16.0, 128.0)? as usize / 16 * 16,
                _ => return Err(format!("\"{k}\" is not known here. Say density or voxels")),
            }
        }
        if d > cell.densest() {
            return Err(format!("{} closes at {:.0} %", cell.name, 100.0 * cell.densest()));
        }
        tell(Event::Now(&format!("{} in {n}³ cubes, six ways", cell.name), None));
        let clock = std::time::Instant::now();
        let result = homog::average([n; 3], &homog::fill(cell, cell.wall(d), n), NU, true, 1e-6);
        let lab = Lab { cell: cell.number(), wanted: d, cubes: n, seconds: clock.elapsed().as_secs_f64(), result };
        let r = &lab.result;
        let mut out = vec![format!(
            "{}, {:.1} % filled, wall {:.3} of the cell, {} cubes, {} steps, {:.1} s",
            cell.name,
            100.0 * r.density,
            cell.wall(d),
            thousands(r.cubes),
            r.steps,
            lab.seconds
        )];
        out.push("stiffness as a share of the solid, xx yy zz yz zx xy:".into());
        for row in &r.c {
            out.push(format!("  {}", row.iter().map(|v| format!("{:>8.4}", if v.abs() < 5e-5 { 0.0 } else { *v })).collect::<Vec<_>>().join(" ")));
        }
        let p = r.pull();
        out.push(format!("pulled along x, y, z: {:.4} {:.4} {:.4}", p[0], p[1], p[2]));
        let mut labs = (*self.state.labs).clone();
        labs.retain(|l| l.cell != lab.cell);
        labs.push(lab);
        self.state.labs = Arc::new(labs);
        Ok(out.join("\n"))
    }

    fn checks(&mut self, w: &mut Words, tell: Tell) -> Answer {
        let only: Vec<String> = std::iter::from_fn(|| w.next()).map(str::to_lowercase).collect();
        if let Some(o) = only.iter().find(|o| !checks::ALL.contains(&o.as_str())) {
            return Err(format!("there is no check called {o}. The checks are {}", checks::ALL.join(", ")));
        }
        let list: Vec<&str> = checks::ALL.iter().copied().filter(|c| only.is_empty() || only.iter().any(|o| o == c)).collect();
        let mut done: Vec<Check> = if only.is_empty() { Vec::new() } else { (*self.state.checks).clone() };
        let mut out = Vec::new();
        for (i, id) in list.iter().enumerate() {
            if !tell(Event::Now(&format!("check {} of {}", i + 1, list.len()), Some(i as f64 / list.len() as f64))) {
                return Err(study::STOPPED.into());
            }
            let Some(c) = checks::run(id) else { continue };
            out.push(check_text(&c));
            match done.iter_mut().find(|d| d.id == c.id) {
                Some(d) => *d = c,
                None => done.push(c),
            }
            self.state.checks = Arc::new(done.clone());
            tell(Event::State(self.state()));
        }
        let outside = self.state.checks.iter().filter(|c| !c.holds()).count();
        out.push(format!("{} of {} inside of what is allowed", self.state.checks.len() - outside, self.state.checks.len()));
        Ok(out.join("\n"))
    }

    fn export(&mut self, w: &mut Words, tell: Tell) -> Answer {
        let path = PathBuf::from(w.next().ok_or("name the file: export part.3mf")?);
        let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if kind != "stl" && kind != "3mf" {
            return Err("the name of the file has to end in .3mf or .stl".into());
        }
        let detail = if w.take("detail") { Some(w.within("the detail in mm", 0.03, 5.0)?) } else { None };
        w.end()?;
        let l = self.state.lattice.clone();
        let mut watch = |t: &str, s: f64| tell(Event::Now(t, Some(s)));
        let (mesh, audit) = match detail {
            Some(d) => export::mesh(&l, d, &mut watch)?,
            None => export::mesh_well(&l, &mut watch)?,
        };
        tell(Event::Now("writes the file", None));
        let bytes = export::write(&mesh, &audit, &self.state.part.name, &path)?;
        drop(mesh);
        export::read_back(&path, &audit)?;
        let mut out = format!("wrote {}, {:.1} MB, read again and good\n{}", path.display(), bytes as f64 / 1e6, audit.text());
        match self.state.run().filter(|_| !self.state.changed) {
            Some(r) if r.real.is_empty() => out += "\n! this shape has no proof yet, only averaged material was calculated",
            None => out += "\n! this shape was not calculated yet",
            _ => {}
        }
        Ok(out)
    }

    fn report(&mut self, w: &mut Words, tell: Tell) -> Answer {
        let path = PathBuf::from(w.next().ok_or("name the file: report part.html")?);
        w.end()?;
        let run = self.state.run().ok_or("there is no result to report yet")?.clone();
        if run.lattice.is_none() {
            return Err("this result has to be opened first: run ".to_string() + &run.number.to_string());
        }
        tell(Event::Now("draws the pictures", None));
        let twin = self.state.runs.iter().find(|r| study::is_twin(r, &run) && !r.real.is_empty() && r.number != run.number).cloned();
        let text = crate::report::page(&self.state.part, &run, twin.as_deref(), self.state.walls.as_deref().filter(|_| !self.state.changed));
        std::fs::write(&path, &text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(format!("wrote {}, {:.1} MB", path.display(), text.len() as f64 / 1e6))
    }

    fn part_text(&self) -> String {
        let p = &self.state.part;
        let s = sub(p.hi, p.lo);
        let mut out = format!(
            "{}: {} × {} × {} mm, {:.1} cm³, {} faces, solid {:.1} g",
            p.name,
            short((s[0] * 100.0).round() / 100.0),
            short((s[1] * 100.0).round() / 100.0),
            short((s[2] * 100.0).round() / 100.0),
            p.volume * 1e-3,
            p.faces.len(),
            p.volume * self.state.plan.material.density * 1e-3
        );
        for n in &p.notes {
            out += &format!("\n! {n}");
        }
        if p.shape == Shape::Wheel {
            out += "\n! the load sits at one place of the rim, and the walls fit that. A wheel that rolls is loaded all around";
        }
        out
    }

    fn info(&self) -> String {
        let p = &self.state.plan;
        let mut out = vec![self.part_text()];
        out.push(match p.inside {
            Inside::Lattice => format!(
                "{} in cells of {} mm, {}, {}, skin {} mm",
                p.cell().map_or("", |c| c.name),
                short(p.size),
                map_text(&p.map),
                walls_text(&p.walls),
                short(p.skin)
            ),
            _ => format!("{}, skin {} mm", p.title(), short(p.skin)),
        });
        let name = |f: u16| self.state.part.faces.get(f as usize - 1).map_or("", |x| &x.name);
        out.extend(p.keeps.iter().map(|k| format!("face {}, {}: {} mm solid", k.face, name(k.face), short(k.thickness))));
        out.extend(p.open.iter().map(|f| format!("face {f}, {}: open", name(*f))));
        out.extend(p.holds.iter().map(|h| format!("face {}, {}: held{}", h.face, name(h.face), axes_text(h.axes))));
        for c in &p.cases {
            out.extend(c.pushes.iter().map(|x| {
                format!(
                    "face {}, {}: {} {} {} N{}",
                    x.face,
                    name(x.face),
                    short(x.force[0]),
                    short(x.force[1]),
                    short(x.force[2]),
                    if p.cases.len() > 1 { format!(", case {}", c.name) } else { String::new() }
                )
            }));
        }
        out.push(material_text(p));
        out.push(match self.state.run() {
            Some(r) if !self.state.changed => {
                if r.real.is_empty() {
                    rough_text(r)
                } else {
                    proof_text(r)
                }
            }
            Some(r) => format!("changed since run {}", r.number),
            None => format!("{:.1} g, not calculated yet", self.state.grams),
        });
        out.join("\n")
    }

    fn faces(&self) -> String {
        let mut out = Vec::new();
        for (i, f) in self.state.part.faces.iter().enumerate().take(200) {
            let kind = match f.kind {
                Kind::Plane => "flat".to_string(),
                Kind::Hole { radius } => format!("hole Ø {:.1}", 2.0 * radius),
                Kind::Round { radius } => format!("round Ø {:.1}", 2.0 * radius),
                Kind::Curved => "curved".into(),
            };
            let c = f.centre.map(|v| if v.abs() < 0.05 { 0.0 } else { v });
            out.push(format!("{:>3}  {:<28} {:<12} {:>9.1} mm²  at {:.1}, {:.1}, {:.1}", i + 1, f.name, kind, f.area, c[0], c[1], c[2]));
        }
        if self.state.part.faces.len() > 200 {
            out.push(format!("and {} more", self.state.part.faces.len() - 200));
        }
        out.join("\n")
    }
}

fn open_part(name: &str, size: Option<f64>) -> Result<Part, String> {
    if let Some(e) = EXAMPLES.iter().find(|e| e.0.eq_ignore_ascii_case(name)) {
        return Part::example(e.2);
    }
    Part::open(Path::new(name), size.map_or(Unit::File, Unit::Size))
}

/// The shape for settings that nobody has calculated yet, and its weight. Walls that need a
/// calculation first keep the ones of the last run, or start even.
fn draft(ground: &Ground, plan: &Plan, run: Option<&Run>) -> Result<(Arc<Lattice>, f64), String> {
    let cell = plan.cell()?;
    let same = |r: &&Run| {
        let p = &r.plan;
        p.walls == plan.walls
            && p.cell == plan.cell
            && p.size == plan.size
            && p.map == plan.map
            && r.density.len() == ground.scale.len()
            && p.inside == plan.inside
    };
    let lattice = match (plan.walls, run.filter(same)) {
        (Walls::Even { wall }, _) => ground.even(plan, wall)?.0,
        (_, Some(r)) => ground.lattice(plan, &r.density)?,
        (Walls::Weight { grams } | Walls::Auto { grams, .. }, _) => {
            let g = plan.material.density * 1e-3;
            let share = ((grams / g - ground.volumes[0]) / ground.volumes[1].max(1e-9)).clamp(0.02, 0.9 * cell.densest());
            ground.lattice(plan, &vec![share as f32; ground.scale.len()])?
        }
        (Walls::Stress { thin, thick, .. }, _) => ground.even(plan, 0.5 * (thin + thick))?.0,
    };
    let volume = if plan.inside == Inside::Solid { ground.part.volume } else { lattice.volume() };
    Ok((Arc::new(lattice), volume * plan.material.density * 1e-3))
}

fn thin_thick(w: &mut Words, plan: &Plan) -> Result<(f64, f64), String> {
    let (a, b) = (w.within("the thinnest wall", 0.05, 0.4 * plan.size)?, w.within("the thickest wall", 0.05, 0.4 * plan.size)?);
    if a >= b { Err("the thinnest wall comes first, then the thickest".into()) } else { Ok((a, b)) }
}

fn axes_text(axes: [bool; 3]) -> String {
    if axes == [true; 3] {
        return String::new();
    }
    format!(" along {}", ["x", "y", "z"].iter().zip(axes).filter(|a| a.1).map(|a| *a.0).collect::<Vec<_>>().join(" and "))
}

pub fn map_text(m: &Map) -> String {
    match m {
        Map::Box => "in rows".into(),
        Map::Cylinder { count, .. } => format!("{count} around an axis"),
        Map::Sphere { count, .. } => format!("{count} around a point"),
    }
}

pub fn walls_text(w: &Walls) -> String {
    match w {
        Walls::Even { wall } => format!("walls of {} mm everywhere", short(*wall)),
        Walls::Weight { grams } => format!("even walls for {} g", short(*grams)),
        Walls::Stress { thin, thick, grams } => {
            format!("walls by stress from {} to {} mm{}", short(*thin), short(*thick), grams.map_or(String::new(), |g| format!(" for {} g", short(g))))
        }
        Walls::Auto { thin, thick, grams } => format!("stiffest walls for {} g, {} to {} mm", short(*grams), short(*thin), short(*thick)),
    }
}

fn material_text(p: &Plan) -> String {
    let m = &p.material;
    format!(
        "{}: stiffness {} MPa, strength {} MPa, {} MPa between layers along {}, {} g/cm³",
        p.material_name,
        short(m.e),
        short(m.strength),
        short(m.layers),
        ["x", "y", "z"][p.layers],
        short(m.density)
    )
}

pub fn check_text(c: &Check) -> String {
    let allowed = match c.rule {
        checks::Rule::Within(t) if c.known == 0.0 => format!("allowed {t:.0e}"),
        checks::Rule::Within(t) => format!("allowed {} %", short(100.0 * t)),
        checks::Rule::Below => "must not be above".into(),
    };
    let off = if c.known == 0.0 { format!("{:.1e}", c.ours) } else { format!("{:+.2} %", 100.0 * c.off()) };
    format!("{} {:<38} known {:>9} ours {:>9}  {:>9}  {}", if c.holds() { "·" } else { "!" }, c.name, short(c.known), short(c.ours), off, allowed)
}

fn rough_text(r: &Run) -> String {
    let Some(x) = &r.rough else { return String::new() };
    let c = r.worst();
    format!(
        "run {}: {}, {:.1} g ({:.0} % of solid), moves {} mm as averaged material, {} cubes of {} mm, {:.1} s",
        r.number,
        r.title(),
        r.grams,
        100.0 * r.grams / r.solid_grams,
        fine(x.movement[c]),
        thousands(x.cubes),
        short(x.h),
        x.seconds
    )
}

fn real_text(r: &Run, x: &study::Real) -> String {
    let c = r.worst();
    format!(
        "real walls in {} cubes of {} mm: moves {} mm, 99.9 % of the material under {:.1} MPa, pull between layers under {:.1} MPa\n{} steps, {:.1e} of the load left, {:.1} s, {:.2} GB",
        thousands(x.cubes),
        short(x.h),
        fine(x.movement[c]),
        x.stresses.nearly_all,
        x.pulls.nearly_all,
        x.trace.len(),
        x.left,
        x.seconds,
        x.bytes as f64 / 1e9
    )
}

/// The result of a proof in plain words.
pub fn proof_text(r: &Run) -> String {
    let c = r.worst();
    let mut out = vec![format!("run {}: {}, {:.1} g, {:.0} % of the solid part", r.number, r.title(), r.grams, 100.0 * r.grams / r.solid_grams)];
    for x in &r.real {
        out.push(format!(
            "  cubes of {} mm: moves {} mm, stress {:.1} MPa, pull between layers {:.1} MPa, {} cubes, {:.1} s",
            short(x.h),
            fine(x.movement[c]),
            x.stresses.nearly_all,
            x.pulls.nearly_all,
            thousands(x.cubes),
            x.seconds
        ));
    }
    if let (Some(m), Some(s), Some(p)) = (r.movement(), r.stress(), r.pull()) {
        out.push(format!(
            "  endlessly small cubes: moves {:.6$} ± {:.6$} mm, stress {:.1} ± {:.1} MPa, pull {:.1} ± {:.1} MPa",
            m.value,
            m.range,
            s.value,
            s.range,
            p.value,
            p.range,
            digits(m.value)
        ));
        if let Some(a) = &r.rough {
            out.push(format!("  averaged material said {} mm, {:+.0} %", fine(a.movement[c]), 100.0 * (a.movement[c] / m.value - 1.0)));
        }
    }
    if let Some(s) = r.safety() {
        let what = if s.least() < 1.0 {
            "It fails"
        } else if s.least() < 1.5 {
            "That is little"
        } else {
            "It holds"
        };
        out.push(format!(
            "  {what}: safety {:.2} against staying bent, {:.2} against tearing between layers{}",
            s.bending,
            s.layers,
            if s.counts_doubt { ", with the ± counted against it" } else { "" }
        ));
    }
    if let Some(x) = r.finest().filter(|x| x.loose.0 > 0) {
        out.push(format!("  ! {} loose pieces with {:.0} mm³ were left out", x.loose.0, x.loose.1));
    }
    out.join("\n")
}

fn against(r: &Run, even: &Run) -> String {
    let (c, d) = (r.worst(), even.worst());
    match (r.finest(), even.finest()) {
        (Some(a), Some(b)) if a.h == b.h => format!(
            "  even walls of the same weight (run {}) move {} mm on the same cubes, so these walls move {}, and their stress is {:.1} against {:.1} MPa",
            even.number,
            fine(b.movement[d]),
            change(a.movement[c] / b.movement[d]),
            a.stresses.nearly_all,
            b.stresses.nearly_all
        ),
        _ => String::new(),
    }
}

/// One line of a comparison. `change`: B against A as a share.
pub struct Line {
    pub what: &'static str,
    pub a: String,
    pub b: String,
    pub change: Option<f64>,
    /// Whether less is better. `None` if neither is.
    pub less: Option<bool>,
}

pub fn difference(a: &Run, b: &Run) -> Vec<Line> {
    let mut out = Vec::new();
    let line = |what, x: Option<f64>, y: Option<f64>, digits: usize, unit: &str, less| {
        let t = |v: Option<f64>| v.map_or("–".into(), |v| format!("{v:.digits$} {unit}"));
        Line { what, a: t(x), b: t(y), change: x.zip(y).filter(|(x, _)| x.abs() > 1e-12).map(|(x, y)| y / x - 1.0), less }
    };
    let text = |r: &Run| if r.plan.inside == Inside::Lattice { r.plan.cell().map_or(String::new(), |c| c.name.to_string()) } else { r.title() };
    out.push(Line { what: "Walls", a: a.title(), b: b.title(), change: None, less: None });
    out.push(Line { what: "Cell", a: text(a), b: text(b), change: None, less: None });
    out.push(line("Weight", Some(a.grams), Some(b.grams), 1, "g", Some(true)));
    out.push(line("Thinnest wall", Some(a.walls[0]), Some(b.walls[0]), 2, "mm", None));
    out.push(line("Thickest wall", Some(a.walls[2]), Some(b.walls[2]), 2, "mm", None));
    let m = |r: &Run| r.rough.as_ref().map(|x| x.movement[r.worst()]);
    out.push(line("Movement, averaged", m(a), m(b), 3, "mm", Some(true)));
    // Only the same size of cubes is a fair comparison.
    let common = a.real.iter().filter(|x| b.real.iter().any(|y| y.h == x.h)).map(|x| x.h).fold(f64::MAX, f64::min);
    let at = |r: &Run, f: &dyn Fn(&study::Real) -> f64| r.real.iter().find(|x| x.h == common).or(r.finest()).map(f);
    out.push(line("Movement, real walls", at(a, &|x| x.movement[a.worst()]), at(b, &|x| x.movement[b.worst()]), 3, "mm", Some(true)));
    out.push(line("Movement, estimate", a.movement().map(|g| g.value), b.movement().map(|g| g.value), 3, "mm", Some(true)));
    out.push(line("  its ±", a.movement().map(|g| g.range), b.movement().map(|g| g.range), 3, "mm", None));
    out.push(line("Stress, 99.9 %", at(a, &|x| x.stresses.nearly_all), at(b, &|x| x.stresses.nearly_all), 1, "MPa", Some(true)));
    out.push(line("Pull between layers", at(a, &|x| x.pulls.nearly_all), at(b, &|x| x.pulls.nearly_all), 1, "MPa", Some(true)));
    out.push(line("Safety", a.safety().map(|s| s.least()), b.safety().map(|s| s.least()), 2, "", Some(false)));
    out.push(line("Cubes of", (common < f64::MAX).then_some(common), (common < f64::MAX).then_some(common), 3, "mm", None));
    out
}

fn cells(w: &mut Words) -> Answer {
    w.take("density");
    let d = if w.done() { 0.2 } else { w.within("the density in %", 2.0, 80.0)? / 100.0 };
    w.end()?;
    let mut out = vec![format!(
        "{:<11} {:<15} {:>9} {:>9} {:>9} {:>9}   at {:.0} % filled, wall as a share of the cell, stiffness of the solid = 1",
        "",
        "",
        "wall",
        "pull",
        "shear",
        "evenness",
        100.0 * d
    )];
    for c in &CELLS {
        let k = Table::of(c).at(d);
        let s = homog::inverse(&law(&k));
        out.push(format!("{:<11} {:<15} {:>9.4} {:>9.4} {:>9.4} {:>9.2}", c.id, c.name, c.wall(d), 1.0 / s[0][0], k[4], zener(&k)));
    }
    Ok(out.join("\n"))
}

/// 1 when a cell is as stiff in every direction.
pub fn zener(k: &crate::tables::Six) -> f64 {
    2.0 * k[4] / (k[0] - k[1])
}

fn help(w: &mut Words) -> Answer {
    if let Some(name) = w.next() {
        let c = COMMANDS.iter().find(|c| c.0 == name.to_lowercase()).ok_or_else(|| format!("there is no command {name}"))?;
        return Ok(format!("{}\n  {}", c.2, c.1.replace(" | ", "\n  ")));
    }
    Ok(COMMANDS.iter().map(|c| format!("{:<10} {}\n{:<10} {}", c.0, c.2, "", c.1)).collect::<Vec<_>>().join("\n"))
}
