//! `prism.inventory`: a runtime package. An item is a data asset (`type: "Item"`, a file `name.item.data.ron` under `data/items/`): a name, a shape on the grid, a weight, how it wears, where it hangs.
//! `Inventory` is the bag: a grid pack, a hide that opens on the ground, strap slots, access times, weight, wear and a text save (`rules`).
//! The Gobo module `inventory` is for the scripts; the game draws the bag and moves the items with the pointer.
use bevy::asset::{AssetLoader, LoadContext, LoadedFolder, io::Reader};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use serde::Deserialize;

pub mod rules;

pub use rules::{Added, HIDE, Inventory, PACK, Piece, Place, REACH, Strap, Worn, cells, extent};

/// One kind of item.
#[derive(Asset, TypePath, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ItemDef {
    pub id: String,
    /// What the player reads, and what scripts call it ("Salt", "Scroll of Throw Sand").
    pub name: String,
    /// What it is for the game: "food", "scroll", "book", "material", "hide"...
    pub kind: String,
    /// How the game draws it ("slab", "book", "scroll", "vial", "loaf", "roll", "pinch", "lump").
    pub look: String,
    pub colour: String,
    pub accent: String,
    /// Its cells on the grid: rows split by `/`, `X` a cell ("XX/X.").
    pub shape: String,
    pub weight: f32,
    /// How thick it is, in metres.
    pub thick: f32,
    /// How many hands it takes (a strap row of the hands has two slots).
    pub hands: u8,
    /// How many slots it takes on each strap (0: it does not hang there).
    pub back: u8,
    pub belt: u8,
    pub hip: u8,
    /// Where it is worn on the body ("head", "chest", "arms", "legs"), or empty.
    pub wear: String,
    /// What it looks like on the body ("hat", "hood", "jerkin", "bracers", "boots", "dagger", "sword", "pouch", "lamp"): empty, the look of the item.
    pub gear: String,
    /// How much it wears in a minute (1 breaks it), and by each use.
    pub wear_minute: f32,
    pub wear_use: f32,
    /// How many fit in one piece of the bag.
    pub stack: u32,
    /// "cuts" (not in the hide), "fragile" (not in the hide), "hard" (bulky ones not in the hide), "bare" (not in the pack), "smell".
    pub flags: Vec<String>,
    pub value: i64,
    pub text: String,
}

