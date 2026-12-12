//! The hub's Open… and New… flows through the real systems (`poll`, `apply_commands`) on a real
//! multithreaded Bevy schedule: the regression test for the freeze.
//!
//! The freeze: the dialog was asked *inside* the system that applies commands (`rfd`'s blocking
//! API), which on macOS waits for the main thread while the main thread waits for the system. Here
//! the dialog is a fake that stays pending until the test releases it, so a system that waits for
//! its answer never returns from `app.update()`; a watchdog turns that hang into a failure that
//! names the cause. The fake is asked from the IO task pool like the native one.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker as TaskWaker};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_prism::inspector::InspectorUiCommand;
use prism_studio::commands::StudioCommand;
use prism_studio::dialogs::{DialogBackend, DialogKind};
use prism_studio::hub;
use prism_studio::model::Studio;
use prism_studio::{apply_commands, poll};
use prism_studio_core::Waker;

/// A dialog the test answers by hand.
#[derive(Clone, Default)]
struct Gate(Arc<Mutex<GateState>>);

#[derive(Default)]
struct GateState {
    answer: Option<Option<PathBuf>>,
    waker: Option<TaskWaker>,
    asked: Vec<DialogKind>,
}

impl Gate {
    fn answer(&self, p: Option<PathBuf>) {
        let mut g = self.0.lock().unwrap();
        g.answer = Some(p);
        if let Some(w) = g.waker.take() {
            w.wake();
        }
    }
    fn asked(&self) -> Vec<DialogKind> {
        self.0.lock().unwrap().asked.clone()
    }
    fn backend(&self) -> DialogBackend {
        let gate = self.clone();
        DialogBackend::new(move |kind| {
            gate.0.lock().unwrap().asked.push(kind);
            Box::pin(Wait(gate.clone()))
        })
    }
}

struct Wait(Gate);

impl Future for Wait {
    type Output = Option<PathBuf>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut g = (self.0).0.lock().unwrap();
        match g.answer.take() {
            Some(a) => Poll::Ready(a),
            None => {
                g.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

fn app(config: &Path, gate: &Gate) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_message::<StudioCommand>()
        .add_message::<InspectorUiCommand>()
        .add_systems(Update, (poll, apply_commands).chain());
    let mut studio = Studio::new(Some(config.to_path_buf()), Waker::new(|| {}));
    studio.dialogs = gate.backend();
    app.insert_resource(studio);
    // The task pools are created by the plugin on `finish`; run it like `App::run` does.
    app.finish();
    app.cleanup();
    app
}

fn studio(app: &App) -> &Studio {
    app.world().resource::<Studio>()
}

/// Runs `f` on a thread and fails if it does not finish: a hang is the bug.
fn within<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(v) => v,
        Err(mpsc::RecvTimeoutError::Timeout) => panic!(
            "{what}: a frame never finished (a system is waiting for a dialog or a project: the hub freeze)"
        ),
        // The closure panicked: show its message.
        Err(mpsc::RecvTimeoutError::Disconnected) => match handle.join() {
            Err(e) => std::panic::resume_unwind(e),
            Ok(()) => unreachable!("the closure ended without a value"),
        },
    }
}

/// Frames until `cond`, or the test fails.
fn frames_until(app: &mut App, what: &str, cond: impl Fn(&Studio) -> bool) -> u32 {
    let start = Instant::now();
    let mut n = 0;
    while !cond(studio(app)) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "gave up waiting for: {what}"
        );
        app.update();
        n += 1;
        std::thread::sleep(Duration::from_millis(2));
    }
    n
}

