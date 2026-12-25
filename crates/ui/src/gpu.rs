//! Talks to the graphics card. Everything unsafe of this program is in this file: the calls of
//! OpenGL. Pictures are made away from the screen and handed to the window as finished images.

#![allow(unsafe_code)]

use crate::shader::{self, Form, Lay, Variant};
use glow::HasContext;
use latticewright_engine::vec3::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Numbers on a grid for the card. The number tells whether the card has them already.
pub struct Volume {
    id: u64,
    pub n: [usize; 3],
    /// One or three numbers of 16 bits for every place.
    data: Vec<u16>,
    pub lo: V,
    pub size: V,
}

impl Volume {
    fn new(n: [usize; 3], h: f64, lo: V, data: Vec<u16>) -> Arc<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Arc::new(Self { id: NEXT.fetch_add(1, Ordering::Relaxed), n, data, lo, size: n.map(|n| n as f64 * h) })
    }

    pub fn one(n: [usize; 3], h: f64, lo: V, data: &[f32]) -> Arc<Self> {
        Self::new(n, h, lo, data.iter().map(|v| half(*v)).collect())
    }

    pub fn three(n: [usize; 3], h: f64, lo: V, data: &[[f32; 3]]) -> Arc<Self> {
        Self::new(n, h, lo, data.iter().flatten().map(|v| half(*v)).collect())
    }
}

/// A number in 16 bits: 11 digits of it, up to 65 504.
fn half(v: f32) -> u16 {
    let sign = if v.is_sign_negative() { 0x8000 } else { 0 };
    let v = v.abs().min(65_504.0);
    // Adding this lets the processor round off everything below the smallest step.
    if v < 6.103_515_6e-5 {
        return sign | (v + 0.5).to_bits().wrapping_sub(0.5f32.to_bits()) as u16;
    }
    let b = v.to_bits() + 0x0fff + (v.to_bits() >> 13 & 1);
    sign | ((b >> 13) - (112 << 10)) as u16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Resin,
    Stress,
    Walls,
    Body,
}

/// Everything that is in a picture.
#[derive(Clone)]
pub struct Scene {
    pub form: Form,
    pub cell: Option<usize>,
    pub lay: Lay,
    /// Centre, axis and the direction where the count begins.
    pub middle: V,
    pub axis: V,
    pub east: V,
    pub count: f64,
    pub start: f64,
    pub size: f64,
    pub skin: f64,
    pub open: bool,
    /// The same wall everywhere, or 0 to look into `walls`.
    pub wall: f64,
    pub lo: V,
    pub hi: V,
    pub cut: [f64; 4],
    pub mode: Mode,
    /// Lowest and highest number of the colours.
    pub scale: [f64; 2],
    /// Walls thinner than this are marked.
    pub limit: f64,
    /// How many times the movement is enlarged, and by how much steps have to be shorter.
    pub moved: f64,
    pub step: f64,
    /// Height of the plate below the part, if there is one.
    pub floor: Option<f64>,
    pub up: V,
    pub layer: f64,
    /// Smallest step for the slope of the outside. Larger for parts that come from a grid.
    pub fine: f64,
    pub back: [f32; 3],
    /// For blocks its edge, for bodies its radius.
    pub block: f64,
    pub stiffness: [f64; 4],
    pub space: Option<Arc<Volume>>,
    pub walls: Option<Arc<Volume>>,
    pub stress: Option<Arc<Volume>>,
    pub movement: Option<Arc<Volume>>,
    pub chosen: Option<Arc<Volume>>,
    pub hover: Option<Arc<Volume>>,
}

pub const BACK: [f32; 3] = [0.0212, 0.0212, 0.0212];