impl Default for ItemDef {
    fn default() -> Self {
        ItemDef {
            id: String::new(),
            name: String::new(),
            kind: "material".into(),
            look: "slab".into(),
            colour: "#8a7a5a".into(),
            accent: "#c8b88a".into(),
            shape: "X".into(),
            weight: 0.3,
            thick: 0.05,
            hands: 1,
            back: 0,
            belt: 0,
            hip: 0,
            wear: String::new(),
            gear: String::new(),
            wear_minute: 0.0,
            wear_use: 0.0,
            stack: 1,
            flags: vec![],
            value: 0,
            text: String::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename = "Data")]
struct File {
    #[allow(dead_code)]
    version: u32,
    r#type: String,
    values: ItemDef,
}

/// Reads the text of a `.data.ron` of type `Item`.
pub fn read(text: &str) -> Result<ItemDef, String> {
    let file: File = ron::from_str(text).map_err(|e| e.to_string())?;
    match () {
        _ if file.r#type != "Item" => Err(format!("its type is `{}`, not `Item`", file.r#type)),
        _ if file.values.name.is_empty() => Err("an item needs a name".into()),
        _ if !file.values.shape.contains('X') => Err("an item needs a shape with at least one X".into()),
        _ => Ok(file.values),
    }
}

#[derive(Default, TypePath)]
struct ItemLoader;

impl AssetLoader for ItemLoader {
    type Asset = ItemDef;
    type Settings = ();
    type Error = std::io::Error;
    fn extensions(&self) -> &[&str] {
        &["item.data.ron"]
    }
    async fn load(&self, reader: &mut dyn Reader, _: &(), _: &mut LoadContext<'_>) -> Result<ItemDef, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        read(&String::from_utf8_lossy(&bytes)).map_err(std::io::Error::other)
    }
}

/// The folder of the item assets.
#[derive(Resource)]
pub struct ItemsFolder {
    pub path: String,
    handle: Option<Handle<LoadedFolder>>,
}

impl Default for ItemsFolder {
    fn default() -> Self {
        ItemsFolder { path: "data/items".into(), handle: None }
    }
}

fn start(server: Res<AssetServer>, mut folder: ResMut<ItemsFolder>) {
    let path = folder.path.clone();
    folder.handle = Some(server.load_folder(path));
}

/// Takes the item definitions in when the folder is loaded, then the text of a save that waited for them.
fn collect(server: Res<AssetServer>, folder: Res<ItemsFolder>, defs: Res<Assets<ItemDef>>, mut inventory: ResMut<Inventory>) {
    if !inventory.ready
        && let Some(handle) = &folder.handle
        && server.is_loaded_with_dependencies(handle)
    {
        inventory.defs = defs.iter().map(|(_, d)| (d.name.clone(), d.clone())).collect();
        inventory.ready = true;
        inventory.touch();
    }
    inventory.settle();
}

pub struct InventoryApi;

fn with<T>(ctx: &mut HostCtx, f: impl FnOnce(&mut Inventory) -> T) -> T {
    f(&mut ctx.world().resource_mut::<Inventory>())
}

/// What the hero carries, for the scripts.
#[gobo::module(name = "inventory", ctx = HostCtx)]
impl InventoryApi {
    /// One more of this item. Where it went: "stacked", "pack", "strap" or "ground" (it did not fit and lies round the hero).
    pub fn add(ctx: &mut HostCtx, item: String) -> String {
        if item.is_empty() || item.contains([';', '=', '|']) {
            return String::new();
        }
        with(ctx, |b| b.add(&item).word().to_string())
    }
    /// Uses one of this item up, from what can be reached: true if there was one.
    pub fn take(ctx: &mut HostCtx, item: String) -> bool {
        with(ctx, |b| b.take(&item))
    }
    /// How many of this item can be reached.
    pub fn count(ctx: &mut HostCtx, item: String) -> i64 {
        with(ctx, |b| i64::from(b.count(&item)))
    }
    pub fn has(ctx: &mut HostCtx, item: String) -> bool {
        with(ctx, |b| b.count(&item) > 0)
    }
    /// How many pieces are carried.
    pub fn total(ctx: &mut HostCtx) -> i64 {
        with(ctx, |b| (0..b.pieces.len()).filter(|&i| b.carried(i)).count() as i64)
    }
    /// What is carried, in kilograms, and how fast the hero walks with it (1 is as fast as with nothing).
    pub fn weight(ctx: &mut HostCtx) -> f64 {
        with(ctx, |b| f64::from(b.carried_kg()))
    }
    pub fn speed(ctx: &mut HostCtx) -> f64 {
        with(ctx, |b| f64::from(b.speed()))
    }
    /// How fast the hero walks when the back feels the load `felt` times (a strong back is below 1).
    pub fn speed_felt(ctx: &mut HostCtx, felt: f64) -> f64 {
        with(ctx, |b| f64::from(b.speed_felt(felt as f32)))
    }
    /// Seconds to take this item into the hands from the nearest place that has it (-1: it cannot be reached).
    pub fn access(ctx: &mut HostCtx, item: String) -> f64 {
        with(ctx, |b| f64::from(b.access_of(&item)))
    }
    /// Wears one of this item by a use: true if there was one.
    pub fn wear_use(ctx: &mut HostCtx, item: String) -> bool {
        with(ctx, |b| b.wear_use(&item))
    }
    /// How worn the most worn piece of this item is: 0 as new, 1 about to break (-1: none carried).
    pub fn wear(ctx: &mut HostCtx, item: String) -> f64 {
        with(ctx, |b| f64::from(b.wear_of(&item)))
    }
    /// What the item data says: its kind and its text.
    pub fn kind(ctx: &mut HostCtx, item: String) -> String {
        with(ctx, |b| b.def(&item).kind)
    }
    pub fn text(ctx: &mut HostCtx, item: String) -> String {
        with(ctx, |b| b.def(&item).text)
    }
    /// The names of what is on a place of the body: "head", "chest", "arms", "legs" (worn) or a strap ("hands", "back", "belt", "hip"), with commas; empty when nothing is there.
    pub fn on(ctx: &mut HostCtx, place: String) -> String {
        with(ctx, |b| b.on(&place))
    }
    /// The item data is loaded.
    pub fn ready(ctx: &mut HostCtx) -> bool {
        with(ctx, |b| b.ready)
    }
    /// True once after the bag changed: the moment to write the save.
    pub fn changed(ctx: &mut HostCtx) -> bool {
        with(ctx, |b| b.ready && b.take_changed())
    }
    /// The bag as text to keep in a save, and the way back.
    pub fn dump(ctx: &mut HostCtx) -> String {
        with(ctx, |b| b.dump())
    }
    pub fn restore(ctx: &mut HostCtx, text: String) {
        with(ctx, |b| b.restore(&text));
    }
    /// Gives a list "Salt=3;Bread=1".
    pub fn give_list(ctx: &mut HostCtx, text: String) {
        with(ctx, |b| b.give_list(&text));
    }
    /// Empties the bag.
    pub fn clear(ctx: &mut HostCtx) {
        with(ctx, |b| b.clear());
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.inventory: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(InventoryApi::module());
        app.init_asset::<ItemDef>()
            .init_asset_loader::<ItemLoader>()
            .init_resource::<Inventory>()
            .init_resource::<ItemsFolder>()
            .add_systems(Startup, start)
            .add_systems(Update, collect);
    }
}

/// The text of `scripts/host.goboi`: the interface of `inventory` for the language server.
pub fn interface() -> String {
    format!("// The interface of prism.inventory (made by `cargo test` in crate/): the inventory module.\n{}", InventoryApi::module().goboi())
}
