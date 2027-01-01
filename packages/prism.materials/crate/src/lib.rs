//! `prism.materials`: a runtime package. One model of matter for every trade.
//!
//! - **The eight properties** (`model`): density, hardness, toughness, elasticity, work window, corrosion, affinity and purity, 0 to 10, for every material.
//!   A material is a data asset `data/materials/<id>.matter.data.ron` (`type: "Matter"`); the `Table` resource holds them once the folder is loaded.
//! - **The durability formula** (`durability`): type base x material x work x layers x fit x hand x tool.
//! - **Wear** (`wear`): a piece has two bars, integrity and edge or finish; blows, blocks, rain and swamp take from them, a whetstone gives the edge back.
//! - The Gobo module `materials` is for the scripts. The bag of `prism.inventory` keeps the bars and the factors of each piece and draws them on its sheet.
use bevy::asset::{AssetLoader, LoadContext, LoadedFolder, io::Reader};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};

pub mod durability;
pub mod model;
pub mod wear;

pub use durability::{FACTORS, Factors, hand_factor, material_factor, tool_factor, work_factor};
pub use model::{Matter, PROPS, Props, Table, read};
pub use wear::Cost;

/// Who is making things now: the fundamental of the trade (1 is an ordinary body) and the rank (0 curious to 4 master). The scripts keep it up to date.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Maker {
    pub attr: f32,
    pub rank: i32,
}

impl Default for Maker {
    fn default() -> Self {
        Maker { attr: 1.0, rank: 0 }
    }
}

impl Maker {
    /// The hand factor of this maker (0.9 to 1.15).
    pub fn hand(&self) -> f32 {
        hand_factor(self.attr, self.rank)
    }
}

/// How wet the world is where the hero stands, 0 to 1 (rain, swamp). Set by the scripts; the bag rusts and rots things by it.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Wetness(pub f32);

#[derive(Default, TypePath)]
struct MatterLoader;

impl AssetLoader for MatterLoader {
    type Asset = Matter;
    type Settings = ();
    type Error = std::io::Error;
    fn extensions(&self) -> &[&str] {
        &["matter.data.ron"]
    }
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<Matter, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}

/// The folder of the material assets, and whether the table was built from it.
#[derive(Resource)]
pub struct MaterialsFolder {
    pub path: String,
    handle: Option<Handle<LoadedFolder>>,
    pub ready: bool,
}

impl Default for MaterialsFolder {
    fn default() -> Self {
        MaterialsFolder { path: "data/materials".into(), handle: None, ready: false }
    }
}

fn start(server: Res<AssetServer>, mut folder: ResMut<MaterialsFolder>) {
    let path = folder.path.clone();
    folder.handle = Some(server.load_folder(path));
}

fn collect(server: Res<AssetServer>, mut folder: ResMut<MaterialsFolder>, matters: Res<Assets<Matter>>, mut table: ResMut<Table>) {
    if !folder.ready
        && let Some(handle) = &folder.handle
        && server.is_loaded_with_dependencies(handle)
    {
        *table = Table::from_matters(matters.iter().map(|(_, m)| m.clone()));
        folder.ready = true;
        info!("prism.materials: {} materials", table.len());
    }
}

pub struct MaterialsApi;

fn table(ctx: &mut HostCtx) -> Table {
    ctx.world().resource::<Table>().clone()
}

