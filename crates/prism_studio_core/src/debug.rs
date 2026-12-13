//! The debugger client (S12): the Studio speaks the Debug Adapter Protocol to a running game
//! over TCP (`gobo-dap`'s `listen`, opened by `bevy_gobo`'s `GoboDebugPlugin`).
//!
//! [`Debugger`] is a plain model: a [`DapLink`] feeds it messages, [`Debugger::poll`] folds them
//! into the state the Debugger, REPL and script editor draw (stopped or running, the thread
//! list, the stack, scopes with variables, watches, the debug output, the REPL lines), and the
//! methods (`continue_`, `step_over`, `toggle_breakpoint`, `repl`, ...) send requests. It owns no
//! UI and no Bevy, so the whole conversation is tested against a real game thread
//! ([`fixture`]).
//!
//! Breakpoints belong to the Studio, not to a session: they are kept while the game is not
//! running and are sent on connect. The adapter moves a breakpoint to the next line with code
//! and answers with the line it landed on; that line replaces the requested one.
use gobo_lsp::json::{Json, obj};
use gobo_lsp::server::{read_message, write_message};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::BufReader;
use std::net::TcpStream;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// The address a game opts into with `PRISM_STUDIO_GOBO_DEBUG` (see `Debugger::DEFAULT_ADDR`).
pub const ENV_ADDR: &str = "PRISM_STUDIO_GOBO_DEBUG";

/// The TCP connection to the adapter.
pub struct DapLink {
    stream: TcpStream,
    // a Mutex only so that the Studio resource is `Sync`
    rx: Mutex<Receiver<Json>>,
}

