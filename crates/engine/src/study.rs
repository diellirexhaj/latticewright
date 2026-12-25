//! From a part and a list of wishes to a lattice, its averaged calculation and the proof.

use crate::averaged::{self, Shares, carry_out, regrade, smooth};
use crate::cells::{Cell, find};
use crate::grip::{Case, Grip, Hold};
use crate::homog::strain;
use crate::lattice::{Inside, Lattice, Map};
use crate::pack::Packed;
use crate::part::{Keep, Part, Shape, Space, between};
use crate::proof::{self, Material, Proof, Spread, Step};
use crate::tables::Table;
use crate::vec3::*;
use crate::voxels::{Body, FULL, Field, Grid};
use rayon::prelude::*;
use std::sync::Arc;
use std::time::Instant;

/// How thick the walls get.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase", tag = "how")]
pub enum Walls {
    /// The same everywhere, in mm.
    Even { wall: f64 },
    /// The same everywhere, so thick that the part has this weight in g.
    Weight { grams: f64 },
    /// From thin to thick with the stress of the part with even walls. Without a weight the thickest
    /// wall comes where the highest 2 % of the stress are.
    Stress { thin: f64, thick: f64, grams: Option<f64> },
    /// The stiffest part for a weight.
    Auto { thin: f64, thick: f64, grams: f64 },
}

/// Everything a person decides. This is what a project file holds.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    /// Name of an example, or a file.
    pub part: String,
    /// Length of one unit in mm, if the file does not say it right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<f64>,
    pub skin: f64,
    /// Faces with solid material behind them.
    pub keeps: Vec<Keep>,
    /// Faces without a skin, so that powder or resin gets out.
    pub open: Vec<u16>,
    pub inside: Inside,
    pub cell: String,
    pub size: f64,
    pub map: Map,
    pub walls: Walls,
    pub holds: Vec<Hold>,
    pub cases: Vec<Case>,
    pub material: Material,
    pub material_name: String,
    /// Direction in which the part is printed, layer on layer: 0 x, 1 y, 2 z.
    pub layers: usize,
    /// Width of the nozzle in mm.
    pub nozzle: f64,
}

/// Prusament PETG after its data sheet 1.1: E 1.5 GPa, yield 47 MPa, 18 MPa between the layers,
/// 1.27 g/cm³. Values of a printed specimen.
pub const PETG: Material = Material { e: 1500.0, strength: 47.0, layers: 18.0, density: 1.27 };

impl Plan {
    pub fn new(part: &Part) -> Self {
        let size = sub(part.hi, part.lo);
        let small = size[0].min(size[1]).min(size[2]);
        let push = |face, force| vec![Case { name: "1".into(), pushes: vec![crate::grip::Push { face, force }] }];
        let hold = |faces: &[(u16, [bool; 3])]| faces.iter().map(|f| Hold { face: f.0, axes: f.1 }).collect::<Vec<_>>();
        let keep = |faces: &[(u16, f64)]| faces.iter().map(|f| Keep { face: f.0, thickness: f.1 }).collect::<Vec<_>>();
        let all = [true; 3];
        let mut p = Plan {
            part: part.source.clone(),
            unit: None,
            skin: 1.2,
            keeps: Vec::new(),
            open: Vec::new(),
            inside: Inside::Lattice,
            cell: "gyroid".into(),
            // Cells of 8 mm print well. Small parts need smaller ones to hold any.
            size: (small / 2.5).clamp(3.0, 8.0).round(),
            map: Map::Box,
            walls: Walls::Even { wall: 0.8 },
            holds: Vec::new(),
            cases: Vec::new(),
            material: PETG,
            material_name: "PETG".into(),
            layers: 2,
            nozzle: 0.4,
        };
        match part.shape {
            Shape::Bracket => {
                p.keeps = keep(&[(3, 2.0), (4, 2.0), (5, 2.0), (6, 2.0), (7, 2.4), (8, 2.4)]);
                p.holds = hold(&[(3, all), (4, all), (5, all), (6, all)]);
                p.cases = push(7, [800.0, 0.0, 0.0]);
                p.size = 8.0;
            }
            Shape::Wheel => {
                p.keeps = keep(&[(1, 3.5)]);
                p.holds = hold(&[(1, all)]);
                p.cases = push(5, [0.0, 250.0, 0.0]);
                p.map = Map::Cylinder { centre: [0.0; 3], axis: [0.0, 0.0, 1.0], count: 24, start: 2.0 };
                p.size = 8.0;
            }
            Shape::Bar => {
                p.holds = hold(&[(4, all), (5, [false, true, true])]);
                p.cases = push(6, [0.0, 0.0, -600.0]);
                p.size = 8.0;
            }
            Shape::Mesh => p.skin = (small / 20.0).clamp(0.8, 1.2),
        }
        p
    }

