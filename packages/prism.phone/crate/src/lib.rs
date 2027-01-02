//! `prism.phone`: what a phone can do. The Gobo host module `phone`:
//!
//! * `tap(kind)`, `vibrate(seconds, strength)`, `set_vibration(on)`;
//! * `notify_in(id, title, text, seconds)`, `cancel(id)`, `cancel_all()`, `opened_by()`; the player has to
//!   allow them: `ask_notifications()`, `notifications()`;
//! * `share(text)`, `share_picture(text)`: a picture of what is on the screen;
//! * `keep_awake(on)`, `open_link(url)`, `ask_review()`, `is_phone()`.
//!
//! On Android this is `android/java/`. A computer opens the link, writes the picture and says the rest in
//! the log, so the game's side can be written there.
use std::path::Path;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy_gobo::{GoboRuntime, HostCtx};

#[cfg(not(target_os = "android"))]
mod desk;
#[cfg(target_os = "android")]
mod device;
#[cfg(not(target_os = "android"))]
use desk as os;
#[cfg(target_os = "android")]
use device as os;

#[derive(Resource, Debug)]
pub struct Phone {
    /// What the settings screen says about vibration.
    pub vibration: bool,
    /// A computer: the player was asked about notifications.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    asked: bool,
}

impl Default for Phone {
    fn default() -> Self {
        Self { vibration: true, asked: false }
    }
}

/// An address that may leave the game: the web and mail, never a file or a program.
fn link(url: &str) -> Result<&str, String> {
    let ok = ["https://", "http://", "mailto:"].iter().any(|p| url.starts_with(p)) && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then_some(url).ok_or_else(|| format!("phone::open_link: `{url}` is not a web or mail address (https://…, mailto:…)"))
}

/// Seconds as the phone counts them: a year at most.
fn delay(seconds: f64) -> Result<i64, String> {
    const YEAR: f64 = 365.0 * 24.0 * 3600.0;
    if (0.0..=YEAR).contains(&seconds) { Ok(seconds.ceil() as i64) } else { Err(format!("phone::notify_in: {seconds} seconds: from 0 to a year")) }
}

fn write_png(picture: Image, file: &Path) -> Result<(), String> {
    let picture = picture.try_into_dynamic().map_err(|e| e.to_string())?;
    // opaque: what is see-through in the window is not in a chat
    picture.to_rgb8().save_with_format(file, image::ImageFormat::Png).map_err(|e| format!("{}: {e}", file.display()))
}

pub struct Api;

