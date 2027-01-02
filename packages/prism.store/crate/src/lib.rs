//! `prism.store`: purchases in a mobile game. The Gobo host module `store`:
//!
//! * `sell(id, kind, price)`: what there is, `"keep"` (bought once) or `"use"` (used up, bought again);
//! * `start()`, `state()`, `price(id)`, `title(id)`, `buy(id)`, `result()`, `is_open()`;
//! * `owns(id)` for what is kept, `paid()` and `given(id)` for what is used up;
//! * `restore()`, and `forget()` for trying it on the computer.
//!
//! On Android this is Google Play (`android/java/`). On a computer a debug build shows a stand-in with the
//! same rules; a release build has no store.
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx, ScriptSet};

#[cfg(target_os = "android")]
mod device;
mod standin;

/// A thing that is sold.
#[derive(Clone, Debug, PartialEq)]
pub struct Goods {
    pub id: String,
    /// It is used up, and can be bought again.
    pub used: bool,
    /// What the stand-in says it costs.
    pub price: String,
}

#[derive(Resource, Default, Debug)]
pub struct Store {
    goods: Vec<Goods>,
    standin: standin::StandIn,
}

impl Store {
    fn find(&self, id: &str) -> Result<&Goods, String> {
        self.goods.iter().find(|g| g.id == id).ok_or_else(|| format!("store: `{id}` is not sold here (`store::sell` comes first)"))
    }

    fn sell(&mut self, id: String, kind: &str, price: String) -> Result<(), String> {
        // what the Play Console takes
        let start = id.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit());
        if !start || !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.') {
            return Err(format!("store::sell: the id `{id}` has small letters, digits, `_` and `.`, and starts with a letter or a digit"));
        }
        let used = match kind {
            "keep" => false,
            "use" => true,
            _ => return Err(format!("store::sell: the kind is \"keep\" or \"use\", not \"{kind}\"")),
        };
        self.goods.retain(|g| g.id != id);
        self.goods.push(Goods { id, used, price });
        Ok(())
    }

    /// For the Java side: `no_ads,coins*`.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    fn line(&self) -> String {
        self.goods.iter().map(|g| format!("{}{}", g.id, if g.used { "*" } else { "" })).collect::<Vec<_>>().join(",")
    }
}

pub struct Api;

fn store<'a>(ctx: &'a mut HostCtx) -> Mut<'a, Store> {
    ctx.world().resource_mut::<Store>()
}

