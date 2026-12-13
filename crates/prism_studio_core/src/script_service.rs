//! The script analysis as a service on its own thread (I3b): [`ScriptHost`] behind the
//! [`Worker`](crate::worker::Worker) channel, so the editor's main thread never waits for Gobo.
//!
//! The main thread sends the text of the open scripts as **commands** (cheap: a path and a
//! string) and asks as **queries**:
//!
//! * [`ScriptQuery::Refresh`] (slot [`ANALYSE`]): looks at the script files on disk, and when
//!   anything changed (or `force`) analyses every script and answers the reports and the type
//!   table;
//! * [`ScriptQuery::Definition`] and [`ScriptQuery::Hover`] (slots [`DEFINITION`], [`HOVER`]):
//!   *go to definition* and the hover text of the name at an offset. Completion and references
//!   will be more slots of the same kind.
//!
//! The host is made on the worker (`Workspace` is not `Send`). A test flag slows every query down
//! ([`ScriptService::spawn`]'s `delay`, and the `PRISM_STUDIO_ANALYSIS_DELAY_MS` environment
//! variable) to prove the editor does not wait for it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::script::{ScriptHost, ScriptReport, ScriptTable, Site};
use crate::worker::{Cancel, Service, Worker};

/// The slot of [`ScriptQuery::Refresh`].
pub const ANALYSE: &str = "analyse";
/// The slot of [`ScriptQuery::Definition`].
pub const DEFINITION: &str = "definition";
/// The slot of [`ScriptQuery::Hover`].
pub const HOVER: &str = "hover";

/// The environment variable that makes every query take that many milliseconds longer (a test
/// flag: it shows the editor does not wait for the analysis).
pub const DELAY_ENV: &str = "PRISM_STUDIO_ANALYSIS_DELAY_MS";

/// A change of what the service knows.
#[derive(Debug)]
pub enum ScriptCommand {
    /// Forget everything: another project is open.
    Reset,
    /// The text of an open script (saved or not) is what the project says.
    SetText {
        /// Absolute path.
        file: PathBuf,
        /// The whole text.
        text: String,
    },
    /// The script is no longer open: the file on disk is what the project says.
    Close(PathBuf),
}

/// A question to the service.
#[derive(Debug)]
pub enum ScriptQuery {
    /// Look at the files, analyse again when something changed (or `force`).
    Refresh {
        /// The project's scripts directory (opened when it exists and the service has no host).
        root: PathBuf,
        /// Analyse even when no file changed (a document changed).
        force: bool,
        /// Whatever the caller wants echoed back with the answer (the revisions it had sent).
        tag: BTreeMap<String, u64>,
    },
    /// Where the name at byte `offset` of `file` is declared.
    Definition {
        /// Absolute path.
        file: PathBuf,
        /// Byte offset.
        offset: usize,
    },
    /// The hover text of the name at byte `offset` of `file`.
    Hover {
        /// Absolute path.
        file: PathBuf,
        /// Byte offset.
        offset: usize,
    },
}

/// What the service answers.
#[derive(Debug)]
pub enum ScriptAnswer {
    /// To [`ScriptQuery::Refresh`].
    Refreshed(Refreshed),
    /// To [`ScriptQuery::Definition`].
    Definition(Option<Site>),
    /// To [`ScriptQuery::Hover`].
    Hover(Option<String>),
}

/// The answer to a [`ScriptQuery::Refresh`].
#[derive(Debug, Default)]
pub struct Refreshed {
    /// Whether there is a host (the scripts directory exists).
    pub host: bool,
    /// The analysis, when it ran: `None` means no file changed and nothing was forced.
    pub analysis: Option<Analysis>,
    /// The `tag` of the query.
    pub tag: BTreeMap<String, u64>,
}

/// Every script analysed.
#[derive(Debug, Default)]
pub struct Analysis {
    /// Each script (absolute path) and what the analysis says.
    pub reports: Vec<(PathBuf, ScriptReport)>,
    /// The project's type table.
    pub table: ScriptTable,
}

type Finger = Vec<(PathBuf, Option<SystemTime>, u64)>;