    pub fn cell(&self) -> Result<&'static Cell, String> {
        find(&self.cell).ok_or_else(|| format!("there is no cell called {}", self.cell))
    }

    pub fn upright(&self) -> V {
        std::array::from_fn(|a| f64::from(a == self.layers))
    }

    /// Whether a result for one plan holds for the other as well. The nozzle only matters for the
    /// check of the walls.
    pub fn same(&self, other: &Plan) -> bool {
        *self == Plan { nozzle: self.nozzle, ..other.clone() }
    }

    /// Whether both are held and pushed the same way. Without that, movements say nothing about which
    /// of the two is the better part.
    pub fn same_loads(&self, other: &Plan) -> bool {
        self.holds == other.holds && self.cases == other.cases
    }

    /// In a few words, for lists.
    pub fn title(&self) -> String {
        match (self.inside, self.walls) {
            (Inside::Solid, _) => "Solid".into(),
            (Inside::Empty, _) => "Skin only".into(),
            (_, Walls::Even { .. } | Walls::Weight { .. }) => "Even wall".into(),
            (_, Walls::Stress { .. }) => "Wall by stress".into(),
            (_, Walls::Auto { .. }) => "Autograde".into(),
        }
    }
}

/// Things that take long once and then stay the same while only walls and loads change.
pub struct Ground {
    pub part: Arc<Part>,
    pub space: Arc<Space>,
    pub shares: Arc<Shares>,
    /// Length of a cell in each cube in mm. Differs where cells go around an axis.
    pub scale: Arc<Vec<f32>>,
    pub skin: f64,
    pub volumes: [f64; 2],
}

impl Ground {
    pub fn new(part: &Arc<Part>, plan: &Plan, old: Option<&Ground>) -> Result<Self, String> {
        let faces = part.faces.len() as u16;
        if let Some(f) = plan.keeps.iter().map(|k| k.face).chain(plan.open.iter().copied()).find(|f| *f == 0 || *f > faces) {
            return Err(format!("there is no face {f}, the part has {faces}"));
        }
        let space = match old {
            Some(o) if Arc::ptr_eq(&o.part, part) && o.space.same(&plan.keeps, &plan.open) => o.space.clone(),
            _ => Arc::new(Space::new(part, &plan.keeps, &plan.open)),
        };
        let size = sub(part.hi, part.lo);
        // Four cubes per cell, but never more than about 300 000.
        let h = (plan.size / 4.0).max((size[0] * size[1] * size[2] / 3.0e5).cbrt());
        // The corners sit on round numbers, and there is room for a movement around the part.
        let lo: V = std::array::from_fn(|a| ((part.lo[a] - 0.6 * h) / h).floor() * h);
        let n = std::array::from_fn(|a| ((part.hi[a] + 0.6 * h - lo[a]) / h).ceil() as usize);
        let grid = Grid { n, h, lo };
        let shares = match old {
            Some(o) if Arc::ptr_eq(&o.space, &space) && o.skin == plan.skin && o.shares.grid.n == grid.n && o.shares.grid.h == grid.h => o.shares.clone(),
            _ => Arc::new(Shares::new(grid, &space, plan.skin)),
        };
        let grid = &shares.grid;
        let scale = (0..grid.len())
            .into_par_iter()
            .with_min_len(4096)
            .map(|e| {
                let [i, j, k] = grid.place(e);
                plan.map.spot(grid.centre(i, j, k), plan.size).even() as f32
            })
            .collect();
        let volumes = shares.volumes();
        Ok(Self { part: part.clone(), space, shares, scale: Arc::new(scale), skin: plan.skin, volumes })
    }

    /// The finished part with this filled share in each cube.
    pub fn lattice(&self, plan: &Plan, density: &[f32]) -> Result<Lattice, String> {
        let cell = plan.cell()?;
        let mut walls: Vec<f32> = (0..density.len())
            .into_par_iter()
            .map(|e| if self.shares.is_core(e) { (cell.wall(density[e] as f64) * self.scale[e] as f64) as f32 } else { 0.0 })
            .collect();
        carry_out(&mut walls, |e| self.shares.is_core(e), &self.shares.grid, 4);
        Ok(self.with_walls(plan, cell, walls))
    }

    fn with_walls(&self, plan: &Plan, cell: &'static Cell, walls: Vec<f32>) -> Lattice {
        Lattice {
            part: self.part.clone(),
            space: self.space.clone(),
            cell,
            size: plan.size,
            map: plan.map,
            skin: plan.skin,
            inside: plan.inside,
            grid: self.shares.grid.clone(),
            walls: Arc::new(walls),
        }
    }

    /// The same wall everywhere.
    pub fn even(&self, plan: &Plan, wall: f64) -> Result<(Lattice, Vec<f32>), String> {
        let cell = plan.cell()?;
        let walls = vec![wall as f32; self.shares.grid.len()];
        Ok((self.with_walls(plan, cell, walls), self.densities(plan, cell, |_| wall)))
    }

    /// Filled shares for walls in mm. All of a solid part and nothing of an empty one.
    fn densities(&self, plan: &Plan, cell: &Cell, wall: impl Fn(usize) -> f64 + Sync) -> Vec<f32> {
        (0..self.scale.len())
            .into_par_iter()
            .with_min_len(1024)
            .map(|e| match plan.inside {
                _ if !self.shares.is_core(e) => 0.0,
                Inside::Solid => 1.0,
                Inside::Empty => 0.01,
                Inside::Lattice => cell.density(wall(e) / self.scale[e] as f64) as f32,
            })
            .collect()
    }
}

