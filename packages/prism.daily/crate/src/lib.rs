//! `prism.daily`: a game that goes on while it is closed. The Gobo host module `daily`: days in a row
//! (`is_new_day`, `collect`, `streak`), timers (`start`, `left`, `is_ready`), things that fill up by themselves
//! (`count`, `spend`, `next`, `add`) and the time the player was `away`. All of it is in the save.
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, GoboSave, HostCtx, SaveValue, ScriptSet};
use chrono::{DateTime, Datelike, Local};

/// Seconds between two times the clock is written down.
const WRITE: i64 = 15;
const SEEN: &str = "daily.seen";
const DAY: &str = "daily.day";
const STREAK: &str = "daily.streak";

/// The clock of the game: the real one, but it never runs back.
#[derive(Resource, Debug, Default)]
pub struct Daily {
    /// Seconds since 1970 in the last frame.
    now: i64,
    away: i64,
    /// Whose times these are.
    profile: Option<String>,
    written: i64,
    /// `pretend`.
    ahead: i64,
}

/// The number of the day at this time, where the player is.
fn day(now: i64) -> i64 {
    DateTime::from_timestamp(now, 0).map_or(0, |t| i64::from(t.with_timezone(&Local).num_days_from_ce()))
}

impl Daily {
    /// The clock says `real`.
    fn tick(&mut self, real: i64, save: &mut GoboSave) {
        let real = real + self.ahead;
        let profile = save.profile().to_string();
        if self.profile.as_ref() != Some(&profile) {
            let seen = save.get_int(SEEN, 0);
            self.away = if seen == 0 { 0 } else { (real - seen).max(0) };
            self.now = seen;
            self.written = seen;
            self.profile = Some(profile);
        }
        self.now = self.now.max(real);
        if self.now - self.written >= WRITE {
            self.written = self.now;
            save.set(SEEN, SaveValue::Int(self.now));
        }
    }
}

/// What is there of something that fills up: how many, and since when the next one is on its way.
fn filled((n, since): (i64, i64), most: i64, seconds: i64, now: i64) -> (i64, i64) {
    if n >= most {
        return (n, now);
    }
    let came = (now - since).max(0) / seconds;
    if n + came >= most { (most, now) } else { (n + came, since + came * seconds) }
}

/// The save, at a time.
struct Book<'a> {
    now: i64,
    save: &'a mut GoboSave,
}

fn timer(id: &str) -> String {
    format!("daily.timer.{id}")
}

fn fill_keys(id: &str) -> (String, String) {
    (format!("daily.fill.{id}.n"), format!("daily.fill.{id}.since"))
}

impl Book<'_> {
    fn is_new_day(&self) -> bool {
        self.save.get_int(DAY, 0) < day(self.now)
    }

    fn collect(&mut self) -> i64 {
        let (last, today) = (self.save.get_int(DAY, 0), day(self.now));
        if last >= today {
            return 0;
        }
        let streak = if last == today - 1 { self.save.get_int(STREAK, 0) + 1 } else { 1 };
        self.save.set(DAY, SaveValue::Int(today));
        self.save.set(STREAK, SaveValue::Int(streak));
        streak
    }

    fn streak(&self) -> i64 {
        if self.save.get_int(DAY, 0) >= day(self.now) - 1 { self.save.get_int(STREAK, 0) } else { 0 }
    }

    fn start(&mut self, id: &str, seconds: i64) {
        self.save.set(&timer(id), SaveValue::Int(self.now + seconds));
    }

    fn left(&self, id: &str) -> i64 {
        (self.save.get_int(&timer(id), 0) - self.now).max(0)
    }

    fn is_ready(&self, id: &str) -> bool {
        let end = self.save.get_int(&timer(id), 0);
        end > 0 && end <= self.now
    }

    fn forget(&mut self, id: &str) {
        let (n, since) = fill_keys(id);
        for key in [timer(id), n, since] {
            self.save.remove(&key);
        }
    }

    fn fill(&self, id: &str, most: i64, seconds: i64) -> (i64, i64) {
        let (n, since) = fill_keys(id);
        filled((self.save.get_int(&n, most), self.save.get_int(&since, self.now)), most, seconds, self.now)
    }

    /// `n` more (or fewer); `false` when there are not enough.
    fn change(&mut self, id: &str, most: i64, seconds: i64, n: i64) -> bool {
        let (have, since) = self.fill(id, most, seconds);
        let Some(now) = have.checked_add(n).filter(|now| *now >= 0) else { return false };
        let keys = fill_keys(id);
        self.save.set(&keys.0, SaveValue::Int(now));
        self.save.set(&keys.1, SaveValue::Int(since));
        true
    }

    fn next(&self, id: &str, most: i64, seconds: i64) -> i64 {
        let (n, since) = self.fill(id, most, seconds);
        if n >= most { 0 } else { since + seconds - self.now }
    }
}