impl DapLink {
    pub fn connect(addr: &str) -> std::io::Result<DapLink> {
        let stream = TcpStream::connect(addr)?;
        let _ = stream.set_nodelay(true);
        let reader = stream.try_clone()?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut r = BufReader::new(reader);
            while let Ok(Some(m)) = read_message(&mut r) {
                if tx.send(m).is_err() {
                    return;
                }
            }
        });
        Ok(DapLink {
            stream,
            rx: Mutex::new(rx),
        })
    }

    fn send(&mut self, j: &Json) -> bool {
        write_message(&mut self.stream, j).is_ok()
    }

    /// The next message, and whether the connection is gone.
    fn next(&mut self) -> (Option<Json>, bool) {
        match self.rx.get_mut().unwrap().try_recv() {
            Ok(m) => (Some(m), false),
            Err(TryRecvError::Empty) => (None, false),
            Err(TryRecvError::Disconnected) => (None, true),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Disconnected,
    Running,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Var {
    pub name: String,
    pub value: String,
    pub ty: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    pub vars: Vec<Var>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    pub thread: i64,
    /// `breakpoint`, `step`, `pause`, `exception`.
    pub reason: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutKind {
    Out,
    Err,
    Console,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub kind: OutKind,
    pub text: String,
    /// `(path, line)` of the `print` or `log::*` call.
    pub at: Option<(String, u32)>,
}

/// One line typed in the REPL and what came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplLine {
    pub input: String,
    /// `None` while the game has not answered.
    pub output: Option<String>,
    pub ok: bool,
}

#[derive(Clone, Debug)]
enum Purpose {
    Ignore,
    Breakpoints(String),
    Threads,
    Stack(i64),
    Scopes,
    Vars(usize),
    Watch(usize),
    Repl(usize),
}

/// The debugger's whole state.
#[derive(Default)]
pub struct Debugger {
    link: Option<DapLink>,
    pub state: State,
    /// Breakpoint lines by absolute file path (1-based), kept across sessions.
    pub breakpoints: BTreeMap<String, BTreeSet<u32>>,
    /// Lines the adapter has verified in this session.
    pub verified: BTreeSet<(String, u32)>,
    pub threads: Vec<Thread>,
    pub stop: Option<Stop>,
    pub stack: Vec<Frame>,
    pub frame: usize,
    pub scopes: Vec<Scope>,
    pub watches: Vec<(String, String)>,
    pub output: Vec<Output>,
    pub repl: Vec<ReplLine>,
    /// Why the last connection attempt failed or the session ended.
    pub note: Option<String>,
    pending: HashMap<i64, Purpose>,
    seq: i64,
    /// Moves whenever the panels have something new to draw.
    pub rev: u64,
    /// Moves when a stop arrives (the editor comes to the front).
    pub stops: u64,
}

impl Debugger {
    /// Where games that opt in listen (`GoboDebugPlugin::new("127.0.0.1:4711")`).
    pub const DEFAULT_ADDR: &'static str = "127.0.0.1:4711";

    pub fn connected(&self) -> bool {
        self.link.is_some()
    }

    fn req(&mut self, command: &str, args: Json, why: Purpose) {
        self.seq += 1;
        let m = obj([
            ("seq", self.seq.into()),
            ("type", "request".into()),
            ("command", command.into()),
            ("arguments", args),
        ]);
        self.pending.insert(self.seq, why);
        if self.link.as_mut().is_none_or(|l| !l.send(&m)) {
            self.pending.remove(&self.seq);
            self.lost("the connection to the game closed");
        }
    }

    /// Connects, sets every breakpoint the Studio holds and lets the game run.
    pub fn connect(&mut self, addr: &str) -> Result<(), String> {
        self.disconnect();
        let link = DapLink::connect(addr).map_err(|e| format!("{addr}: {e}"))?;
        self.link = Some(link);
        self.state = State::Running;
        self.note = None;
        self.req(
            "initialize",
            obj([("adapterID", "prism-studio".into())]),
            Purpose::Ignore,
        );
        self.req("attach", obj([]), Purpose::Ignore);
        let files: Vec<String> = self.breakpoints.keys().cloned().collect();
        for f in files {
            self.send_breakpoints(&f);
        }
        self.req("configurationDone", obj([]), Purpose::Ignore);
        self.req("threads", obj([]), Purpose::Threads);
        self.rev += 1;
        Ok(())
    }

    pub fn disconnect(&mut self) {
        if self.link.is_some() {
            self.req("disconnect", obj([]), Purpose::Ignore);
        }
        self.lost("");
    }

    fn lost(&mut self, why: &str) {
        let was = self.link.take().is_some();
        self.pending.clear();
        self.state = State::Disconnected;
        self.stop = None;
        self.stack.clear();
        self.scopes.clear();
        self.threads.clear();
        self.verified.clear();
        if was && !why.is_empty() {
            self.note = Some(why.to_string());
        }
        self.rev += 1;
    }

    fn send_breakpoints(&mut self, path: &str) {
        let lines: Vec<Json> = self
            .breakpoints
            .get(path)
            .into_iter()
            .flatten()
            .map(|l| obj([("line", (*l).into())]))
            .collect();
        self.req(
            "setBreakpoints",
            obj([
                ("source", obj([("path", path.into())])),
                ("breakpoints", Json::Arr(lines)),
            ]),
            Purpose::Breakpoints(path.to_string()),
        );
    }

    /// Adds or removes the breakpoint at `line` of `path`; sent at once when connected.
    pub fn toggle_breakpoint(&mut self, path: &str, line: u32) -> bool {
        let set = self.breakpoints.entry(path.to_string()).or_default();
        let on = set.insert(line);
        if !on {
            set.remove(&line);
        }
        if set.is_empty() {
            self.breakpoints.remove(path);
            self.verified.retain(|(p, _)| p != path);
        }
        if self.link.is_some() {
            self.send_breakpoints(path);
        }
        self.rev += 1;
        on
    }

    pub fn has_breakpoint(&self, path: &str, line: u32) -> bool {
        self.breakpoints
            .get(path)
            .is_some_and(|s| s.contains(&line))
    }

    pub fn breakpoint_count(&self) -> usize {
        self.breakpoints.values().map(|s| s.len()).sum()
    }

    fn resume(&mut self, command: &str) {
        let Some(s) = self.stop.clone() else { return };
        self.req(
            command,
            obj([("threadId", s.thread.into())]),
            Purpose::Ignore,
        );
        self.state = State::Running;
        self.stop = None;
        self.stack.clear();
        self.scopes.clear();
        self.rev += 1;
    }

    pub fn continue_(&mut self) {
        self.resume("continue");
    }
    pub fn step_over(&mut self) {
        self.resume("next");
    }
    pub fn step_in(&mut self) {
        self.resume("stepIn");
    }
    pub fn step_out(&mut self) {
        self.resume("stepOut");
    }

    /// Stops the main thread at the next opportunity (a running game).
    pub fn pause(&mut self) {
        if self.state == State::Running {
            self.req("pause", obj([("threadId", 1i64.into())]), Purpose::Ignore);
        }
    }

    /// Shows another frame of the stack: its locals and watches.
    pub fn select_frame(&mut self, i: usize) {
        if i < self.stack.len() && self.state == State::Stopped {
            self.frame = i;
            self.scopes.clear();
            self.refresh_frame();
            self.rev += 1;
        }
    }

    /// Switches to another thread (a coroutine task): its stack.
    pub fn select_thread(&mut self, id: i64) {
        if self.state == State::Stopped {
            self.req(
                "stackTrace",
                obj([("threadId", id.into())]),
                Purpose::Stack(id),
            );
        }
    }

    fn refresh_frame(&mut self) {
        let Some(f) = self.stack.get(self.frame) else {
            return;
        };
        let id = f.id;
        self.req("scopes", obj([("frameId", id.into())]), Purpose::Scopes);
        for i in 0..self.watches.len() {
            self.eval_watch(i);
        }
    }

    pub fn add_watch(&mut self, expr: &str) {
        self.watches.push((expr.trim().to_string(), String::new()));
        let i = self.watches.len() - 1;
        if self.state == State::Stopped {
            self.eval_watch(i);
        }
        self.rev += 1;
    }

    pub fn remove_watch(&mut self, i: usize) {
        if i < self.watches.len() {
            self.watches.remove(i);
            self.rev += 1;
        }
    }

    fn eval_watch(&mut self, i: usize) {
        let mut args = obj([
            ("expression", self.watches[i].0.clone().into()),
            ("context", "watch".into()),
        ]);
        if let Some(f) = self.stack.get(self.frame) {
            args.set("frameId", f.id.into());
        }
        self.req("evaluate", args, Purpose::Watch(i));
    }

    /// A line typed in the REPL: evaluated in the selected frame when stopped, in the game's
    /// project scope while it runs. Without a connection the line is answered at once.
    pub fn repl(&mut self, input: &str) {
        let input = input.trim();
        if input.is_empty() {
            return;
        }
        self.repl.push(ReplLine {
            input: input.to_string(),
            output: None,
            ok: true,
        });
        let i = self.repl.len() - 1;
        if self.link.is_none() {
            self.repl[i].output =
                Some("not attached to a game: attach in the Debugger first".into());
            self.repl[i].ok = false;
        } else {
            let mut args = obj([("expression", input.into()), ("context", "repl".into())]);
            if self.state == State::Stopped
                && let Some(f) = self.stack.get(self.frame)
            {
                args.set("frameId", f.id.into());
            }
            self.req("evaluate", args, Purpose::Repl(i));
        }
        self.rev += 1;
    }

    /// Folds in what has arrived. Returns whether anything changed.
    pub fn poll(&mut self) -> bool {
        let before = self.rev;
        loop {
            let (m, gone) = match self.link.as_mut() {
                Some(l) => l.next(),
                None => return self.rev != before,
            };
            if gone {
                self.lost("the game closed the debug connection");
                break;
            }
            let Some(m) = m else { break };
            match m.get("type").and_then(Json::as_str) {
                Some("event") => self.event(&m),
                Some("response") => self.response(&m),
                _ => {}
            }
        }
        self.rev != before
    }

    fn event(&mut self, m: &Json) {
        let body = m.get("body").cloned().unwrap_or(Json::Null);
        match m.get("event").and_then(Json::as_str).unwrap_or("") {
            "stopped" => {
                let thread = body.get("threadId").and_then(Json::as_i64).unwrap_or(1);
                self.state = State::Stopped;
                self.stop = Some(Stop {
                    thread,
                    reason: body
                        .get("reason")
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .into(),
                    text: body.get("text").and_then(Json::as_str).unwrap_or("").into(),
                });
                self.stack.clear();
                self.scopes.clear();
                self.frame = 0;
                self.stops += 1;
                self.req("threads", obj([]), Purpose::Threads);
                self.req(
                    "stackTrace",
                    obj([("threadId", thread.into())]),
                    Purpose::Stack(thread),
                );
            }
            "continued" => {
                self.state = State::Running;
                self.stop = None;
            }
            "terminated" | "exited" => self.lost("the debug session ended"),
            "output" => {
                let kind = match body.get("category").and_then(Json::as_str) {
                    Some("stderr") => OutKind::Err,
                    Some("console") => OutKind::Console,
                    _ => OutKind::Out,
                };
                let text = body.get("output").and_then(Json::as_str).unwrap_or("");
                let at = body
                    .get("source")
                    .and_then(|s| s.get("path"))
                    .and_then(Json::as_str)
                    .map(|p| {
                        (
                            p.to_string(),
                            body.get("line").and_then(Json::as_u32).unwrap_or(1),
                        )
                    });
                self.output.push(Output {
                    kind,
                    text: text.trim_end_matches('\n').to_string(),
                    at,
                });
                if self.output.len() > 2000 {
                    self.output.drain(..500);
                }
            }
            _ => {}
        }
        self.rev += 1;
    }

    fn response(&mut self, m: &Json) {
        let Some(seq) = m.get("request_seq").and_then(Json::as_i64) else {
            return;
        };
        let why = self.pending.remove(&seq).unwrap_or(Purpose::Ignore);
        let ok = m.get("success").and_then(Json::as_bool).unwrap_or(false);
        let body = m.get("body").cloned().unwrap_or(Json::Null);
        let message = m
            .get("message")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        match why {
            Purpose::Ignore => {}
            Purpose::Breakpoints(path) => {
                let mut landed = BTreeSet::new();
                for b in body
                    .get("breakpoints")
                    .and_then(Json::as_array)
                    .unwrap_or(&[])
                {
                    let line = b.get("line").and_then(Json::as_u32).unwrap_or(0);
                    if line == 0 {
                        continue;
                    }
                    landed.insert(line);
                    if b.get("verified").and_then(Json::as_bool).unwrap_or(false) {
                        self.verified.insert((path.clone(), line));
                    }
                }
                if ok && !landed.is_empty() {
                    self.breakpoints.insert(path, landed);
                }
            }
            Purpose::Threads => {
                self.threads = body
                    .get("threads")
                    .and_then(Json::as_array)
                    .unwrap_or(&[])
                    .iter()
                    .map(|t| Thread {
                        id: t.get("id").and_then(Json::as_i64).unwrap_or(0),
                        name: t.get("name").and_then(Json::as_str).unwrap_or("").into(),
                    })
                    .collect();
            }
            Purpose::Stack(thread) => {
                if let Some(s) = &mut self.stop {
                    s.thread = thread;
                }
                self.stack = body
                    .get("stackFrames")
                    .and_then(Json::as_array)
                    .unwrap_or(&[])
                    .iter()
                    .map(|f| Frame {
                        id: f.get("id").and_then(Json::as_i64).unwrap_or(0),
                        name: f.get("name").and_then(Json::as_str).unwrap_or("").into(),
                        path: f
                            .get("source")
                            .and_then(|s| s.get("path"))
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .into(),
                        line: f.get("line").and_then(Json::as_u32).unwrap_or(0),
                    })
                    .collect();
                self.frame = 0;
                self.scopes.clear();
                self.refresh_frame();
            }
            Purpose::Scopes => {
                self.scopes.clear();
                for (i, s) in body
                    .get("scopes")
                    .and_then(Json::as_array)
                    .unwrap_or(&[])
                    .iter()
                    .enumerate()
                {
                    self.scopes.push(Scope {
                        name: s.get("name").and_then(Json::as_str).unwrap_or("").into(),
                        vars: Vec::new(),
                    });
                    if let Some(r) = s.get("variablesReference").cloned() {
                        self.req(
                            "variables",
                            obj([("variablesReference", r)]),
                            Purpose::Vars(i),
                        );
                    }
                }
            }
            Purpose::Vars(i) => {
                if let Some(s) = self.scopes.get_mut(i) {
                    s.vars = body
                        .get("variables")
                        .and_then(Json::as_array)
                        .unwrap_or(&[])
                        .iter()
                        .map(|v| Var {
                            name: v.get("name").and_then(Json::as_str).unwrap_or("").into(),
                            value: v.get("value").and_then(Json::as_str).unwrap_or("").into(),
                            ty: v.get("type").and_then(Json::as_str).unwrap_or("").into(),
                        })
                        .collect();
                }
            }
            Purpose::Watch(i) => {
                if let Some(w) = self.watches.get_mut(i) {
                    w.1 = if ok {
                        body.get("result")
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .to_string()
                    } else {
                        format!("⚠ {message}")
                    };
                }
            }
            Purpose::Repl(i) => {
                if let Some(l) = self.repl.get_mut(i) {
                    l.ok = ok;
                    l.output = Some(if ok {
                        body.get("result")
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .to_string()
                    } else {
                        message
                    });
                }
            }
        }
        self.rev += 1;
    }
}

/// A game thread that hosts the adapter, for the tests and the scripted check: a real Gobo VM
/// running coroutine tasks a frame at a time, `gobo-dap` listening on a real TCP port.
pub mod fixture {
    use gobo_core::compile_source;
    use gobo_core::vm::{Limits, ScriptError, TaskHost, Vm};
    use gobo_dap::{Bridge, Ctx, ProgramEvaluator, listen, poll};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    struct Root;
    impl TaskHost for Root {
        fn enter(&mut self, _owner: u64) -> Option<(*mut u64, usize)> {
            Some((std::ptr::null_mut(), 0))
        }
        fn leave(&mut self, _owner: u64, _completed: bool) {}
        fn trapped(&mut self, _owner: u64, _err: ScriptError) {}
    }

    pub struct Game {
        pub addr: String,
        done: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    /// Runs `source` (the text of the file at `path`) with the coroutines `tasks` started,
    /// a frame of `dt` seconds every few milliseconds once a debugger has configured the session.
    pub fn start(source: &str, path: &str, tasks: &[&str], dt: f64) -> Result<Game, String> {
        let transport = listen("127.0.0.1:0").map_err(|e| e.to_string())?;
        let addr = transport.addr.to_string();
        let done = Arc::new(AtomicBool::new(false));
        let d2 = done.clone();
        let (source, path) = (source.to_string(), path.to_string());
        let tasks: Vec<String> = tasks.iter().map(|s| s.to_string()).collect();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let built = compile_source(&source, &[])
                .map_err(|d| format!("{d:?}"))
                .and_then(|p| {
                    Vm::new(Arc::new(p), vec![], Limits::default()).map_err(|e| e.to_string())
                });
            let mut vm = match built {
                Ok(vm) => vm,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            for t in &tasks {
                match vm.program().func_index(t) {
                    Some(f) => {
                        let _ = vm.spawn_task(f, 1);
                    }
                    None => {
                        let _ = ready_tx.send(Err(format!("no coroutine {t}")));
                        return;
                    }
                }
            }
            let _ = ready_tx.send(Ok(()));
            let shared = Bridge::new(
                Box::new(ProgramEvaluator::new(&source)),
                &path,
                transport.rx,
                transport.tx,
            );
            let mut host = Root;
            let ctx = Ctx(std::ptr::null_mut());
            while !d2.load(Ordering::Relaxed) {
                poll(&shared, &mut vm, ctx, &source);
                if !shared.lock().unwrap().session.configured {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                vm.begin_task_frame(dt);
                unsafe { vm.run_tasks(std::ptr::null_mut(), &mut host) };
                std::thread::sleep(Duration::from_millis(3));
            }
        });
        ready_rx.recv().map_err(|e| e.to_string())??;
        Ok(Game {
            addr,
            done,
            thread: Some(thread),
        })
    }

    impl Drop for Game {
        fn drop(&mut self) {
            self.done.store(true, Ordering::Relaxed);
            // a game stopped in the hook leaves when the connection goes; the thread then ends
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const SRC: &str = "use time::wait\n\ncoro fn brain(n: int) {\n    let a = n + 1\n    wait(1.0)\n    let b = a + 1\n    wait(1.0)\n    let c = b + 1\n}\ncoro fn idle() {\n    wait(100.0)\n}\n";
    const PATH: &str = "/game/brain.gobo";

    fn until(d: &mut Debugger, what: &str, f: impl Fn(&Debugger) -> bool) {
        let t = Instant::now();
        while !f(d) {
            d.poll();
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "timed out waiting for {what}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    // `brain` is spawned with no arguments in the fixture, so use a wrapper coroutine.
    fn src() -> String {
        format!("{SRC}coro fn run() {{\n    brain(10)\n}}\n")
    }

    #[test]
    fn a_breakpoint_in_a_coroutine_stops_shows_its_stack_and_locals_and_steps() {
        let game = fixture::start(&src(), PATH, &["run", "idle"], 0.5).unwrap();
        let mut d = Debugger::default();
        // set before connecting: the Studio keeps breakpoints between sessions
        assert!(d.toggle_breakpoint(PATH, 6));
        d.connect(&game.addr).unwrap();
        until(&mut d, "the stop", |d| {
            d.state == State::Stopped
                && !d.scopes.iter().all(|s| s.vars.is_empty())
                && !d.stack.is_empty()
        });
        let stop = d.stop.clone().unwrap();
        assert_eq!(stop.reason, "breakpoint");
        assert!(
            stop.thread > 1,
            "a coroutine task is a thread of its own: {stop:?}"
        );
        assert_eq!((d.stack[0].name.as_str(), d.stack[0].line), ("brain", 6));
        assert_eq!(d.stack[0].path, PATH);
        assert!(
            d.stack.iter().any(|f| f.name == "run"),
            "the caller is on the stack: {:?}",
            d.stack
        );
        assert!(
            d.threads.len() >= 3,
            "main thread plus the tasks: {:?}",
            d.threads
        );
        let locals = d
            .scopes
            .iter()
            .find(|s| s.name == "Locals")
            .expect("locals scope");
        assert!(
            locals.vars.iter().any(|v| v.name == "a" && v.value == "11"),
            "{locals:?}"
        );
        // the adapter verified the breakpoint
        assert!(d.verified.contains(&(PATH.to_string(), 6)));
        // watch and REPL evaluate in the selected frame
        d.add_watch("a + 1");
        d.repl("n * 2");
        until(&mut d, "the evaluations", |d| {
            d.watches[0].1 == "12" && d.repl[0].output.as_deref() == Some("20")
        });
        // step over runs to the next line (7 is `wait`, the task is back at 8 or later)
        d.step_over();
        assert_eq!(d.state, State::Running);
        until(&mut d, "the step", |d| {
            d.state == State::Stopped && !d.stack.is_empty()
        });
        assert_eq!(d.stop.as_ref().unwrap().reason, "step");
        assert!(d.stack[0].line > 6, "{:?}", d.stack[0]);
        // remove the breakpoint, continue: the game runs on
        assert!(!d.toggle_breakpoint(PATH, 6));
        d.continue_();
        std::thread::sleep(Duration::from_millis(80));
        d.poll();
        assert_eq!(d.state, State::Running);
        d.disconnect();
        assert_eq!(d.state, State::Disconnected);
    }

    #[test]
    fn the_repl_answers_while_the_game_runs_and_without_one() {
        let mut d = Debugger::default();
        d.repl("1 + 1");
        assert!(!d.repl[0].ok);
        assert!(
            d.repl[0]
                .output
                .as_deref()
                .unwrap()
                .contains("not attached")
        );
        let game = fixture::start(&src(), PATH, &["idle"], 0.01).unwrap();
        d.connect(&game.addr).unwrap();
        d.repl("2 + 3");
        until(&mut d, "the answer", |d| d.repl[1].output.is_some());
        assert!(d.repl[1].ok, "{:?}", d.repl[1]);
        assert_eq!(d.repl[1].output.as_deref(), Some("5"));
        d.repl("nope(");
        until(&mut d, "the error", |d| d.repl[2].output.is_some());
        assert!(!d.repl[2].ok);
        d.disconnect();
    }

    #[test]
    fn a_breakpoint_on_a_blank_line_lands_on_the_next_line_with_code() {
        let game = fixture::start(&src(), PATH, &["idle"], 0.01).unwrap();
        let mut d = Debugger::default();
        d.connect(&game.addr).unwrap();
        d.toggle_breakpoint(PATH, 2); // the blank line after `use`
        until(&mut d, "the move", |d| !d.has_breakpoint(PATH, 2));
        assert_eq!(d.breakpoint_count(), 1);
        d.disconnect();
    }

    #[test]
    fn connecting_to_nothing_is_an_error_and_not_a_crash() {
        let mut d = Debugger::default();
        assert!(d.connect("127.0.0.1:1").is_err());
        assert_eq!(d.state, State::Disconnected);
    }
}
