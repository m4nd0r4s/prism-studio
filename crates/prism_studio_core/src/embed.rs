//! The Studio's half of the embedded Game view (S13).
//!
//! [`Embed`] lives in [`crate::play::Play`] and has **one worker thread per run** (started with the
//! link, ended with it) that
//!
//! * waits for the game's `prism.hello` and checks it lists `frame.stream`;
//! * keeps the game's subscription equal to what the view *wants* ([`EmbedWant`]): when the size
//!   changes it makes a new shared-memory ring ([`prism_slp::frames`]), tells the game with
//!   `prism.frame.subscribe` and drops the old one; when the view is not embedded any more
//!   (pop-out) it says `prism.frame.unsubscribe` and the game's window is its own again;
//! * sends the forwarded input in batches (`prism.input`, one call per few milliseconds at most);
//! * wakes the UI when a frame is there.
//!
//! The UI reads with [`Embed::poll_frame`] (a copy out of the ring into its image) and writes with
//! [`Embed::send_input`]. Everything is measured: the delay of a picture since the game asked for
//! it, the frame rate, and the **input latency**: the time from sending a batch to seeing the
//! first picture the game drew after applying it ([`EmbedStats`]).

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prism_slp::Client;
use prism_slp::frames::{self, PixelFormat, Ring};
use prism_slp::input::{InputEvent, batch_to_json};
use serde_json::json;

use crate::wake::Waker;

/// What the Game view asks for. Equal values ask for the same thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmbedWant {
    /// The picture's size in pixels (the window's physical size).
    pub width: u32,
    pub height: u32,
    /// The window's scale factor: 1 for a fixed preset, the Studio's for *Fit*.
    pub scale: f32,
    /// The most pictures a second the game makes; 0 while the view is not on screen.
    pub fps: u32,
    /// The picture is shown in the Studio and the game's own window is hidden.
    pub embedded: bool,
}

impl Default for EmbedWant {
    fn default() -> Self {
        EmbedWant {
            width: 0,
            height: 0,
            scale: 1.0,
            fps: 60,
            embedded: true,
        }
    }
}

/// How the stream is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmbedStatus {
    /// No run, or the view is not embedded.
    Off,
    /// A run, waiting for the game's hello.
    Waiting,
    /// The game has no `frame.stream` (an older `StudioLink`, or none): its own window stays.
    Unsupported,
    /// The game is subscribed.
    Streaming,
    /// The last subscribe failed.
    Failed(String),
}

/// What was measured since the run started.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmbedStats {
    /// Pictures a second the Studio read (over the last second).
    pub fps: f32,
    /// Milliseconds from the game asking for a picture to the Studio holding it (last, mean).
    pub frame_ms: f32,
    pub frame_mean_ms: f32,
    /// Milliseconds from sending an input batch to the first picture drawn after it (last, mean).
    pub input_ms: Option<f32>,
    pub input_mean_ms: Option<f32>,
    pub frames: u64,
    /// Pictures the game made that the Studio never read (it was slower than the game).
    pub skipped: u64,
}

/// A picture the Studio just read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub frame: u64,
}

#[derive(Default)]
struct Inner {
    want: EmbedWant,
    status: Option<EmbedStatus>,
    ring: Option<Arc<Ring>>,
    /// Bumped each time the ring is replaced, so the reader starts again at frame 0.
    ring_gen: u64,
    /// What the game last said about its own window (`visible` in its answers).
    window_visible: Option<bool>,
    after: u64,
    read_gen: u64,
    stats: EmbedStats,
    window: VecDeque<Instant>,
    frame_sum: f64,
    input_sum: f64,
    input_n: u64,
    sent: VecDeque<(u64, Instant)>,
    input_samples: Vec<f32>,
    frame_samples: Vec<f32>,
}

/// See the module's docs.
pub struct Embed {
    inner: Arc<Mutex<Inner>>,
    tx: Mutex<Option<Sender<InputEvent>>>,
    wake: Waker,
}

