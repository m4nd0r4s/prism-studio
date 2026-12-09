//! The native Open and New dialogs of the hub, asked **without ever blocking a system**.
//!
//! # The freeze this module exists for
//!
//! The first version called `rfd::FileDialog::pick_folder()` (the synchronous API) from the system
//! that applies commands. Bevy's multithreaded executor runs that system on a worker thread, and on
//! macOS `rfd` then does a `dispatch_sync` to the **main** thread to show the panel; the main thread
//! was parked inside the same schedule run, waiting for that very system. Neither could move: the
//! window froze the moment *Open…* or *New…* was clicked (a `sample` of the process shows the main
//! thread in `MultiThreadedExecutor::run`, the worker in `rfd::…::run_on_main` →
//! `dispatch_sync_f_slow`).
//!
//! # The rule
//!
//! **A system never waits for the user, a thread, or a slow disk.** The dialog is asked on the IO
//! task pool (`rfd`'s async API: the panel is a sheet on the window and the event loop keeps
//! running), its answer comes back through a channel that
//! [`Studio::poll`](crate::model::Studio::poll) reads every frame, and the hub shows what is going
//! on ("Waiting for the file dialog…") instead of looking dead.
//!
//! [`DialogBackend`] is the seam: the app uses [`DialogBackend::native`]; tests and the scripted
//! check put in a fake that answers with a path after a delay (or never), so the whole flow
//! (command → dialog → open/create → project) runs without a window server.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy::tasks::IoTaskPool;
use prism_studio_core::Waker;

/// Which dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    /// Pick the folder of an existing project.
    OpenProject,
    /// Choose a name and a place for a new project.
    NewProject,
}

/// What the user picked (`None`: cancelled).
pub type Picked = Option<PathBuf>;

/// A dialog in flight.
pub type PickFuture = Pin<Box<dyn Future<Output = Picked> + Send>>;

type Ask = dyn Fn(DialogKind) -> PickFuture + Send + Sync;

/// How a dialog is shown. It is called **on the IO task pool, inside the task**, never in a
/// system: the future it returns is what may take a long time.
#[derive(Resource, Clone)]
pub struct DialogBackend(Arc<Ask>);

impl DialogBackend {
    /// The operating system's dialog, through `rfd`'s async API.
    pub fn native() -> Self {
        Self::new(|kind| {
            Box::pin(async move {
                let handle = match kind {
                    DialogKind::OpenProject => {
                        rfd::AsyncFileDialog::new()
                            .set_title("Open a Prism project")
                            .pick_folder()
                            .await
                    }
                    DialogKind::NewProject => {
                        rfd::AsyncFileDialog::new()
                            .set_title("New Prism project: choose a name and a place")
                            .set_file_name("my_game")
                            .save_file()
                            .await
                    }
                };
                handle.map(|h| h.path().to_path_buf())
            })
        })
    }

    /// Any other way to answer (a fake in tests and in the scripted check).
    pub fn new(f: impl Fn(DialogKind) -> PickFuture + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    fn ask(&self, kind: DialogKind) -> PickFuture {
        (self.0)(kind)
    }
}

/// A dialog the user has not answered yet.
pub struct PendingDialog {
    /// Which.
    pub kind: DialogKind,
    rx: Mutex<Receiver<Picked>>,
}

impl PendingDialog {
    /// Starts the dialog on the IO task pool and returns at once. The answer is read with
    /// [`PendingDialog::try_answer`]; `wake` runs when it arrives so an idle event loop draws.
    pub fn start(kind: DialogKind, backend: &DialogBackend, wake: Waker) -> Self {
        let (tx, rx) = mpsc::channel();
        let backend = backend.clone();
        IoTaskPool::get()
            .spawn(async move {
                let picked = backend.ask(kind).await;
                let _ = tx.send(picked);
                wake.wake();
            })
            .detach();
        Self {
            kind,
            rx: Mutex::new(rx),
        }
    }

    /// `Some(answer)` once the user answered (or the dialog could not be shown: a cancel).
    pub fn try_answer(&self) -> Option<Picked> {
        match self.rx.lock().unwrap_or_else(|e| e.into_inner()).try_recv() {
            Ok(p) => Some(p),
            Err(mpsc::TryRecvError::Empty) => None,
            // The task died without answering: treat it as a cancel rather than wait forever.
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
        }
    }
}