/// What the averaged calculation says.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Rough {
    pub h: f64,
    pub cubes: usize,
    pub corners: usize,
    pub seconds: f64,
    /// What was left of the load after each step, of the last calculation.
    pub trace: Vec<f64>,
    pub movement: Vec<f64>,
    pub top: Vec<f64>,
    /// 99.9 % of the material has less, in MPa.
    pub nearly_all: f64,
    /// 99 % has less, and the highest of all.
    pub most: f64,
    pub peak: f64,
    /// 99 % stress in slices of 2 mm along z, and the height where they begin.
    pub slices: Vec<f64>,
    pub bottom: f64,
    /// Movement after each round of grading.
    pub rounds: Vec<f64>,
    #[serde(skip)]
    pub fields: Option<Arc<Fields>>,
    #[serde(skip)]
    pub u: Vec<Field<f64>>,
}

/// Pictures of a result: stress in cubes, and movements at the corners of the rough grid.
#[derive(Clone, Debug)]
pub struct Fields {
    pub grid: Grid,
    /// Worst of all cases, in MPa. Carried a little outside, so that a surface never reads an empty cube.
    pub stress: Vec<f32>,
    pub corners: Grid,
    /// Movement in mm in the middle of the cubes of `corners`, for the first case that moves most.
    pub movement: Vec<[f32; 3]>,
}

/// One calculation on the real walls.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Real {
    pub h: f64,
    pub cubes: usize,
    pub corners: usize,
    pub bytes: usize,
    pub seconds: f64,
    pub volume: f64,
    pub loose: (usize, f64),
    pub trace: Vec<f64>,
    pub left: f64,
    pub movement: Vec<f64>,
    pub top: Vec<f64>,
    pub support: Vec<V>,
    pub stresses: Spread,
    pub pulls: Spread,
    /// Share of the material above each of 40 stresses, evenly spaced up to `above_top` MPa.
    pub above: Vec<f64>,
    pub above_top: f64,
    /// 99 % stress in slices of 2 mm along z, and the height where they begin.
    pub slices: Vec<f64>,
    pub bottom: f64,
}

/// A number and how far off it may be.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Guess {
    pub value: f64,
    pub range: f64,
}

/// Goes on from two sizes of cubes to endlessly small ones. The error shrinks with h to the power
/// of 1.25: between 1 for partly filled cubes and 2 for full ones, as five sizes of the bracket
/// showed. The range is the way from the finest result to the estimate.
pub fn towards_zero(coarse: (f64, f64), fine: (f64, f64)) -> Guess {
    let ratio = (coarse.0 / fine.0).max(1.05).powf(1.25);
    let step = (fine.1 - coarse.1) / (ratio - 1.0);
    // Two results can agree by chance, so there is always a little doubt.
    Guess { value: fine.1 + step, range: step.abs().max(0.01 * fine.1.abs()) }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Run {
    pub number: usize,
    pub plan: Plan,
    /// In g, measured on the finished shape.
    pub grams: f64,
    /// Of the solid part.
    pub solid_grams: f64,
    /// Thinnest, mean and thickest wall that was asked for, in mm.
    pub walls: [f64; 3],
    /// Walls in µm for every rough cube, so that the run can be opened again.
    #[serde(with = "crate::pack::numbers")]
    pub microns: Vec<u16>,
    pub rough: Option<Rough>,
    pub real: Vec<Real>,
    /// Only while the run lies in a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packed: Option<Packed>,
    #[serde(skip)]
    pub fields: Option<Arc<Fields>>,
    #[serde(skip)]
    pub lattice: Option<Arc<Lattice>>,
    #[serde(skip)]
    pub density: Arc<Vec<f32>>,
}

/// Safety against staying bent and against tearing between layers. Below 1 it fails.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Safety {
    pub bending: f64,
    pub layers: f64,
    /// Counts the doubt, or the calculation has only one size of cubes.
    pub counts_doubt: bool,
}

impl Safety {
    pub fn least(&self) -> f64 {
        self.bending.min(self.layers)
    }
}

impl Run {
    pub fn title(&self) -> String {
        self.plan.title()
    }

    fn guess(&self, f: impl Fn(&Real) -> f64) -> Option<Guess> {
        let mut r: Vec<&Real> = self.real.iter().collect();
        r.sort_by(|a, b| a.h.total_cmp(&b.h));
        (r.len() > 1).then(|| towards_zero((r[1].h, f(r[1])), (r[0].h, f(r[0]))))
    }

    /// The case that moves most.
    pub fn worst(&self) -> usize {
        let m = self.finest().map(|r| &r.movement).or(self.rough.as_ref().map(|r| &r.movement));
        m.and_then(|m| (0..m.len()).max_by(|a, b| m[*a].total_cmp(&m[*b]))).unwrap_or(0)
    }

    pub fn movement(&self) -> Option<Guess> {
        let c = self.worst();
        self.guess(|r| r.movement[c])
    }

    pub fn stress(&self) -> Option<Guess> {
        self.guess(|r| r.stresses.nearly_all)
    }

    pub fn pull(&self) -> Option<Guess> {
        self.guess(|r| r.pulls.nearly_all)
    }

    pub fn finest(&self) -> Option<&Real> {
        self.real.iter().min_by(|a, b| a.h.total_cmp(&b.h))
    }