impl Default for Scene {
    fn default() -> Self {
        Self {
            form: Form::Block,
            cell: None,
            lay: Lay::Box,
            middle: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            east: [1.0, 0.0, 0.0],
            count: 24.0,
            start: 0.0,
            size: 8.0,
            skin: 0.0,
            open: false,
            wall: 0.0,
            lo: [0.0; 3],
            hi: [1.0; 3],
            cut: [0.0, 0.0, 1.0, 1e6],
            mode: Mode::Resin,
            scale: [0.0, 1.0],
            limit: 0.0,
            moved: 0.0,
            step: 0.78,
            floor: Some(0.0),
            up: [0.0, 0.0, 1.0],
            layer: 0.2,
            fine: 0.02,
            back: BACK,
            block: 16.0,
            stiffness: [1.0, 1.0, 2.0, 2.0],
            space: None,
            walls: None,
            stress: None,
            movement: None,
            chosen: None,
            hover: None,
        }
    }
}

/// Where the picture is taken from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub at: V,
    pub x: V,
    pub y: V,
    pub z: V,
    pub tan: f64,
}

struct Program {
    id: glow::Program,
    /// The part that draws, for its complaints if it is refused.
    shader: glow::Shader,
    ready: bool,
    places: HashMap<&'static str, Option<glow::UniformLocation>>,
}

struct Target {
    texture: glow::Texture,
    buffer: glow::Framebuffer,
    size: [i32; 2],
}

/// A picture on the screen and how far it is.
pub struct Picture {
    key: u64,
    since: Instant,
    /// Many pictures on top of each other, and the quick one.
    sum: Option<Target>,
    quick: Option<Target>,
    out: Option<Target>,
    pub id: Option<egui::TextureId>,
    /// Finished pictures in the sum, and the strip that comes next.
    pub done: u32,
    strip: i32,
    pub most: u32,
    pub waiting: bool,
}

impl Picture {
    pub fn new(most: u32) -> Self {
        Self { key: 0, since: Instant::now(), sum: None, quick: None, out: None, id: None, done: 0, strip: 0, most, waiting: false }
    }
}

/// How fine the pictures are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Whatever the card can do without getting slow.
    Auto,
    Low,
    High,
}

/// Makes an image of the window out of a texture of the card.
pub trait Register {
    fn register(&mut self, t: glow::Texture) -> egui::TextureId;
}

pub struct Gpu {
    gl: Arc<glow::Context>,
    es: bool,
    /// Whether the driver can build shaders on the side.
    side: bool,
    empty: glow::VertexArray,
    corners: glow::Shader,
    screen: Program,
    programs: HashMap<Variant, Program>,
    volumes: HashMap<u64, (glow::Texture, Instant)>,
    nothing: glow::Texture,
    pub card: String,
    pub quality: Quality,
    /// Size of the quick picture as a share of the window.
    pub share: f64,
    /// The share of the last one.
    pub used: f64,
    /// Wait for everything, for pictures without a person in front of them.
    pub patient: bool,
    /// Milliseconds the card took for the last quick picture.
    pub took: f64,
    budget: Instant,
    pub fault: Option<String>,
}

const STRIP: i32 = 96;
/// Milliseconds of each frame that may go into pictures at rest.
const REST: f64 = 9.0;

impl Gpu {
    pub fn new(gl: Arc<glow::Context>) -> Result<Self, String> {
        // SAFETY: plain calls of OpenGL on the context of the window, which is current while the
        // window is built and drawn. Only objects made here are used.
        unsafe {
            let v = gl.version().clone();
            let es = v.is_embedded;
            if !es && (v.major, v.minor) < (3, 3) || es && v.major < 3 {
                return Err(format!("the graphics card offers OpenGL {}.{}, this program needs 3.3", v.major, v.minor));
            }
            let e = gl.supported_extensions();
            let side = e.contains("GL_KHR_parallel_shader_compile") || e.contains("GL_ARB_parallel_shader_compile");
            let corners = compile(&gl, glow::VERTEX_SHADER, &shader::corners(es))?;
            gl.compile_shader(corners);
            let screen = link(&gl, corners, &shader::screen(es))?;
            let nothing = volume(&gl, [1, 1, 1], &[half(1.0); 3])?;
            let card = gl.get_parameter_string(glow::RENDERER);
            let card = card.split("/PCIe").next().unwrap_or(&card).split(" (0x").next().unwrap_or(&card).trim().to_string();
            Ok(Self {
                empty: gl.create_vertex_array()?,
                es,
                side,
                corners,
                screen,
                programs: HashMap::new(),
                volumes: HashMap::new(),
                nothing,
                card,
                quality: Quality::Auto,
                share: 1.0,
                used: 1.0,
                patient: false,
                took: 0.0,
                budget: Instant::now(),
                fault: None,
                gl,
            })
        }
    }