fn fingerprint(host: &ScriptHost) -> Finger {
    host.files()
        .into_iter()
        .map(|f| {
            let m = std::fs::metadata(&f).ok();
            (
                f,
                m.as_ref().and_then(|m| m.modified().ok()),
                m.map_or(0, |m| m.len()),
            )
        })
        .collect()
}

/// The state on the worker thread.
pub struct ScriptService {
    host: Option<ScriptHost>,
    /// The open documents' text: kept here so a host that appears later gets it.
    texts: HashMap<PathBuf, String>,
    finger: Finger,
    delay: Arc<AtomicU64>,
}

impl ScriptService {
    /// Starts the analysis thread. `delay` is the test flag: every query takes that many
    /// milliseconds longer (0: no delay), changeable while it runs.
    pub fn spawn(delay: Arc<AtomicU64>) -> Worker<ScriptService> {
        Worker::spawn("studio-scripts", move || ScriptService {
            host: None,
            texts: HashMap::new(),
            finger: Vec::new(),
            delay,
        })
    }

    /// The delay the environment asks for ([`DELAY_ENV`]), milliseconds.
    pub fn delay_from_env() -> u64 {
        std::env::var(DELAY_ENV)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    fn slow(&self, cancel: &Cancel) {
        let until = Instant::now() + Duration::from_millis(self.delay.load(Ordering::Relaxed));
        while Instant::now() < until && !cancel.is_cancelled() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Makes the host when there is none and the directory exists. Whether it was just made.
    fn open(&mut self, root: &Path) -> bool {
        if self.host.is_some() {
            return false;
        }
        let Some(mut h) = ScriptHost::open(root) else {
            return false;
        };
        for (f, t) in &self.texts {
            h.set_text(f, t);
        }
        self.finger = fingerprint(&h);
        self.host = Some(h);
        true
    }
}

impl Service for ScriptService {
    type Command = ScriptCommand;
    type Query = ScriptQuery;
    type Answer = ScriptAnswer;

    fn command(&mut self, c: ScriptCommand) {
        match c {
            ScriptCommand::Reset => {
                self.host = None;
                self.texts.clear();
                self.finger.clear();
            }
            ScriptCommand::SetText { file, text } => {
                if let Some(h) = self.host.as_mut() {
                    h.set_text(&file, &text);
                }
                self.texts.insert(file, text);
            }
            ScriptCommand::Close(file) => {
                if let Some(h) = self.host.as_mut() {
                    h.close(&file);
                }
                self.texts.remove(&file);
            }
        }
    }

    fn query(&mut self, q: ScriptQuery, cancel: &Cancel) -> ScriptAnswer {
        match q {
            ScriptQuery::Refresh { root, force, tag } => {
                let mut changed = self.open(&root);
                let Some(host) = self.host.as_mut() else {
                    return ScriptAnswer::Refreshed(Refreshed {
                        host: false,
                        analysis: None,
                        tag,
                    });
                };
                // Files that changed on disk (an editor outside, a `git checkout`, a new file).
                let now = fingerprint(host);
                if now != self.finger {
                    for (f, ..) in now.iter().chain(self.finger.iter()) {
                        host.file_changed(f);
                    }
                    self.finger = now;
                    changed = true;
                }
                if !(changed || force) {
                    return ScriptAnswer::Refreshed(Refreshed {
                        host: true,
                        analysis: None,
                        tag,
                    });
                }
                self.slow(cancel);
                let host = self.host.as_mut().expect("a host");
                let mut reports = Vec::new();
                let mut table = None;
                for f in host.files() {
                    let Some(r) = host.analyse(&f) else { continue };
                    if table.is_none() {
                        table = Some(r.table.clone());
                    }
                    reports.push((f, r));
                }
                ScriptAnswer::Refreshed(Refreshed {
                    host: true,
                    analysis: Some(Analysis {
                        reports,
                        table: table.unwrap_or_default(),
                    }),
                    tag,
                })
            }
            ScriptQuery::Definition { file, offset } => {
                self.slow(cancel);
                ScriptAnswer::Definition(
                    self.host.as_ref().and_then(|h| h.definition(&file, offset)),
                )
            }
            ScriptQuery::Hover { file, offset } => {
                self.slow(cancel);
                ScriptAnswer::Hover(self.host.as_ref().and_then(|h| h.hover(&file, offset)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "@component @module(\"bevy\") struct Transform {\n    translation: Vec3 = Vec3::new(0.0, 0.0, 0.0),\n}\n";
    const SHIP: &str = "use ecs::{@behaviour}\nuse bevy::Transform\n\n@behaviour(requires: [Transform])\nstruct Ship {\n    export speed: float = 9.0\n}\n";

    fn wait<S: Service + 'static>(
        w: &mut Worker<S>,
        slot: &'static str,
    ) -> Vec<crate::worker::Reply<S::Answer>> {
        let t = Instant::now();
        let mut got = Vec::new();
        while w.pending(slot) && t.elapsed() < Duration::from_secs(10) {
            got.extend(w.poll());
            std::thread::sleep(Duration::from_millis(2));
        }
        got
    }

    #[test]
    fn the_analysis_runs_on_its_own_thread_and_a_slow_one_does_not_block_the_sender() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("gobo.toml"), "").unwrap();
        std::fs::write(dir.path().join("host.goboi"), HOST).unwrap();
        std::fs::write(dir.path().join("ship.gobo"), SHIP).unwrap();
        let delay = Arc::new(AtomicU64::new(300));
        let mut w = ScriptService::spawn(delay.clone());
        let file = dir.path().join("ship.gobo");
        let refresh = |force| ScriptQuery::Refresh {
            root: dir.path().to_path_buf(),
            force,
            tag: BTreeMap::from([("ship.gobo".to_string(), 1)]),
        };
        // sending is instant although the analysis takes 300 ms
        let t = Instant::now();
        w.command(ScriptCommand::SetText {
            file: file.clone(),
            text: SHIP.replace("9.0", "10.0"),
        });
        w.query(ANALYSE, refresh(true));
        assert!(
            t.elapsed() < Duration::from_millis(50),
            "sending took {:?}",
            t.elapsed()
        );
        let r = wait(&mut w, ANALYSE);
        let ScriptAnswer::Refreshed(a) = &r[0].answer else {
            panic!("a refresh")
        };
        assert!(a.host);
        assert_eq!(a.tag["ship.gobo"], 1, "the tag comes back");
        let an = a.analysis.as_ref().expect("an analysis");
        assert_eq!(an.reports.len(), 1);
        assert!(an.table.behaviour("Ship").is_some());
        // nothing changed, nothing forced: no second analysis
        w.query(ANALYSE, refresh(false));
        let r = wait(&mut w, ANALYSE);
        let ScriptAnswer::Refreshed(a) = &r[0].answer else {
            panic!("a refresh")
        };
        assert!(a.analysis.is_none());
        // the text the editor holds is what is analysed (an unsaved edit with an error)
        w.command(ScriptCommand::SetText {
            file: file.clone(),
            text: SHIP.replace("9.0", "\"x\""),
        });
        w.query(ANALYSE, refresh(true));
        let r = wait(&mut w, ANALYSE);
        let ScriptAnswer::Refreshed(a) = &r[0].answer else {
            panic!("a refresh")
        };
        assert!(a.analysis.as_ref().unwrap().reports[0].1.errors() >= 1);
        // an answer to a text that was edited since is dropped
        w.query(ANALYSE, refresh(true));
        w.command(ScriptCommand::SetText {
            file: file.clone(),
            text: SHIP.into(),
        });
        assert!(wait(&mut w, ANALYSE).is_empty());
        assert_eq!(w.stats().stale, 1);
        // hover and definition are slots of the same channel
        delay.store(0, Ordering::Relaxed);
        w.query(HOVER, ScriptQuery::Hover { file, offset: 40 });
        let r = wait(&mut w, HOVER);
        assert!(matches!(r[0].answer, ScriptAnswer::Hover(_)));
    }
}