    /// From the real walls only. The averaged material cannot say it.
    pub fn safety(&self) -> Option<Safety> {
        let m = &self.plan.material;
        let up = |g: Option<Guess>, one: f64| g.map_or(one, |g| (g.value + g.range).max(one));
        let fine = self.finest()?;
        Some(Safety {
            bending: m.strength / up(self.stress(), fine.stresses.nearly_all).max(1e-9),
            layers: m.layers / up(self.pull(), fine.pulls.nearly_all).max(1e-9),
            counts_doubt: self.real.len() > 1,
        })
    }
}

/// What a long calculation tells about itself. Saying false stops it.
pub enum News<'a> {
    /// What is being done now, and how much of it is done if that is known.
    Now(&'a str, Option<f64>),
    /// A step of a solver: what is left of the load.
    Left(usize, f64),
    /// Walls changed while grading.
    Graded(&'a Lattice, usize, f64),
}
pub type Watch<'a> = &'a mut dyn FnMut(News) -> bool;

/// The answer when somebody stopped the work.
pub const STOPPED: &str = "stopped";

fn say(watch: Watch, text: &str) -> Result<(), String> {
    if watch(News::Now(text, None)) { Ok(()) } else { Err(STOPPED.into()) }
}

/// Averaged material, with walls graded as the plan wants.
pub fn rough(ground: &Ground, plan: &Plan, number: usize, watch: Watch) -> Result<Run, String> {
    let cell = plan.cell()?;
    let table = Table::of(cell);
    let part = &ground.part;
    let shares = &ground.shares;
    let grams = |volume: f64| volume * plan.material.density * 1e-3;
    let solid_grams = grams(part.volume);
    let clock = Instant::now();

    let wanted = match plan.walls {
        Walls::Weight { grams } | Walls::Auto { grams, .. } => Some(grams),
        Walls::Stress { grams, .. } => grams,
        Walls::Even { .. } => None,
    }
    .filter(|_| plan.inside == Inside::Lattice);
    let least = grams(ground.volumes[0]);
    if let Some(g) = wanted {
        if g <= least * 1.02 {
            return Err(format!("{g:.1} g is not possible: the skin and the solid zones alone weigh {least:.1} g"));
        }
        if g >= solid_grams {
            return Err(format!("{g:.1} g is not lighter than the solid part with {solid_grams:.1} g"));
        }
    }
    // Volume of the lattice alone that belongs to a weight.
    let space_for = |g: f64| (g / (plan.material.density * 1e-3) - ground.volumes[0]).max(0.0);

    say(watch, "sets the walls")?;
    let (mut lattice, mut density) = match (plan.walls, wanted) {
        (Walls::Even { wall }, _) => ground.even(plan, wall)?,
        (_, Some(g)) => {
            let share = space_for(g) / ground.volumes[1].max(1e-9);
            if share > cell.densest() {
                return Err(format!("{g:.1} g needs walls that close the cells. Take a thicker skin or solid material instead"));
            }
            even_for(ground, plan, cell, g, share)?
        }
        (Walls::Stress { thin, thick, .. }, None) => ground.even(plan, 0.5 * (thin + thick))?,
        _ => ground.even(plan, 1.0)?,
    };

    let mut rounds = Vec::new();
    let mut start = None;
    let mut solve = |density: &[f32], round: usize, watch: Watch| -> Result<averaged::Averaged, String> {
        say(watch, &if round == 0 { "averaged material".to_string() } else { format!("averaged material, round {round}") })?;
        let body = shares.body();
        let grip = Grip::new(part, &body, &plan.holds, &plan.cases)?;
        let cases = grip.pulls.len();
        let (mut out, _) =
            averaged::solve(shares, body, &grip, table, &plan.map, plan.size, density, plan.material.e, start.take(), &mut |s, l| watch(News::Left(s, l)));
        if out.traces.iter().any(|t| t.stopped) {
            return Err(STOPPED.into());
        }
        if let Some(t) = out.traces.iter().find(|t| !(t.left < 1e-3)) {
            return Err(format!("the averaged calculation does not come to rest, {:.1} % of the load is left", t.left * 100.0));
        }
        rounds.push(out.movement.iter().sum::<f64>() / cases as f64);
        start = Some(out.u.clone());
        out.traces.truncate(cases);
        Ok(out)
    };
    let mut out = solve(&density, 0, watch)?;
    let radius = 0.75 * plan.size;
    let limit = |thin: f64, thick: f64| {
        let scale = ground.scale.clone();
        move |e: usize| [cell.density(thin / scale[e] as f64), cell.density(thick / scale[e] as f64)]
    };
    if plan.inside == Inside::Lattice {
        match plan.walls {
            Walls::Auto { thin, thick, grams: g } => {
                let limits = limit(thin, thick);
                let range = [volume_with(shares, |e| limits(e)[0]), volume_with(shares, |e| limits(e)[1])];
                let mut target = space_for(g);
                if target < range[0] || target > range[1] {
                    let [a, b] = range.map(|v| grams(v + ground.volumes[0]));
                    return Err(impossible(g, [thin, thick], [a, b]));
                }
                for round in 1..=8 {
                    let gain = smooth(&out.gain, shares, radius);
                    let change = regrade(shares, &mut density, &gain, target, &limits, 0.15);
                    lattice = ground.lattice(plan, &density)?;
                    if round >= 3 || change < 0.02 {
                        // The table of densities is not the real shape: weigh it, and aim a little off.
                        let real = lattice.volume() - ground.volumes[0];
                        target = (target * space_for(g) / real.max(1e-9)).clamp(range[0], range[1]);
                    }
                    if !watch(News::Graded(&lattice, round, change)) {
                        return Err(STOPPED.into());
                    }
                    out = solve(&density, round, watch)?;
                    if round >= 4 && change < 0.03 {
                        break;
                    }
                }
            }
            Walls::Stress { thin, thick, grams: g } => {
                let stress = smooth(&out.stress, shares, radius);
                let mut sorted: Vec<f32> = (0..density.len()).filter(|e| shares.core[*e] > 0.3).map(|e| out.stress[e]).collect();
                sorted.sort_by(f32::total_cmp);
                let most = sorted.get((sorted.len() as f64 * 0.98) as usize).copied().unwrap_or(1.0).max(1e-9) as f64;
                let walls = |reference: f64| {
                    let stress = &stress;
                    move |e: usize| thin + (thick - thin) * (stress[e] as f64 / reference).min(1.0)
                };
                let mut reference = most;
                if let Some(g) = g {
                    // The lower the reference, the more walls are thick.
                    let weigh = |r: f64| -> Result<f64, String> { Ok(grams(ground.lattice(plan, &ground.densities(plan, cell, walls(r)))?.volume())) };
                    let (mut lo, mut hi) = (most * 1e-3, most * 50.0);
                    let (a, b) = (weigh(hi)?, weigh(lo)?);
                    if g < a || g > b {
                        return Err(impossible(g, [thin, thick], [a, b]));
                    }
                    for _ in 0..12 {
                        reference = (lo * hi).sqrt();
                        let w = weigh(reference)?;
                        if (w - g).abs() < 0.002 * g {
                            break;
                        }
                        if w > g { lo = reference } else { hi = reference }
                    }
                }
                density = ground.densities(plan, cell, walls(reference));
                lattice = ground.lattice(plan, &density)?;
                if !watch(News::Graded(&lattice, 1, 0.0)) {
                    return Err(STOPPED.into());
                }
                out = solve(&density, 1, watch)?;
            }
            Walls::Even { .. } | Walls::Weight { .. } => {}
        }
    }
    say(watch, "weighs the part")?;
    let volume = if plan.inside == Inside::Solid { part.volume } else { lattice.volume() };
    let fields = Arc::new(rough_fields(shares, &out));
    let filled: Vec<usize> = (0..out.stress.len()).filter(|e| shares.solid[*e] + shares.core[*e] > 0.5).collect();
    let mut ordered: Vec<f32> = filled.iter().map(|e| out.stress[*e]).collect();
    ordered.sort_by(f32::total_cmp);
    let below = |share: f64| ordered.get((ordered.len() as f64 * share) as usize).copied().unwrap_or(0.0) as f64;
    let rough = Rough {
        h: shares.grid.h,
        cubes: out.cubes,
        corners: out.corners,
        seconds: clock.elapsed().as_secs_f64(),
        trace: out.traces.iter().flat_map(|t| t.steps.clone()).collect(),
        movement: out.movement,
        top: out.top,
        nearly_all: below(0.999),
        most: below(0.99),
        peak: ordered.last().copied().unwrap_or(0.0) as f64,
        slices: slices(&shares.grid, filled.iter().map(|e| (shares.grid.place(*e)[2], out.stress[*e]))),
        bottom: shares.grid.lo[2],
        rounds,
        fields: Some(fields.clone()),
        u: out.u,
    };
    let mut run = Run {
        number,
        plan: plan.clone(),
        grams: grams(volume),
        solid_grams,
        walls: [0.0; 3],
        microns: lattice.walls.iter().map(|w| (w * 1000.0).round().clamp(0.0, 65535.0) as u16).collect(),
        rough: Some(rough),
        real: Vec::new(),
        packed: None,
        fields: Some(fields),
        lattice: Some(Arc::new(lattice)),
        density: Arc::new(density),
    };
    run.walls = wall_range(&run, ground);
    Ok(run)
}

/// Thinnest, mean and thickest wall in the lattice.
fn wall_range(run: &Run, ground: &Ground) -> [f64; 3] {
    let (mut lo, mut hi, mut sum, mut n) = (f64::MAX, 0.0f64, 0.0, 0.0);
    for (e, w) in run.microns.iter().enumerate().filter(|(e, _)| ground.shares.core[*e] > 0.3) {
        let (w, s) = (*w as f64 * 1e-3, ground.shares.core[e] as f64);
        lo = lo.min(w);
        hi = hi.max(w);
        sum += w * s;
        n += s;
    }
    if n > 0.0 && run.plan.inside == Inside::Lattice { [lo, sum / n, hi] } else { [0.0; 3] }
}

fn volume_with(shares: &Shares, density: impl Fn(usize) -> f64) -> f64 {
    (0..shares.core.len()).filter(|e| shares.is_core(*e)).map(|e| density(e) * shares.core[e] as f64).sum::<f64>() * shares.grid.h.powi(3)
}

/// The even wall that gives a weight.
fn even_for(ground: &Ground, plan: &Plan, cell: &'static Cell, grams: f64, share: f64) -> Result<(Lattice, Vec<f32>), String> {
    let mean = ground.scale.iter().enumerate().filter(|(e, _)| ground.shares.is_core(*e)).map(|(_, s)| *s as f64).fold((0.0, 0.0), |a, s| (a.0 + s, a.1 + 1.0));
    let scale = if mean.1 > 0.0 { mean.0 / mean.1 } else { plan.size };
    let mut wall = cell.wall(share) * scale;
    let mut last: Option<(f64, f64)> = None;
    for _ in 0..5 {
        let (l, d) = ground.even(plan, wall)?;
        let g = l.volume() * plan.material.density * 1e-3;
        if (g - grams).abs() < 0.001 * grams {
            return Ok((l, d));
        }
        // Weight grows nearly in a straight line with the wall.
        let slope =
            last.map(|(w, v)| (g - v) / (wall - w)).filter(|s| *s > 0.0).unwrap_or_else(|| (g - ground.volumes[0] * plan.material.density * 1e-3) / wall);
        last = Some((wall, g));
        wall = (wall + (grams - g) / slope.max(1e-9)).clamp(0.05, 0.5 * scale);
    }
    ground.even(plan, wall)
}

/// Even walls again, with the weight of another run and everything else like it.
pub fn twin(run: &Run) -> Plan {
    Plan { walls: Walls::Weight { grams: run.grams }, ..run.plan.clone() }
}

fn impossible(grams: f64, [thin, thick]: [f64; 2], [a, b]: [f64; 2]) -> String {
    let way = if grams > b { "Allow thicker walls or ask for less weight" } else { "Allow thinner walls or ask for more weight" };
    format!("{grams:.1} g is not possible with walls from {thin} to {thick} mm: that gives {a:.1} to {b:.1} g. {way}")
}

/// Whether a result has even walls, the weight of another run and everything else like it.
pub fn is_twin(even: &Run, run: &Run) -> bool {
    matches!(even.plan.walls, Walls::Even { .. } | Walls::Weight { .. })
        && even.rough.is_some()
        && (even.grams / run.grams - 1.0).abs() < 2e-3
        && even.plan.same(&Plan { walls: even.plan.walls, ..run.plan.clone() })
}

/// Memory that is free now, in bytes.
pub fn free_memory() -> u64 {
    let mut s = sysinfo::System::new();
    s.refresh_memory();
    s.available_memory()
}

/// How large a calculation on real walls gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub h: f64,
    pub cubes: f64,
    pub bytes: f64,
    /// Guessed from the speed of earlier calculations.
    pub seconds: f64,
}

