//! Draws the window into picture files, without a person in front of it. A script moves the mouse,
//! presses keys and types, on the same way into the program that a person has.
//!
//!     latticewright --shot model out.png 1440x810
//!     latticewright --script steps.txt
//!
//! Lines of a script:
//!
//!     size 1440x810          size of the window
//!     do open wheel; prove   commands
//!     wait                   until everything is calculated and drawn
//!     frames 60              a second, for what moves on its own
//!     press Prove            click on what has this name for a screen reader
//!     click 700 300          also: move, double, right, shift
//!     drag 700 300 760 320   also: slide, with the right button
//!     wheel 700 300 -3
//!     key F5                 also: ctrl K
//!     type gyroid
//!     drop part.stl          a file, dropped on the window
//!     expect run 9           fails when no text on the screen contains it
//!     shot out.png

use eframe::egui::{self, Context, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, TextureId, Vec2, pos2, vec2};
use eframe::egui_glow::Painter;
use eframe::glow::{self, HasContext};
use glutin::config::ConfigTemplateBuilder;
use glutin::context::{ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext};
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{Surface, WindowSurface};
use glutin_winit::{DisplayBuilder, GlWindow};
use latticewright_engine::cells::CELLS;
use latticewright_ui::desk::Desk;
use latticewright_ui::gpu::{Eye, Gpu, Picture, Quality, Register, Scene};
use latticewright_ui::theme;
use latticewright_ui::views::cells::{block_scene, strip_eye};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::raw_window_handle::HasWindowHandle as _;

type Try<T> = Result<T, String>;

fn told(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// A graphics card without anything on the screen. The hidden window has to stay for it.
struct Card {
    gl: Arc<glow::Context>,
    _context: PossiblyCurrentContext,
    _surface: Surface<WindowSurface>,
    _window: winit::window::Window,
    _events: winit::event_loop::EventLoop<()>,
}

impl Card {
    fn new() -> Try<Self> {
        let events = winit::event_loop::EventLoop::new().map_err(told)?;
        let look =
            winit::window::Window::default_attributes().with_visible(false).with_title("Latticewright").with_inner_size(winit::dpi::PhysicalSize::new(64, 64));
        let (window, config) = DisplayBuilder::new()
            .with_window_attributes(Some(look))
            .build(&events, ConfigTemplateBuilder::new(), |mut all| all.next().expect("a way to draw"))
            .map_err(told)?;
        let window = window.ok_or("no window")?;
        let handle = window.window_handle().map_err(told)?.as_raw();
        let display = config.display();
        let surface = window.build_surface_attributes(Default::default()).map_err(told)?;
        // SAFETY: the window lives as long as the context and the surface, see the fields.
        unsafe {
            let ways = [None, Some(ContextApi::Gles(None))].map(|api| {
                let b = ContextAttributesBuilder::new();
                api.map_or(b.clone(), |a| b.with_context_api(a)).build(Some(handle))
            });
            let context = ways.iter().find_map(|w| display.create_context(&config, w).ok()).ok_or("the graphics card gives no context")?;
            let surface = display.create_window_surface(&config, &surface).map_err(told)?;
            let context = context.make_current(&surface).map_err(told)?;
            let gl = glow::Context::from_loader_function_cstr(|name| display.get_proc_address(name));
            Ok(Self { gl: Arc::new(gl), _context: context, _surface: surface, _window: window, _events: events })
        }
    }
}

/// A picture on the card that takes the place of the window.
struct Canvas {
    buffer: glow::Framebuffer,
    texture: glow::Texture,
    size: [u32; 2],
}

impl Canvas {
    fn new(gl: &glow::Context, size: [u32; 2]) -> Try<Self> {
        // SAFETY: the context is current as long as the program runs.
        unsafe {
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                size[0] as i32,
                size[1] as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            for k in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, glow::NEAREST as i32);
            }
            let buffer = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(buffer));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
            Ok(Self { buffer, texture, size })
        }
    }

    fn clear(&self, gl: &glow::Context) {
        // SAFETY: as above.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.buffer));
            gl.disable(glow::SCISSOR_TEST);
            gl.viewport(0, 0, self.size[0] as i32, self.size[1] as i32);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
    }

    fn drop(self, gl: &glow::Context) {
        // SAFETY: both were made in `new`.
        unsafe {
            gl.delete_framebuffer(self.buffer);
            gl.delete_texture(self.texture);
        }
    }

    /// Red, green and blue, from the top.
    fn read(&self, gl: &glow::Context) -> Vec<u8> {
        let (w, h) = (self.size[0] as usize, self.size[1] as usize);
        let mut data = vec![0; 4 * w * h];
        // SAFETY: the vector has room for all points.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.buffer));
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut data)));
        }
        data.chunks_exact(4 * w).rev().flat_map(|row| row.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]])).collect()
    }
}

