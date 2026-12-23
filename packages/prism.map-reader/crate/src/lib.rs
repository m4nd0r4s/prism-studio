//! `prism.map-reader`: what a drawn map says. A sheet is a text of places, each `id` or `id@metres` (how far out the mapmaker's fix of it was; no number means exact, as a place drawn from one's own
//! notebook is), joined with commas (`temple,mill@12,well@31`). A reader can make out the places whose error is within what the sheet's ink and the reader's eye allow (`readable`); of those
//! they learn the ones they do not know yet (`news`). Two maps of the same places merge keeping the better fix of each (`merge`), and a sheet is told in a line (`summary`).
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};

/// A place on a sheet and how far out it is (metres, 0 when exact).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub error: f32,
}

/// The places of a sheet.
pub fn parse(sheet: &str) -> Vec<Entry> {
    sheet
        .split(',')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(|e| match e.split_once('@') {
            Some((id, err)) => Entry { id: id.to_string(), error: err.parse().unwrap_or(0.0) },
            None => Entry { id: e.to_string(), error: 0.0 },
        })
        .collect()
}

/// A sheet from its places.
pub fn write(entries: &[Entry]) -> String {
    entries.iter().map(|e| if e.error > 0.05 { format!("{}@{:.0}", e.id, e.error) } else { e.id.clone() }).collect::<Vec<_>>().join(",")
}

/// The places a reader can make out: the ones fixed to within `limit` metres. A good eye (a bigger limit) reads a rougher sheet.
pub fn readable(sheet: &str, limit: f32) -> Vec<Entry> {
    parse(sheet).into_iter().filter(|e| e.error <= limit).collect()
}

/// The readable places the reader does not know yet (`known` are ids joined with commas).
pub fn news(sheet: &str, limit: f32, known: &str) -> Vec<Entry> {
    let known: Vec<&str> = known.split(',').collect();
    readable(sheet, limit).into_iter().filter(|e| !known.contains(&e.id.as_str())).collect()
}

/// Two sheets as one: every place once, with the better fix.
pub fn merge(a: &str, b: &str) -> String {
    let mut out = parse(a);
    for e in parse(b) {
        match out.iter_mut().find(|o| o.id == e.id) {
            Some(o) => o.error = o.error.min(e.error),
            None => out.push(e),
        }
    }
    write(&out)
}

/// A disc a sheet draws on the map: the place, how far out the mapmaker's fix of it was, how far from the place the sheet shows the ground, and where the error pushed it (metres, x and z).
#[derive(Clone, Debug, PartialEq)]
pub struct Disc {
    pub id: String,
    pub error: f32,
    pub radius: f32,
    pub dx: f32,
    pub dz: f32,
}

/// The way a place is out on a sheet: the same for the same place every time (a hash of its id), so a crooked sheet stays crooked the same way.
fn direction(id: &str) -> (f32, f32) {
    let mut h: u32 = 2166136261;
    for b in id.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    let angle = (h % 3600) as f32 / 3600.0 * std::f32::consts::TAU;
    (angle.cos(), angle.sin())
}

/// The discs a sheet draws: `radius` metres round each of its places, pushed `error` metres off where the place lies.
pub fn areas(sheet: &str, radius: f32) -> Vec<Disc> {
    parse(sheet)
        .into_iter()
        .map(|e| {
            let (x, z) = direction(&e.id);
            Disc { dx: x * e.error, dz: z * e.error, id: e.id, error: e.error, radius }
        })
        .collect()
}

/// A sheet in a line: how many places and how well they are fixed.
pub fn summary(sheet: &str) -> String {
    let all = parse(sheet);
    if all.is_empty() {
        return "an empty sheet".to_string();
    }
    let worst = all.iter().map(|e| e.error).fold(0.0, f32::max);
    let how = if worst <= 0.05 { "drawn from memory".to_string() } else { format!("measured, none out by more than {worst:.0} m") };
    format!("{} place{}, {how}", all.len(), if all.len() == 1 { "" } else { "s" })
}

pub struct MapreaderApi;

#[gobo::module(name = "mapreader", ctx = HostCtx)]
impl MapreaderApi {
    /// The ids of the places of a sheet (`temple,mill@12`), as a list.
    pub fn places(_ctx: &mut HostCtx, sheet: String) -> Vec<String> {
        parse(&sheet).into_iter().map(|e| e.id).collect()
    }
    /// How far out a place of the sheet is, in metres (0 when exact), or -1 when the sheet does not list it.
    pub fn error_of(_ctx: &mut HostCtx, sheet: String, id: String) -> f64 {
        parse(&sheet).iter().find(|e| e.id == id).map_or(-1.0, |e| f64::from(e.error))
    }
    /// The ids of the places a reader can make out when they can read sheets fixed to within `limit` metres.
    pub fn readable(_ctx: &mut HostCtx, sheet: String, limit: f64) -> Vec<String> {
        readable(&sheet, limit as f32).into_iter().map(|e| e.id).collect()
    }
    /// The ids of the readable places the reader does not know yet (`known` are ids joined with commas).
    pub fn news(_ctx: &mut HostCtx, sheet: String, limit: f64, known: String) -> Vec<String> {
        news(&sheet, limit as f32, &known).into_iter().map(|e| e.id).collect()
    }
    /// A sheet with a place added (or its fix bettered): `error` in metres, 0 when exact.
    pub fn add(_ctx: &mut HostCtx, sheet: String, id: String, error: f64) -> String {
        merge(&sheet, &write(&[Entry { id, error: error as f32 }]))
    }
    /// Two sheets as one, with the better fix of each place.
    pub fn merge(_ctx: &mut HostCtx, a: String, b: String) -> String {
        merge(&a, &b)
    }
    /// The discs a sheet draws on the map, one text each: `id|error|radius|dx|dz` (metres). The ground inside a disc shows `dx`, `dz` metres off where it lies.
    pub fn areas(_ctx: &mut HostCtx, sheet: String, radius: f64) -> Vec<String> {
        areas(&sheet, radius as f32).into_iter().map(|d| format!("{}|{:.1}|{:.0}|{:.2}|{:.2}", d.id, d.error, d.radius, d.dx, d.dz)).collect()
    }
    /// A sheet told in a line.
    pub fn summary(_ctx: &mut HostCtx, sheet: String) -> String {
        summary(&sheet)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.map-reader: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(MapreaderApi::module());
    }
}

/// The text of `scripts/host.goboi`: the interface of `mapreader` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.map-reader (made by `cargo test` in crate/): the mapreader module.\n{}", MapreaderApi::module().goboi())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_draws_a_disc_round_each_place_pushed_by_its_error() {
        let discs = areas("temple,mill@16,well@31", 60.0);
        assert_eq!(discs.len(), 3);
        assert_eq!((discs[0].dx, discs[0].dz), (0.0, 0.0), "an exact place is not pushed");
        let mill = &discs[1];
        assert!(((mill.dx * mill.dx + mill.dz * mill.dz).sqrt() - 16.0).abs() < 0.01);
        assert_eq!(mill.radius, 60.0);
        assert_eq!(areas("mill@16", 60.0)[0], *mill, "the same push every time");
    }
}