/// Cubes per second that a solve handles, all steps included. Replaced by the last real one.
pub const PACE: f64 = 90_000.0;

/// Counts the cubes on a sample of places. Good to a few percent.
pub fn measure(lattice: &Lattice, h: f64, cases: usize, pace: f64) -> Size {
    let grid = Grid::around(lattice.part.lo, lattice.part.hi, h);
    let all = grid.len();
    let step = (all / 60_000).max(1);
    let samples = all / step;
    let hits = (0..samples)
        .into_par_iter()
        .with_min_len(256)
        .filter(|s| {
            // A golden step visits everything evenly.
            let e = ((*s as f64 * 0.618_033_988_749_895).fract() * all as f64) as usize;
            lattice.share(&grid, grid.place(e.min(all - 1))) >= 8
        })
        .count();
    let cubes = hits as f64 / samples.max(1) as f64 * all as f64;
    // One byte for each place, cubes or not.
    Size { h, cubes, bytes: proof::bytes(cubes) + all as f64 + cubes * 24.0 * (cases - 1) as f64, seconds: cubes * cases as f64 / pace }
}

/// Two sizes of cubes for a proof: the finer one so that `target` cubes are not exceeded, the
/// coarser one 1.5 times as large.
pub fn sizes(lattice: &Lattice, thinnest: f64, target: f64) -> [f64; 2] {
    // Three cubes through the thinnest wall is what a good answer needs. More is a waste.
    let best = (thinnest / 3.0).max(0.05);
    let first = measure(lattice, best.max(0.5), 1, PACE);
    // Between surface and volume: the number of cubes grows with about h to the power of -2.7.
    let mut h = (first.h * (first.cubes / target).powf(1.0 / 2.7)).max(best);
    for _ in 0..3 {
        let m = measure(lattice, h, 1, PACE);
        if m.cubes <= target * 1.03 {
            break;
        }
        h *= (m.cubes / target).powf(1.0 / 2.7).max(1.01);
    }
    let h = (h * 200.0).ceil() / 200.0;
    [h * 1.5, h]
}

