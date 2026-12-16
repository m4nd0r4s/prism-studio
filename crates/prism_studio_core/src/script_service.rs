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

use crate::script::{ScriptDiag, ScriptToken};
use crate::script::{ScriptHost, ScriptReport, ScriptTable, Site};
use crate::script_lsp::{Action, CompletionItem, FileEdits, Place, Signature, Symbol};
use crate::worker::{Cancel, Service, Worker};

/// The slot of [`ScriptQuery::Refresh`].
pub const ANALYSE: &str = "analyse";
/// The slot of [`ScriptQuery::Definition`].
pub const DEFINITION: &str = "definition";
/// The slot of [`ScriptQuery::Hover`].
pub const HOVER: &str = "hover";
/// The slot of [`ScriptQuery::Complete`].
pub const COMPLETE: &str = "complete";
/// The slot of [`ScriptQuery::Signature`].
pub const SIGNATURE: &str = "signature";
/// The slot of [`ScriptQuery::References`].
pub const REFERENCES: &str = "references";
/// The slot of [`ScriptQuery::PrepareRename`] and [`ScriptQuery::Rename`].
pub const RENAME: &str = "rename";
/// The slot of [`ScriptQuery::Symbols`].
pub const SYMBOLS: &str = "symbols";
/// The slot of [`ScriptQuery::Actions`].
pub const ACTIONS: &str = "actions";
/// The slot of [`ScriptQuery::Wesl`].
pub const WESL: &str = "wesl";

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
    /// The completion items at byte `offset` of `file` (a script, or a shader with `assets`).
    Complete {
        /// Absolute path.
        file: PathBuf,
        /// Byte offset.
        offset: usize,
        /// The project's asset root (shaders resolve imports and materials there).
        assets: PathBuf,
    },
    /// The signature of the call at `offset`.
    Signature {
        /// Absolute path.
        file: PathBuf,
        /// Byte offset.
        offset: usize,
    },
    /// Every use of the name at `offset`.
    References {
        /// Absolute path.
        file: PathBuf,
        /// Byte offset.
        offset: usize,
    },
    /// Whether the name at `offset` can be renamed.
    PrepareRename {
        /// Absolute path.
        file: PathBuf,
        /// Byte offset.
        offset: usize,
    },
    /// The edits that rename the name at `offset`.
    Rename {
        /// Absolute path.
        file: PathBuf,
        /// Byte offset.
        offset: usize,
        /// The new name.
        name: String,
    },
    /// The outline of `file`.
    Symbols {
        /// Absolute path.
        file: PathBuf,
    },
    /// The quick fixes for a range of `file`.
    Actions {
        /// Absolute path.
        file: PathBuf,
        /// Start (byte offset).
        start: usize,
        /// End (byte offset).
        end: usize,
    },
    /// The tokens of a shader and, with `diagnose`, what compiling it says (on save).
    Wesl {
        /// Absolute path.
        file: PathBuf,
        /// The project's asset root.
        assets: PathBuf,
        /// Compile it (on save), not only colour it.
        diagnose: bool,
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
    /// To [`ScriptQuery::Complete`].
    Complete {
        /// The file asked about.
        file: PathBuf,
        /// The offset asked about.
        offset: usize,
        /// The items.
        items: Vec<CompletionItem>,
    },
    /// To [`ScriptQuery::Signature`].
    Signature(Option<Signature>),
    /// To [`ScriptQuery::References`].
    References(Vec<Place>),
    /// To [`ScriptQuery::PrepareRename`]: the range and the name, or why not.
    PrepareRename(Result<(usize, usize, String), String>),
    /// To [`ScriptQuery::Rename`]: the edits, or why not.
    Rename(Result<Vec<FileEdits>, String>),
    /// To [`ScriptQuery::Symbols`].
    Symbols {
        /// The file.
        file: PathBuf,
        /// Its outline.
        symbols: Vec<Symbol>,
    },
    /// To [`ScriptQuery::Actions`].
    Actions(Vec<Action>),
    /// To [`ScriptQuery::Wesl`].
    Wesl {
        /// The shader.
        file: PathBuf,
        /// Its tokens.
        tokens: Vec<ScriptToken>,
        /// What compiling it said, when it was asked to.
        diagnostics: Option<Vec<ScriptDiag>>,
    },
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

fn is_gobo(file: &Path) -> bool {
    file.extension()
        .is_some_and(|e| e == "gobo" || e == "goboi")
}

fn is_shader(file: &Path) -> bool {
    file.extension().is_some_and(|e| e == "wesl" || e == "wgsl")
}

type Finger = Vec<(PathBuf, Option<SystemTime>, u64)>;

/// The scripts and the interfaces (`.goboi`: the game writes its own again at every run).
fn fingerprint(host: &ScriptHost) -> Finger {
    host.sources()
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

    /// The text of `file`: the editor's copy, else the disk's.
    fn text_of(&self, file: &Path) -> String {
        self.texts
            .get(file)
            .cloned()
            .or_else(|| std::fs::read_to_string(file).ok())
            .unwrap_or_default()
    }

    /// Makes the host when there is none and the directory exists. Whether it was just made.
    fn open(&mut self, root: &Path) -> bool {
        if self.host.is_some() {
            return false;
        }
        let Some(mut h) = ScriptHost::open(root) else {
            return false;
        };
        for (f, t) in self.texts.iter().filter(|(f, _)| is_gobo(f)) {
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
                if let Some(h) = self.host.as_mut()
                    && is_gobo(&file)
                {
                    h.set_text(&file, &text);
                }
                self.texts.insert(file, text);
            }
            ScriptCommand::Close(file) => {
                if let Some(h) = self.host.as_mut()
                    && is_gobo(&file)
                {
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
                    let gone = self.finger.iter().filter(|o| !now.contains(o));
                    let new = now.iter().filter(|n| !self.finger.contains(n));
                    for (f, ..) in gone.chain(new) {
                        // The analysis keeps every file open; only the editor's copy wins over
                        // the disk.
                        if !self.texts.contains_key(f) {
                            host.close(f);
                        }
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
            ScriptQuery::Complete {
                file,
                offset,
                assets,
            } => {
                self.slow(cancel);
                let items = if is_shader(&file) {
                    let text = self.text_of(&file);
                    let rel = file
                        .strip_prefix(&assets)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    crate::wesl_lang::complete(&text, offset, &assets, &rel)
                } else {
                    self.host
                        .as_ref()
                        .map(|h| h.complete(&file, offset))
                        .unwrap_or_default()
                };
                ScriptAnswer::Complete {
                    file,
                    offset,
                    items,
                }
            }
            ScriptQuery::Signature { file, offset } => {
                self.slow(cancel);
                ScriptAnswer::Signature(self.host.as_ref().and_then(|h| h.signature(&file, offset)))
            }
            ScriptQuery::References { file, offset } => {
                self.slow(cancel);
                ScriptAnswer::References(
                    self.host
                        .as_ref()
                        .map(|h| h.references(&file, offset))
                        .unwrap_or_default(),
                )
            }
            ScriptQuery::PrepareRename { file, offset } => {
                self.slow(cancel);
                ScriptAnswer::PrepareRename(match self.host.as_ref() {
                    Some(h) => h.prepare_rename(&file, offset),
                    None => Err("there are no scripts here".into()),
                })
            }
            ScriptQuery::Rename { file, offset, name } => {
                self.slow(cancel);
                ScriptAnswer::Rename(match self.host.as_ref() {
                    Some(h) => h.rename(&file, offset, &name),
                    None => Err("there are no scripts here".into()),
                })
            }
            ScriptQuery::Symbols { file } => {
                self.slow(cancel);
                let symbols = if is_shader(&file) {
                    let text = self.text_of(&file);
                    crate::wesl_lang::declarations(&text)
                        .into_iter()
                        .filter_map(|(_, name, _)| {
                            let offset = text.find(&name)?;
                            Some(Symbol {
                                name,
                                detail: String::new(),
                                depth: 0,
                                offset,
                                line: crate::editor::line_of(&text, offset) + 1,
                            })
                        })
                        .collect()
                } else {
                    self.host
                        .as_ref()
                        .map(|h| h.symbols(&file))
                        .unwrap_or_default()
                };
                ScriptAnswer::Symbols { file, symbols }
            }
            ScriptQuery::Actions { file, start, end } => {
                self.slow(cancel);
                ScriptAnswer::Actions(
                    self.host
                        .as_ref()
                        .map(|h| h.code_actions(&file, start, end))
                        .unwrap_or_default(),
                )
            }
            ScriptQuery::Wesl {
                file,
                assets,
                diagnose,
            } => {
                self.slow(cancel);
                let text = self.text_of(&file);
                ScriptAnswer::Wesl {
                    tokens: crate::wesl_lang::tokens(&text),
                    diagnostics: diagnose
                        .then(|| crate::wesl_lang::diagnose(&file, &text, &assets)),
                    file,
                }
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

    /// What the game writes while the Studio is open, and scripts edited or deleted outside it.
    #[test]
    fn what_changes_on_disk_is_seen() {
        let dir = tempfile::tempdir().unwrap();
        let write = |f: &str, t: &str| std::fs::write(dir.path().join(f), t).unwrap();
        write("gobo.toml", "");
        write("host.goboi", "module game\nfn old()\n");
        write("a.gobo", "use game\nfn a() { game::fresh() }\n");
        write("b.gobo", "fn b() { nothing() }\n");
        write(
            "c.gobo",
            "use ecs::{@behaviour}\n@behaviour\nstruct C { var n: int = 0 }\n",
        );
        let mut w = ScriptService::spawn(Arc::new(AtomicU64::new(0)));
        let mut look = || {
            w.query(
                ANALYSE,
                ScriptQuery::Refresh {
                    root: dir.path().to_path_buf(),
                    force: false,
                    tag: BTreeMap::new(),
                },
            );
            let mut r = wait(&mut w, ANALYSE);
            let ScriptAnswer::Refreshed(a) = r.remove(0).answer else {
                panic!("a refresh")
            };
            let a = a.analysis.expect("an analysis");
            let errors: Vec<usize> = a.reports.iter().map(|r| r.1.errors()).collect();
            (errors, a.table.behaviours.len())
        };
        let (errors, _) = look();
        assert!(errors[0] > 0 && errors[1] > 0, "{errors:?}");
        // the game ran and wrote its interface again
        write("host.goboi", "module game\nfn fresh()\n");
        assert_eq!(look().0[0], 0);
        // a script fixed by another editor, and one deleted
        write("b.gobo", "fn b() {}\n");
        std::fs::remove_file(dir.path().join("c.gobo")).unwrap();
        assert_eq!(look(), (vec![0, 0], 0));
    }
}
