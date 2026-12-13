//! The test runner panel's model (S12): `@test` functions of the script root, run by Gobo's own
//! runner (`gobo_core::testing::run_project_tests`, the code behind `gobo test`) on a worker
//! thread, each test in a fresh VM. Results stream in as the tests finish; a failure carries the
//! message and the file, line and column of the failing instruction so a click opens the source.
use gobo_core::project::{self, ProjectSource};
use gobo_core::testing::{self, TestEvent, TestOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Running,
    Passed,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub name: String,
    pub status: Status,
    pub message: Option<String>,
    /// `(file, line, column)` of the failure (or of nothing, for a pass).
    pub at: Option<(PathBuf, u32, u32)>,
    pub ms: f64,
    /// What the test printed.
    pub output: Vec<String>,
}

/// A compile error that stopped the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileError {
    pub file: PathBuf,
    pub line: u32,
    pub column: u32,
    pub message: String,
}

enum Msg {
    Total(usize),
    Begin(String),
    Done(Case),
    Errors(Vec<CompileError>),
    Finished(f64),
}

/// The panel's state.
#[derive(Default)]
pub struct Tests {
    pub cases: Vec<Case>,
    pub errors: Vec<CompileError>,
    pub running: bool,
    pub total: usize,
    pub last_ms: Option<f64>,
    /// The name filter of the last run (`""`: all).
    pub filter: String,
    /// `None` until a run has been asked for.
    pub ran: bool,
    pub rev: u64,
    // a Mutex only so that the Studio resource is `Sync`
    rx: Option<Mutex<Receiver<Msg>>>,
}

impl Tests {
    pub fn passed(&self) -> usize {
        self.cases
            .iter()
            .filter(|c| c.status == Status::Passed)
            .count()
    }
    pub fn failed(&self) -> usize {
        self.cases
            .iter()
            .filter(|c| c.status == Status::Failed)
            .count()
    }

    /// Runs the tests of `root` whose name contains `filter`. Starts nothing when one is running.
    pub fn run(&mut self, root: &Path, filter: &str) {
        if self.running {
            return;
        }
        let (tx, rx) = channel();
        let root = root.to_path_buf();
        let flt = filter.to_string();
        self.cases.clear();
        self.errors.clear();
        self.total = 0;
        self.running = true;
        self.ran = true;
        self.filter = filter.to_string();
        self.rx = Some(Mutex::new(rx));
        self.rev += 1;
        std::thread::spawn(move || run_thread(&root, &flt, &tx));
    }

    /// Re-runs one test by its exact name.
    pub fn rerun(&mut self, root: &Path, name: &str) {
        self.run(root, name);
    }

    /// Folds in what the worker has sent; `true` if the panel changed.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = self.rx.as_mut() else {
            return false;
        };
        let msgs: Vec<Msg> = std::iter::from_fn(|| rx.get_mut().unwrap().try_recv().ok()).collect();
        let mut changed = false;
        let mut finished = false;
        for m in msgs {
            changed = true;
            match m {
                Msg::Total(n) => self.total = n,
                Msg::Begin(name) => self.cases.push(Case {
                    name,
                    status: Status::Running,
                    message: None,
                    at: None,
                    ms: 0.0,
                    output: vec![],
                }),
                Msg::Done(c) => match self.cases.iter_mut().rev().find(|x| x.name == c.name) {
                    Some(slot) => *slot = c,
                    None => self.cases.push(c),
                },
                Msg::Errors(e) => self.errors = e,
                Msg::Finished(ms) => {
                    self.last_ms = Some(ms);
                    finished = true;
                }
            }
        }
        if finished {
            self.running = false;
            self.rx = None;
        }
        if changed {
            self.rev += 1;
        }
        changed
    }
}

