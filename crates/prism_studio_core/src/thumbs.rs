//! Thumbnails (S3, I5), made off the main thread and cached on disk.
//!
//! A texture's thumbnail is the image itself, downscaled to fit [`SIZE`] px; the other kinds are
//! described in [`crate::previews`] (cards, waveforms, and the images the Studio renders). They are
//! kept in `.prism/thumbs/<key>.png` (or `.json` for a card). **The key is a content hash**
//! ([`crate::previews::plan`]: the file's own hash plus those of its dependencies), so a rename or
//! a move finds the same thumbnail, an edit of the file or of anything it uses makes a new one,
//! and bumping [`crate::previews::VERSION`] invalidates every cached thumbnail when the way they
//! are made changes. Nothing here is ever committed (`.prism/` is ignored).
//!
//! [`Thumbnailer`] owns two worker threads. [`Thumbnailer::request`] queues a texture;
//! [`Thumbnailer::want`] says which hashes are still on screen, and queued work for anything else
//! is dropped, so scrolling fast through thousands of textures never builds a backlog; the
//! newest request is served first. [`Thumbnailer::poll`] collects what finished (RGBA pixels, ready
//! for a GPU image), and the [`Waker`] is called so a sleeping UI draws a frame for it.
//!
//! Only PNG and JPEG are decoded; `.ktx2`, `.hdr` and `.exr` have no preview yet and say so
//! (a failure with a reason, which the UI shows as the kind's icon and a tooltip).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use crate::previews::Card;
use crate::util::write_atomic;
use crate::wake::Waker;

/// The longest side of a thumbnail, px.
pub const SIZE: u32 = 128;
/// The cache keeps at most this many files.
pub const MAX_FILES: usize = 6000;
/// Source files bigger than this are not decoded for a preview (bytes).
pub const MAX_SOURCE: u64 = 96 * 1024 * 1024;

/// A finished thumbnail: RGBA8 pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumb {
    /// Width, px.
    pub width: u32,
    /// Height, px.
    pub height: u32,
    /// `width * height * 4` bytes, straight alpha.
    pub rgba: Arc<Vec<u8>>,
}

/// What a thumbnail is: a picture or a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    /// RGBA pixels.
    Image(Thumb),
    /// An icon and a few lines.
    Card(Card),
}

/// What one request ended as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// The key it was requested under.
    pub hash: String,
    /// The preview, or why there is none ([`MISS`]: only the cache was asked and it has none).
    pub result: Result<Preview, String>,
}

/// The reason of a [`Make::Cached`] request the cache could not answer: the Studio renders it.
pub const MISS: &str = "not cached";

/// What a request asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Make {
    /// A texture: the image, scaled down.
    Image,
    /// The card of a data asset.
    Data,
    /// The mini code card of a script.
    Script,
    /// The card of an input map.
    Input,
    /// The card of a shader graph.
    Graph,
    /// The waveform over the spectrogram of a `.wav` or `.ogg`.
    Wave,
    /// A package kind's picture: the image (the source), cropped from its top left to the
    /// `(w, h)` of the field `cell` of the file `of` (a sprite sheet's first frame).
    Frame { of: PathBuf, cell: Option<String> },
    /// Only what the cache has (a picture the Studio rendered before); [`MISS`] otherwise.
    Cached,
    /// Writes a picture the Studio rendered into the cache (nothing is reported back).
    Store(Thumb),
}

/// The cache file of a key, inside `dir` (`.prism/thumbs`).
pub fn cache_path(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.png"))
}

/// The cache file of a card.
pub fn card_path(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.json"))
}

/// Writes a picture into the cache (best effort: a read-only checkout only misses the cache).
pub fn store(cache_dir: &Path, key: &str, t: &Thumb) {
    if std::fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let mut png = Vec::new();
    use image::ImageEncoder;
    let enc = image::codecs::png::PngEncoder::new(&mut png);
    if enc
        .write_image(
            t.rgba.as_slice(),
            t.width,
            t.height,
            image::ExtendedColorType::Rgba8,
        )
        .is_ok()
    {
        let _ = write_atomic(&cache_path(cache_dir, key), &png);
    }
}

