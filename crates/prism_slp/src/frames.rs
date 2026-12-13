//! The frame ring (S13): how the running game's picture reaches the Studio without a socket.
//!
//! The Studio **creates** a POSIX shared-memory object ([`Ring::create`]), the game **opens** it
//! by name ([`Ring::open`], told by `prism.frame.subscribe`) and writes each captured frame into
//! one of [`SLOTS`] slots; the Studio reads the newest ([`Ring::read_latest`]). Nothing blocks:
//! the writer never waits for the reader (a slow Studio drops frames, a torn read is detected by
//! the slot's sequence counter and retried), and the Studio unlinks the name as soon as the game
//! has the mapping ([`Ring::unlink`]), so a crash leaves nothing behind.
//!
//! This is the *frame stream* of the S0(d) verdict. The `IOSurface` GPU path would replace the
//! copy and keep this module's meta (frame number, capture time, input sequence).
//!
//! Layout: a 4 KiB header (magic, format, size, `latest`, one [`SlotHeader`] per slot), then the
//! slots, `width * height * 4` bytes each. Unix only: elsewhere `create` says *unsupported* and the
//! Game tab keeps its card.

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};

/// Slots in the ring: one being written, one being read, one in between.
pub const SLOTS: usize = 3;
const HEADER: usize = 4096;
const MAGIC: u64 = 0x5052_4953_4d46_5231; // "PRISMFR1"
#[cfg(unix)]
const PAGE: usize = 16384;

/// The pixel layout of a slot (what the swapchain gave the game).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Rgba8,
    Bgra8,
}

impl PixelFormat {
    #[cfg(unix)]
    fn code(self) -> u32 {
        match self {
            PixelFormat::Rgba8 => 0,
            PixelFormat::Bgra8 => 1,
        }
    }
    #[cfg(unix)]
    fn from_code(c: u32) -> Option<Self> {
        match c {
            0 => Some(PixelFormat::Rgba8),
            1 => Some(PixelFormat::Bgra8),
            _ => None,
        }
    }
}

/// What the game says about a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameMeta {
    /// 1, 2, 3 … in the order the game wrote them.
    pub frame: u64,
    /// Wall clock (microseconds since the epoch) when the game asked for the picture: the start of
    /// the capture; the Studio's `now - captured_us` is the delay of the whole stream.
    pub captured_us: u64,
    /// The newest `prism.input` batch the game had applied before this frame was drawn.
    pub input_seq: u64,
}

#[repr(C)]
struct SlotHeader {
    /// `2 * frame` when stable, `2 * frame + 1` while being written.
    seq: AtomicU64,
    frame: AtomicU64,
    captured_us: AtomicU64,
    input_seq: AtomicU64,
}

#[repr(C)]
struct Header {
    magic: AtomicU64,
    format: AtomicU64,
    width: AtomicU64,
    height: AtomicU64,
    /// The newest finished frame number (0: none yet).
    latest: AtomicU64,
    slots: [SlotHeader; SLOTS],
}

/// A mapped ring. The creator owns the name until [`Ring::unlink`] (or drop).
pub struct Ring {
    #[cfg_attr(not(unix), allow(dead_code))]
    base: *mut u8,
    #[cfg_attr(not(unix), allow(dead_code))]
    len: usize,
    #[cfg_attr(not(unix), allow(dead_code))]
    name: String,
    width: u32,
    height: u32,
    format: PixelFormat,
    #[cfg_attr(not(unix), allow(dead_code))]
    linked: bool,
}

// The mapping is plain shared memory accessed through atomics and bounded copies.
unsafe impl Send for Ring {}
unsafe impl Sync for Ring {}

fn frame_bytes(width: u32, height: u32) -> usize {
    width as usize * height as usize * 4
}

#[cfg(unix)]
fn total_len(width: u32, height: u32) -> usize {
    let n = HEADER + SLOTS * frame_bytes(width, height);
    n.div_ceil(PAGE) * PAGE
}

