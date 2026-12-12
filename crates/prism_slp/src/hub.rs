//! The hub: where the game puts what the Studio may ask for. Cheap to write to from any thread,
//! and free when nobody watches.
//!
//! Logs and asset reloads are kept in rings (a Studio that attaches late still gets the last ones,
//! which is also how the last lines before a crash survive); the profiler keeps only the latest
//! sample. A watcher reads with a cursor per topic and sleeps on a condition variable.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use crate::model::{AssetReloaded, Hello, LogEvent, Sample};

/// How many log events the hub keeps.
pub const LOG_RING: usize = 5000;
/// How many asset reloads it keeps.
pub const ASSET_RING: usize = 256;

struct Ring<T> {
    next: u64,
    items: VecDeque<(u64, T)>,
    cap: usize,
}

impl<T: Clone> Ring<T> {
    fn new(cap: usize) -> Self {
        Self {
            next: 1,
            items: VecDeque::new(),
            cap,
        }
    }

    fn push(&mut self, item: T) -> u64 {
        let seq = self.next;
        self.next += 1;
        if self.items.len() == self.cap {
            self.items.pop_front();
        }
        self.items.push_back((seq, item));
        seq
    }

    fn since(&self, cursor: u64) -> Vec<(u64, T)> {
        self.items
            .iter()
            .filter(|(s, _)| *s > cursor)
            .cloned()
            .collect()
    }
}

struct Inner {
    logs: Ring<LogEvent>,
    assets: Ring<AssetReloaded>,
    profile: Option<(u64, Sample)>,
    profile_seq: u64,
}

/// A batch of what is new for a watcher.
#[derive(Default)]
pub struct Batch {
    pub logs: Vec<(u64, LogEvent)>,
    pub assets: Vec<(u64, AssetReloaded)>,
    pub profile: Option<(u64, Sample)>,
}

impl Batch {
    pub fn is_empty(&self) -> bool {
        self.logs.is_empty() && self.assets.is_empty() && self.profile.is_none()
    }
}

/// The cursors of a watcher: the last sequence number of each topic it has seen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cursor {
    pub log: u64,
    pub asset: u64,
    pub profile: u64,
}

/// See the module's docs.
pub struct Hub {
    inner: Mutex<Inner>,
    cv: Condvar,
    hello: Mutex<Option<Hello>>,
    watchers: AtomicUsize,
    enabled: AtomicBool,
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

impl Hub {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                logs: Ring::new(LOG_RING),
                assets: Ring::new(ASSET_RING),
                profile: None,
                profile_seq: 0,
            }),
            cv: Condvar::new(),
            hello: Mutex::new(None),
            watchers: AtomicUsize::new(0),
            enabled: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether a link is up (an event is worth making). Set by whoever starts the server.
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    /// How many event streams are open.
    pub fn watchers(&self) -> usize {
        self.watchers.load(Ordering::Relaxed)
    }

    pub(crate) fn watcher_joined(&self) {
        self.watchers.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn watcher_left(&self) {
        self.watchers.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn set_hello(&self, hello: Hello) {
        *self.hello.lock().unwrap_or_else(|e| e.into_inner()) = Some(hello);
    }

    pub fn hello(&self) -> Option<Hello> {
        self.hello.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn log(&self, event: LogEvent) {
        self.lock().logs.push(event);
        self.cv.notify_all();
    }

    pub fn asset_reloaded(&self, event: AssetReloaded) {
        self.lock().assets.push(event);
        self.cv.notify_all();
    }

    pub fn profile(&self, sample: Sample) {
        {
            let mut g = self.lock();
            g.profile_seq += 1;
            let seq = g.profile_seq;
            g.profile = Some((seq, sample));
        }
        self.cv.notify_all();
    }

    /// What is newer than `cursor`, moving the cursor on.
    pub fn take(&self, cursor: &mut Cursor) -> Batch {
        let g = self.lock();
        Self::collect(&g, cursor)
    }

    fn collect(g: &Inner, cursor: &mut Cursor) -> Batch {
        let logs = g.logs.since(cursor.log);
        if let Some((s, _)) = logs.last() {
            cursor.log = *s;
        }
        let assets = g.assets.since(cursor.asset);
        if let Some((s, _)) = assets.last() {
            cursor.asset = *s;
        }
        let profile = g.profile.filter(|(s, _)| *s > cursor.profile);
        if let Some((s, _)) = profile {
            cursor.profile = s;
        }
        Batch {
            logs,
            assets,
            profile,
        }
    }

    /// Like [`Hub::take`], but waits up to `timeout` for something new first.
    pub fn wait(&self, cursor: &mut Cursor, timeout: Duration) -> Batch {
        let mut g = self.lock();
        let mut probe = *cursor;
        if Self::collect(&g, &mut probe).is_empty() {
            g = self
                .cv
                .wait_timeout(g, timeout)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        Self::collect(&g, cursor)
    }

    /// The last `n` log events (what the game said before it went quiet).
    pub fn recent_logs(&self, n: usize) -> Vec<LogEvent> {
        let g = self.lock();
        let len = g.logs.items.len();
        g.logs
            .items
            .iter()
            .skip(len.saturating_sub(n))
            .map(|(_, e)| e.clone())
            .collect()
    }

    /// The newest sequence numbers, for a watcher that wants only what comes next.
    pub fn head(&self) -> Cursor {
        let g = self.lock();
        Cursor {
            log: g.logs.next - 1,
            asset: g.assets.next - 1,
            profile: g.profile_seq,
        }
    }
}

/// The hub of this process: the game has one, whoever writes to it.
pub fn hub() -> &'static Arc<Hub> {
    static HUB: OnceLock<Arc<Hub>> = OnceLock::new();
    HUB.get_or_init(|| Arc::new(Hub::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Level;

    #[test]
    fn a_watcher_sees_each_event_once_and_the_ring_forgets_the_oldest() {
        let hub = Hub::new();
        for i in 0..(LOG_RING + 10) {
            hub.log(LogEvent::new(Level::Info, "t", format!("m{i}")));
        }
        let mut c = Cursor::default();
        let b = hub.take(&mut c);
        assert_eq!(b.logs.len(), LOG_RING);
        assert_eq!(b.logs[0].1.message, "m10");
        assert!(hub.take(&mut c).is_empty());
        hub.log(LogEvent::new(Level::Warn, "t", "late"));
        let b = hub.take(&mut c);
        assert_eq!(b.logs.len(), 1);
        assert_eq!(b.logs[0].1.level, Level::Warn);
    }

    #[test]
    fn wait_returns_when_something_arrives_and_times_out_when_not() {
        let hub = Arc::new(Hub::new());
        let mut c = Cursor::default();
        let t = std::time::Instant::now();
        assert!(hub.wait(&mut c, Duration::from_millis(60)).is_empty());
        assert!(t.elapsed() >= Duration::from_millis(50));
        let h2 = hub.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            h2.profile(Sample::default());
        });
        let b = hub.wait(&mut c, Duration::from_secs(5));
        assert!(b.profile.is_some());
    }

    #[test]
    fn only_the_latest_profile_sample_is_kept() {
        let hub = Hub::new();
        hub.profile(Sample {
            frame: 1,
            ..Default::default()
        });
        hub.profile(Sample {
            frame: 2,
            ..Default::default()
        });
        let mut c = Cursor::default();
        assert_eq!(hub.take(&mut c).profile.unwrap().1.frame, 2);
    }
}