/// Reads a cached picture.
pub fn cached(cache_dir: &Path, key: &str) -> Option<Thumb> {
    image::open(cache_path(cache_dir, key))
        .ok()
        .map(|i| from_rgba(i.into_rgba8()))
}

/// Keeps the cache from growing for ever: the oldest files go once there are more than `max`.
pub fn trim(cache_dir: &Path, max: usize) -> usize {
    let Ok(rd) = std::fs::read_dir(cache_dir) else {
        return 0;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file()
                .then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), e.path()))
        })
        .collect();
    if files.len() <= max {
        return 0;
    }
    files.sort();
    let drop = files.len() - max;
    for (_, p) in files.iter().take(drop) {
        let _ = std::fs::remove_file(p);
    }
    drop
}

/// Whether a file name is a format a thumbnail can be made of.
pub fn supported(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg"].iter().any(|e| lower.ends_with(e))
}

/// Why a file has no preview, when [`supported`] says so.
pub fn unsupported_reason(path: &str) -> String {
    let ext = path.rsplit('.').next().unwrap_or("this format");
    format!("no preview for .{ext} yet")
}

fn from_rgba(img: image::RgbaImage) -> Thumb {
    Thumb {
        width: img.width(),
        height: img.height(),
        rgba: Arc::new(img.into_raw()),
    }
}

/// Makes (or reads from the cache) the thumbnail of `src` under `hash`. The bool is whether it
/// came from the cache. A cache file that does not decode is made again.
pub fn render(src: &Path, cache_dir: &Path, hash: &str) -> Result<(Thumb, bool), String> {
    if let Some(t) = cached(cache_dir, hash) {
        return Ok((t, true));
    }
    let size = std::fs::metadata(src)
        .map_err(|e| format!("cannot read the file: {e}"))?
        .len();
    if size > MAX_SOURCE {
        return Err(format!(
            "too large to preview ({} MB)",
            size / (1024 * 1024)
        ));
    }
    let img = image::open(src).map_err(|e| format!("cannot decode the image: {e}"))?;
    // never enlarged: a 16 px icon stays 16 px
    let small = if img.width() <= SIZE && img.height() <= SIZE {
        img.into_rgba8()
    } else {
        img.thumbnail(SIZE, SIZE).into_rgba8()
    };
    let thumb = from_rgba(small);
    store(cache_dir, hash, &thumb);
    Ok((thumb, false))
}