    /// Once before the first picture of a frame.
    pub fn begin(&mut self) {
        self.budget = Instant::now();
        let old: Vec<u64> = self.volumes.iter().filter(|v| v.1.1.elapsed() > Duration::from_secs(20)).map(|v| *v.0).collect();
        for id in old {
            if let Some((t, _)) = self.volumes.remove(&id) {
                // SAFETY: made in `load`, and nobody else knows it.
                unsafe { self.gl.delete_texture(t) };
            }
        }
    }

    fn load(&mut self, v: &Option<Arc<Volume>>) -> Result<glow::Texture, String> {
        let Some(v) = v else { return Ok(self.nothing) };
        if let Some(t) = self.volumes.get_mut(&v.id) {
            t.1 = Instant::now();
            return Ok(t.0);
        }
        // SAFETY: `volume` checks the length of the data.
        let t = unsafe { volume(&self.gl, v.n, &v.data)? };
        self.volumes.insert(v.id, (t, Instant::now()));
        Ok(t)
    }

    /// Begins to build a shader without waiting for it.
    pub fn prepare(&mut self, v: Variant) -> Result<bool, String> {
        if !self.programs.contains_key(&v) {
            // SAFETY: as in `new`.
            let p = unsafe { link(&self.gl, self.corners, &shader::rays(v, self.es))? };
            self.programs.insert(v, p);
            if !self.side && !self.patient {
                // Shows the word about the shader before the driver blocks everything.
                return Ok(false);
            }
        }
        let p = self.programs.get_mut(&v).ok_or("no shader")?;
        finish(&self.gl, p, !self.side || self.patient)
    }