/// A fresh name that fits macOS's 31-character limit.
pub fn new_name() -> String {
    use std::sync::atomic::AtomicU32;
    static N: AtomicU32 = AtomicU32::new(0);
    format!(
        "/prism-{:x}-{:x}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(unix)]
impl Ring {
    /// Creates the object (the Studio side). `width` and `height` are the pixel size of every slot.
    pub fn create(name: &str, width: u32, height: u32, format: PixelFormat) -> io::Result<Ring> {
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err(io::Error::other("frame size out of range"));
        }
        let len = total_len(width, height);
        let cname = std::ffi::CString::new(name).map_err(io::Error::other)?;
        // SAFETY: plain libc calls on a name we own; every failure is checked.
        unsafe {
            let fd = libc::shm_open(
                cname.as_ptr(),
                libc::O_CREAT | libc::O_EXCL | libc::O_RDWR,
                0o600 as libc::c_uint,
            );
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::ftruncate(fd, len as libc::off_t) != 0 {
                let e = io::Error::last_os_error();
                libc::close(fd);
                libc::shm_unlink(cname.as_ptr());
                return Err(e);
            }
            let base = map(fd, len);
            libc::close(fd);
            let base = match base {
                Ok(b) => b,
                Err(e) => {
                    libc::shm_unlink(cname.as_ptr());
                    return Err(e);
                }
            };
            let ring = Ring {
                base,
                len,
                name: name.to_string(),
                width,
                height,
                format,
                linked: true,
            };
            let h = ring.header();
            h.format.store(format.code() as u64, Ordering::Relaxed);
            h.width.store(width as u64, Ordering::Relaxed);
            h.height.store(height as u64, Ordering::Relaxed);
            h.latest.store(0, Ordering::Relaxed);
            h.magic.store(MAGIC, Ordering::Release);
            Ok(ring)
        }
    }

    /// Opens an existing object (the game side).
    pub fn open(name: &str) -> io::Result<Ring> {
        let cname = std::ffi::CString::new(name).map_err(io::Error::other)?;
        // SAFETY: as in `create`.
        unsafe {
            let fd = libc::shm_open(cname.as_ptr(), libc::O_RDWR, 0);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let mut st: libc::stat = std::mem::zeroed();
            if libc::fstat(fd, &mut st) != 0 {
                let e = io::Error::last_os_error();
                libc::close(fd);
                return Err(e);
            }
            let len = st.st_size as usize;
            if len < HEADER {
                libc::close(fd);
                return Err(io::Error::other("the frame ring is too small"));
            }
            let base = map(fd, len);
            libc::close(fd);
            let base = base?;
            let h = &*(base as *const Header);
            let magic = h.magic.load(Ordering::Acquire);
            let format = PixelFormat::from_code(h.format.load(Ordering::Relaxed) as u32);
            let (w, hh) = (
                h.width.load(Ordering::Relaxed) as u32,
                h.height.load(Ordering::Relaxed) as u32,
            );
            let ok = format.is_some() && magic == MAGIC && total_len(w, hh) <= len;
            if !ok {
                libc::munmap(base as *mut libc::c_void, len);
                return Err(io::Error::other("not a frame ring"));
            }
            Ok(Ring {
                base,
                len,
                name: name.to_string(),
                width: w,
                height: hh,
                format: format.unwrap_or(PixelFormat::Rgba8),
                linked: false,
            })
        }
    }

    /// Removes the name: the mapping stays alive in both processes, nobody can open it again.
    pub fn unlink(&mut self) {
        if self.linked {
            if let Ok(c) = std::ffi::CString::new(self.name.as_str()) {
                // SAFETY: the name is ours.
                unsafe { libc::shm_unlink(c.as_ptr()) };
            }
            self.linked = false;
        }
    }
}

#[cfg(unix)]
unsafe fn map(fd: libc::c_int, len: usize) -> io::Result<*mut u8> {
    // SAFETY: the caller passes a valid descriptor of at least `len` bytes.
    let p = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            fd,
            0,
        )
    };
    if p == libc::MAP_FAILED {
        Err(io::Error::last_os_error())
    } else {
        Ok(p as *mut u8)
    }
}

#[cfg(not(unix))]
impl Ring {
    pub fn create(_: &str, _: u32, _: u32, _: PixelFormat) -> io::Result<Ring> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the frame ring needs a unix shared-memory object",
        ))
    }
    pub fn open(_: &str) -> io::Result<Ring> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the frame ring needs a unix shared-memory object",
        ))
    }
    pub fn unlink(&mut self) {}
}

impl Ring {
    fn header(&self) -> &Header {
        // SAFETY: the mapping is at least HEADER bytes, page aligned, and `Header` is atomics only.
        unsafe { &*(self.base as *const Header) }
    }