/// Makes what a request asks for. The bool is whether it came from the cache.
fn make(
    kind: &Make,
    src: &Path,
    cache_dir: &Path,
    key: &str,
) -> Result<(Option<Preview>, bool), String> {
    let text = |what: &str| {
        std::fs::read_to_string(src).map_err(|e| format!("cannot read the {what}: {e}"))
    };
    let card = |build: &dyn Fn(&str) -> Card| -> Result<(Option<Preview>, bool), String> {
        if let Some(c) = std::fs::read_to_string(card_path(cache_dir, key))
            .ok()
            .and_then(|t| crate::previews::card_from_json(&t))
        {
            return Ok((Some(Preview::Card(c)), true));
        }
        let c = build(&text("file")?);
        if std::fs::create_dir_all(cache_dir).is_ok()
            && let Ok(j) = serde_json::to_string(&c)
        {
            let _ = write_atomic(&card_path(cache_dir, key), j.as_bytes());
        }
        Ok((Some(Preview::Card(c)), false))
    };
    match kind {
        Make::Image => render(src, cache_dir, key).map(|(t, c)| (Some(Preview::Image(t)), c)),
        Make::Cached => cached(cache_dir, key)
            .map(|t| (Some(Preview::Image(t)), true))
            .ok_or_else(|| MISS.to_string()),
        Make::Store(t) => {
            store(cache_dir, key.strip_prefix("store:").unwrap_or(key), t);
            Ok((None, false))
        }
        Make::Frame { of, cell } => {
            if let Some(t) = cached(cache_dir, key) {
                return Ok((Some(Preview::Image(t)), true));
            }
            let crop = match cell {
                Some(f) => std::fs::read_to_string(of)
                    .ok()
                    .and_then(|t| crate::previews::ron_pair(&t, f)),
                None => None,
            };
            let mut img = image::open(src).map_err(|e| format!("cannot decode the image: {e}"))?;
            if let Some((w, h)) = crop
                && w > 0
                && h > 0
            {
                img = img.crop_imm(0, 0, w.min(img.width()), h.min(img.height()));
            }
            let small = if img.width() <= SIZE && img.height() <= SIZE {
                img.into_rgba8()
            } else {
                img.thumbnail(SIZE, SIZE).into_rgba8()
            };
            let t = from_rgba(small);
            store(cache_dir, key, &t);
            Ok((Some(Preview::Image(t)), false))
        }
        Make::Data => card(&crate::previews::data_card),
        Make::Input => card(&crate::previews::input_card),
        Make::Graph => card(&crate::previews::graph_card),
        Make::Script => {
            let name = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            card(&|t| crate::previews::script_card(t, &name))
        }
        Make::Wave => {
            if let Some(t) = cached(cache_dir, key) {
                return Ok((Some(Preview::Image(t)), true));
            }
            let t = crate::sound::analysis::picture(
                &crate::sound::analysis::decode(src)?,
                SIZE,
                SIZE / 2,
            );
            store(cache_dir, key, &t);
            Ok((Some(Preview::Image(t)), false))
        }
    }
}

struct Job {
    hash: String,
    src: PathBuf,
    make: Make,
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    queued: HashSet<String>,
    done: Vec<Done>,
    stop: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake_workers: Condvar,
    cache_dir: PathBuf,
    waker: Option<Waker>,
    decoded: AtomicUsize,
    from_cache: AtomicUsize,
}

/// Makes thumbnails on two background threads.
pub struct Thumbnailer {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
    /// Hashes already finished or in flight, so they are not requested twice.
    seen: HashMap<String, ()>,
}

impl Thumbnailer {
    /// Starts the workers; thumbnails are cached in `cache_dir`.
    pub fn new(cache_dir: PathBuf, waker: Option<Waker>) -> Self {
        // the cache never grows without bound: the oldest files go (off the caller's thread)
        let dir = cache_dir.clone();
        let _ = std::thread::Builder::new()
            .name("prism-thumbs-trim".into())
            .spawn(move || {
                trim(&dir, MAX_FILES);
            });
        Self::with_workers(cache_dir, waker, 2)
    }

