//! Calculates the numbers that the program has stored in itself: how much of each cell is filled
//! for each wall, with "stiffness" also how stiff each cell is, and with "known" the answers of the
//! checks (both take minutes).
//!
//!     cargo run --release -p latticewright-engine --example tables

use latticewright_engine::{cells::CELLS, checks, tables};

fn main() -> std::io::Result<()> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    if std::env::args().any(|a| a == "known") {
        let all: Vec<String> = checks::ALL.iter().filter_map(|id| checks::run(id)).map(|c| serde_json::to_string(&c).unwrap_or_default()).collect();
        std::fs::write(format!("{folder}/known.json"), format!("[\n{}\n]\n", all.join(",\n")))?;
        for n in [16, 24, 32, 48, 64, 80, 96] {
            println!("({n}, {:.6}),", checks::sheet_with(n));
        }
        return Ok(());
    }
    let filled: Vec<String> = CELLS.iter().map(|c| format!("{:?}", c.count_filled())).collect();
    std::fs::write(format!("{folder}/filled.json"), format!("[\n{}\n]\n", filled.join(",\n")))?;
    if std::env::args().any(|a| a == "stiffness") {
        // The new shares are only known to the next start of this program.
        if CELLS.iter().any(|c| (c.wall(0.2) - 0.0).abs() < 1e-9) {
            println!("Run this once more, now that the shares are stored");
            return Ok(());
        }
        let all: Vec<String> = tables::make(48, &mut |t| println!("{t}")).iter().map(|t| serde_json::to_string(t).unwrap_or_default()).collect();
        std::fs::write(format!("{folder}/tables.json"), format!("[\n{}\n]\n", all.join(",\n")))?;
    }
    println!("stored");
    Ok(())
}
