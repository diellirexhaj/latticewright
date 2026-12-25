//! The way from a part to a file, by the same lines that the window and the command line send.

use latticewright_engine::{
    files::{Unit, read},
    session::{COMMANDS, Session, State},
};

fn say(s: &mut Session, line: &str) -> String {
    s.line(line, &mut |_| true).unwrap_or_else(|e| panic!("{line}: {e}"))
}

fn refused(s: &mut Session, line: &str) -> String {
    match s.line(line, &mut |_| true) {
        Ok(t) => panic!("{line} should have been refused, it said {t}"),
        Err(e) => e,
    }
}

fn now(s: &Session) -> (usize, usize, f64, State) {
    let state = s.state();
    (state.runs.len(), state.current.unwrap_or(0), state.grams, state)
}

/// A small block with a hole, held at one end and pulled at the other.
fn block() -> Session {
    let mut s = Session::new().unwrap();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/step/box_with_hole.step");
    say(&mut s, &format!("open \"{file}\"; lattice gyroid cell 5; skin 0.6; wall 0.6; fix face 1; load face 2 100 0 -50"));
    s
}

#[test]
fn the_whole_way_from_a_part_to_a_file() {
    let mut s = block();
    refused(&mut s, "prove voxel 0.0001");
    say(&mut s, "solve averaged; prove voxel 0.3");
    let (runs, _, grams, state) = now(&s);
    let run = state.run().unwrap().clone();
    assert!(runs == 1 && run.real.len() == 2, "{runs} {}", run.real.len());

    // The lattice moves more than the solid part and less than the skin alone.
    say(&mut s, "inside solid; solve averaged; inside empty; solve averaged");
    let (.., state) = now(&s);
    let moves = |n: usize| state.number(n).unwrap().rough.as_ref().unwrap().movement[0];
    assert!(moves(2) < moves(1) && moves(1) < moves(3), "{} {} {}", moves(2), moves(1), moves(3));

    // What was calculated once comes back with its settings, also after saving.
    say(&mut s, "run 1");
    let dir = std::env::temp_dir().join(format!("latticewright-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let at = |n: &str| dir.join(n).to_string_lossy().into_owned();
    say(&mut s, &format!("save \"{}\"", at("block.lwp")));
    let mut t = Session::new().unwrap();
    say(&mut t, &format!("open \"{}\"", at("block.lwp")));
    let (runs, current, again, state) = now(&t);
    assert_eq!((runs, current), (3, 1));
    assert!((again / grams - 1.0).abs() < 1e-6 && state.run().unwrap().real.len() == 2);

    // Both files hold the weight that was calculated, and the report names it.
    for name in ["block.stl", "block.3mf"] {
        say(&mut t, &format!("export \"{}\"", at(name)));
        let mesh = read(&dir.join(name), Unit::File).unwrap();
        let mut mesh = mesh;
        mesh.repair();
        assert!(mesh.faults().none(), "{name}");
        let weight = mesh.volume() / 1000.0 * state.plan.material.density;
        assert!((weight / grams - 1.0).abs() < 0.012, "{name} {weight} {grams}");
    }
    say(&mut t, &format!("report \"{}\"", at("block.html")));
    let page = std::fs::read_to_string(dir.join("block.html")).unwrap();
    assert!(page.contains(&format!("{grams:.1}")) && !page.contains("NaN"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two bars that run through each other, as many programs write them: one file, two closed bodies.
#[test]
fn crossing_bodies_become_one() {
    let ends = |lo: [f32; 3], hi: [f32; 3]| {
        let at = move |i: usize| [0, 1, 2].map(|a| if i >> a & 1 == 1 { hi[a] } else { lo[a] });
        [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]]
            .into_iter()
            .flat_map(move |q| [[at(q[0]), at(q[1]), at(q[2])], [at(q[0]), at(q[2]), at(q[3])]])
    };
    let all: Vec<_> = ends([-40.0, -8.0, 0.0], [40.0, 8.0, 14.0]).chain(ends([-8.0, -30.0, 2.0], [8.0, 30.0, 20.0])).collect();
    let mut bytes = vec![0u8; 80];
    bytes.extend((all.len() as u32).to_le_bytes());
    for t in &all {
        bytes.extend([0u8; 12]);
        bytes.extend(t.iter().flatten().flat_map(|v| v.to_le_bytes()));
        bytes.extend([0u8; 2]);
    }
    let dir = std::env::temp_dir().join(format!("latticewright-cross-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
    std::fs::write(file("cross.stl"), bytes).unwrap();
    // The place where they cross counts once.
    let true_volume = 80.0 * 16.0 * 14.0 + 16.0 * 60.0 * 18.0 - 16.0 * 16.0 * 12.0;

    let mut s = Session::new().unwrap();
    let said = say(&mut s, &format!("open \"{}\"", file("cross.stl")));
    assert!(said.contains("treated as one"), "{said}");
    say(&mut s, "fix face 1; load face 2 0 0 -50; lattice gyroid cell 6; wall 0.6; solve averaged");
    let inside = s.state().run().unwrap().lattice.as_ref().unwrap().volume();
    say(&mut s, &format!("export \"{}\"", file("lattice.stl")));
    say(&mut s, &format!("inside solid; export \"{}\"", file("solid.stl")));
    // One surface that does not cut through itself, or the export would have refused it.
    for (name, volume) in [("lattice.stl", inside), ("solid.stl", true_volume)] {
        let mut m = read(std::path::Path::new(&file(name)), Unit::File).unwrap();
        m.join();
        assert!(m.faults().none(), "{name}: {}", m.faults().text());
        assert!((m.volume() / volume - 1.0).abs() < 0.01, "{name}: {} against {volume}", m.volume());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn results_come_back_with_their_settings() {
    let mut s = block();
    say(&mut s, "solve averaged; check");
    assert!(now(&s).3.walls.is_some());
    // Nothing about the walls changes when the same thing is solved again.
    say(&mut s, "solve averaged");
    let (runs, current, _, state) = now(&s);
    assert!((runs, current) == (1, 1) && state.walls.is_some() && !state.changed);
    say(&mut s, "wall 0.9");
    let (.., state) = now(&s);
    assert!(state.changed && state.walls.is_none());
    say(&mut s, "wall 0.6");
    let (runs, current, _, state) = now(&s);
    assert!((runs, current) == (1, 1) && !state.changed);
    // Another nozzle only changes the check of the print.
    say(&mut s, "check; check nozzle 0.8");
    let (.., state) = now(&s);
    assert!(!state.changed && state.walls.is_some_and(|w| w.places.iter().any(|p| p.wall < 0.9)));
}

#[test]
fn a_wanted_weight_is_met_and_moves_less_than_even_walls() {
    let mut s = block();
    let even = now(&s).2;
    say(&mut s, &format!("autograde weight {even:.3} walls 0.4 1.6"));
    say(&mut s, &format!("weight {even:.3}; solve averaged"));
    let (.., state) = now(&s);
    let [graded, plain] = [1, 2].map(|n| state.number(n).unwrap().clone());
    assert!((graded.grams / plain.grams - 1.0).abs() < 2e-3, "{} {}", graded.grams, plain.grams);
    assert!(latticewright_engine::study::is_twin(&plain, &graded) && plain.plan.same_loads(&graded.plan));
    assert!(graded.rough.as_ref().unwrap().movement[0] < plain.rough.as_ref().unwrap().movement[0]);
}

#[test]
fn mistakes_are_answered_and_change_nothing() {
    let mut s = block();
    let before = s.state().plan;
    for (line, part) in [
        ("nonsense", "not a command"),
        ("load face 99 1 0 0", "no face 99"),
        ("wall -1", "wall"),
        ("lattice something", "something"),
        ("autograde weight 1", "skin"),
        ("autograde weight 3.5 walls 0.3 0.5", "Allow"),
        ("open nothing.stl", "nothing.stl"),
        ("compare 5 6", "5"),
    ] {
        let e = refused(&mut s, line);
        assert!(e.contains(part), "{line}: {e}");
    }
    let mut free = Session::new().unwrap();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/step/box_with_hole.step");
    say(&mut free, &format!("open \"{file}\"; load face 2 1 0 0"));
    refused(&mut free, "solve averaged");
    assert!(before.same(&s.state().plan));
}

#[test]
fn a_calculation_stops_when_it_is_told_to() {
    let mut s = block();
    let mut left = 3;
    let e = s.line("autograde weight 3 walls 0.3 2", &mut |_| {
        left -= 1;
        left > 0
    });
    assert!(e.is_err_and(|e| e.contains("stopped")));
    assert!(s.state().runs.is_empty());
}

#[test]
fn every_command_is_explained() {
    let mut s = Session::new().unwrap();
    for c in COMMANDS {
        assert!(say(&mut s, &format!("help {}", c.0)).contains(c.0));
    }
}