    fn with_workers(cache_dir: PathBuf, waker: Option<Waker>, workers: usize) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
            wake_workers: Condvar::new(),
            cache_dir,
            waker,
            decoded: AtomicUsize::new(0),
            from_cache: AtomicUsize::new(0),
        });
        let workers = (0..workers)
            .map(|i| {
                let shared = shared.clone();
                std::thread::Builder::new()
                    .name(format!("prism-thumbs-{i}"))
                    .spawn(move || work(&shared))
                    .expect("a thread")
            })
            .collect();
        Self {
            shared,
            workers,
            seen: HashMap::new(),
        }
    }

    /// Queues the texture at `src` under its content `hash`. A hash asked for before (done or on
    /// its way) is not queued again; use [`Thumbnailer::forget`] to ask again.
    pub fn request(&mut self, hash: &str, src: PathBuf) {
        self.request_make(hash, src, Make::Image);
    }

    /// Queues `what` for the file at `src` under `key`.
    pub fn request_make(&mut self, key: &str, src: PathBuf, what: Make) {
        if self.seen.insert(key.to_string(), ()).is_some() {
            return;
        }
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.queued.insert(key.to_string()) {
            q.jobs.push(Job {
                hash: key.to_string(),
                src,
                make: what,
            });
        }
        drop(q);
        self.shared.wake_workers.notify_one();
    }

    /// Writes a picture the Studio rendered into the cache, on a worker.
    pub fn store(&mut self, key: &str, t: Thumb) {
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.jobs.push(Job {
            hash: format!("store:{key}"),
            src: PathBuf::new(),
            make: Make::Store(t),
        });
        drop(q);
        self.shared.wake_workers.notify_one();
    }

    /// Drops queued work for any hash not in `wanted` (it scrolled out of view) so it can be asked
    /// for again later.
    pub fn want(&mut self, wanted: &HashSet<String>) {
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        let Queue { jobs, queued, .. } = &mut *q;
        let mut dropped = Vec::new();
        jobs.retain(|j| {
            let keep = matches!(j.make, Make::Store(_)) || wanted.contains(&j.hash);
            if !keep {
                queued.remove(&j.hash);
                dropped.push(j.hash.clone());
            }
            keep
        });
        drop(q);
        for h in dropped {
            self.seen.remove(&h);
        }
    }

    /// Forgets that `hash` was requested, so the next request queues it again.
    pub fn forget(&mut self, hash: &str) {
        self.seen.remove(hash);
    }

    /// What finished since the last call.
    pub fn poll(&mut self) -> Vec<Done> {
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut q.done)
    }

    /// Whether anything is queued or being made.
    pub fn busy(&self) -> bool {
        let q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        !q.jobs.is_empty() || !q.queued.is_empty()
    }

    /// How many images were decoded from their source, and how many thumbnails came from the
    /// cache, since the start.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.shared.decoded.load(Ordering::Relaxed),
            self.shared.from_cache.load(Ordering::Relaxed),
        )
    }
}

impl Drop for Thumbnailer {
    fn drop(&mut self) {
        {
            let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.stop = true;
            q.jobs.clear();
        }
        self.shared.wake_workers.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

fn work(shared: &Shared) {
    loop {
        let job = {
            let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if q.stop {
                    return;
                }
                // the newest request first: it is the one that is on screen now
                if let Some(job) = q.jobs.pop() {
                    break job;
                }
                q = shared
                    .wake_workers
                    .wait(q)
                    .unwrap_or_else(|e| e.into_inner());
            }
        };
        let silent = matches!(job.make, Make::Store(_));
        let result = make(&job.make, &job.src, &shared.cache_dir, &job.hash);
        let result = result.map(|(preview, cached)| {
            let counter = if cached {
                &shared.from_cache
            } else {
                &shared.decoded
            };
            counter.fetch_add(1, Ordering::Relaxed);
            preview
        });
        {
            let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.queued.remove(&job.hash);
            if !silent {
                q.done.push(Done {
                    hash: job.hash,
                    result: result.map(|p| p.expect("a request that is not a store has a preview")),
                });
            }
        }
        if let Some(w) = &shared.waker {
            w.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn png(path: &Path, w: u32, h: u32, rgb: [u8; 3]) {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb(rgb));
        img.save(path).unwrap();
    }

    fn wait_for(t: &mut Thumbnailer, n: usize) -> Vec<Done> {
        let start = Instant::now();
        let mut out = Vec::new();
        while out.len() < n {
            out.extend(t.poll());
            assert!(start.elapsed() < Duration::from_secs(20), "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
        out
    }

    #[test]
    fn a_thumbnail_fits_the_size_keeps_the_ratio_and_is_cached_under_the_hash() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("big.png");
        png(&src, 400, 200, [200, 30, 30]);
        let cache = dir.path().join("cache");
        let (t, cached) = render(&src, &cache, "abc123").unwrap();
        assert!(!cached);
        assert_eq!((t.width, t.height), (128, 64));
        assert_eq!(t.rgba.len(), 128 * 64 * 4);
        assert_eq!(&t.rgba[..4], &[200, 30, 30, 255]);
        let file = cache_path(&cache, "abc123");
        assert!(file.is_file(), "{file:?}");
        assert!(file.to_string_lossy().ends_with("abc123.png"));
        // the second time it is read from the cache, even if the source is gone (the key is the
        // content hash, not the path: a moved or renamed file finds it)
        std::fs::remove_file(&src).unwrap();
        let (t2, cached2) = render(&src, &cache, "abc123").unwrap();
        assert!(cached2);
        assert_eq!(t2, t);
    }

    #[test]
    fn a_new_hash_is_a_new_thumbnail_and_a_small_image_is_not_enlarged() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.png");
        let cache = dir.path().join("cache");
        png(&src, 32, 32, [10, 10, 10]);
        let (a, _) = render(&src, &cache, "h1").unwrap();
        assert_eq!((a.width, a.height), (32, 32));
        png(&src, 32, 32, [250, 250, 250]);
        let (stale, _) = render(&src, &cache, "h1").unwrap();
        assert_eq!(&stale.rgba[..3], &[10, 10, 10], "same hash, same thumbnail");
        let (fresh, cached) = render(&src, &cache, "h2").unwrap();
        assert!(!cached);
        assert_eq!(&fresh.rgba[..3], &[250, 250, 250]);
    }

    #[test]
    fn broken_sources_and_broken_cache_files_are_handled() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let bad = dir.path().join("bad.png");
        std::fs::write(&bad, "not an image").unwrap();
        let err = render(&bad, &cache, "bad").unwrap_err();
        assert!(err.contains("cannot decode"), "{err}");
        assert!(render(&dir.path().join("missing.png"), &cache, "m").is_err());
        // a cache file that does not decode is made again from the source
        let src = dir.path().join("ok.png");
        png(&src, 8, 8, [1, 2, 3]);
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache_path(&cache, "k"), "garbage").unwrap();
        let (t, cached) = render(&src, &cache, "k").unwrap();
        assert!(!cached);
        assert_eq!(&t.rgba[..3], &[1, 2, 3]);
        assert!(supported("a/b.PNG") && supported("x.jpeg") && !supported("x.ktx2"));
        assert_eq!(unsupported_reason("x.ktx2"), "no preview for .ktx2 yet");
    }