/// The calculation on the real walls with cubes of size `h`. Adds its result to the run.
pub fn real(ground: &Ground, run: &mut Run, h: f64, watch: Watch) -> Result<(), String> {
    let lattice = run.lattice.clone().ok_or("this run has no walls yet")?;
    let plan = run.plan.clone();
    let cases = plan.cases.len();
    let size = measure(&lattice, h, cases, PACE);
    let free = free_memory() as f64;
    // Leave something for everybody else on this computer.
    if size.bytes > 0.85 * free {
        return Err(format!("cubes of {h:.3} mm need about {:.1} GB of memory, {:.1} GB are free. Take larger cubes", size.bytes / 1e9, free / 1e9));
    }
    let clock = Instant::now();
    say(watch, &format!("cuts the walls into cubes of {h:.3} mm"))?;
    let grid = Grid::around(ground.part.lo, ground.part.hi, h);
    let fill = lattice.fill(&grid);
    let grip = |b: &Body| Grip::new(&ground.part, b, &plan.holds, &plan.cases);
    // The averaged movements are a good place to begin.
    let first = run.rough.as_ref().filter(|r| r.u.len() == cases).map(|r| Start::new(&ground.shares, &r.u));
    let start = first.as_ref().map(|s| |case: usize, p: V| s.at(case, p));
    let start: Option<&(dyn Fn(usize, V) -> V + Sync)> = start.as_ref().map(|s| s as _);
    let text = format!("real walls, cubes of {h:.3} mm");
    let proof = proof::solve(grid, fill, &grip, &plan.material, plan.upright(), start, 1e-5, &mut |s| match s {
        Step::Cubes(..) => watch(News::Now(&text, None)),
        Step::Solve(_, step, left) => watch(News::Left(step, left)),
    })?;
    let worst = (0..cases).max_by(|a, b| proof.movement[*a].total_cmp(&proof.movement[*b])).unwrap_or(0);
    let fields = real_fields(&ground.shares.grid, &proof, worst);
    let (above, above_top) = above(&proof.body, &proof.stress, proof.stresses.nearly_all * 1.25);
    let real = Real {
        h,
        cubes: proof.cubes,
        corners: proof.corners,
        bytes: proof.bytes,
        seconds: clock.elapsed().as_secs_f64(),
        volume: proof.volume,
        loose: proof.loose,
        trace: proof.traces.iter().flat_map(|t| t.steps.clone()).collect(),
        left: proof.traces.iter().map(|t| t.left).fold(0.0, f64::max),
        movement: proof.movement,
        top: proof.top,
        support: proof.support,
        slices: {
            let mut all = Vec::with_capacity(proof.stress.len());
            proof.body.each(|e, at, _| {
                if proof.body.fill[e] > FULL / 4 {
                    all.push((at[2], proof.stress[e]));
                }
            });
            slices(&proof.body.grid, all.into_iter())
        },
        bottom: proof.body.grid.lo[2],
        stresses: proof.stresses,
        pulls: proof.pulls,
        above,
        above_top,
    };
    let finest = run.finest().is_none_or(|r| h <= r.h);
    run.real.retain(|r| r.h != h);
    run.real.push(real);
    run.real.sort_by(|a, b| b.h.total_cmp(&a.h));
    if finest || run.fields.is_none() {
        run.fields = Some(Arc::new(fields));
    }
    Ok(())
}

