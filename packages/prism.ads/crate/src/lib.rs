//! `prism.ads`: ads in a mobile game. The Gobo host module `ads`:
//!
//! * `start()`: asks for consent where the law wants it and starts the ad network;
//! * `prepare(kind)`, `is_ready(kind)`, `show(kind)`, `result(kind)` with the kinds `"rewarded"` (watch
//!   it to the end, get something) and `"interstitial"` (the whole screen, between two levels);
//! * `show_banner(edge)`, `hide_banner()`, `banner_height()`;
//! * `set_unit(kind, platform, id)`: your ids; without one it is Google's test ad;
//! * `set_audience(who)`, `set_rating(rating)`: before `start()`;
//! * `has_privacy_choices()`, `show_privacy_choices()`: the entry the settings screen must have.
//!
//! On Android this is Google AdMob (`android/java/`). On a computer a debug build shows a stand-in with
//! the same rules, so the game's side can be written and tried there; a release build has no ads.
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx, ScriptSet};

#[cfg(target_os = "android")]
mod device;
mod standin;

/// A sort of ad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rewarded = 0,
    Interstitial = 1,
    Banner = 2,
}

impl Kind {
    /// A sort that covers the screen.
    fn full(name: &str) -> Result<Kind, String> {
        match name {
            "rewarded" => Ok(Kind::Rewarded),
            "interstitial" => Ok(Kind::Interstitial),
            _ => Err(format!("ads: the kind is \"rewarded\" or \"interstitial\", not \"{name}\"")),
        }
    }

    fn any(name: &str) -> Result<Kind, String> {
        if name == "banner" { Ok(Kind::Banner) } else { Kind::full(name).map_err(|e| e.replace("the kind is", "the kind is \"banner\",")) }
    }

    /// Google's unit for trying it (Android): a click on it costs nobody anything.
    fn test_unit(self) -> &'static str {
        match self {
            Kind::Rewarded => "ca-app-pub-3940256099942544/5224354917",
            Kind::Interstitial => "ca-app-pub-3940256099942544/1033173712",
            Kind::Banner => "ca-app-pub-3940256099942544/9214589741",
        }
    }
}

/// What the game said about its ads.
#[derive(Resource, Default, Debug)]
pub struct Ads {
    /// The Android unit of each kind; empty: the test unit.
    units: [String; 3],
    test: bool,
    audience: String,
    rating: String,
    /// An emulator plays a phone in Europe.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    europe: bool,
    standin: standin::StandIn,
}

impl Ads {
    /// The unit that is asked for an ad.
    pub fn unit(&self, kind: Kind) -> &str {
        let own = &self.units[kind as usize];
        // clicks on the ads of a build in the works would cost the developer the account
        if own.is_empty() || self.test || cfg!(debug_assertions) { kind.test_unit() } else { own }
    }
}

pub struct Api;

fn ads<'a>(ctx: &'a HostCtx) -> Mut<'a, Ads> {
    ctx.world().resource_mut::<Ads>()
}