fn fixture(dir: &Path) -> PathBuf {
    let root = dir.join("demo");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(
        root.join("Prism.toml"),
        "format = 1\n[project]\nname = \"demo\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    root
}

#[test]
fn open_from_the_hub_does_not_block_a_frame() {
    within("open", || {
        let dir = tempfile::tempdir().unwrap();
        let root = fixture(dir.path());
        let gate = Gate::default();
        let mut app = app(&dir.path().join("config"), &gate);

        app.world_mut()
            .write_message(StudioCommand::OpenProjectDialog);
        // The frame that handles the command returns while the dialog is still open.
        app.update();
        let n = frames_until(&mut app, "the dialog to be asked", |_| {
            !gate.asked().is_empty()
        });
        assert!(n < 10_000);
        assert_eq!(gate.asked(), vec![DialogKind::OpenProject]);

        // While it is open the window keeps running frames and shows what it waits for.
        for _ in 0..20 {
            app.update();
            std::thread::sleep(Duration::from_millis(2));
        }
        let s = studio(&app);
        assert!(s.busy() && !s.is_open());
        assert!(hub::busy_text(s).unwrap().contains("file dialog"));
        // A second click while the dialog is open does not open a second one.
        app.world_mut()
            .write_message(StudioCommand::OpenProjectDialog);
        app.update();
        assert_eq!(gate.asked().len(), 1);

        // The user picks the folder: the project opens in the background and the hub follows.
        gate.answer(Some(root.clone()));
        frames_until(&mut app, "the project to open", |s| s.is_open());
        let s = studio(&app);
        assert!(!s.busy());
        assert_eq!(s.session().unwrap().name(), "demo");
        assert_eq!(s.recents.entries()[0].name, "demo");
    });
}

#[test]
fn new_from_the_hub_does_not_block_a_frame() {
    within("new", || {
        let dir = tempfile::tempdir().unwrap();
        let gate = Gate::default();
        let mut app = app(&dir.path().join("config"), &gate);
        let target = dir.path().join("fresh_game");

        app.world_mut()
            .write_message(StudioCommand::NewProjectDialog);
        app.update();
        frames_until(&mut app, "the dialog to be asked", |_| {
            !gate.asked().is_empty()
        });
        assert_eq!(gate.asked(), vec![DialogKind::NewProject]);
        for _ in 0..20 {
            app.update();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(studio(&app).busy() && !studio(&app).is_open());
        assert!(
            !target.exists(),
            "nothing is created before the user answers"
        );

        gate.answer(Some(target.clone()));
        frames_until(&mut app, "the project to be created and opened", |s| {
            s.is_open()
        });
        assert!(target.join("Prism.toml").is_file());
        assert!(target.join("Cargo.toml").is_file());
        assert_eq!(studio(&app).session().unwrap().name(), "fresh_game");
        assert!(!studio(&app).busy());
        // a new project names its main scene
        assert_eq!(
            studio(&app).session().unwrap().main_scene(),
            Some("scenes/levels/main.scene.ron")
        );
    });
}

#[test]
fn cancelling_the_dialog_returns_to_the_hub() {
    within("cancel", || {
        let dir = tempfile::tempdir().unwrap();
        let gate = Gate::default();
        let mut app = app(&dir.path().join("config"), &gate);
        app.world_mut()
            .write_message(StudioCommand::OpenProjectDialog);
        app.update();
        frames_until(&mut app, "the dialog to be asked", |_| {
            !gate.asked().is_empty()
        });
        assert!(studio(&app).busy());
        gate.answer(None);
        frames_until(&mut app, "the hub to be free again", |s| !s.busy());
        let s = studio(&app);
        assert!(
            !s.is_open() && s.notice.is_none(),
            "a cancel is not an error"
        );
        // And a new dialog can be asked.
        app.world_mut()
            .write_message(StudioCommand::NewProjectDialog);
        app.update();
        frames_until(&mut app, "the second dialog", |_| gate.asked().len() == 2);
    });
}

#[test]
fn a_project_that_does_not_open_says_why_and_frees_the_hub() {
    within("bad open", || {
        let dir = tempfile::tempdir().unwrap();
        let gate = Gate::default();
        let mut app = app(&dir.path().join("config"), &gate);
        app.world_mut()
            .write_message(StudioCommand::OpenProject(dir.path().join("nothing")));
        app.update();
        frames_until(&mut app, "the failed open to be reported", |s| {
            !s.busy() && s.notice.is_some()
        });
        assert!(!studio(&app).is_open());
    });
}