fn store(path: &str, size: [u32; 2], rgb: &[u8]) -> Try<()> {
    let file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(file), size[0], size[1]);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::High);
    e.write_header().and_then(|mut w| w.write_image_data(rgb)).map_err(told)
}

struct Host<'a>(&'a mut Painter);

impl Register for Host<'_> {
    fn register(&mut self, t: glow::Texture) -> TextureId {
        self.0.register_native_texture(t)
    }
}

/// Something on the screen with a name.
struct Named {
    name: String,
    rect: Rect,
    acts: bool,
}

struct Play {
    ctx: Context,
    desk: Desk,
    painter: Painter,
    canvas: Canvas,
    card: Card,
    events: Vec<Event>,
    dropped: Vec<egui::DroppedFileHandle>,
    time: f64,
    held: Modifiers,
    names: Vec<Named>,
    /// Everything that is written on the screen now.
    words: Vec<String>,
    slowest: f64,
}

/// Collects the texts of a drawing that lie within the part that is shown.
fn words_of(shape: &egui::Shape, clip: Rect, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Vec(all) => all.iter().for_each(|s| words_of(s, clip, out)),
        egui::Shape::Text(t) if clip.intersects(t.visual_bounding_rect()) => out.push(t.galley.text().to_string()),
        _ => {}
    }
}

impl Play {
    fn new(size: [u32; 2]) -> Try<Self> {
        let card = Card::new()?;
        let painter = Painter::new(card.gl.clone(), "", None, true).map_err(told)?;
        let ctx = Context::default();
        ctx.enable_accesskit();
        theme::install(&ctx);
        let mut desk = Desk::new(&ctx, Some(card.gl.clone()));
        desk.dialogs = false;
        if let Ok(g) = &mut desk.gpu {
            g.quality = Quality::High;
        }
        let canvas = Canvas::new(&card.gl, size)?;
        Ok(Self {
            ctx,
            desk,
            painter,
            canvas,
            card,
            events: Vec::new(),
            dropped: Vec::new(),
            time: 0.0,
            held: Modifiers::NONE,
            names: Vec::new(),
            words: Vec::new(),
            slowest: 0.0,
        })
    }