#[gobo::module(name = "phone", ctx = HostCtx)]
impl Api {
    /// Does the game run on a phone or a tablet?
    pub fn is_phone(ctx: &mut HostCtx) -> bool {
        let _ = ctx;
        cfg!(any(target_os = "android", target_os = "ios"))
    }
    /// A short touch under the finger: `"light"` (a button), `"medium"` (something lands), `"heavy"` (a hit).
    pub fn tap(ctx: &mut HostCtx, kind: String) -> Result<(), String> {
        let kind = ["light", "medium", "heavy"]
            .iter()
            .position(|k| *k == kind)
            .ok_or_else(|| format!("phone::tap: \"light\", \"medium\" or \"heavy\", not \"{kind}\""))?;
        if ctx.world().resource::<Phone>().vibration {
            os::tap(kind as i32);
        }
        Ok(())
    }
    /// Vibrates for some seconds (5 at most), `strength` from 0 to 1. For a touch of the interface `tap` is better.
    pub fn vibrate(ctx: &mut HostCtx, seconds: f64, strength: f64) {
        let (ms, strength) = ((seconds.clamp(0.0, 5.0) * 1000.0) as i32, (strength.clamp(0.0, 1.0) * 255.0) as i32);
        if ctx.world().resource::<Phone>().vibration && ms > 0 && strength > 0 {
            os::vibrate(ms, strength);
        }
    }
    /// The switch of your settings screen: off, `tap` and `vibrate` do nothing.
    pub fn set_vibration(ctx: &mut HostCtx, on: bool) {
        ctx.world().resource_mut::<Phone>().vibration = on;
    }
    /// May the game send notifications? `"unasked"`, `"asking"`, `"allowed"`, `"refused"`.
    pub fn notifications(ctx: &mut HostCtx) -> String {
        #[cfg(target_os = "android")]
        let s = { let _ = ctx; os::notifications() };
        #[cfg(not(target_os = "android"))]
        let s = if ctx.world().resource::<Phone>().asked { 2 } else { 0 };
        ["unasked", "asking", "allowed", "refused"].get(s as usize).unwrap_or(&"refused").to_string()
    }
    /// Android's question, when the player has a reason to say yes (not on the first screen): it is asked twice at most, ever.
    pub fn ask_notifications(ctx: &mut HostCtx) {
        ctx.world().resource_mut::<Phone>().asked = true;
        #[cfg(target_os = "android")]
        os::ask_notifications();
    }
    /// A notification some seconds from now, also when the game is closed. The same `id` again replaces the one that waits. The phone may take some minutes more.
    pub fn notify_in(ctx: &mut HostCtx, id: String, title: String, text: String, seconds: f64) -> Result<(), String> {
        let _ = ctx;
        os::notify_in(&id, &title, &text, delay(seconds)?);
        Ok(())
    }
    /// Takes a notification back, one that waits or one that is shown.
    pub fn cancel(ctx: &mut HostCtx, id: String) {
        let _ = ctx;
        os::cancel(&id);
    }
    pub fn cancel_all(ctx: &mut HostCtx) {
        let _ = ctx;
        os::cancel_all();
    }
    /// The `id` of the notification the player tapped to come here, said once; `""` when there was none.
    pub fn opened_by(ctx: &mut HostCtx) -> String {
        let _ = ctx;
        #[cfg(target_os = "android")]
        return os::opened_by();
        #[cfg(not(target_os = "android"))]
        String::new()
    }
    /// Keeps the screen on while nobody touches it: a cutscene, a game of waiting. Turn it off again.
    pub fn keep_awake(ctx: &mut HostCtx, on: bool) {
        let _ = ctx;
        os::keep_awake(on);
    }
    /// Opens a web page or a mail (`https://…`, `mailto:…`) in its own app.
    pub fn open_link(ctx: &mut HostCtx, url: String) -> Result<(), String> {
        let _ = ctx;
        os::open_link(link(&url)?);
        Ok(())
    }
    /// Lets the player send a text with an app of their choice.
    pub fn share(ctx: &mut HostCtx, text: String) {
        let _ = ctx;
        os::share(&text, false);
    }
    /// The same with a picture of the next frame: hide the buttons first.
    pub fn share_picture(ctx: &mut HostCtx, text: String) {
        ctx.world().spawn(Screenshot::primary_window()).observe(move |shot: On<ScreenshotCaptured>| {
            match write_png(shot.image.clone(), &os::picture_file()) {
                Ok(()) => os::share(&text, true),
                Err(e) => error!("prism.phone: the picture: {e}"),
            }
        });
    }
    /// The stars of the store over the game, after a good moment. The store decides whether it shows them, and does not say.
    pub fn ask_review(ctx: &mut HostCtx) {
        let _ = ctx;
        os::ask_review();
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.phone: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Phone>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `phone` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.phone (made by `cargo test` in crate/): the phone module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    #[test]
    fn only_the_web_and_mail_open() {
        for good in ["https://example.com/a?b=c", "mailto:hi@example.com"] {
            assert!(link(good).is_ok());
        }
        for bad in ["file:///etc/passwd", "/Applications/Mail.app", "https://a b", "javascript:1", "-a"] {
            assert!(link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_notification_waits_a_year_at_most() {
        assert_eq!(delay(0.2), Ok(1));
        assert_eq!(delay(3600.0), Ok(3600));
        for bad in [-1.0, f64::NAN, f64::INFINITY, 4e7] {
            assert!(delay(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_picture_is_an_opaque_png() {
        let size = Extent3d { width: 2, height: 1, depth_or_array_layers: 1 };
        // blue, green, red, alpha: what a window is made of
        let window = Image::new(size, TextureDimension::D2, vec![0, 0, 255, 0, 255, 0, 0, 255], TextureFormat::Bgra8UnormSrgb, RenderAssetUsages::all());
        let file = std::env::temp_dir().join(format!("prism_phone_{}.png", std::process::id()));
        write_png(window, &file).unwrap();
        let back = image::open(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(back.to_rgba8().into_raw(), [255, 0, 0, 255, 0, 0, 255, 255]);
    }
}
