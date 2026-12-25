//! The calculations run on a thread of their own, one after the other. The window only asks and
//! listens, so it never waits.

use egui::Context;
use latticewright_engine::lattice::Lattice;
use latticewright_engine::session::{Event, Session, State};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

pub enum Ask {
    /// A line of commands.
    Line(String),
    /// Gives a stored result its walls, so that it can be drawn next to another one.
    Shape(usize),
}

pub enum Tell {
    Begin(u64),
    Now(String, Option<f64>),
    /// Step of a solver and what is left of the load.
    Left(usize, f64),
    State(Box<State>),
    /// New walls while grading.
    Lattice(Arc<Lattice>),
    Done {
        id: u64,
        result: Result<String, String>,
        seconds: f64,
    },
}

pub struct Job {
    pub id: u64,
    pub line: String,
    /// Started by the window itself. Gives way to everything a person asks for.
    pub quiet: bool,
    pub since: Option<Instant>,
}

pub struct Worker {
    send: Sender<(u64, Ask)>,
    get: Receiver<Tell>,
    /// All jobs up to this number have to end.
    stop: Arc<AtomicU64>,
    next: u64,
    pub jobs: VecDeque<Job>,
}

pub use latticewright_engine::study::STOPPED;

impl Worker {
    /// `first` makes the session, on the new thread.
    pub fn new(ctx: &Context, first: impl FnOnce() -> Result<Session, String> + Send + 'static) -> Self {
        let (send, asks) = channel::<(u64, Ask)>();
        let (tell, get) = channel();
        let stop = Arc::new(AtomicU64::new(0));
        let (ctx, end) = (ctx.clone(), stop.clone());
        std::thread::spawn(move || {
            let say = |t: Tell| {
                let _ = tell.send(t);
                ctx.request_repaint();
            };
            say(Tell::Begin(1));
            let clock = Instant::now();
            let mut session = match first() {
                Ok(s) => s,
                Err(e) => return say(Tell::Done { id: 1, result: Err(e), seconds: 0.0 }),
            };
            say(Tell::State(Box::new(session.state())));
            say(Tell::Done { id: 1, result: Ok(String::new()), seconds: clock.elapsed().as_secs_f64() });
            while let Ok((id, ask)) = asks.recv() {
                let clock = Instant::now();
                let goes = || end.load(Ordering::Relaxed) < id;
                if !goes() {
                    say(Tell::Done { id, result: Err(STOPPED.into()), seconds: 0.0 });
                    continue;
                }
                say(Tell::Begin(id));
                let result = match ask {
                    Ask::Line(line) => session.line(&line, &mut |e| {
                        match e {
                            Event::Now(t, s) => say(Tell::Now(t.into(), s)),
                            Event::Left(s, l) => say(Tell::Left(s, l)),
                            Event::Lattice(l) => say(Tell::Lattice(l)),
                            Event::State(s) => say(Tell::State(Box::new(s))),
                        }
                        goes()
                    }),
                    Ask::Shape(n) => session.shape(n).map(|()| String::new()),
                };
                say(Tell::State(Box::new(session.state())));
                say(Tell::Done { id, result, seconds: clock.elapsed().as_secs_f64() });
            }
        });
        let first = Job { id: 1, line: String::new(), quiet: true, since: None };
        Self { send, get, stop, next: 2, jobs: VecDeque::from([first]) }
    }

    pub fn ask(&mut self, ask: Ask, line: &str, quiet: bool) {
        if !quiet {
            // What the window does on its own can wait.
            let idle = self.jobs.iter().take_while(|j| j.quiet && j.id > 1).last().map(|j| j.id);
            if let Some(id) = idle {
                self.stop.fetch_max(id, Ordering::Relaxed);
            }
        }
        self.jobs.push_back(Job { id: self.next, line: line.into(), quiet, since: None });
        let _ = self.send.send((self.next, ask));
        self.next += 1;
    }

    /// Ends what is running and forgets what was waiting. False if there was nothing.
    pub fn stop(&self) -> bool {
        self.stop.fetch_max(self.next - 1, Ordering::Relaxed);
        self.jobs.iter().any(|j| !j.quiet)
    }

    pub fn news(&mut self) -> Option<Tell> {
        let t = self.get.try_recv().ok()?;
        if let Tell::Begin(id) = t
            && let Some(j) = self.jobs.iter_mut().find(|j| j.id == id)
        {
            j.since = Some(Instant::now());
        }
        Some(t)
    }

    /// Takes a finished job off the list.
    pub fn done(&mut self, id: u64) -> Option<Job> {
        let i = self.jobs.iter().position(|j| j.id == id)?;
        self.jobs.remove(i)
    }

    pub fn idle(&self) -> bool {
        self.jobs.is_empty()
    }

    /// The job of a person that is running or waiting.
    pub fn busy(&self) -> Option<&Job> {
        self.jobs.iter().find(|j| !j.quiet)
    }
}