    fn frame(&mut self) {
        self.time += 1.0 / 60.0;
        let size = vec2(self.canvas.size[0] as f32, self.canvas.size[1] as f32);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(self.time),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            max_texture_side: Some(self.painter.max_texture_side()),
            events: std::mem::take(&mut self.events),
            dropped_files: std::mem::take(&mut self.dropped),
            ..RawInput::default()
        };
        self.canvas.clear(&self.card.gl);
        let begun = Instant::now();
        let (desk, painter) = (&mut self.desk, &mut self.painter);
        let mut out = self.ctx.run_ui(input, |ui| {
            desk.tick(ui.ctx());
            desk.show(ui, &mut Host(painter));
        });
        self.slowest = self.slowest.max(begun.elapsed().as_secs_f64());
        if let Some(u) = out.platform_output.accesskit_update {
            self.names = u
                .nodes
                .iter()
                .filter_map(|(_, n)| {
                    let b = n.bounds()?;
                    let name = n.label().or(n.value())?.to_string();
                    let rect = Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32));
                    Some(Named { name, rect, acts: n.supports_action(egui::accesskit::Action::Click) })
                })
                .collect();
        }
        self.words.clear();
        out.shapes.iter().for_each(|s| words_of(&s.shape, s.clip_rect, &mut self.words));
        let shapes = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        self.canvas.clear(&self.card.gl);
        self.painter.paint_and_update_textures(self.canvas.size, out.pixels_per_point, &shapes, &mut out.textures_delta);
    }

    fn event(&mut self, e: Event) {
        self.events.push(e);
        self.frame();
    }

    fn hold(&mut self, m: Modifiers) {
        self.held = m;
        self.event(Event::ModifiersChanged(m));
    }

    fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
        self.event(Event::PointerButton { pos, button, pressed, modifiers: self.held });
    }

    fn click(&mut self, p: Pos2, b: PointerButton) {
        self.event(Event::PointerMoved(p));
        self.button(p, b, true);
        self.button(p, b, false);
        self.frame();
    }

    fn drag(&mut self, a: Pos2, b: Pos2, button: PointerButton) {
        self.event(Event::PointerMoved(a));
        self.button(a, button, true);
        for i in 1..=12 {
            self.event(Event::PointerMoved(a + (b - a) * (i as f32 / 12.0)));
        }
        self.button(b, button, false);
        self.frame();
    }

    fn wait(&mut self) -> Try<()> {
        let begun = Instant::now();
        loop {
            self.frame();
            if self.desk.resting() {
                break;
            }
            if begun.elapsed() > Duration::from_secs(1200) {
                return Err("it did not get ready in 20 minutes".into());
            }
            if self.desk.worker.busy().is_some() {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        // Words that a picture brought with it, and the place of the mouse
        self.frame();
        self.frame();
        Ok(())
    }

    fn step(&mut self, line: &str) -> Try<()> {
        let (name, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let n: Vec<f32> = rest.split_whitespace().map_while(|w| w.parse().ok()).collect();
        let at = |i: usize| match n.get(2 * i..2 * i + 2) {
            Some(p) => Ok(pos2(p[0], p[1])),
            None => Err(format!("{name} needs a place: {name} 700 300")),
        };
        match name {
            "size" => {
                let size = size(rest)?;
                std::mem::replace(&mut self.canvas, Canvas::new(&self.card.gl, size)?).drop(&self.card.gl);
                self.frame();
            }
            "do" => {
                self.desk.run(rest);
                self.frame();
            }
            "wait" => self.wait()?,
            "frames" => (0..n.first().map_or(1, |n| *n as usize)).for_each(|_| self.frame()),
            "press" => {
                let same = |x: &&Named| x.acts && x.name == rest;
                let like = |x: &&Named| x.acts && x.name.starts_with(rest);
                let r = self.names.iter().find(same).or(self.names.iter().find(like)).map(|x| x.rect).ok_or_else(|| {
                    let all: Vec<&str> = self.names.iter().filter(|n| n.acts).map(|n| n.name.as_str()).collect();
                    format!("nothing to press is called {rest:?}. There are: {}", all.join(" | "))
                })?;
                self.click(r.center(), PointerButton::Primary);
            }
            "click" => self.click(at(0)?, PointerButton::Primary),
            "right" => self.click(at(0)?, PointerButton::Secondary),
            "double" => {
                self.click(at(0)?, PointerButton::Primary);
                self.click(at(0)?, PointerButton::Primary);
            }
            "shift" => {
                self.hold(Modifiers::SHIFT);
                self.click(at(0)?, PointerButton::Primary);
                self.hold(Modifiers::NONE);
            }
            "move" => {
                self.event(Event::PointerMoved(at(0)?));
                self.frame();
            }
            "leave" => self.event(Event::PointerGone),
            "drag" => self.drag(at(0)?, at(1)?, PointerButton::Primary),
            "slide" => self.drag(at(0)?, at(1)?, PointerButton::Secondary),
            "wheel" => {
                self.event(Event::PointerMoved(at(0)?));
                let delta = Vec2::new(0.0, n.get(2).copied().unwrap_or(1.0));
                self.event(Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: self.held,
                });
                for _ in 0..20 {
                    self.frame();
                }
            }
            "key" => {
                let (m, k) = rest.strip_prefix("ctrl ").map_or((Modifiers::NONE, rest), |k| (Modifiers::COMMAND | Modifiers::CTRL, k));
                let key = Key::from_name(k).ok_or_else(|| format!("there is no key {k:?}"))?;
                self.hold(m);
                for pressed in [true, false] {
                    self.event(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: m });
                }
                self.hold(Modifiers::NONE);
            }
            "type" => self.event(Event::Text(rest.to_string())),
            "expect" => {
                self.frame();
                if !self.words.iter().any(|w| w.contains(rest)) {
                    return Err(format!("nothing on the screen says {rest:?}. It says: {}", self.words.join(" | ")));
                }
            }
            "drop" => {
                self.dropped.push(Arc::new(Dropped(rest.into())));
                self.frame();
            }
            "names" => self.names.iter().for_each(|n| println!("{:?} {} {}", n.rect, if n.acts { "*" } else { " " }, n.name)),
            "journal" => self.desk.journal.iter().for_each(|e| println!("{:>4} {:?} {}", e.seconds, e.tone, e.text)),
            "speed" => self.speed(rest),
            "shot" => {
                self.patient(true);
                self.wait()?;
                store(rest, self.canvas.size, &self.canvas.read(&self.card.gl))?;
                self.patient(false);
            }
            _ => return Err(format!("a script cannot {name:?}")),
        }
        Ok(())
    }

    fn patient(&mut self, on: bool) {
        if let Ok(g) = &mut self.desk.gpu {
            g.patient = on;
        }
    }

    /// Turns the part and measures how long the pictures take.
    fn speed(&mut self, what: &str) {
        if let Ok(g) = &mut self.desk.gpu {
            g.quality = match what {
                "low" => Quality::Low,
                "high" => Quality::High,
                _ => Quality::Auto,
            };
        }
        let (mut all, mut card) = (Vec::new(), Vec::new());
        for i in 0..130 {
            self.desk.work.cam.turn(4.0, if i % 40 < 20 { 0.8 } else { -0.8 });
            let t = Instant::now();
            self.frame();
            // SAFETY: the context is current. Waits for the card, as the screen would.
            unsafe { self.card.gl.finish() };
            // The first ones build shaders and find their size.
            if i >= 30 {
                all.push(1e3 * t.elapsed().as_secs_f64());
                card.push(self.desk.gpu.as_ref().map_or(0.0, |g| g.took));
            }
        }
        all.sort_by(f64::total_cmp);
        card.sort_by(f64::total_cmp);
        if let Ok(g) = &mut self.desk.gpu {
            println!(
                "{}, {} x {}: whole frame {:.1} ms in the middle, {:.1} ms for 95 %, part alone {:.1} ms, {:.0} % of the points",
                g.card,
                self.canvas.size[0],
                self.canvas.size[1],
                all[50],
                all[95],
                card[50],
                100.0 * g.used
            );
            g.quality = Quality::High;
        }
    }
}

