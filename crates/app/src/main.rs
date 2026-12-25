//! Latticewright in a window.

// Without this, Windows opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shot;

use eframe::egui::{Context, IconData, TextureId, Ui, ViewportBuilder};
use eframe::glow;
use latticewright_ui::desk::{Desk, quoted};
use latticewright_ui::gpu::Register;
use latticewright_ui::theme;
use std::process::ExitCode;

const HELP: &str = "\
Latticewright makes parts for 3D printing light and calculates whether they still hold

latticewright [part or project]

  --version    print the version
  --help       print this text

Opens .stl, .obj, .3mf and .step parts and .lwp projects.
The program \"lattice\" does the same without a window, for scripts.";

struct App(Desk);

struct Host<'a>(&'a mut eframe::Frame);

impl Register for Host<'_> {
    fn register(&mut self, t: glow::Texture) -> TextureId {
        self.0.register_native_glow_texture(t)
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.0.tick(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.0.show(ui, &mut Host(frame));
    }
}

fn icon() -> IconData {
    let read = || {
        let mut r = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icon.png"))).read_info().ok()?;
        let mut rgba = vec![0; r.output_buffer_size()?];
        let info = r.next_frame(&mut rgba).ok()?;
        Some(IconData { width: info.width, height: info.height, rgba })
    };
    read().unwrap_or_default()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut file = None;
    match args.first().map(String::as_str) {
        None => {}
        Some("--version") => {
            println!("latticewright {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        // For the pictures of this project and its tests. Not a part of what the program promises.
        Some("--shot" | "--script" | "--cells" | "--icon") => {
            return match shot::run(&args) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            };
        }
        Some(other) if other.starts_with("--") => {
            eprintln!("latticewright does not know {other:?}.\n\n{HELP}");
            return ExitCode::from(2);
        }
        Some(f) => file = Some(f.to_string()),
    }
    one_core_for_the_window();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Latticewright")
            .with_app_id("io.github.diellirexhaj.latticewright")
            .with_icon(icon())
            .with_inner_size([1480.0, 920.0])
            .with_min_inner_size([1060.0, 640.0]),
        centered: true,
        ..Default::default()
    };
    let ran = eframe::run_native(
        "Latticewright",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            let mut desk = Desk::new(&cc.egui_ctx, cc.gl.clone());
            if let Some(f) = file {
                desk.run(&format!("open {}", quoted(&f)));
            }
            Ok(Box::new(App(desk)))
        }),
    );
    match ran {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("The window could not be opened: {e}");
            ExitCode::FAILURE
        }
    }
}

/// A long calculation leaves one core free, so that the pictures stay smooth.
fn one_core_for_the_window() {
    if std::env::var_os("RAYON_NUM_THREADS").is_none() {
        let n = std::thread::available_parallelism().map_or(2, |n| n.get());
        let _ = rayon::ThreadPoolBuilder::new().num_threads(n.saturating_sub(1).max(1)).build_global();
    }
}