fn with<R>(ctx: &mut HostCtx, f: impl FnOnce(&mut Book) -> R) -> Result<R, String> {
    let world = ctx.world();
    if !world.contains_resource::<GoboSave>() {
        return Err("daily: the game has no `GoboSavePlugin`".into());
    }
    Ok(world.resource_scope(|world, mut daily: Mut<Daily>| {
        let mut save = world.resource_mut::<GoboSave>();
        // a script may ask before the first `Update`, and after it changed the profile
        if daily.profile.as_deref() != Some(save.profile()) {
            daily.tick(Local::now().timestamp(), &mut save);
        }
        f(&mut Book { now: daily.now, save: &mut save })
    }))
}

fn whole(seconds: f64) -> Result<i64, String> {
    if (1.0..1.0e10).contains(&seconds) { Ok(seconds.round() as i64) } else { Err(format!("daily: {seconds} is not a number of seconds from 1 on")) }
}

pub struct Api;

#[gobo::module(name = "daily", ctx = HostCtx)]
impl Api {
    /// Was today's reward not collected yet?
    pub fn is_new_day(ctx: &mut HostCtx) -> Result<bool, String> {
        with(ctx, |b| b.is_new_day())
    }
    /// Takes today's reward: which day in a row it is, from 1. A second time on the same day it gives 0.
    pub fn collect(ctx: &mut HostCtx) -> Result<i64, String> {
        with(ctx, |b| b.collect())
    }
    /// How many days in a row were collected; 0 when one was missed.
    pub fn streak(ctx: &mut HostCtx) -> Result<i64, String> {
        with(ctx, |b| b.streak())
    }
    /// Starts a timer, or starts it again. It goes on while the game is closed.
    pub fn start(ctx: &mut HostCtx, id: String, seconds: f64) -> Result<(), String> {
        let seconds = whole(seconds)?;
        with(ctx, |b| b.start(&id, seconds))
    }
    /// Seconds until the timer is done; 0 when it is, or when it was never started.
    pub fn left(ctx: &mut HostCtx, id: String) -> Result<f64, String> {
        with(ctx, |b| b.left(&id) as f64)
    }
    /// Was it started, and is it done?
    pub fn is_ready(ctx: &mut HostCtx, id: String) -> Result<bool, String> {
        with(ctx, |b| b.is_ready(&id))
    }
    /// The timer was never started; and something that fills up is full.
    pub fn forget(ctx: &mut HostCtx, id: String) -> Result<(), String> {
        with(ctx, |b| b.forget(&id))
    }
    /// How many there are now of something that fills up by itself: one more every `seconds`, up to `most`. Full at the start.
    pub fn count(ctx: &mut HostCtx, id: String, most: i64, seconds: f64) -> Result<i64, String> {
        let seconds = whole(seconds)?;
        with(ctx, |b| b.fill(&id, most, seconds).0)
    }
    /// Takes one away; `false` when there is none.
    pub fn spend(ctx: &mut HostCtx, id: String, most: i64, seconds: f64) -> Result<bool, String> {
        let seconds = whole(seconds)?;
        with(ctx, |b| b.change(&id, most, seconds, -1))
    }
    /// Gives `n` more, also above `most`: a present, a purchase.
    pub fn add(ctx: &mut HostCtx, id: String, most: i64, seconds: f64, n: i64) -> Result<(), String> {
        let seconds = whole(seconds)?;
        with(ctx, |b| {
            b.change(&id, most, seconds, n.max(0));
        })
    }
    /// Seconds until the next one is there; 0 when it is full.
    pub fn next(ctx: &mut HostCtx, id: String, most: i64, seconds: f64) -> Result<f64, String> {
        let seconds = whole(seconds)?;
        with(ctx, |b| b.next(&id, most, seconds) as f64)
    }
    /// Seconds between the last time the game was played and this start; 0 at the very first one. The same until the game is closed.
    pub fn away(ctx: &mut HostCtx) -> Result<f64, String> {
        with(ctx, |_| ())?;
        Ok(ctx.world().resource::<Daily>().away as f64)
    }
    /// Seconds as a clock says them: `"3:59:08"`, `"4:05"`.
    pub fn text(ctx: &mut HostCtx, seconds: f64) -> String {
        let _ = ctx;
        clock(seconds)
    }
    /// While you make the game: the clock is that many hours later than it is, until the game is closed. A shipped game does not listen to it.
    pub fn pretend(ctx: &mut HostCtx, hours: f64) -> Result<(), String> {
        with(ctx, |_| ())?;
        if cfg!(debug_assertions) {
            let world = ctx.world();
            world.resource_scope(|world, mut daily: Mut<Daily>| {
                daily.ahead += (hours.max(0.0) * 3600.0) as i64;
                daily.tick(Local::now().timestamp(), &mut world.resource_mut::<GoboSave>());
            });
        }
        Ok(())
    }
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).ceil() as i64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

