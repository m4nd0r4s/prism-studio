//! Spike (d), the IOSurface part: a minimal feasibility check of **sharing one GPU-capable
//! surface between two processes on macOS**, with raw FFI and no crates.
//!
//! The Studio process creates a 1920x1080 BGRA `IOSurface` and publishes its global id; a child
//! process (standing for the game) looks it up by id, locks it, writes a frame counter and a pattern
//! into it; the Studio reads it back. This is the CPU-visible half of the real design; the GPU half
//! (a `MTLTexture` made from the same surface in each process, and wgpu's
//! `create_texture_from_hal`) is analysed in docs/spikes.md.
//!
//! `cargo run -p spike_d_iosurface --release`
#![allow(non_camel_case_types, non_upper_case_globals)]
use std::ffi::c_void;
use std::process::Command;
use std::time::Instant;

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFNumberRef = *const c_void;
type IOSurfaceRef = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFNumberCreate(alloc: *const c_void, the_type: isize, value: *const c_void) -> CFNumberRef;
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        n: isize,
        key_cb: *const c_void,
        value_cb: *const c_void,
    ) -> CFDictionaryRef;
    fn CFRelease(cf: CFTypeRef);
}

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    static kIOSurfaceWidth: CFStringRef;
    static kIOSurfaceHeight: CFStringRef;
    static kIOSurfaceBytesPerElement: CFStringRef;
    static kIOSurfacePixelFormat: CFStringRef;
    static kIOSurfaceIsGlobal: CFStringRef;
    fn IOSurfaceCreate(props: CFDictionaryRef) -> IOSurfaceRef;
    fn IOSurfaceGetID(s: IOSurfaceRef) -> u32;
    fn IOSurfaceLookup(id: u32) -> IOSurfaceRef;
    fn IOSurfaceLock(s: IOSurfaceRef, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceUnlock(s: IOSurfaceRef, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceGetBaseAddress(s: IOSurfaceRef) -> *mut u8;
    fn IOSurfaceGetBytesPerRow(s: IOSurfaceRef) -> usize;
    fn IOSurfaceGetAllocSize(s: IOSurfaceRef) -> usize;
}

const W: i32 = 1920;
const H: i32 = 1080;
const K_CF_NUMBER_SINT32: isize = 3;

fn num(v: i32) -> CFNumberRef {
    unsafe { CFNumberCreate(std::ptr::null(), K_CF_NUMBER_SINT32, (&v as *const i32).cast()) }
}

fn create(global: bool) -> IOSurfaceRef {
    unsafe {
        let mut keys: Vec<CFTypeRef> = vec![kIOSurfaceWidth, kIOSurfaceHeight, kIOSurfaceBytesPerElement, kIOSurfacePixelFormat];
        // 'BGRA' = 0x42475241
        let mut vals: Vec<CFTypeRef> = vec![num(W), num(H), num(4), num(0x4247_5241)];
        if global {
            keys.push(kIOSurfaceIsGlobal);
            vals.push(kCFBooleanTrue);
        }
        let d = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            vals.as_ptr(),
            keys.len() as isize,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        );
        let s = IOSurfaceCreate(d);
        CFRelease(d);
        s
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--child") {
        child(args[2].parse().unwrap());
        return;
    }
    // Without the global flag the id cannot be looked up from another process.
    for global in [false, true] {
        let s = create(global);
        assert!(!s.is_null());
        let id = unsafe { IOSurfaceGetID(s) };
        let size = unsafe { IOSurfaceGetAllocSize(s) };
        // Fill with a known pattern.
        unsafe {
            IOSurfaceLock(s, 0, std::ptr::null_mut());
            let base = IOSurfaceGetBaseAddress(s);
            for i in 0..16 {
                *base.add(i) = 0xA0 + i as u8;
            }
            IOSurfaceUnlock(s, 0, std::ptr::null_mut());
        }
        let t = Instant::now();
        let out = Command::new(std::env::current_exe().unwrap()).args(["--child", &id.to_string()]).output().unwrap();
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        let text = String::from_utf8_lossy(&out.stdout);
        println!("SPIKE_D_IOSURFACE global={global} id={id} alloc={} MiB; child (spawn + lookup + write) {ms:.0} ms: {}", size >> 20, text.trim());
        if global {
            // What the child wrote is visible here: the memory is the same.
            unsafe {
                IOSurfaceLock(s, 1, std::ptr::null_mut()); // read-only
                let base = IOSurfaceGetBaseAddress(s);
                let stride = IOSurfaceGetBytesPerRow(s);
                let px = |x: usize, y: usize| std::slice::from_raw_parts(base.add(y * stride + x * 4), 4).to_vec();
                println!("SPIKE_D_IOSURFACE parent reads what the child wrote: frame counter byte0={:#04x}, pixel(100,50)={:02x?}", px(0, 0)[0], px(100, 50));
                IOSurfaceUnlock(s, 1, std::ptr::null_mut());
                // The cost of a CPU copy of one frame out of the surface (the frame-stream path's floor).
                let mut dst = vec![0u8; stride * H as usize];
                IOSurfaceLock(s, 1, std::ptr::null_mut());
                let t = Instant::now();
                for _ in 0..100 {
                    std::ptr::copy_nonoverlapping(base, dst.as_mut_ptr(), dst.len());
                }
                let per = t.elapsed().as_secs_f32() * 1000.0 / 100.0;
                IOSurfaceUnlock(s, 1, std::ptr::null_mut());
                println!("SPIKE_D_IOSURFACE memcpy of one 1080p BGRA frame: {per:.2} ms ({:.1} GB/s)", dst.len() as f32 / per / 1e6);
            }
        }
        unsafe { CFRelease(s) };
    }
}

fn child(id: u32) {
    unsafe {
        let s = IOSurfaceLookup(id);
        if s.is_null() {
            println!("lookup FAILED: the id is not visible to another process");
            return;
        }
        IOSurfaceLock(s, 0, std::ptr::null_mut());
        let base = IOSurfaceGetBaseAddress(s);
        let first: Vec<u8> = std::slice::from_raw_parts(base, 4).to_vec();
        *base = 0x2a; // a frame counter
        let stride = IOSurfaceGetBytesPerRow(s);
        let p = base.add(50 * stride + 100 * 4);
        for (i, v) in [0x10u8, 0x20, 0x30, 0xff].iter().enumerate() {
            *p.add(i) = *v;
        }
        IOSurfaceUnlock(s, 0, std::ptr::null_mut());
        println!("lookup ok, saw the parent's bytes {first:02x?}, wrote a counter and a pixel");
        CFRelease(s);
    }
}
