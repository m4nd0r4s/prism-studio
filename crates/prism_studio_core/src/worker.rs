//! A request/response channel to one worker thread: the seam the editor's language services use
//! (analysis and diagnostics today; hover, completion, go to definition and references next).
//!
//! The rule it enforces: **the main thread never waits for a language service.** It sends, it keeps
//! drawing, and it applies what comes back when it comes back.
//!
//! * the service ([`Service`]) lives on the worker thread and is *made there* (`make` runs on the
//!   thread), so it need not be `Send` (Gobo's workspace holds `Rc`s);
//! * a **command** mutates the service (a document's new text, a file that changed). Commands are
//!   never dropped and run in the order they were sent, before any query sent after them. Every
//!   command moves the channel's [`version`](Worker::version) on;
//! * a **query** asks something of the service in a named [`Slot`] (`"analyse"`, `"hover"`). Only
//!   the latest query of a slot counts: an older one that has not started is skipped, one that
//!   is running is allowed to finish but its answer is dropped;
//! * a query is stamped with the version it was sent at. An answer whose version is no longer the
//!   current one (a command was sent since, the document it describes has changed) is **stale** and
//!   [`poll`](Worker::poll) drops it. The caller sends the query again when it wants the answer
//!   for the newer state;
//! * [`cancel`](Worker::cancel) forgets a slot's query: it is skipped if it has not started, the
//!   [`Cancel`] the service is given says so if it has, and its answer is dropped either way.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// A kind of query. The latest query of each slot is the only one that counts.
pub type Slot = &'static str;

/// What a [`Service`] is: state kept on the worker thread, changed by commands, asked by queries.
pub trait Service {
    /// A change of the service's state.
    type Command: Send + 'static;
    /// A question about the service's state.
    type Query: Send + 'static;
    /// What a query answers.
    type Answer: Send + 'static;

    /// Applies a command.
    fn command(&mut self, command: Self::Command);

    /// Answers a query. `cancel` turns true when the caller no longer wants the answer: a long
    /// query can stop early (its answer is dropped anyway).
    fn query(&mut self, query: Self::Query, cancel: &Cancel) -> Self::Answer;
}

/// Tells a running query that its answer is not wanted any more.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// Whether the caller cancelled (or superseded) the query.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The identity of one query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    /// Unique per channel, increasing.
    pub id: u64,
    /// The channel's [`version`](Worker::version) when the query was sent.
    pub version: u64,
}

/// An answer that is still wanted.
#[derive(Debug)]
pub struct Reply<A> {
    /// The slot of the query.
    pub slot: Slot,
    /// Which query this answers.
    pub ticket: Ticket,
    /// What it answers.
    pub answer: A,
}

/// How many queries ran, were skipped before they started and were dropped when they arrived.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Queries the service ran.
    pub ran: u64,
    /// Queries skipped without running (superseded or cancelled before they started).
    pub skipped: u64,
    /// Answers dropped on arrival: superseded, cancelled or stale (the state moved on).
    pub dropped: u64,
    /// Of those, answers dropped because the state had moved on.
    pub stale: u64,
}

enum Msg<S: Service> {
    Command(S::Command),
    Query {
        slot: Slot,
        ticket: Ticket,
        cancel: Cancel,
        query: S::Query,
    },
}

#[derive(Default)]
struct Shared {
    /// The latest query of each slot still wanted: `(ticket id, its cancel flag)`.
    wanted: Mutex<HashMap<Slot, (u64, Cancel)>>,
    ran: AtomicU64,
    skipped: AtomicU64,
}

/// The main thread's end of the channel to a service running on its own thread.
pub struct Worker<S: Service> {
    tx: Sender<Msg<S>>,
    rx: Receiver<Reply<S::Answer>>,
    shared: Arc<Shared>,
    next: u64,
    version: u64,
    dropped: u64,
    stale: u64,
}