/// A file as it arrives when it is dropped on the window.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn size(text: &str) -> Try<[u32; 2]> {
    let two: Vec<u32> = text.split('x').filter_map(|w| w.trim().parse().ok()).filter(|v| (200..=8000).contains(v)).collect();
    two.try_into().map_err(|_| format!("a size looks like 1440x810, not {text:?}"))
}

pub fn run(args: &[String]) -> Try<()> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match (args[0].as_str(), arg(1), arg(2)) {
        ("--shot", Some(view), Some(out)) => {
            let mut p = Play::new(size(arg(3).unwrap_or("1440x810"))?)?;
            p.wait()?;
            p.step(&format!("do view {view}"))?;
            p.step(&format!("shot {out}"))
        }
        ("--script", Some(file), _) => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            let mut p = Play::new([1440, 810])?;
            p.wait()?;
            let begun = Instant::now();
            for (i, line) in text.lines().enumerate() {
                let line = line.trim();
                if !line.is_empty() && !line.starts_with('#') {
                    println!("{:>6.1} s  {line}", begun.elapsed().as_secs_f64());
                    p.step(line).map_err(|e| format!("line {}, {line}: {e}", i + 1))?;
                }
            }
            println!("{} steps, slowest frame {:.0} ms", text.lines().filter(|l| !l.trim().is_empty()).count(), 1e3 * p.slowest);
            Ok(())
        }
        ("--cells", Some(out), _) => cells(out),
        ("--icon", Some(out), _) => icon(out),
        _ => Err("--shot VIEW out.png [1440x810], --script steps.txt".into()),
    }
}