/// The matter of the game, for the scripts.
#[gobo::module(name = "materials", ctx = HostCtx)]
impl MaterialsApi {
    /// The material data is loaded.
    pub fn ready(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<MaterialsFolder>().ready
    }
    /// Whether the table has a material with this id.
    pub fn known(ctx: &mut HostCtx, id: String) -> bool {
        ctx.world().resource::<Table>().contains(&id)
    }
    /// What the player reads for a material id, and its category ("metal", "wood", "bone", "leather", "food"...). Empty when unknown.
    pub fn name(ctx: &mut HostCtx, id: String) -> String {
        ctx.world().resource::<Table>().get(&id).map(|m| m.name.clone()).unwrap_or_default()
    }
    pub fn category(ctx: &mut HostCtx, id: String) -> String {
        ctx.world().resource::<Table>().get(&id).map(|m| m.category.clone()).unwrap_or_default()
    }
    /// One of the eight properties of a material (`density`, `hardness`, `toughness`, `elasticity`, `window`, `corrosion`, `affinity`, `purity`), 0 for an unknown one.
    pub fn prop(ctx: &mut HostCtx, id: String, name: String) -> f64 {
        f64::from(ctx.world().resource::<Table>().props(&id).get(&name).unwrap_or(0.0))
    }
    /// The eight properties of a material in one line, for a sheet.
    pub fn line(ctx: &mut HostCtx, id: String) -> String {
        let t = table(ctx);
        let p = t.props(&id);
        PROPS.iter().zip(p.all()).map(|(n, v)| format!("{n} {v:.1}")).collect::<Vec<_>>().join(", ")
    }
    /// The maker's hand (0.9 to 1.15) from a fundamental (1 is an ordinary body) and a rank (0 to 4).
    pub fn hand(ctx: &mut HostCtx, attr: f64, rank: i64) -> f64 {
        let _ = ctx;
        f64::from(hand_factor(attr as f32, rank as i32))
    }
    /// Tells the game who is making things: the fundamental of the trade and the rank. Pieces made after this carry the hand it gives.
    pub fn set_maker(ctx: &mut HostCtx, attr: f64, rank: i64) {
        *ctx.world().resource_mut::<Maker>() = Maker { attr: attr as f32, rank: rank as i32 };
    }
    /// The hand factor of the maker told last.
    pub fn maker_hand(ctx: &mut HostCtx) -> f64 {
        f64::from(ctx.world().resource::<Maker>().hand())
    }
    /// How wet it is where the hero stands, 0 to 1. Rain and swamp rust what lies in the open.
    pub fn set_wet(ctx: &mut HostCtx, wet: f64) {
        ctx.world().resource_mut::<Wetness>().0 = (wet as f32).clamp(0.0, 1.0);
    }
    pub fn wet(ctx: &mut HostCtx) -> f64 {
        f64::from(ctx.world().resource::<Wetness>().0)
    }
    /// The points of integrity the formula gives: base x material x work x layers x fit x hand x tool.
    #[allow(clippy::too_many_arguments)]
    pub fn integrity(ctx: &mut HostCtx, base: f64, material: f64, work: f64, layers: f64, fit: f64, hand: f64, tool: f64) -> f64 {
        let _ = ctx;
        let f = Factors { base: base as f32, material: material as f32, work: work as f32, layers: layers as f32, fit: fit as f32, hand: hand as f32, tool: tool as f32 };
        f64::from(f.integrity())
    }
    /// How much of its blow a weapon with this edge keeps (0.75 to 1).
    pub fn edge_power(ctx: &mut HostCtx, edge: f64) -> f64 {
        let _ = ctx;
        f64::from(wear::edge_power(edge as f32))
    }
    /// The word for an edge (keen, good, dull, ruined) or a finish (bright, good, rough, pitted).
    pub fn edge_word(ctx: &mut HostCtx, edge: f64, edged: bool) -> String {
        let _ = ctx;
        wear::edge_word(edge as f32, edged).to_string()
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.materials: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(MaterialsApi::module());
        app.init_asset::<Matter>()
            .init_asset_loader::<MatterLoader>()
            .init_resource::<Table>()
            .init_resource::<Maker>()
            .init_resource::<Wetness>()
            .init_resource::<MaterialsFolder>()
            .add_systems(Startup, start)
            .add_systems(Update, collect);
    }
}

/// The text of `scripts/host.goboi`: the interface of `materials` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.materials (made by `cargo test` in crate/): the materials module.\n{}", MaterialsApi::module().goboi())
}