#[gobo::module(name = "ads", ctx = HostCtx)]
impl Api {
    /// Asks for consent where the law wants it (Europe), then starts the ad network. Once, when the first menu is up.
    pub fn start(ctx: &mut HostCtx) {
        let mut a = ads(ctx);
        #[cfg(target_os = "android")]
        device::start(&a.audience, &a.rating, a.europe);
        a.standin.start();
    }
    /// `"off"`, `"starting"`, `"ready"`, or `"refused"`: the player said no, and there are no ads.
    pub fn state(ctx: &mut HostCtx) -> String {
        #[cfg(target_os = "android")]
        let s = { let _ = ctx; device::state() };
        #[cfg(not(target_os = "android"))]
        let s = ads(ctx).standin.state();
        ["off", "starting", "ready", "refused"].get(s as usize).unwrap_or(&"off").to_string()
    }
    /// Your ad unit for a kind (`"rewarded"`, `"interstitial"`, `"banner"`) on a platform (`"android"`, `"ios"`). Without one it is a test ad.
    pub fn set_unit(ctx: &mut HostCtx, kind: String, platform: String, id: String) -> Result<(), String> {
        let kind = Kind::any(&kind)?;
        if !id.starts_with("ca-app-pub-") || !id.contains('/') {
            return Err(format!("ads::set_unit: `{id}` is not an ad unit (`ca-app-pub-…/…`; the one with `~` is the app's and goes into Prism.toml)"));
        }
        match platform.as_str() {
            "android" => ads(ctx).units[kind as usize] = id,
            "ios" => {}
            _ => return Err(format!("ads::set_unit: the platform is \"android\" or \"ios\", not \"{platform}\"")),
        }
        Ok(())
    }
    /// Test ads even where there are units: for a release build that only you and your testers have.
    pub fn set_test(ctx: &mut HostCtx, on: bool) {
        ads(ctx).test = on;
    }
    /// Who plays: `"child"`, `"teen"` or `"everyone"`. Before `start`. A game for children must say so.
    pub fn set_audience(ctx: &mut HostCtx, who: String) -> Result<(), String> {
        if !["child", "teen", "everyone"].contains(&who.as_str()) {
            return Err(format!("ads::set_audience: \"child\", \"teen\" or \"everyone\", not \"{who}\""));
        }
        ads(ctx).audience = who;
        Ok(())
    }
    /// The strongest ads that may come: `"G"`, `"PG"`, `"T"` or `"MA"`. Before `start`.
    pub fn set_rating(ctx: &mut HostCtx, rating: String) -> Result<(), String> {
        if !["G", "PG", "T", "MA"].contains(&rating.as_str()) {
            return Err(format!("ads::set_rating: \"G\", \"PG\", \"T\" or \"MA\", not \"{rating}\""));
        }
        ads(ctx).rating = rating;
        Ok(())
    }
    /// To see the consent form while you make the game: an emulator says it is in Europe, and is asked at every start. Before `start`; take it out before you publish (a player's phone does not listen to it).
    pub fn pretend_europe(ctx: &mut HostCtx) {
        ads(ctx).europe = true;
    }
    /// Gets an ad of this kind, so that it is there when the moment comes; after each one the next is fetched by itself.
    pub fn prepare(ctx: &mut HostCtx, kind: String) -> Result<(), String> {
        let kind = Kind::full(&kind)?;
        let mut a = ads(ctx);
        #[cfg(target_os = "android")]
        device::prepare(kind, a.unit(kind));
        a.standin.prepare(kind);
        Ok(())
    }
    /// Is there an ad to show now? Offer "watch an ad for a life" only then.
    pub fn is_ready(ctx: &mut HostCtx, kind: String) -> Result<bool, String> {
        let kind = Kind::full(&kind)?;
        #[cfg(target_os = "android")]
        return Ok({ let _ = ctx; device::is_ready(kind) });
        #[cfg(not(target_os = "android"))]
        Ok(ads(ctx).standin.is_ready(kind))
    }
    /// Shows the ad; `false` when there is none. The game stands still until it is over; then `result` has the end.
    pub fn show(ctx: &mut HostCtx, kind: String) -> Result<bool, String> {
        let kind = Kind::full(&kind)?;
        #[cfg(target_os = "android")]
        return Ok({ let _ = ctx; device::show(kind) });
        #[cfg(not(target_os = "android"))]
        Ok(ads(ctx).standin.show(kind))
    }
    /// How the ad ended, said once: `"rewarded"` (watched: give what was promised), `"closed"`, `"failed"`; `""` while there is nothing to say.
    pub fn result(ctx: &mut HostCtx, kind: String) -> Result<String, String> {
        let kind = Kind::full(&kind)?;
        #[cfg(target_os = "android")]
        return Ok({ let _ = ctx; device::result(kind) });
        #[cfg(not(target_os = "android"))]
        Ok(ads(ctx).standin.result(kind))
    }
    /// Is an ad over the game now?
    pub fn is_showing(ctx: &mut HostCtx) -> bool {
        #[cfg(target_os = "android")]
        return { let _ = ctx; device::is_showing() };
        #[cfg(not(target_os = "android"))]
        ads(ctx).standin.is_showing()
    }
    /// A banner at the `"top"` or the `"bottom"` of the screen.
    pub fn show_banner(ctx: &mut HostCtx, edge: String) -> Result<(), String> {
        let top = match edge.as_str() {
            "top" => true,
            "bottom" => false,
            _ => return Err(format!("ads::show_banner: \"top\" or \"bottom\", not \"{edge}\"")),
        };
        let mut a = ads(ctx);
        #[cfg(target_os = "android")]
        device::show_banner(a.unit(Kind::Banner), top);
        a.standin.banner = Some(top);
        Ok(())
    }
    pub fn hide_banner(ctx: &mut HostCtx) {
        #[cfg(target_os = "android")]
        device::hide_banner();
        ads(ctx).standin.banner = None;
    }
    /// How much of the screen the banner takes, in the pixels of the interface; 0 while there is none.
    pub fn banner_height(ctx: &mut HostCtx) -> f64 {
        #[cfg(target_os = "android")]
        {
            let world = ctx.world();
            let scale = world.query_filtered::<&Window, With<bevy::window::PrimaryWindow>>().single(world).map_or(1.0, |w| w.scale_factor());
            f64::from(device::banner_height() as f32 / scale)
        }
        #[cfg(not(target_os = "android"))]
        ads(ctx).standin.banner_height()
    }
    /// Must the settings screen have an entry "privacy choices"? (Where consent was asked, the player may change the answer.)
    pub fn has_privacy_choices(ctx: &mut HostCtx) -> bool {
        let _ = ctx;
        #[cfg(target_os = "android")]
        return device::has_privacy_choices();
        #[cfg(not(target_os = "android"))]
        false
    }
    pub fn show_privacy_choices(ctx: &mut HostCtx) {
        let _ = ctx;
        #[cfg(target_os = "android")]
        device::show_privacy_choices();
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.ads: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Ads>();
        if cfg!(not(target_os = "android")) {
            app.add_systems(Update, (standin::tick, standin::draw).chain().before(ScriptSet::Update));
        }
    }
}

/// The text of `scripts/host.goboi`: the interface of `ads` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.ads (made by `cargo test` in crate/): the ads module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_in_the_works_only_asks_for_test_ads() {
        let mut a = Ads::default();
        assert_eq!(a.unit(Kind::Rewarded), Kind::Rewarded.test_unit());
        a.units[0] = "ca-app-pub-1/2".into();
        assert_eq!(a.unit(Kind::Rewarded) == "ca-app-pub-1/2", !cfg!(debug_assertions));
        a.test = true;
        assert_eq!(a.unit(Kind::Rewarded), Kind::Rewarded.test_unit());
    }
}