impl Embed {
    pub fn new(wake: Waker) -> Self {
        Embed {
            inner: Arc::default(),
            tx: Mutex::new(None),
            wake,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sets what the view wants (cheap; the worker acts on a change).
    pub fn set_want(&self, want: EmbedWant) {
        self.lock().want = want;
    }

    pub fn want(&self) -> EmbedWant {
        self.lock().want
    }

    /// Whether the next run should hide the game's window from its first frame.
    pub fn wants_embedded(&self) -> bool {
        self.lock().want.embedded
    }

    pub fn status(&self) -> EmbedStatus {
        self.lock().status.clone().unwrap_or(EmbedStatus::Off)
    }

    /// Whether the game says its own window is hidden (`None`: it has not said).
    pub fn window_hidden(&self) -> Option<bool> {
        self.lock().window_visible.map(|v| !v)
    }

    pub fn stats(&self) -> EmbedStats {
        self.lock().stats.clone()
    }

    /// The input latencies measured so far, in milliseconds (for the check and for tuning).
    pub fn input_samples(&self) -> Vec<f32> {
        self.lock().input_samples.clone()
    }

    /// The delays of the pictures measured so far, in milliseconds.
    pub fn frame_samples(&self) -> Vec<f32> {
        self.lock().frame_samples.clone()
    }

    /// Forgets the measurements (call it when a view starts to be measured).
    pub fn reset_stats(&self) {
        let mut g = self.lock();
        g.stats = EmbedStats::default();
        g.window.clear();
        g.frame_sum = 0.0;
        g.input_sum = 0.0;
        g.input_n = 0;
        g.input_samples.clear();
        g.frame_samples.clear();
    }

    /// Queues an input event for the game (dropped unless a game is subscribed).
    pub fn send_input(&self, ev: InputEvent) {
        if let Some(tx) = self.tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(ev);
        }
    }

    /// Copies the newest picture, if there is one the caller has not read, into `out`
    /// (`width * height * 4` bytes in the ring's channel order).
    pub fn poll_frame(&self, out: &mut Vec<u8>) -> Option<FrameInfo> {
        let (ring, after, generation) = {
            let g = self.lock();
            let ring = g.ring.clone()?;
            let after = if g.read_gen == g.ring_gen { g.after } else { 0 };
            (ring, after, g.ring_gen)
        };
        let meta = ring.read_latest(after, out)?;
        let now = Instant::now();
        let mut g = self.lock();
        if g.ring_gen != generation {
            return None;
        }
        let skipped = meta.frame.saturating_sub(after).saturating_sub(1);
        g.read_gen = generation;
        g.after = meta.frame;
        g.stats.frames += 1;
        g.stats.skipped += if after == 0 { 0 } else { skipped };
        let ms = unix_us().saturating_sub(meta.captured_us) as f32 / 1000.0;
        g.stats.frame_ms = ms;
        g.frame_sum += ms as f64;
        g.stats.frame_mean_ms = (g.frame_sum / g.stats.frames as f64) as f32;
        if g.frame_samples.len() < 4000 {
            g.frame_samples.push(ms);
        }
        g.window.push_back(now);
        while g
            .window
            .front()
            .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(1))
        {
            g.window.pop_front();
        }
        g.stats.fps = g.window.len() as f32;
        // input sent before this picture was drawn is now on screen
        while let Some((seq, at)) = g.sent.front().copied() {
            if seq > meta.input_seq {
                break;
            }
            g.sent.pop_front();
            let ms = now.duration_since(at).as_secs_f32() * 1000.0;
            g.input_sum += ms as f64;
            g.input_n += 1;
            g.stats.input_ms = Some(ms);
            g.stats.input_mean_ms = Some((g.input_sum / g.input_n as f64) as f32);
            if g.input_samples.len() < 4000 {
                g.input_samples.push(ms);
            }
        }
        Some(FrameInfo {
            width: ring.width(),
            height: ring.height(),
            format: ring.format(),
            frame: meta.frame,
        })
    }

    /// Starts the worker for a new run. `stop` says when the run is over.
    pub fn start(&self, client: Client, stop: impl Fn() -> bool + Send + 'static) {
        {
            let mut g = self.lock();
            let want = g.want;
            *g = Inner::default();
            g.want = want;
            g.status = Some(EmbedStatus::Waiting);
        }
        let (tx, rx) = mpsc::channel();
        *self.tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let (inner, wake) = (self.inner.clone(), self.wake.clone());
        std::thread::Builder::new()
            .name("studio-embed".into())
            .spawn(move || worker(client, inner, rx, wake, stop))
            .ok();
    }

    /// The run ended: no picture, no input.
    pub fn end(&self) {
        *self.tx.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let mut g = self.lock();
        g.ring = None;
        g.status = Some(EmbedStatus::Off);
    }
}

fn unix_us() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

const CALL_TIMEOUT: Duration = Duration::from_secs(3);

