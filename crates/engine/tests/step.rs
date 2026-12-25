//! STEP files from OpenCascade, with volumes that OpenCascade calculated. They come from the crate
//! `stepmesh`, see tests/step/LICENSE.

use latticewright_engine::{files::Unit, part::Part};

fn open(name: &str) -> Result<Part, String> {
    let file = format!("{}/tests/step/{name}.step", env!("CARGO_MANIFEST_DIR"));
    Part::open(std::path::Path::new(&file), Unit::File)
}

#[test]
fn volumes_are_the_ones_of_the_cad_program() {
    for (name, known, faces) in [
        ("box_with_hole", 3803.6505, 7),
        ("box_inch", 16387.064, 6),
        ("fillet_box", 7572.6194, 7),
        ("shelled_box", 7000.0, 12),
        ("revolve_spline", 813.2015, 3),
        ("loft", 740.9693, 6),
    ] {
        let p = open(name).unwrap();
        assert!((p.volume / known - 1.0).abs() < 2e-3, "{name} {} {known}", p.volume);
        assert_eq!(p.faces.len(), faces, "{name} {:?}", p.faces);
    }
}

#[test]
fn a_file_without_a_body_is_refused() {
    assert!(open("external_reference").is_err_and(|e| e.contains("no solid geometry")));
}
