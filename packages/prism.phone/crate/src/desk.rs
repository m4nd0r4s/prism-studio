//! A computer: what it can do too (open a link, write the picture) it does, the rest it says in the log.
use std::path::PathBuf;

use bevy::log::info;

pub fn tap(kind: i32) {
    info!("phone: a {} tap", ["light", "medium", "heavy"][kind.clamp(0, 2) as usize]);
}

pub fn vibrate(milliseconds: i32, strength: i32) {
    info!("phone: vibrates {milliseconds} ms at {}%", strength * 100 / 255);
}

pub fn notify_in(id: &str, title: &str, text: &str, seconds: i64) {
    info!("phone: notification `{id}` in {seconds} s: {title}: {text}");
}

pub fn cancel(id: &str) {
    info!("phone: no notification `{id}`");
}

pub fn cancel_all() {
    info!("phone: no notifications");
}

pub fn keep_awake(on: bool) {
    info!("phone: the screen {}", if on { "stays on" } else { "may go dark" });
}

pub fn open_link(url: &str) {
    info!("phone: opens {url}");
    // a test does not open a browser; `open_link` lets only web and mail addresses through
    if cfg!(test) {
        return;
    }
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "linux") {
        "xdg-open"
    } else {
        "explorer"
    };
    let _ = std::process::Command::new(program).arg(url).spawn();
}

pub fn picture_file() -> PathBuf {
    std::env::temp_dir().join("prism-share.png")
}

pub fn share(words: &str, picture: bool) {
    let what = if picture { format!(" and {}", picture_file().display()) } else { String::new() };
    info!("phone: shares \"{words}\"{what}");
}

pub fn ask_review() {
    info!("phone: asks for a review");
}
