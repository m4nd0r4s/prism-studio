//! Measures the embedded Game view's stream without a window (S13): launches a game that links
//! `StudioLink` as the Studio would (`PRISM_EMBED=1`), subscribes at a size, reads pictures for a
//! few seconds, forwards key presses and reports the frame rate, the delay of a picture and the
//! input latency. Writes the last picture as a PNG.
//!
//! `cargo run --release -p prism_studio_core --example embed_probe -- <game exe> <cwd> [WxH] [seconds] [out.png]`

use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use prism_slp::frames::PixelFormat;
use prism_slp::input::InputEvent;
use prism_studio_core::Waker;
use prism_studio_core::embed::{Embed, EmbedStatus, EmbedWant};

fn percentile(v: &mut [f32], p: f32) -> f32 {
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() {
        return 0.0;
    }
    v[((v.len() as f32 * p) as usize).min(v.len() - 1)]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (exe, cwd) = (&args[1], &args[2]);
    let (w, h) = args
        .get(3)
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .unwrap_or((1280u32, 720u32));
    let secs: u64 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(6);
    let out = args.get(5).cloned();
    let port = prism_slp::free_port();
    let token = prism_slp::new_token();
    let mut child = Command::new(exe)
        .current_dir(cwd)
        .env(prism_slp::ENV_PORT, port.to_string())
        .env(prism_slp::ENV_TOKEN, &token)
        .env(prism_slp::ENV_PARENT, std::process::id().to_string())
        .env("PRISM_STUDIO", "1")
        .env("PRISM_EMBED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        // `PRISM_FPS_LOG=1` makes the game print its frame rate once a second: keep it
        .stderr(if std::env::var_os("PRISM_FPS_LOG").is_some() {
            Stdio::inherit()
        } else {
            Stdio::null()
        })
        .spawn()
        .expect("spawn the game");
    let stop = Arc::new(AtomicBool::new(false));
    let embed = Embed::new(Waker::new(|| {}));
    embed.set_want(EmbedWant {
        width: w,
        height: h,
        scale: 1.0,
        // `PROBE_FPS=120` asks for a faster stream (the Studio asks for the display's rate)
        fps: std::env::var("PROBE_FPS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60),
        embedded: true,
    });
    // `PROBE_WATCH=1`: ask for the world ten times a second, as the Studio's Hierarchy does
    if std::env::var_os("PROBE_WATCH").is_some() {
        let (client, s3) = (prism_slp::Client::new(port, token.clone()), stop.clone());
        std::thread::spawn(move || {
            let mut cursor: Option<u64> = None;
            while !s3.load(Ordering::SeqCst) {
                if let Ok(v) = client.call(
                    "prism.world.watch",
                    serde_json::json!({"cursor": cursor, "limit": 3000}),
                    Duration::from_secs(3),
                ) {
                    cursor = v.get("seq").and_then(serde_json::Value::as_u64);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
    let s2 = stop.clone();
    embed.start(prism_slp::Client::new(port, token), move || {
        s2.load(Ordering::SeqCst)
    });
    let t0 = Instant::now();
    let mut buf = Vec::new();
    let mut last = None;
    let mut first_at: Option<Instant> = None;
    let mut next_key = Instant::now();
    let mut down = false;
    while t0.elapsed() < Duration::from_secs(secs + 120) {
        if let Some(info) = embed.poll_frame(&mut buf) {
            if first_at.is_none() {
                println!(
                    "first picture after {:.0} ms",
                    t0.elapsed().as_secs_f32() * 1000.0
                );
                embed.reset_stats();
                first_at = Some(Instant::now());
            }
            last = Some(info);
        }
        if let Some(at) = first_at {
            if at.elapsed() > Duration::from_secs(secs) {
                break;
            }
            if Instant::now() >= next_key {
                down = !down;
                embed.send_input(InputEvent::Key {
                    code: "KeyD".into(),
                    logical: String::new(),
                    text: Some("d".into()),
                    down,
                    repeat: false,
                });
                next_key = Instant::now() + Duration::from_millis(137);
            }
        } else if matches!(
            embed.status(),
            EmbedStatus::Failed(_) | EmbedStatus::Unsupported
        ) && t0.elapsed() > Duration::from_secs(5)
        {
            println!("status: {:?}", embed.status());
            break;
        }
        std::thread::sleep(Duration::from_micros(1500));
    }
    let st = embed.stats();
    let (mut fr, mut inp) = (embed.frame_samples(), embed.input_samples());
    println!(
        "pictures {} ({:.1}/s, mean delay {:.1} ms, p95 {:.1} ms, skipped {}), size {:?}",
        st.frames,
        st.frames as f32 / secs as f32,
        st.frame_mean_ms,
        percentile(&mut fr, 0.95),
        st.skipped,
        last.map(|l| (l.width, l.height))
    );
    println!(
        "input latency: {} samples, mean {:.1} ms, median {:.1} ms, p95 {:.1} ms",
        inp.len(),
        st.input_mean_ms.unwrap_or(0.0),
        percentile(&mut inp, 0.5),
        percentile(&mut inp, 0.95)
    );
    // resizing from the tab: the time from asking for a size to the first picture of that size
    for (rw, rh) in [(800u32, 600u32), (1920, 1080), (w, h)] {
        let at = Instant::now();
        embed.set_want(EmbedWant {
            width: rw,
            height: rh,
            scale: 1.0,
            fps: 60,
            embedded: true,
        });
        let mut got = None;
        while at.elapsed() < Duration::from_secs(5) {
            if let Some(info) = embed.poll_frame(&mut buf)
                && (info.width, info.height) == (rw, rh)
            {
                got = Some(at.elapsed());
                break;
            }
            std::thread::sleep(Duration::from_micros(500));
        }
        match got {
            Some(t) => println!(
                "resize to {rw}x{rh}: first picture of that size after {:.0} ms",
                t.as_secs_f32() * 1000.0
            ),
            None => println!("resize to {rw}x{rh}: no picture of that size within 5 s"),
        }
    }
    if let (Some(path), Some(info)) = (out, last) {
        let mut rgba = buf.clone();
        if info.format == PixelFormat::Bgra8 {
            for p in rgba.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
        }
        image::save_buffer(
            &path,
            &rgba,
            info.width,
            info.height,
            image::ColorType::Rgba8,
        )
        .expect("write png");
        println!("wrote {path}");
    }
    stop.store(true, Ordering::SeqCst);
    let _ = child.kill();
    let _ = child.wait();
}
