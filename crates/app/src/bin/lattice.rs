//! Latticewright without a window. Commands come as arguments or, line by line, from the input:
//!
//!     lattice "open bracket; autograde weight 62; prove; export bracket.3mf"
//!     lattice open part.stl
//!     lattice < steps.txt

use latticewright_engine::session::{Event, Session, commands};
use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// One line at the bottom that tells what is going on. Only for people, not for files.
struct Progress {
    on: bool,
    text: String,
    last: Instant,
    shown: bool,
}

impl Progress {
    fn tell(&mut self, e: Event) -> bool {
        let more = match e {
            Event::Now(t, share) => {
                let new = share.map_or(t.to_string(), |s| format!("{t} {:.0} %", s * 100.0));
                let urgent = !self.text.starts_with(t);
                self.text = new;
                if urgent {
                    self.last = Instant::now() - Duration::from_secs(1);
                }
                String::new()
            }
            Event::Left(step, left) => format!(", step {step}, {left:.1e} left"),
            _ => return true,
        };
        if self.on && self.last.elapsed() > Duration::from_millis(80) {
            self.last = Instant::now();
            self.shown = true;
            let line: String = format!("{}{more}", self.text).chars().take(100).collect();
            eprint!("\r\x1b[2K{line}");
            let _ = std::io::stderr().flush();
        }
        true
    }

    fn clear(&mut self) {
        if std::mem::take(&mut self.shown) {
            eprint!("\r\x1b[2K");
            let _ = std::io::stderr().flush();
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version" || a == "-V") {
        println!("lattice {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let mut session = match Session::new() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let mut progress = Progress { on: std::io::stderr().is_terminal(), text: String::new(), last: Instant::now(), shown: false };
    // Prints every answer as soon as it is there. False after the first failure.
    let mut run = |line: &str| {
        for one in commands(line) {
            let answer = session.line(one, &mut |e| progress.tell(e));
            progress.clear();
            match answer {
                Ok(t) => println!("{t}"),
                Err(e) => {
                    eprintln!("{e}");
                    return false;
                }
            }
        }
        true
    };
    if !args.is_empty() {
        let line = match args.as_slice() {
            [one] if one == "--help" || one == "-h" => "help".to_string(),
            [one] => one.clone(),
            // The shell took the quotation marks away. Names with spaces need them again.
            many => many.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" "),
        };
        return if run(&line) { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let person = std::io::stdin().is_terminal();
    if person {
        println!("Latticewright {}. \"help\" lists the commands, \"quit\" ends", env!("CARGO_PKG_VERSION"));
    }
    loop {
        if person {
            print!("> ");
            let _ = std::io::stdout().flush();
        }
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // Files written by some programs begin with a mark.
        let line = line.trim_start_matches('\u{feff}').trim();
        if line == "quit" || line == "exit" {
            break;
        }
        // In a list of steps the next ones would work on something wrong.
        if !run(line) && !person {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