fn above(body: &Body, stress: &[f32], top: f64) -> (Vec<f64>, f64) {
    let mut bins = [0u64; 40];
    let mut all = 0;
    for (s, f) in stress.iter().zip(&body.fill) {
        all += *f as u64;
        let n = ((*s as f64 / top.max(1e-9) * 40.0) as usize).min(40);
        bins[..n].iter_mut().for_each(|b| *b += *f as u64);
    }
    (bins.iter().map(|b| *b as f64 / all.max(1) as f64).collect(), top)
}

/// 99 % of the material in each slice of 2 mm has less stress.
fn slices(grid: &Grid, stress: impl Iterator<Item = (usize, f32)>) -> Vec<f64> {
    let count = (grid.n[2] as f64 * grid.h / 2.0).ceil() as usize;
    let mut all: Vec<Vec<f32>> = vec![Vec::new(); count];
    stress.for_each(|(k, s)| all[(((k as f64 + 0.5) * grid.h / 2.0) as usize).min(count - 1)].push(s));
    all.into_iter()
        .map(|mut v| {
            if v.is_empty() {
                return 0.0;
            }
            let i = ((v.len() as f64 * 0.99) as usize).min(v.len() - 1);
            *v.select_nth_unstable_by(i, f32::total_cmp).1 as f64
        })
        .collect()
}

/// Movements of the rough corners, looked up anywhere.
struct Start {
    grid: Grid,
    u: Vec<Vec<[f32; 4]>>,
}

impl Start {
    fn new(shares: &Shares, u: &[Field<f64>]) -> Self {
        let body = shares.body();
        let n = shares.grid.n.map(|n| n + 1);
        let grid = Grid { n, h: shares.grid.h, lo: shares.grid.lo };
        let u = u
            .iter()
            .map(|u| {
                let mut out = vec![[0f32; 4]; n[0] * n[1] * n[2]];
                body.each_node(|c, at| out[grid.index(at[0], at[1], at[2])] = [u[0][c] as f32, u[1][c] as f32, u[2][c] as f32, 1.0]);
                out
            })
            .collect();
        Self { grid, u }
    }

    fn at(&self, case: usize, p: V) -> V {
        let g = &self.grid;
        let mut c = [0; 3];
        let mut t = [0.0; 3];
        for a in 0..3 {
            let v = ((p[a] - g.lo[a]) / g.h).clamp(0.0, (g.n[a] - 1) as f64);
            c[a] = (v as usize).min(g.n[a] - 2);
            t[a] = v - c[a] as f64;
        }
        let mut s = [0.0; 4];
        for m in 0..8 {
            let v = self.u[case][g.index(c[0] + (m & 1), c[1] + (m >> 1 & 1), c[2] + (m >> 2))];
            let w: f64 = (0..3).map(|a| if m >> a & 1 == 1 { t[a] } else { 1.0 - t[a] }).product();
            (0..4).for_each(|i| s[i] += w * v[i] as f64);
        }
        if s[3] > 1e-6 { [s[0] / s[3], s[1] / s[3], s[2] / s[3]] } else { [0.0; 3] }
    }
}