    fn target(&self, size: [i32; 2], light: bool) -> Result<Target, String> {
        // SAFETY: as in `new`. The binding of the window is put back by the caller.
        unsafe {
            let gl = &self.gl;
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            shape(gl, size, light);
            for (k, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            let buffer = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(buffer));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err("the graphics card cannot draw into pictures with fine light".into());
            }
            Ok(Target { texture, buffer, size })
        }
    }

    fn sized(&self, t: &mut Option<Target>, size: [i32; 2], light: bool) -> Result<bool, String> {
        match t {
            Some(t) if t.size == size => Ok(false),
            Some(t) => {
                // SAFETY: the texture is ours. It keeps its name, so the window goes on showing it.
                unsafe {
                    self.gl.bind_texture(glow::TEXTURE_2D, Some(t.texture));
                    shape(&self.gl, size, light);
                }
                t.size = size;
                Ok(true)
            }
            None => {
                *t = Some(self.target(size, light)?);
                Ok(true)
            }
        }
    }

    /// Goes on with a picture. `size` in points of the screen. True if there is more to come.
    pub fn draw(&mut self, pic: &mut Picture, scene: &Scene, eye: &Eye, size: [u32; 2], host: &mut dyn Register) -> bool {
        // SAFETY: as in `new`.
        let window = unsafe { self.gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) };
        let more = self.go_on(pic, scene, eye, size, host);
        // SAFETY: gives the window its own state back. The window sets everything else itself.
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, window);
            self.gl.bind_vertex_array(None);
            self.gl.use_program(None);
            self.gl.active_texture(glow::TEXTURE0);
        }
        more.unwrap_or_else(|e| {
            self.fault = Some(e);
            false
        })
    }

    fn go_on(&mut self, pic: &mut Picture, scene: &Scene, eye: &Eye, size: [u32; 2], host: &mut dyn Register) -> Result<bool, String> {
        let size = size.map(|s| s.clamp(8, 8192) as i32);
        let key = key(scene, eye, size);
        let quick = Variant { form: scene.form, cell: scene.cell, lay: scene.lay, moved: scene.moved != 0.0, quick: true };
        let slow = Variant { quick: false, ..quick };
        if key != pic.key {
            pic.key = key;
            pic.done = 0;
            pic.strip = 0;
            pic.since = Instant::now();
            if !self.patient {
                pic.waiting = !self.prepare(quick)?;
                self.prepare(slow)?;
                if pic.waiting {
                    pic.key = 0;
                    return Ok(true);
                }
                let share = match self.quality {
                    Quality::Auto => self.share,
                    Quality::Low => self.share.min(0.5),
                    Quality::High => 1.0,
                };
                let small = size.map(|s| ((s as f64 * share).round() as i32).max(8));
                self.sized(&mut pic.quick, small, true)?;
                let clock = Instant::now();
                self.rays(pic.quick.as_ref(), quick, scene, eye, 1, [0.0; 2], None)?;
                // SAFETY: as in `new`. Waits, so that the time is the one of the card.
                unsafe { self.gl.finish() };
                self.took = clock.elapsed().as_secs_f64() * 1e3;
                self.used = share;
                self.pace(share);
                self.develop(pic, true, size, host)?;
                return Ok(true);
            }
        }
        if pic.done >= pic.most {
            return Ok(false);
        }
        if !self.patient && pic.since.elapsed() < Duration::from_millis(110) {
            return Ok(true);
        }
        if !self.prepare(slow)? && !self.patient {
            return Ok(true);
        }
        let low = self.quality == Quality::Low || self.quality == Quality::Auto && self.share < 0.4;
        let whole = if low { size.map(|s| (s * 2 / 3).max(8)) } else { size };
        let fresh = self.sized(&mut pic.sum, whole, true)?;
        if fresh || pic.done == 0 && pic.strip == 0 {
            (pic.done, pic.strip) = (0, 0);
            // SAFETY: as in `new`.
            unsafe {
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, pic.sum.as_ref().map(|t| t.buffer));
                self.gl.disable(glow::SCISSOR_TEST);
                self.gl.clear_color(0.0, 0.0, 0.0, 0.0);
                self.gl.clear(glow::COLOR_BUFFER_BIT);
            }
        }
        let before = pic.done;
        loop {
            let k = pic.done + 1;
            let jitter = [(k as f64 * 0.754_877_7).fract() - 0.5, (k as f64 * 0.569_840_3).fract() - 0.5];
            self.rays(pic.sum.as_ref(), slow, scene, eye, k as i32, jitter, Some(pic.strip))?;
            pic.strip += STRIP;
            if pic.strip >= whole[1] {
                pic.strip = 0;
                pic.done += 1;
            }
            // SAFETY: as in `new`.
            unsafe { self.gl.finish() };
            if pic.done >= pic.most || !self.patient && self.budget.elapsed().as_secs_f64() * 1e3 > REST {
                break;
            }
        }
        // The first ones are still full of grain, and the quick picture looks better.
        if pic.done > before && pic.done >= 18.min(pic.most) {
            self.develop(pic, false, size, host)?;
        }
        Ok(pic.done < pic.most)
    }

    /// A card that is too slow gets a smaller picture while something moves.
    fn pace(&mut self, share: f64) {
        if self.quality == Quality::High {
            return;
        }
        // Time goes with the number of points. Aim at 11 ms, and move there step by step.
        let want = (share * (11.0 / self.took.max(0.5)).sqrt()).clamp(0.25, 1.0);
        if self.took > 14.0 || self.took < 7.0 {
            self.share = 0.6 * share + 0.4 * want;
        }
        if self.share > 0.97 {
            self.share = 1.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rays(&mut self, target: Option<&Target>, v: Variant, s: &Scene, eye: &Eye, frame: i32, jitter: [f64; 2], strip: Option<i32>) -> Result<(), String> {
        let target = target.ok_or("no picture to draw into")?;
        let textures =
            [self.load(&s.space)?, self.load(&s.walls)?, self.load(&s.stress)?, self.load(&s.movement)?, self.load(&s.chosen)?, self.load(&s.hover)?];
        let p = self.programs.get_mut(&v).ok_or("no shader")?;
        if !finish(&self.gl, p, true)? {
            return Err("the shader is not ready".into());
        }
        let gl = &self.gl;
        let north = cross(s.axis, s.east);
        let far = [1e9; 3];
        let place = |v: &Option<Arc<Volume>>| v.as_ref().map_or((far, [1.0; 3]), |v| (v.lo, v.size));
        let ramp = if s.mode == Mode::Stress { crate::theme::STRESS } else { crate::theme::WALLS };
        // SAFETY: as in `new`. Uniforms that the compiler threw away have no place and are skipped.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.buffer));
            gl.viewport(0, 0, target.size[0], target.size[1]);
            gl.use_program(Some(p.id));
            gl.bind_vertex_array(Some(self.empty));
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            match strip {
                Some(y) => {
                    gl.enable(glow::SCISSOR_TEST);
                    gl.scissor(0, y, target.size[0], STRIP);
                    gl.enable(glow::BLEND);
                    gl.blend_equation(glow::FUNC_ADD);
                    gl.blend_func(glow::ONE, glow::ONE);
                }
                None => {
                    gl.disable(glow::SCISSOR_TEST);
                    gl.disable(glow::BLEND);
                }
            }
            let id = p.id;
            let places = &mut p.places;
            let mut at = |name: &'static str| *places.entry(name).or_insert_with(|| gl.get_uniform_location(id, name));
            let mut three = |name: &'static str, v: V| {
                let l = at(name);
                gl.uniform_3_f32(l.as_ref(), v[0] as f32, v[1] as f32, v[2] as f32);
            };
            for (name, v) in [
                ("uEye", eye.at),
                ("uX", eye.x),
                ("uY", eye.y),
                ("uZ", eye.z),
                ("uBlo", s.lo),
                ("uBhi", s.hi),
                ("uResin", crate::theme::light(crate::theme::RESIN).map(f64::from)),
                ("uCap", crate::theme::light(crate::theme::CAP).map(f64::from)),
                ("uBack", s.back.map(f64::from)),
                ("uPlate", crate::theme::light(crate::theme::PLATE).map(f64::from)),
                ("uMiddle", s.middle),
                ("uAxis", s.axis),
                ("uEast", s.east),
                ("uNorth", north),
                ("uUp", s.up),
            ] {
                three(name, v);
            }
            for (names, v) in [
                (["uPlo", "uPsize"], &s.space),
                (["uWlo", "uWsize"], &s.walls),
                (["uSlo", "uSsize"], &s.stress),
                (["uUlo", "uUsize"], &s.movement),
                (["uAlo", "uAsize"], &s.chosen),
                (["uHlo", "uHsize"], &s.hover),
            ] {
                let (lo, size) = place(v);
                three(names[0], lo);
                three(names[1], size);
            }
            let colours: Vec<f32> = ramp.iter().flat_map(|c| crate::theme::light(*c)).collect();
            let l = at("uRamp");
            gl.uniform_3_f32_slice(l.as_ref(), &colours);
            let l = at("uRes");
            gl.uniform_2_f32(l.as_ref(), target.size[0] as f32, target.size[1] as f32);
            let l = at("uJitter");
            gl.uniform_2_f32(l.as_ref(), jitter[0] as f32, jitter[1] as f32);
            for (name, v) in [("uCut", s.cut), ("uScale", [s.scale[0], s.scale[1], 0.0, 0.0]), ("uC", s.stiffness)] {
                let l = at(name);
                gl.uniform_4_f32(l.as_ref(), v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32);
            }
            let wide = len(sub(s.hi, s.lo));
            for (name, v) in [
                ("uTan", eye.tan),
                ("uL", s.size),
                ("uSkin", s.skin),
                ("uOpen", f64::from(s.open)),
                ("uCount", s.count),
                ("uStart", s.start),
                ("uWall", s.wall),
                ("uMove", s.moved),
                ("uStep", s.step),
                ("uGround", f64::from(s.floor.is_some())),
                ("uFloor", s.floor.unwrap_or(0.0)),
                ("uLimit", s.limit),
                ("uFade", 1.7 * wide),
                ("uLines", if wide < 400.0 { 10.0 } else { 100.0 }),
                ("uLayer", s.layer),
                ("uFine", s.fine),
                ("uBody", s.block),
                ("uBlock", s.block),
            ] {
                let l = at(name);
                gl.uniform_1_f32(l.as_ref(), v as f32);
            }
            let mode = match s.mode {
                Mode::Resin => 0,
                Mode::Stress => 1,
                Mode::Walls => 2,
                Mode::Body => 3,
            };
            for (name, v) in [("uFrame", frame), ("uMode", mode), ("uP", 0), ("uW", 1), ("uS", 2), ("uU", 3), ("uA", 4), ("uH", 5)] {
                let l = at(name);
                gl.uniform_1_i32(l.as_ref(), v);
            }
            for (i, t) in textures.iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_3D, Some(*t));
            }
            gl.active_texture(glow::TEXTURE0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
        }
        Ok(())
    }

    /// Turns the light of a picture into the image that the window shows.
    fn develop(&mut self, pic: &mut Picture, quick: bool, size: [i32; 2], host: &mut dyn Register) -> Result<(), String> {
        self.sized(&mut pic.out, size, false)?;
        finish(&self.gl, &mut self.screen, true)?;
        let (Some(out), Some(from)) = (&pic.out, if quick { &pic.quick } else { &pic.sum }) else { return Ok(()) };
        let gl = &self.gl;
        // SAFETY: as in `new`.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(out.buffer));
            gl.viewport(0, 0, size[0], size[1]);
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.use_program(Some(self.screen.id));
            gl.bind_vertex_array(Some(self.empty));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(from.texture));
            gl.uniform_1_i32(gl.get_uniform_location(self.screen.id, "uT").as_ref(), 0);
            gl.uniform_2_f32(gl.get_uniform_location(self.screen.id, "uSize").as_ref(), size[0] as f32, size[1] as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
        if pic.id.is_none() {
            pic.id = Some(host.register(out.texture));
        }
        Ok(())
    }
}