fn run_thread(root: &Path, filter: &str, tx: &std::sync::mpsc::Sender<Msg>) {
    let started = std::time::Instant::now();
    let done = |tx: &std::sync::mpsc::Sender<Msg>| {
        let _ = tx.send(Msg::Finished(started.elapsed().as_secs_f64() * 1000.0));
    };
    let sources: Vec<ProjectSource> = match project::discover(root) {
        Ok(s) => s,
        Err(e) => {
            let _ = tx.send(Msg::Errors(vec![CompileError {
                file: root.to_path_buf(),
                line: 1,
                column: 1,
                message: e,
            }]));
            done(tx);
            return;
        }
    };
    let by_module: Vec<(String, PathBuf)> = sources
        .iter()
        .map(|s| (s.module.clone(), PathBuf::from(&s.path)))
        .collect();
    let opts = TestOptions {
        file: &root.to_string_lossy(),
        ..TestOptions::default()
    };
    let filter = (!filter.is_empty()).then_some(filter);
    let mut on = |e: &TestEvent<'_>| match e {
        TestEvent::SuiteStart { total } => {
            let _ = tx.send(Msg::Total(*total));
        }
        TestEvent::TestStart { name } => {
            let _ = tx.send(Msg::Begin((*name).to_string()));
        }
        TestEvent::TestResult(r) => {
            // a failure in a project names its file, or the module the test is named after
            let file = r.location_file.as_ref().map(PathBuf::from).or_else(|| {
                let module = r.name.rsplit_once("::").map(|(m, _)| m)?;
                by_module
                    .iter()
                    .find(|(m, _)| m == module)
                    .map(|(_, p)| p.clone())
            });
            let at = match (file, r.location) {
                (Some(f), Some((l, c))) => Some((f, l, c)),
                _ => None,
            };
            let _ = tx.send(Msg::Done(Case {
                name: r.name.clone(),
                status: if r.passed {
                    Status::Passed
                } else {
                    Status::Failed
                },
                message: r.message.clone(),
                at,
                ms: r.duration.as_secs_f64() * 1000.0,
                output: r.output.iter().map(|o| o.message.clone()).collect(),
            }));
        }
        TestEvent::SuiteEnd { .. } => {}
    };
    // `gobo test` has no host interface: a script that names a game's types (`bevy::Transform`)
    // does not compile here. Such files are left out, with their errors listed, and the tests
    // of the rest still run (a Gobo ask: the runner taking the project's `.goboi`).
    let mut srcs = sources;
    let mut errors: Vec<CompileError> = Vec::new();
    loop {
        let Err(e) = testing::run_project_tests(&srcs, filter, &opts, &mut on) else {
            break;
        };
        let mut bad: Vec<String> = Vec::new();
        for d in &e.diagnostics {
            let (f, l, c) = e.map.line_col(d.span.start);
            if !bad.iter().any(|b| b == f) {
                bad.push(f.to_string());
            }
            errors.push(CompileError {
                file: PathBuf::from(f),
                line: l as u32,
                column: c as u32,
                message: d.message.clone(),
            });
        }
        let before = srcs.len();
        srcs.retain(|s| !bad.contains(&s.path));
        if srcs.len() == before || srcs.is_empty() {
            break;
        }
    }
    if !errors.is_empty() {
        let _ = tx.send(Msg::Errors(errors));
    }
    done(tx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait(t: &mut Tests) {
        let s = Instant::now();
        while t.running {
            t.poll();
            assert!(
                s.elapsed() < Duration::from_secs(20),
                "the run did not finish"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn results_stream_in_failures_point_at_the_source_and_a_test_reruns_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("math.gobo");
        std::fs::write(
            &file,
            "use editor::@test\n\n@test fn adds() {\n    assert_eq(1 + 1, 2)\n}\n\n@test fn broken() {\n    assert_eq(1 + 1, 3)\n}\n",
        )
        .unwrap();
        let mut t = Tests::default();
        t.run(dir.path(), "");
        assert!(t.running);
        wait(&mut t);
        assert_eq!((t.passed(), t.failed()), (1, 1), "{:?}", t.cases);
        let bad = t.cases.iter().find(|c| c.status == Status::Failed).unwrap();
        assert!(bad.name.ends_with("broken"), "{}", bad.name);
        assert!(bad.message.is_some());
        let (f, l, _) = bad.at.clone().expect("the failure has a place");
        assert_eq!(f.file_name().unwrap(), "math.gobo");
        assert_eq!(l, 8);
        assert!(t.last_ms.is_some());
        // rerun one
        t.rerun(dir.path(), "adds");
        wait(&mut t);
        assert_eq!((t.cases.len(), t.passed()), (1, 1));
    }

    #[test]
    fn a_script_that_does_not_compile_is_a_compile_error_with_a_place() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("bad.gobo"),
            "use editor::@test\n\n@test fn t() {\n    let x = nope\n}\n",
        )
        .unwrap();
        let mut t = Tests::default();
        t.run(dir.path(), "");
        wait(&mut t);
        assert!(t.cases.is_empty());
        assert_eq!(t.errors.len(), 1, "{:?}", t.errors);
        assert_eq!(t.errors[0].line, 4);
    }
}