    #[test]
    fn the_worker_makes_each_hash_once_and_reuses_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let src = dir.path().join("t.png");
        png(&src, 64, 64, [9, 9, 9]);
        let mut t = Thumbnailer::new(cache.clone(), None);
        t.request("one", src.clone());
        t.request("one", src.clone()); // asked twice: made once
        let done = wait_for(&mut t, 1);
        assert_eq!(done[0].hash, "one");
        assert!(done[0].result.is_ok());
        assert_eq!(t.counts(), (1, 0));
        // a new Thumbnailer (a new session) takes it from the cache
        drop(t);
        let mut t = Thumbnailer::new(cache, None);
        t.request("one", src.clone());
        wait_for(&mut t, 1);
        assert_eq!(t.counts(), (0, 1));
        // a failure is reported with its reason
        t.request("nope", dir.path().join("none.png"));
        let done = wait_for(&mut t, 1);
        assert!(done[0].result.as_ref().unwrap_err().contains("cannot"));
    }

    #[test]
    fn work_that_scrolled_away_is_dropped_and_can_be_asked_for_again() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("t.png");
        png(&src, 16, 16, [9, 9, 9]);
        // no workers: the queue stays as it is, so it can be looked at
        let mut t = Thumbnailer::with_workers(dir.path().join("c"), None, 0);
        t.request("a", src.clone());
        t.request("b", src.clone());
        t.request("c", src.clone());
        let keep: HashSet<String> = ["b".to_string()].into();
        t.want(&keep);
        {
            let q = t.shared.queue.lock().unwrap();
            let left: Vec<&str> = q.jobs.iter().map(|j| j.hash.as_str()).collect();
            assert_eq!(left, ["b"]);
            assert!(q.queued.contains("b") && !q.queued.contains("a"));
        }
        assert!(t.busy());
        // a dropped hash can be requested again; a kept one is not queued twice
        t.request("a", src.clone());
        t.request("b", src);
        assert_eq!(t.shared.queue.lock().unwrap().jobs.len(), 2);
    }
}