/// How far the numbers for pictures are carried into the empty space, in rough cubes.
const CARRY: usize = 6;

fn carry_vectors(u: &mut [[f32; 3]], known: &[bool], grid: &Grid) {
    for a in 0..3 {
        let mut one: Vec<f32> = u.iter().map(|v| v[a]).collect();
        carry_out(&mut one, |e| known[e], grid, CARRY * 4);
        u.iter_mut().zip(one).for_each(|(u, v)| u[a] = v);
    }
}

fn rough_fields(shares: &Shares, out: &averaged::Averaged) -> Fields {
    let grid = &shares.grid;
    let mut stress = out.stress.clone();
    carry_out(&mut stress, |e| shares.solid[e] + shares.core[e] > 0.1, grid, 2);
    let worst = (0..out.movement.len()).max_by(|a, b| out.movement[*a].total_cmp(&out.movement[*b])).unwrap_or(0);
    let mut movement = vec![[0f32; 3]; grid.len()];
    let mut known = vec![false; grid.len()];
    let body = shares.body();
    body.each(|_, at, c| {
        let e = grid.index(at[0], at[1], at[2]);
        movement[e] = std::array::from_fn(|a| (c.iter().map(|c| out.u[worst][a][*c as usize]).sum::<f64>() / 8.0) as f32);
        known[e] = true;
    });
    carry_vectors(&mut movement, &known, grid);
    Fields { grid: grid.clone(), stress, corners: grid.clone(), movement }
}

fn real_fields(coarse: &Grid, proof: &Proof, worst: usize) -> Fields {
    let body = &proof.body;
    let grid = &body.grid;
    // At most eight million places, that is enough for any screen.
    let step = ((grid.len() as f64 / 8e6).cbrt().ceil() as usize).max(1);
    let g = Grid { n: grid.n.map(|n| n.div_ceil(step)), h: grid.h * step as f64, lo: grid.lo };
    let mut stress = vec![0f32; g.len()];
    let mut known = vec![false; g.len()];
    let mut movement = vec![[0f64; 4]; coarse.len()];
    body.each(|e, at, c| {
        // Nearly empty cubes at the surface have no meaning of their own.
        if body.fill[e] > FULL / 3 {
            let q = g.index(at[0] / step, at[1] / step, at[2] / step);
            stress[q] = stress[q].max(proof.stress[e]);
            known[q] = true;
        }
        let p = grid.centre(at[0], at[1], at[2]);
        let i: [usize; 3] = std::array::from_fn(|a| (((p[a] - coarse.lo[a]) / coarse.h).max(0.0) as usize).min(coarse.n[a] - 1));
        let m = &mut movement[coarse.index(i[0], i[1], i[2])];
        (0..3).for_each(|a| m[a] += c.iter().map(|c| proof.u[worst][a][*c as usize]).sum::<f64>() / 8.0);
        m[3] += 1.0;
    });
    carry_out(&mut stress, |e| known[e], &g, 2);
    let known: Vec<bool> = movement.iter().map(|m| m[3] > 0.0).collect();
    let mut movement: Vec<[f32; 3]> = movement.iter().map(|m| std::array::from_fn(|a| if m[3] > 0.0 { (m[a] / m[3]) as f32 } else { 0.0 })).collect();
    carry_vectors(&mut movement, &known, coarse);
    Fields { grid: g, stress, corners: coarse.clone(), movement }
}

impl Fields {
    pub fn stress_at(&self, p: V) -> f64 {
        between(&self.grid, &self.stress, p)
    }

    pub fn movement_at(&self, p: V) -> V {
        let (q, t) = crate::part::spot(&self.corners, p);
        let [y, z] = [self.corners.n[0], self.corners.n[0] * self.corners.n[1]];
        std::array::from_fn(|a| {
            let v = |i: usize| self.movement[q + i][a] as f64;
            let l = |i: usize| v(i) * (1.0 - t[0]) + v(i + 1) * t[0];
            (l(0) * (1.0 - t[1]) + l(y) * t[1]) * (1.0 - t[2]) + (l(z) * (1.0 - t[1]) + l(y + z) * t[1]) * t[2]
        })
    }
}

/// Opens a run from a file again: its walls are stored, everything else follows from the plan.
pub fn reopen(ground: &Ground, run: &mut Run) -> Result<(), String> {
    if run.microns.len() != ground.shares.grid.len() {
        return Err(format!("run {} does not fit to this part any more", run.number));
    }
    let cell = run.plan.cell()?;
    let walls: Vec<f32> = run.microns.iter().map(|w| *w as f32 * 1e-3).collect();
    run.density = Arc::new(ground.densities(&run.plan, cell, |e| walls[e] as f64));
    run.lattice = Some(Arc::new(ground.with_walls(&run.plan, cell, walls)));
    if let Some(p) = run.packed.take() {
        run.fields = p.open();
    }
    Ok(())
}

/// Mean strain of a cube, for tests from outside.
pub fn mean_strain(u: &Field<f64>, c: &[u32; 8], h: f64) -> [f64; 6] {
    strain(u, c, h)
}