impl<S: Service + 'static> Worker<S> {
    /// Starts the thread `name`; `make` runs on it and builds the service there.
    pub fn spawn(name: &str, make: impl FnOnce() -> S + Send + 'static) -> Worker<S> {
        let (tx, inbox) = channel::<Msg<S>>();
        let (outbox, rx) = channel::<Reply<S::Answer>>();
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                let mut service = make();
                // Everything waiting is taken at once and run in order, so a query that a later one
                // of its slot supersedes is skipped before it runs.
                while let Ok(first) = inbox.recv() {
                    let mut batch = vec![first];
                    while let Ok(m) = inbox.try_recv() {
                        batch.push(m);
                    }
                    for m in batch {
                        match m {
                            Msg::Command(c) => service.command(c),
                            Msg::Query {
                                slot,
                                ticket,
                                cancel,
                                query,
                            } => {
                                let wanted = theirs
                                    .wanted
                                    .lock()
                                    .expect("lock")
                                    .get(slot)
                                    .is_some_and(|(id, _)| *id == ticket.id);
                                if !wanted || cancel.is_cancelled() {
                                    theirs.skipped.fetch_add(1, Ordering::Relaxed);
                                    continue;
                                }
                                let answer = service.query(query, &cancel);
                                theirs.ran.fetch_add(1, Ordering::Relaxed);
                                if outbox
                                    .send(Reply {
                                        slot,
                                        ticket,
                                        answer,
                                    })
                                    .is_err()
                                {
                                    return;
                                }
                            }
                        }
                    }
                }
            })
            .expect("a worker thread");
        Worker {
            tx,
            rx,
            shared,
            next: 0,
            version: 0,
            dropped: 0,
            stale: 0,
        }
    }

    /// Sends a command: it changes the service's state and moves the [`version`](Self::version) on,
    /// so every answer to a query sent before it is stale.
    pub fn command(&mut self, command: S::Command) {
        self.version += 1;
        let _ = self.tx.send(Msg::Command(command));
    }

    /// Sends a query in `slot`; it supersedes the slot's earlier query. Returns its ticket.
    pub fn query(&mut self, slot: Slot, query: S::Query) -> Ticket {
        self.next += 1;
        let ticket = Ticket {
            id: self.next,
            version: self.version,
        };
        let cancel = Cancel::default();
        if let Some((_, old)) = self
            .shared
            .wanted
            .lock()
            .expect("lock")
            .insert(slot, (ticket.id, cancel.clone()))
        {
            old.0.store(true, Ordering::Relaxed);
        }
        let _ = self.tx.send(Msg::Query {
            slot,
            ticket,
            cancel,
            query,
        });
        ticket
    }

    /// Forgets the query of `slot`: it is skipped if it has not started, told to stop if it has,
    /// and its answer is dropped.
    pub fn cancel(&mut self, slot: Slot) {
        if let Some((_, c)) = self.shared.wanted.lock().expect("lock").remove(slot) {
            c.0.store(true, Ordering::Relaxed);
        }
    }

    /// Whether the query of `slot` has not been answered (or cancelled) yet.
    pub fn pending(&self, slot: Slot) -> bool {
        self.shared.wanted.lock().expect("lock").contains_key(slot)
    }

    /// Whether any slot has a query that has not been answered yet.
    pub fn busy(&self) -> bool {
        !self.shared.wanted.lock().expect("lock").is_empty()
    }

    /// The state version: how many commands were sent.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The answers that arrived and are still wanted: the latest of their slot, made for the
    /// current [version](Self::version). The others are dropped (counted in [`stats`](Self::stats)).
    pub fn poll(&mut self) -> Vec<Reply<S::Answer>> {
        let mut out = Vec::new();
        while let Ok(r) = self.rx.try_recv() {
            let mut wanted = self.shared.wanted.lock().expect("lock");
            let latest = wanted.get(r.slot).is_some_and(|(id, _)| *id == r.ticket.id);
            if !latest {
                self.dropped += 1;
                continue;
            }
            // the slot is answered, stale or not
            wanted.remove(r.slot);
            if r.ticket.version != self.version {
                self.dropped += 1;
                self.stale += 1;
                continue;
            }
            out.push(r);
        }
        out
    }

    /// What ran, what was skipped and what was dropped.
    pub fn stats(&self) -> Stats {
        Stats {
            ran: self.shared.ran.load(Ordering::Relaxed),
            skipped: self.shared.skipped.load(Ordering::Relaxed),
            dropped: self.dropped,
            stale: self.stale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    /// A service that is not `Send` (an `Rc`), keeps a number and is slow when told to be.
    struct Counter {
        n: Rc<std::cell::Cell<i64>>,
        slow: Duration,
    }

    enum Cmd {
        Add(i64),
        Slow(u64),
    }

    impl Service for Counter {
        type Command = Cmd;
        type Query = &'static str;
        type Answer = (i64, &'static str);

        fn command(&mut self, c: Cmd) {
            match c {
                Cmd::Add(k) => self.n.set(self.n.get() + k),
                Cmd::Slow(ms) => self.slow = Duration::from_millis(ms),
            }
        }

        fn query(&mut self, q: &'static str, cancel: &Cancel) -> (i64, &'static str) {
            let until = Instant::now() + self.slow;
            while Instant::now() < until && !cancel.is_cancelled() {
                std::thread::sleep(Duration::from_millis(2));
            }
            (self.n.get(), q)
        }
    }

    fn counter() -> Worker<Counter> {
        Worker::spawn("test-worker", || Counter {
            n: Rc::new(std::cell::Cell::new(0)),
            slow: Duration::ZERO,
        })
    }

    fn wait(w: &mut Worker<Counter>, slot: Slot) -> Vec<Reply<(i64, &'static str)>> {
        let t = Instant::now();
        let mut got = Vec::new();
        while w.pending(slot) && t.elapsed() < Duration::from_secs(5) {
            got.extend(w.poll());
            std::thread::sleep(Duration::from_millis(2));
        }
        got
    }

    #[test]
    fn commands_run_in_order_before_the_queries_sent_after_them() {
        let mut w = counter();
        w.command(Cmd::Add(2));
        w.command(Cmd::Add(3));
        w.query("a", "sum");
        let r = wait(&mut w, "a");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].answer, (5, "sum"));
    }

    #[test]
    fn a_busy_service_skips_the_queries_a_later_one_supersedes() {
        let mut w = counter();
        w.command(Cmd::Slow(100));
        w.query("a", "first");
        // the first query is running; these pile up behind it and only the last one runs
        std::thread::sleep(Duration::from_millis(20));
        w.query("a", "second");
        w.query("a", "third");
        w.query("a", "fourth");
        let r = wait(&mut w, "a");
        assert_eq!(r.len(), 1, "one answer survives");
        assert_eq!(r[0].answer.1, "fourth");
        let s = w.stats();
        // the first ran too (it was started: its answer is dropped), the second and third never did
        assert_eq!(s.skipped, 2);
        assert_eq!(s.dropped, 1);
    }

    #[test]
    fn slots_do_not_supersede_each_other() {
        let mut w = counter();
        w.query("hover", "h");
        w.query("complete", "c");
        let t = Instant::now();
        let mut got = Vec::new();
        while got.len() < 2 && t.elapsed() < Duration::from_secs(5) {
            got.extend(w.poll());
            std::thread::sleep(Duration::from_millis(2));
        }
        got.sort_by_key(|r| r.slot);
        assert_eq!(
            got.iter().map(|r| r.answer.1).collect::<Vec<_>>(),
            ["c", "h"]
        );
    }

    #[test]
    fn an_answer_for_an_older_version_is_dropped() {
        let mut w = counter();
        w.command(Cmd::Slow(60));
        let before = w.query("a", "old");
        // the state moves on while the query runs
        std::thread::sleep(Duration::from_millis(10));
        w.command(Cmd::Add(1));
        let r = wait(&mut w, "a");
        assert!(r.is_empty(), "the answer describes a state that is gone");
        assert_eq!(w.stats().stale, 1);
        assert!(!w.pending("a"), "the slot is free for the next query");
        // asked again, the answer is for the new state
        let after = w.query("a", "new");
        assert!(after.version > before.version);
        let r = wait(&mut w, "a");
        assert_eq!(r[0].answer, (1, "new"));
    }

    #[test]
    fn a_cancelled_query_is_skipped_or_dropped() {
        let mut w = counter();
        w.command(Cmd::Slow(200));
        w.query("a", "running");
        std::thread::sleep(Duration::from_millis(20));
        w.query("b", "waiting");
        w.cancel("a");
        w.cancel("b");
        assert!(!w.busy());
        std::thread::sleep(Duration::from_millis(100));
        assert!(w.poll().is_empty());
        // the running one saw the flag and stopped well before its 200 ms
        let t = Instant::now();
        w.query("c", "next");
        let r = wait(&mut w, "c");
        assert_eq!(r.len(), 1);
        assert!(t.elapsed() < Duration::from_millis(400));
    }

    #[test]
    fn the_caller_is_never_blocked_by_a_slow_service() {
        let mut w = counter();
        w.command(Cmd::Slow(300));
        let t = Instant::now();
        for _ in 0..1000 {
            w.command(Cmd::Add(1));
            w.query("a", "q");
            let _ = w.poll();
        }
        assert!(
            t.elapsed() < Duration::from_millis(100),
            "1000 sends took {:?}",
            t.elapsed()
        );
    }
}