    fn slot_ptr(&self, slot: usize) -> *mut u8 {
        // SAFETY: `slot < SLOTS` and the mapping holds all slots (checked at open and create).
        unsafe {
            self.base
                .add(HEADER + slot * frame_bytes(self.width, self.height))
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn format(&self) -> PixelFormat {
        self.format
    }
    /// The bytes of one frame.
    pub fn frame_len(&self) -> usize {
        frame_bytes(self.width, self.height)
    }
    /// The newest finished frame number (0: none yet).
    pub fn latest(&self) -> u64 {
        self.header().latest.load(Ordering::Acquire)
    }

    /// Writes a frame (the game side). `pixels` must be exactly [`Ring::frame_len`] bytes.
    pub fn write(&self, pixels: &[u8], meta: FrameMeta) {
        assert_eq!(
            pixels.len(),
            self.frame_len(),
            "a frame is width*height*4 bytes"
        );
        let h = self.header();
        let slot = (meta.frame as usize) % SLOTS;
        let s = &h.slots[slot];
        s.seq.store(2 * meta.frame + 1, Ordering::Release);
        // SAFETY: the slot is inside the mapping and `pixels` has the slot's length.
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), self.slot_ptr(slot), pixels.len())
        };
        s.frame.store(meta.frame, Ordering::Relaxed);
        s.captured_us.store(meta.captured_us, Ordering::Relaxed);
        s.input_seq.store(meta.input_seq, Ordering::Relaxed);
        s.seq.store(2 * meta.frame, Ordering::Release);
        h.latest.store(meta.frame, Ordering::Release);
    }

    /// Copies the newest frame into `out` when it is newer than `after` (the Studio side).
    /// `None`: nothing new, or the slot was overwritten while it was read (the next call tries the
    /// newer one).
    pub fn read_latest(&self, after: u64, out: &mut Vec<u8>) -> Option<FrameMeta> {
        let h = self.header();
        let latest = h.latest.load(Ordering::Acquire);
        if latest == 0 || latest <= after {
            return None;
        }
        let slot = (latest as usize) % SLOTS;
        let s = &h.slots[slot];
        if s.seq.load(Ordering::Acquire) != 2 * latest {
            return None;
        }
        let meta = FrameMeta {
            frame: latest,
            captured_us: s.captured_us.load(Ordering::Relaxed),
            input_seq: s.input_seq.load(Ordering::Relaxed),
        };
        let n = self.frame_len();
        out.resize(n, 0);
        // SAFETY: the slot is inside the mapping; a concurrent writer is detected below.
        unsafe { std::ptr::copy_nonoverlapping(self.slot_ptr(slot), out.as_mut_ptr(), n) };
        std::sync::atomic::fence(Ordering::Acquire);
        (s.seq.load(Ordering::Acquire) == 2 * latest).then_some(meta)
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            self.unlink();
            // SAFETY: the mapping was made by `map` with this length and is not used afterwards.
            unsafe { libc::munmap(self.base as *mut libc::c_void, self.len) };
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_frame_written_by_one_mapping_is_read_by_the_other() {
        let name = new_name();
        let mut studio = Ring::create(&name, 4, 3, PixelFormat::Bgra8).expect("create");
        let game = Ring::open(&name).expect("open");
        studio.unlink();
        assert_eq!(
            (game.width(), game.height(), game.format()),
            (4, 3, PixelFormat::Bgra8)
        );
        let mut got = Vec::new();
        assert!(
            studio.read_latest(0, &mut got).is_none(),
            "nothing written yet"
        );
        for frame in 1..=5u64 {
            let px = vec![frame as u8; game.frame_len()];
            game.write(
                &px,
                FrameMeta {
                    frame,
                    captured_us: 1000 + frame,
                    input_seq: 7,
                },
            );
        }
        let meta = studio.read_latest(0, &mut got).expect("a frame");
        assert_eq!((meta.frame, meta.captured_us, meta.input_seq), (5, 1005, 7));
        assert!(got.iter().all(|b| *b == 5) && got.len() == 48);
        assert!(studio.read_latest(5, &mut got).is_none(), "already seen");
        // the name is gone: a late opener is refused
        assert!(Ring::open(&name).is_err());
    }

    #[test]
    fn a_reader_never_returns_a_torn_frame() {
        let name = new_name();
        let mut studio = Ring::create(&name, 64, 64, PixelFormat::Rgba8).expect("create");
        let game = Ring::open(&name).expect("open");
        studio.unlink();
        let writer = std::thread::spawn(move || {
            for frame in 1..=3000u64 {
                game.write(
                    &vec![(frame % 251) as u8; game.frame_len()],
                    FrameMeta {
                        frame,
                        ..Default::default()
                    },
                );
            }
        });
        let (mut seen, mut buf, mut after) = (0, Vec::new(), 0);
        loop {
            if let Some(m) = studio.read_latest(after, &mut buf) {
                let first = buf[0];
                assert!(buf.iter().all(|b| *b == first), "torn frame {}", m.frame);
                assert_eq!(first, (m.frame % 251) as u8);
                after = m.frame;
                seen += 1;
            }
            if writer.is_finished() && studio.latest() == after {
                break;
            }
        }
        writer.join().unwrap();
        assert!(seen > 0);
    }
}