#[gobo::module(name = "store", ctx = HostCtx)]
impl Api {
    /// Something the game sells, with the id it has in the Play Console: `"keep"` (bought once: no ads, a chapter) or `"use"` (used up: coins). `price` is only what the stand-in on the computer says. Before `start`.
    pub fn sell(ctx: &mut HostCtx, id: String, kind: String, price: String) -> Result<(), String> {
        store(ctx).sell(id, &kind, price)
    }
    /// Asks the store for the prices and for what the player has. Once, when the game starts.
    pub fn start(ctx: &mut HostCtx) {
        #[cfg(target_os = "android")]
        device::start(&store(ctx).line());
        #[cfg(not(target_os = "android"))]
        standin::start(ctx.world());
    }
    /// `"off"`, `"starting"`, `"ready"`, or `"none"`: no store here now (no network, no account); it is tried again by itself.
    pub fn state(ctx: &mut HostCtx) -> String {
        #[cfg(target_os = "android")]
        let s = { let _ = ctx; device::state() };
        #[cfg(not(target_os = "android"))]
        let s = store(ctx).standin.state();
        ["off", "starting", "ready", "none"].get(s as usize).unwrap_or(&"off").to_string()
    }
    /// What it costs, in the player's money and as the store writes it; `""` while it is not known: then do not offer it.
    pub fn price(ctx: &mut HostCtx, id: String) -> Result<String, String> {
        let price = store(ctx).find(&id)?.price.clone();
        #[cfg(target_os = "android")]
        return Ok({ let _ = price; device::price(&id) });
        #[cfg(not(target_os = "android"))]
        Ok(if store(ctx).standin.state() == 2 { price } else { String::new() })
    }
    /// Its name in the Play Console, in the player's language; on the computer the id.
    pub fn title(ctx: &mut HostCtx, id: String) -> Result<String, String> {
        store(ctx).find(&id)?;
        #[cfg(target_os = "android")]
        return Ok(device::title(&id));
        #[cfg(not(target_os = "android"))]
        Ok(id)
    }
    /// Opens the store's sheet over the game; `false` when it cannot be bought now. How it ended is in `result`.
    pub fn buy(ctx: &mut HostCtx, id: String) -> Result<bool, String> {
        let goods = store(ctx).find(&id)?.clone();
        #[cfg(target_os = "android")]
        return Ok(device::buy(&goods.id));
        #[cfg(not(target_os = "android"))]
        Ok(store(ctx).standin.buy(goods))
    }
    /// Is the store's sheet over the game?
    pub fn is_open(ctx: &mut HostCtx) -> bool {
        #[cfg(target_os = "android")]
        return { let _ = ctx; device::is_open() };
        #[cfg(not(target_os = "android"))]
        store(ctx).standin.is_open()
    }
    /// How the sheet ended, said once: `"bought"`, `"pending"` (to be paid in a shop, maybe days later), `"cancelled"`, `"failed"`; `""` while there is nothing to say. For a message: what the player has is in `owns` and `paid`.
    pub fn result(ctx: &mut HostCtx) -> String {
        #[cfg(target_os = "android")]
        return { let _ = ctx; device::result() };
        #[cfg(not(target_os = "android"))]
        store(ctx).standin.result()
    }
    /// Does the player have this `"keep"` thing? Also without a network, on a new phone, and no longer when the money was given back.
    pub fn owns(ctx: &mut HostCtx, id: String) -> Result<bool, String> {
        store(ctx).find(&id)?;
        #[cfg(target_os = "android")]
        return Ok(device::owns(&id));
        #[cfg(not(target_os = "android"))]
        Ok(store(ctx).standin.owns(&id))
    }
    /// The id of a `"use"` thing that is paid for and not given yet; `""` when there is none. Give it, save the game, then call `given`. It stays here until then, also when the game is closed in between.
    pub fn paid(ctx: &mut HostCtx) -> String {
        #[cfg(target_os = "android")]
        return { let _ = ctx; device::paid() };
        #[cfg(not(target_os = "android"))]
        store(ctx).standin.paid()
    }
    /// The player has it now: it can be bought again.
    pub fn given(ctx: &mut HostCtx, id: String) -> Result<(), String> {
        if !store(ctx).find(&id)?.used {
            return Err(format!("store::given: `{id}` is kept; only what is used up is given"));
        }
        #[cfg(target_os = "android")]
        device::given(&id);
        #[cfg(not(target_os = "android"))]
        store(ctx).standin.given(&id);
        Ok(())
    }
    /// Asks again for what was bought: for the button "restore purchases". It happens by itself when the game comes back to the front.
    pub fn restore(ctx: &mut HostCtx) {
        let _ = ctx;
        #[cfg(target_os = "android")]
        device::restore();
    }
    /// On the computer: nothing was ever bought. On a phone it does nothing.
    pub fn forget(ctx: &mut HostCtx) {
        store(ctx).standin.forget();
    }
}

/// The player was elsewhere: maybe in the shop, to pay.
#[cfg(target_os = "android")]
fn came_back(mut life: MessageReader<bevy::window::AppLifecycle>) {
    if life.read().any(|l| *l == bevy::window::AppLifecycle::Running) {
        device::restore();
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.store: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Store>();
        #[cfg(target_os = "android")]
        app.add_systems(Update, came_back);
        if cfg!(not(target_os = "android")) {
            app.add_systems(Update, (standin::tick, standin::draw).chain().before(ScriptSet::Update));
            app.add_systems(Update, standin::keep.after(ScriptSet::Update));
        }
    }
}

/// The text of `scripts/host.goboi`: the interface of `store` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.store (made by `cargo test` in crate/): the store module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_sold_has_an_id_the_console_takes() {
        let mut s = Store::default();
        s.sell("no_ads".into(), "keep", "1.99".into()).unwrap();
        s.sell("coins.100".into(), "use", "0.99".into()).unwrap();
        s.sell("no_ads".into(), "keep", "2.99".into()).unwrap();
        assert_eq!(s.line(), "coins.100*,no_ads");
        for id in ["", "No_Ads", "_a", "a b", "a,b", "a*"] {
            assert!(s.sell(id.into(), "keep", String::new()).is_err(), "{id}");
        }
        assert!(s.sell("a".into(), "sell", String::new()).unwrap_err().contains("keep"));
        assert!(s.find("gold").unwrap_err().contains("gold"));
    }
}