/// Changes as soon as anything in the picture does.
fn key(s: &Scene, eye: &Eye, size: [i32; 2]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (s.form, s.cell, s.lay, s.open, s.mode as u8, s.floor.is_some(), size).hash(&mut h);
    let mut add = |v: &[f64]| v.iter().for_each(|v| v.to_bits().hash(&mut h));
    for v in [s.middle, s.axis, s.east, s.lo, s.hi, s.up, eye.at, eye.x, eye.y, eye.z] {
        add(&v);
    }
    add(&s.cut);
    add(&s.scale);
    add(&s.stiffness);
    add(&[s.count, s.start, s.size, s.skin, s.wall, s.limit, s.moved, s.step, s.floor.unwrap_or(0.0), s.layer, s.fine, s.block, eye.tan]);
    for v in [&s.space, &s.walls, &s.stress, &s.movement, &s.chosen, &s.hover] {
        v.as_ref().map_or(0, |v| v.id).hash(&mut h);
    }
    h.finish().max(1)
}

/// # Safety
/// The context of `gl` has to be current.
unsafe fn compile(gl: &glow::Context, kind: u32, text: &str) -> Result<glow::Shader, String> {
    // SAFETY: see above.
    unsafe {
        let s = gl.create_shader(kind)?;
        gl.shader_source(s, text);
        gl.compile_shader(s);
        Ok(s)
    }
}