/// Draws one scene and gives back its points.
fn draw(card: &Card, gpu: &mut Gpu, painter: &mut Painter, scene: &Scene, eye: &Eye, size: [u32; 2]) -> Try<Vec<u8>> {
    let mut pic = Picture::new(256);
    while gpu.draw(&mut pic, scene, eye, size, &mut Host(painter)) {}
    if let Some(e) = gpu.fault.take() {
        return Err(e);
    }
    let texture = pic.id.and_then(|id| painter.texture(id)).ok_or("no picture")?;
    // SAFETY: only reads a picture that was just drawn.
    let canvas = unsafe {
        let buffer = card.gl.create_framebuffer()?;
        card.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(buffer));
        card.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
        Canvas { buffer, texture, size }
    };
    Ok(canvas.read(&card.gl))
}

fn patient_card() -> Try<(Card, Painter, Gpu)> {
    let card = Card::new()?;
    let painter = Painter::new(card.gl.clone(), "", None, true).map_err(told)?;
    let mut gpu = Gpu::new(card.gl.clone())?;
    (gpu.patient, gpu.quality) = (true, Quality::High);
    Ok((card, painter, gpu))
}

/// The twenty cells for the strip on the first page.
fn cells(out: &str) -> Try<()> {
    const N: usize = 176;
    let (card, mut painter, mut gpu) = patient_card()?;
    let mut all = vec![0u8; 3 * 20 * N * N];
    for (i, c) in CELLS.iter().enumerate() {
        let scene = Scene { floor: None, back: theme::light(0x35_35_35), ..block_scene(i, 8.0, 8.0 * c.wall(0.22)) };
        let one = draw(&card, &mut gpu, &mut painter, &scene, &strip_eye(), [N as u32; 2])?;
        for (y, row) in one.as_chunks::<{ 3 * N }>().0.iter().enumerate() {
            let at = 3 * ((i / 5 * N + y) * 5 * N + i % 5 * N);
            all[at..at + 3 * N].copy_from_slice(row);
        }
    }
    store(out, [5 * N as u32, 4 * N as u32], &all)
}

/// One open cell on a dark ground, for the icon.
fn icon(out: &str) -> Try<()> {
    let (card, mut painter, mut gpu) = patient_card()?;
    let scene = Scene { floor: None, back: theme::light(0x24_24_24), ..block_scene(0, 16.0, 16.0 * CELLS[0].wall(0.24)) };
    let one = draw(&card, &mut gpu, &mut painter, &scene, &strip_eye(), [512; 2])?;
    store(out, [512; 2], &one)
}