fn note_visible(inner: &Mutex<Inner>, reply: &serde_json::Value) {
    if let Some(v) = reply.get("visible").and_then(serde_json::Value::as_bool) {
        inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .window_visible = Some(v);
    }
}

fn worker(
    client: Client,
    inner: Arc<Mutex<Inner>>,
    rx: Receiver<InputEvent>,
    wake: Waker,
    stop: impl Fn() -> bool,
) {
    let set = |f: &dyn Fn(&mut Inner)| f(&mut inner.lock().unwrap_or_else(|e| e.into_inner()));
    // 1. the hello
    let hello = loop {
        if stop() {
            return;
        }
        match client.hello(Duration::from_millis(500)) {
            Ok(h) => break h,
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    if !hello.capabilities.iter().any(|c| c == "frame.stream") {
        set(&|g| g.status = Some(EmbedStatus::Unsupported));
        wake.wake();
        return;
    }
    let format = if cfg!(target_os = "macos") {
        PixelFormat::Bgra8
    } else {
        PixelFormat::Rgba8
    };
    let mut applied: Option<EmbedWant> = None;
    let mut sized: Option<(u32, u32, f32)> = None;
    let (mut seq, mut woken, mut retry_at) = (0u64, 0u64, Instant::now());
    let mut batch: Vec<InputEvent> = Vec::new();
    while !stop() {
        // 2. the subscription follows the view
        let want = inner.lock().unwrap_or_else(|e| e.into_inner()).want;
        if applied != Some(want) && Instant::now() >= retry_at {
            if want.embedded && want.width > 0 && want.height > 0 {
                let size = (want.width, want.height, want.scale);
                let result = if sized != Some(size) {
                    let name = frames::new_name();
                    match Ring::create(&name, want.width, want.height, format) {
                        Ok(mut ring) => client
                            .call(
                                "prism.frame.subscribe",
                                json!({"name": name, "width": want.width, "height": want.height,
                                       "scale": want.scale, "fps": want.fps, "hide": true}),
                                CALL_TIMEOUT,
                            )
                            .map(|reply| {
                                note_visible(&inner, &reply);
                                ring.unlink();
                                let ring = Arc::new(ring);
                                set(&|g| {
                                    g.ring = Some(ring.clone());
                                    g.ring_gen += 1;
                                    g.after = 0;
                                });
                                sized = Some(size);
                            })
                            .map_err(|e| e.to_string()),
                        Err(e) => Err(format!("cannot make the frame ring: {e}")),
                    }
                } else {
                    client
                        .call(
                            "prism.frame.subscribe",
                            json!({"fps": want.fps, "hide": true}),
                            CALL_TIMEOUT,
                        )
                        .map(|reply| note_visible(&inner, &reply))
                        .map_err(|e| e.to_string())
                };
                match result {
                    Ok(()) => {
                        applied = Some(want);
                        set(&|g| g.status = Some(EmbedStatus::Streaming));
                    }
                    Err(e) => {
                        set(&|g| g.status = Some(EmbedStatus::Failed(e.clone())));
                        retry_at = Instant::now() + Duration::from_millis(750);
                    }
                }
            } else if !want.embedded {
                if applied.is_some_and(|a| a.embedded)
                    && let Ok(reply) =
                        client.call("prism.frame.unsubscribe", json!({}), CALL_TIMEOUT)
                {
                    note_visible(&inner, &reply);
                }
                sized = None;
                applied = Some(want);
                set(&|g| {
                    g.ring = None;
                    g.status = Some(EmbedStatus::Off);
                });
            }
            wake.wake();
        }
        // 3. input, in batches
        match rx.recv_timeout(Duration::from_millis(3)) {
            Ok(ev) => {
                batch.push(ev);
                while let Ok(ev) = rx.try_recv() {
                    batch.push(ev);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(3)),
        }
        if !batch.is_empty() {
            if applied.is_some_and(|a| a.embedded) && sized.is_some() {
                seq += 1;
                let sent = Instant::now();
                set(&|g| g.sent.push_back((seq, sent)));
                let events = std::mem::take(&mut batch);
                let _ = client.call("prism.input", batch_to_json(seq, &events), CALL_TIMEOUT);
            } else {
                batch.clear();
            }
        }
        // 4. a picture is there: wake the UI
        let ring = inner.lock().unwrap_or_else(|e| e.into_inner()).ring.clone();
        if let Some(ring) = ring {
            let latest = ring.latest();
            if latest != woken {
                woken = latest;
                wake.wake();
            }
        } else {
            woken = 0;
        }
    }
}