/// Begins to build a program. `finish` tells whether it worked.
///
/// # Safety
/// The context of `gl` has to be current.
unsafe fn link(gl: &glow::Context, corners: glow::Shader, text: &str) -> Result<Program, String> {
    // SAFETY: see above.
    unsafe {
        let p = gl.create_program()?;
        let s = compile(gl, glow::FRAGMENT_SHADER, text)?;
        gl.attach_shader(p, corners);
        gl.attach_shader(p, s);
        gl.link_program(p);
        // Stays alive until the program goes.
        gl.delete_shader(s);
        Ok(Program { id: p, shader: s, ready: false, places: HashMap::new() })
    }
}

/// Whether a program can be used. Without `wait` the answer comes at once, and can be "not yet".
fn finish(gl: &glow::Context, p: &mut Program, wait: bool) -> Result<bool, String> {
    if p.ready {
        return Ok(true);
    }
    // SAFETY: the program was made by `link` on the same context.
    unsafe {
        if !wait && !gl.get_program_completion_status(p.id) {
            return Ok(false);
        }
        if !gl.get_program_link_status(p.id) {
            let log = gl.get_program_info_log(p.id) + &gl.get_shader_info_log(p.shader);
            return Err(format!("the graphics card refuses the shader: {}", log.chars().take(600).collect::<String>()));
        }
    }
    p.ready = true;
    Ok(true)
}