fn tick(mut daily: ResMut<Daily>, save: Option<ResMut<GoboSave>>) {
    if let Some(mut save) = save {
        daily.tick(Local::now().timestamp(), &mut save);
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.daily: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(Api::module());
        app.init_resource::<Daily>().add_systems(Update, tick.before(ScriptSet::Update));
    }
}

/// The text of `scripts/host.goboi`: the interface of `daily` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.daily (made by `cargo test` in crate/): the daily module.\n{}", Api::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_gobo::GoboSavePlugin;

    const HOUR: i64 = 3600;
    /// Noon in the middle of a month, whatever the time zone of the computer.
    const T: i64 = 1_800_000_000;

    fn save() -> GoboSave {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy_gobo::GoboPlugin, GoboSavePlugin::new("t").in_memory()));
        app.world_mut().remove_resource::<GoboSave>().unwrap()
    }

    #[test]
    fn the_time_away_counts_and_the_clock_never_runs_back() {
        let mut save = save();
        let mut d = Daily::default();
        d.tick(T, &mut save);
        assert_eq!((d.now, d.away), (T, 0), "the first start");
        d.tick(T + 100, &mut save);
        // closed for an hour
        let mut d = Daily::default();
        d.tick(T + 100 + HOUR, &mut save);
        assert_eq!(d.away, HOUR);
        d.tick(T + 200 + HOUR, &mut save);
        assert_eq!(d.away, HOUR, "the same while it runs");
        // the player sets the clock back
        let mut d = Daily::default();
        d.tick(T - 50 * HOUR, &mut save);
        assert_eq!((d.now, d.away), (T + 200 + HOUR, 0));
    }

    #[test]
    fn lives_come_back_one_by_one() {
        let full = (5, T);
        assert_eq!(filled(full, 5, 1200, T + 10), (5, T + 10), "a full one does not save up time");
        let one_gone = (4, T);
        assert_eq!(filled(one_gone, 5, 1200, T + 1199), (4, T));
        assert_eq!(filled(one_gone, 5, 1200, T + 1200).0, 5);
        assert_eq!(filled((0, T), 5, 1200, T + 2500), (2, T + 2400), "the rest of the third goes on");
        assert_eq!(filled((0, T), 5, 1200, T + 90 * HOUR).0, 5);
        assert_eq!(filled((9, T), 5, 1200, T + 90 * HOUR).0, 9, "a present stays");
    }

    #[test]
    fn days_in_a_row() {
        let mut save = save();
        let mut days = Vec::new();
        for passed in [0, 1, 2, 5] {
            let mut b = Book { now: T + passed * 24 * HOUR, save: &mut save };
            assert!(b.is_new_day());
            days.push(b.collect());
            assert!(!b.is_new_day());
            assert_eq!(b.collect(), 0, "once a day");
        }
        assert_eq!(days, [1, 2, 3, 1], "a day was missed");
        assert_eq!(Book { now: T + 6 * 24 * HOUR, save: &mut save }.streak(), 1, "today's is still to come");
        assert_eq!(Book { now: T + 7 * 24 * HOUR, save: &mut save }.streak(), 0);
    }

    #[test]
    fn a_crop_grows_while_the_game_is_closed() {
        let mut save = save();
        let mut b = Book { now: T, save: &mut save };
        assert!(!b.is_ready("carrots"), "never planted");
        b.start("carrots", 4 * HOUR);
        assert_eq!((b.left("carrots"), b.is_ready("carrots")), (4 * HOUR, false));
        b.now += 4 * HOUR;
        assert_eq!((b.left("carrots"), b.is_ready("carrots")), (0, true));
        b.forget("carrots");
        assert!(!b.is_ready("carrots"));
    }

    #[test]
    fn a_life_is_spent_and_the_next_is_on_its_way() {
        let mut save = save();
        let mut b = Book { now: T, save: &mut save };
        assert!((0..5).all(|_| b.change("lives", 5, 1200, -1)));
        assert!(!b.change("lives", 5, 1200, -1));
        b.now += 1000;
        assert_eq!((b.fill("lives", 5, 1200).0, b.next("lives", 5, 1200)), (0, 200));
        assert!(b.change("lives", 5, 1200, 7), "a present");
        assert_eq!((b.fill("lives", 5, 1200).0, b.next("lives", 5, 1200)), (7, 0));
    }

    #[test]
    fn a_clock_is_read_as_one() {
        assert_eq!([clock(14348.0), clock(245.0), clock(0.0), clock(0.2)], ["3:59:08", "4:05", "0:00", "0:01"]);
    }
}