/// # Safety
/// The context has to be current and the texture bound.
unsafe fn shape(gl: &glow::Context, size: [i32; 2], light: bool) {
    let (inner, kind) = if light { (glow::RGBA16F, glow::HALF_FLOAT) } else { (glow::RGBA8, glow::UNSIGNED_BYTE) };
    // SAFETY: no data is given, only a size.
    unsafe { gl.tex_image_2d(glow::TEXTURE_2D, 0, inner as i32, size[0], size[1], 0, glow::RGBA, kind, glow::PixelUnpackData::Slice(None)) };
}

/// # Safety
/// The context has to be current.
unsafe fn volume(gl: &glow::Context, n: [usize; 3], data: &[u16]) -> Result<glow::Texture, String> {
    let places = n[0] * n[1] * n[2];
    let (inner, outer) = match data.len() {
        l if l == places => (glow::R16F, glow::RED),
        l if l == 3 * places => (glow::RGB16F, glow::RGB),
        _ => return Err("a grid has the wrong number of values".into()),
    };
    let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_ne_bytes()).collect();
    // SAFETY: the length of the data was checked above.
    unsafe {
        let t = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_3D, Some(t));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_image_3d(
            glow::TEXTURE_3D,
            0,
            inner as i32,
            n[0] as i32,
            n[1] as i32,
            n[2] as i32,
            0,
            outer,
            glow::HALF_FLOAT,
            glow::PixelUnpackData::Slice(Some(&bytes)),
        );
        for (k, v) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_R, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_3D, k, v as i32);
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixteen_bits_hold_a_number() {
        for (v, b) in [
            (0.0, 0),
            (1.0, 0x3c00),
            (-2.0, 0xc000),
            (0.5, 0x3800),
            (65_504.0, 0x7bff),
            (1e9, 0x7bff),
            (0.333_333_34, 0x3555),
            (5.960_464_5e-8, 1),
            (-1000.0, 0xe3d0),
        ] {
            assert_eq!(half(v), b, "{v} {:x} {b:x}", half(v));
        }
        // Back again, for many numbers.
        for i in 1..20_000 {
            let v = i as f32 * 0.0371;
            let b = half(v) as u32;
            let back = f32::from_bits(((b >> 10) + 112) << 23 | (b & 0x3ff) << 13);
            assert!((back / v - 1.0).abs() < 4.9e-4, "{v} {back}");
        }
    }
}
