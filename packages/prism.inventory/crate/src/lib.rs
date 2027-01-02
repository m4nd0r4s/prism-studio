//! `prism.inventory`: a runtime package. An item is a data asset (`type: "Item"`, a file `name.item.data.ron` under `data/items/`): a name, a shape on the grid, a weight, how it wears, where it hangs.
//! `Inventory` is the bag: a grid pack, a hide that opens on the ground, strap slots, access times, weight, wear and a text save (`rules`).
//! The Gobo module `inventory` is for the scripts; the game draws the bag and moves the items with the pointer.
use bevy::asset::{AssetLoader, LoadContext, LoadedFolder, io::Reader};
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};
use serde::Deserialize;

pub mod rules;

pub use rules::{Action, Added, DROP_REACH, HIDE, Inventory, Meta, PACK, Piece, Place, REACH, Strap, Worn, cells, extent};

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
    /// How much it wears by each use (1 breaks it). What wears with time is read from the material (its corrosion).
    pub wear_use: f32,
    /// How many fit in one piece of the bag.
    pub stack: u32,
    /// "cuts" (not in the hide), "fragile" (not in the hide), "hard" (bulky ones not in the hide), "bare" (not in the pack), "smell".
    pub flags: Vec<String>,
    pub value: i64,
    pub text: String,
    /// What it can be besides its kind: "edible", "drink", "tool", "weapon", "armour", "clothing", "scroll", "book", "belt", "container", "material". The kind counts as a tag too.
    pub tags: Vec<String>,
    /// What it is made of ("iron", "leather", "wool"): a made item says it in its own data.
    pub material: String,
    /// How many points of wear it takes before it breaks (0: it does not wear by use; a weapon loses one per hit, armour some per blow taken).
    pub durability: f32,
    /// For a belt: how many quick slots it gives (1 to 3). Without a belt there is one.
    pub belt_slots: u8,
    /// For armour: the share of a blow it keeps off the hero (0.1 is a tenth), before it wears out.
    pub defense: f32,
    /// How many uses or portions one has (a scroll, a skin of water, a loaf cut in three): a piece with charges is never stacked.
    pub charges: u32,
    /// How many pages it has to write on (a grimoire); 0 for what has none. What is written lives in the piece (`Meta::pages`).
    pub pages: u8,
    /// How many points of steadiness the thing adds to what is done with it in the hand (a grimoire's bonus to the stability of its seals).
    pub steady: u8,
    /// For a sheath: the longest blade it takes, in metres (0: it holds nothing). A blade in a sheath is safe in the pack and the hide, and takes the sheath's reach plus a draw.
    pub holds: f32,
}

impl ItemDef {
    /// The kind or the tags say so.
    pub fn has(&self, tag: &str) -> bool {
        self.kind == tag || self.tags.iter().any(|t| t == tag) || (tag == "edible" && self.kind == "food")
    }
    /// Whether wear ends in a broken piece that stays (instead of a thing that is used up or spoils).
    pub fn breaks(&self) -> bool {
        self.durability > 0.0 || ["weapon", "armour", "clothing", "tool", "belt", "container"].iter().any(|k| self.has(k))
    }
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
            wear_use: 0.0,
            stack: 1,
            flags: vec![],
            value: 0,
            text: String::new(),
            tags: vec![],
            material: String::new(),
            durability: 0.0,
            belt_slots: 0,
            defense: 0.0,
            charges: 0,
            pages: 0,
            steady: 0,
            holds: 0.0,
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
fn collect(server: Res<AssetServer>, folder: Res<ItemsFolder>, defs: Res<Assets<ItemDef>>, mut inventory: ResMut<Inventory>, table: Option<Res<prism_materials::Table>>, wet: Option<Res<prism_materials::Wetness>>) {
    // the materials of `prism.materials` (the corrosion of a piece) and how wet it is where the hero stands
    if let Some(t) = table
        && t.is_changed()
    {
        inventory.table = (*t).clone();
    }
    if let Some(w) = wet {
        inventory.wet = w.0;
    }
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

/// The piece a quick slot of the belt stands for: what hangs there, or the blade in it when it is a sheath that holds one (the key draws it).
fn in_slot(b: &Inventory, slot: i64) -> Option<usize> {
    let i = b.belt_piece(slot as i32)?;
    Some(b.holding(i).unwrap_or(i))
}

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
    /// How tired the load makes the body, 0 (up to 12 kg) to 1 (34 kg and more), for a back that feels the load `felt` times.
    pub fn load_share(ctx: &mut HostCtx, felt: f64) -> f64 {
        with(ctx, |b| f64::from(b.load_share(felt as f32)))
    }
    /// Does something smell within `reach` metres of this point, strongly enough to carry that far? (The hero's own pack, the open hide, a thing on the ground.)
    pub fn scent_near(ctx: &mut HostCtx, x: f64, z: f64, reach: f64) -> bool {
        with(ctx, |b| b.scent_near((x as f32, z as f32), reach as f32).is_some())
    }
    /// Where the nearest such smell comes from (x, z), and how strong it is (see `scent_near`; the point itself when there is none).
    pub fn scent_x(ctx: &mut HostCtx, x: f64, z: f64, reach: f64) -> f64 {
        with(ctx, |b| f64::from(b.scent_near((x as f32, z as f32), reach as f32).map_or(x as f32, |(s, _)| s.0)))
    }
    pub fn scent_z(ctx: &mut HostCtx, x: f64, z: f64, reach: f64) -> f64 {
        with(ctx, |b| f64::from(b.scent_near((x as f32, z as f32), reach as f32).map_or(z as f32, |(s, _)| s.1)))
    }
    pub fn scent_strength(ctx: &mut HostCtx, x: f64, z: f64, reach: f64) -> f64 {
        with(ctx, |b| f64::from(b.scent_near((x as f32, z as f32), reach as f32).map_or(0.0, |(_, k)| k)))
    }
    /// A creature at this point goes through the laid hide when the hero is not by it: the name of what it ate (empty when it did not reach it or nothing there smells).
    pub fn rummage(ctx: &mut HostCtx, x: f64, z: f64, reach: f64) -> String {
        with(ctx, |b| b.rummage((x as f32, z as f32), reach as f32).unwrap_or_default())
    }
    /// Puts a blade into the closest free sheath it fits: empty when it went, else why not.
    pub fn sheathe(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| match b.find(uid as u32) {
            Some(i) => b.sheathe(i).err().unwrap_or_default(),
            None => "There is nothing to sheathe".into(),
        })
    }
    /// Is the piece in a sheath?
    pub fn sheathed(ctx: &mut HostCtx, uid: i64) -> bool {
        with(ctx, |b| b.find(uid as u32).is_some_and(|i| b.sheath_of(i).is_some()))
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
    /// The number of the first piece on a place of the body or a strap (see `on`), 0 when nothing is there.
    pub fn uid_on(ctx: &mut HostCtx, place: String) -> i64 {
        with(ctx, |b| b.uid_on(&place))
    }
    /// What a piece is made of: the material of its blade (or its first part) when it was made at a bench, else the material of its kind; empty when it has none.
    pub fn material_of(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| {
            let Some(i) = b.find(uid as u32) else { return String::new() };
            let piece = &b.pieces[i];
            let part = piece.meta.as_ref().map(|m| m.part("blade").to_string()).filter(|m| !m.is_empty()).or_else(|| piece.meta.as_ref().and_then(|m| m.parts.first().map(|(_, material)| material.clone())));
            part.unwrap_or_else(|| b.def(&piece.name).material)
        })
    }
    /// One more of this item as a piece of its own (never stacked: a made item, a named one): its number, 0 when the data is not loaded. Fill it in with `set_field`.
    pub fn add_unique(ctx: &mut HostCtx, item: String) -> i64 {
        if item.is_empty() || item.contains([';', '=', '|']) {
            return 0;
        }
        with(ctx, |b| i64::from(b.add_unique(&item, Meta::default()).1))
    }
    /// One more of this item stamped with who gave it, where, how well and on which day of the game (`Day 12`) (a loaf from the baker, the pay of a job): pieces with the same stamp stack. Its number, 0 when the data is not loaded.
    pub fn add_stamped(ctx: &mut HostCtx, item: String, maker: String, place: String, grade: String, day: i64) -> i64 {
        if item.is_empty() || item.contains([';', '=', '|']) {
            return 0;
        }
        let meta = Meta { maker, when: format!("Day {day}"), place, grade, ..Meta::default() };
        with(ctx, |b| i64::from(b.add_unique(&item, meta).1))
    }
    /// Lays a piece on the ground at a point of the world (a drop, a reward left on the floor): its number. Fill it in with `set_field`.
    pub fn lay(ctx: &mut HostCtx, item: String, x: f64, z: f64) -> i64 {
        if item.is_empty() || item.contains([';', '=', '|']) {
            return 0;
        }
        with(ctx, |b| i64::from(b.lay(&item, None, (x as f32, z as f32))))
    }
    /// Lays a piece on the ground like `lay`, and offers it to the world when people play together (a harvest, a reward left on the floor: everybody sees it and the first to reach takes it). Alone it is `lay`.
    pub fn lay_for_all(ctx: &mut HostCtx, item: String, x: f64, z: f64) -> i64 {
        if item.is_empty() || item.contains([';', '=', '|']) {
            return 0;
        }
        with(ctx, |b| {
            let uid = b.lay(&item, None, (x as f32, z as f32));
            b.offer(uid);
            i64::from(uid)
        })
    }
    /// Offers a piece that lies on the ground to the world (a script that filled it in with `set_field` first).
    pub fn offer(ctx: &mut HostCtx, uid: i64) {
        with(ctx, |b| b.offer(uid as u32));
    }
    /// Writes what is known of a piece: maker, when, place, grade, title, seal, durability (its own points), charges, material ("hide@moss boar you hunted", one more each time), part ("blade=iron"), measure ("length=0.9"), note (one more line of history).
    pub fn set_field(ctx: &mut HostCtx, uid: i64, key: String, value: String) -> bool {
        with(ctx, |b| {
            let Some(i) = b.find(uid as u32) else { return false };
            let ok = b.pieces[i].meta.get_or_insert_with(Meta::default).set(&key, &value);
            b.touch();
            ok
        })
    }
    /// What was measured on a piece under this name ("length", "weight"), 0 when nothing was.
    pub fn measure(ctx: &mut HostCtx, uid: i64, name: String) -> f64 {
        with(ctx, |b| b.find(uid as u32).and_then(|i| b.pieces[i].meta.as_ref().map(|m| f64::from(m.measure(&name)))).unwrap_or(0.0))
    }
    /// The number of the weapon in the hands (0 when the hands hold none), broken or not.
    pub fn wielded(ctx: &mut HostCtx) -> i64 {
        with(ctx, |b| b.wielded().map_or(0, |i| i64::from(b.pieces[i].uid)))
    }
    /// The piece with pages that the hands hold (a grimoire), 0 when none.
    pub fn held_book(ctx: &mut HostCtx) -> i64 {
        with(ctx, |b| b.held_book().map_or(0, |i| i64::from(b.pieces[i].uid)))
    }
    /// How many pages the item has to write on (0: it has none), and how many points of steadiness it adds.
    pub fn page_limit(ctx: &mut HostCtx, item: String) -> i64 {
        with(ctx, |b| i64::from(b.def(&item).pages))
    }
    pub fn steady_of(ctx: &mut HostCtx, item: String) -> i64 {
        with(ctx, |b| i64::from(b.def(&item).steady))
    }
    /// The pages written on a piece, and what each says: its name and its text.
    pub fn pages_of(ctx: &mut HostCtx, uid: i64) -> i64 {
        with(ctx, |b| b.find(uid as u32).and_then(|i| b.pieces[i].meta.as_ref().map(|m| m.pages.len() as i64)).unwrap_or(0))
    }
    pub fn page_name(ctx: &mut HostCtx, uid: i64, page: i64) -> String {
        with(ctx, |b| b.find(uid as u32).and_then(|i| b.pieces[i].meta.as_ref().and_then(|m| usize::try_from(page).ok().and_then(|p| m.pages.get(p).map(|x| x.0.clone())))).unwrap_or_default())
    }
    pub fn page_text(ctx: &mut HostCtx, uid: i64, page: i64) -> String {
        with(ctx, |b| b.find(uid as u32).and_then(|i| b.pieces[i].meta.as_ref().and_then(|m| usize::try_from(page).ok().and_then(|p| m.pages.get(p).map(|x| x.1.clone())))).unwrap_or_default())
    }
    /// Writes a page of a piece (the one of that name again if there is one): its number, -1 when there is no room, -2 when the piece has no pages.
    pub fn page_write(ctx: &mut HostCtx, uid: i64, name: String, text: String) -> i64 {
        with(ctx, |b| match b.find(uid as u32).map(|i| b.write_page(i, &name, &text)) {
            Some(Ok(at)) => at as i64,
            Some(Err("no room")) => -1,
            _ => -2,
        })
    }
    /// Tears a page out of a piece: true when there was one.
    pub fn page_tear(ctx: &mut HostCtx, uid: i64, page: i64) -> bool {
        with(ctx, |b| b.find(uid as u32).zip(usize::try_from(page).ok()).and_then(|(i, p)| b.tear_page(i, p)).is_some())
    }
    /// Reads a field of a piece (the same names, and "history", "parts", "measure:length", "part:blade").
    pub fn field(ctx: &mut HostCtx, uid: i64, key: String) -> String {
        with(ctx, |b| b.find(uid as u32).and_then(|i| b.pieces[i].meta.as_ref().map(|m| m.get(&key))).unwrap_or_default())
    }
    /// The number of the piece that can be reached and has this name (the least worn one first), 0 when there is none.
    pub fn uid_of(ctx: &mut HostCtx, item: String) -> i64 {
        with(ctx, |b| {
            (0..b.pieces.len()).filter(|&i| b.pieces[i].name == item && !b.pieces[i].broken && b.reachable(i)).min_by(|&x, &y| b.pieces[x].wear.total_cmp(&b.pieces[y].wear)).map_or(0, |i| i64::from(b.pieces[i].uid))
        })
    }
    /// The numbers of every reachable piece with this name, with commas (the least worn first): for lists where each piece is told apart by its fields.
    pub fn uids_of(ctx: &mut HostCtx, item: String) -> String {
        with(ctx, |b| {
            let mut found: Vec<usize> = (0..b.pieces.len()).filter(|&i| b.pieces[i].name == item && !b.pieces[i].broken && b.reachable(i)).collect();
            found.sort_by(|&x, &y| b.pieces[x].wear.total_cmp(&b.pieces[y].wear));
            found.iter().map(|&i| b.pieces[i].uid.to_string()).collect::<Vec<_>>().join(",")
        })
    }
    /// Where a piece is: "pack", "hide", "ground", a strap ("hands", "back", "belt", "hip") or a place of the body ("head", "chest", "arms", "legs", "waist"); empty when there is no such piece.
    pub fn place_of(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| {
            b.find(uid as u32)
                .map(|i| match b.pieces[i].place {
                    Place::Pack(..) => "pack",
                    Place::Hide(..) => "hide",
                    Place::Ground(..) => "ground",
                    Place::Strap(s, _) => s.name(),
                    Place::Worn(w) => w.name(),
                    Place::Sheathed(..) => "sheath",
                })
                .unwrap_or_default()
                .to_string()
        })
    }
    /// How worn a piece is, from 0 (new) to 1 (about to break). For making things in a test or a trade.
    pub fn set_wear(ctx: &mut HostCtx, uid: i64, wear: f64) {
        with(ctx, |b| {
            if let Some(i) = b.find(uid as u32) {
                b.pieces[i].wear = (wear as f32).clamp(0.0, 1.0);
                b.touch();
            }
        });
    }
    /// Breaks a piece, or makes it whole (for tests and trades).
    pub fn set_broken(ctx: &mut HostCtx, uid: i64, broken: bool) {
        with(ctx, |b| {
            if let Some(i) = b.find(uid as u32) {
                b.pieces[i].broken = broken;
                if broken {
                    b.pieces[i].wear = 1.0;
                }
                b.touch();
            }
        });
    }
    /// Whether this kind of item stacks (a pile of salt) or each one is a piece of its own (a hide, a blade).
    pub fn stacks(ctx: &mut HostCtx, item: String) -> bool {
        with(ctx, |b| b.def(&item).stack > 1)
    }
    /// What a piece is called (its own name if it has one), and the name of its kind of item.
    pub fn shown(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| b.find(uid as u32).map(|i| b.pieces[i].shown()).unwrap_or_default())
    }
    pub fn name_of(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| b.find(uid as u32).map(|i| b.pieces[i].name.clone()).unwrap_or_default())
    }
    /// One use of the piece (a portion if it has charges): true if it is gone.
    pub fn consume(ctx: &mut HostCtx, uid: i64) -> bool {
        with(ctx, |b| b.find(uid as u32).is_some_and(|i| b.consume(i)))
    }
    /// Seconds to take this piece into the hands from where it is (-1: unknown).
    pub fn access_uid(ctx: &mut HostCtx, uid: i64) -> f64 {
        with(ctx, |b| b.find(uid as u32).map_or(-1.0, |i| f64::from(b.access(i))))
    }
    /// Whether the item (by name) is of this tag or kind ("edible", "weapon", "tool"...).
    pub fn has_tag(ctx: &mut HostCtx, item: String, tag: String) -> bool {
        with(ctx, |b| b.def(&item).has(&tag))
    }
    /// How many quick slots the belt has now (1 without a belt, up to 3 with one), and what is in each (empty when nothing). The number is 0 for an empty slot.
    pub fn belt_slots(ctx: &mut HostCtx) -> i64 {
        with(ctx, |b| i64::from(b.belt_slots()))
    }
    pub fn belt_item(ctx: &mut HostCtx, slot: i64) -> String {
        with(ctx, |b| in_slot(b, slot).map(|i| b.pieces[i].name.clone()).unwrap_or_default())
    }
    /// What the HUD writes under a quick slot: how many ("x3") when there are several, else its name.
    pub fn belt_label(ctx: &mut HostCtx, slot: i64) -> String {
        with(ctx, |b| {
            let Some(i) = in_slot(b, slot) else { return String::new() };
            let p = &b.pieces[i];
            if p.count > 1 { format!("x{}", p.count) } else { p.shown().chars().take(10).collect() }
        })
    }
    pub fn belt_uid(ctx: &mut HostCtx, slot: i64) -> i64 {
        with(ctx, |b| in_slot(b, slot).map_or(0, |i| i64::from(b.pieces[i].uid)))
    }
    /// Hangs a piece on the belt, or draws a weapon into the hands, or puts something on: "" when it went, else why not.
    pub fn equip(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| match b.find(uid as u32) {
            Some(i) => b.equip(i).err().unwrap_or_default(),
            None => "Nothing there".into(),
        })
    }
    /// Takes a piece off the body or out of the hands, back into the pack: "" when it went, else why not.
    pub fn unequip(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| match b.find(uid as u32) {
            Some(i) => b.unequip(i).err().unwrap_or_default(),
            None => "Nothing there".into(),
        })
    }
    /// Hangs a piece from the first free quick slot of the belt: "" when it went, else why not.
    pub fn to_belt(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| match b.find(uid as u32) {
            Some(i) => b.to_belt(i).err().unwrap_or_default(),
            None => "Nothing there".into(),
        })
    }
    /// Hangs a piece from the first free place of the back (two slots for a long weapon): "" when it went, else why not.
    pub fn to_back(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| match b.find(uid as u32) {
            Some(i) => b.to_strap(i, Strap::Back).err().unwrap_or_default(),
            None => "Nothing there".into(),
        })
    }
    /// A blow landed with the weapon in the hands: it wears by `points`. The name of the weapon if it broke just now, else empty.
    pub fn wield_hit(ctx: &mut HostCtx, points: f64) -> String {
        with(ctx, |b| b.wield_hit(points as f32).unwrap_or_default())
    }
    /// Whether the weapon in the hands is broken.
    pub fn wield_broken(ctx: &mut HostCtx) -> bool {
        with(ctx, |b| b.wield_broken())
    }
    /// The share of a blow that the armour worn keeps off, from 0 to 0.75.
    pub fn armour_cut(ctx: &mut HostCtx) -> f64 {
        with(ctx, |b| f64::from(b.defense()))
    }
    /// The weapon in the hands pays for a blow it landed or stopped: points of integrity and a share of the edge. The name of the weapon if it broke just now, else empty.
    pub fn wield_wear(ctx: &mut HostCtx, integrity: f64, edge: f64) -> String {
        with(ctx, |b| b.wield_wear(prism_materials::Cost { integrity: integrity as f32, edge: edge as f32 }).unwrap_or_default())
    }
    /// What is left of the edge of the weapon in the hands (1 keen, 0 dull; 1 when the hands are bare), its head's hardness (0 when none), and whether the head cuts or pierces.
    pub fn wield_edge(ctx: &mut HostCtx) -> f64 {
        with(ctx, |b| f64::from(b.wield_edge()))
    }
    pub fn wield_hardness(ctx: &mut HostCtx) -> f64 {
        with(ctx, |b| f64::from(b.wield_props().map_or(0.0, |p| p.hardness)))
    }
    pub fn wield_edged(ctx: &mut HostCtx) -> bool {
        with(ctx, |b| b.wield_edged())
    }
    /// The edge (or finish) of a piece, 0 to 1, and its integrity left as a share of its most (1 as new). -1 when there is no such piece.
    pub fn edge(ctx: &mut HostCtx, uid: i64) -> f64 {
        with(ctx, |b| b.find(uid as u32).map_or(-1.0, |i| f64::from(b.pieces[i].edge)))
    }
    /// The inspect card of a piece as text (lines joined by " / "), empty when there is no such piece.
    pub fn card(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| b.find(uid as u32).map_or(String::new(), |i| b.inspect(i).join(" / ")))
    }
    /// The card of something that is not in the bag but offered by another person (a trade token such as `Bread|3|0|-|0.000` or `Salt=2`), as text (lines joined by " / ").
    pub fn inspect_text(ctx: &mut HostCtx, token: String) -> String {
        with(ctx, |b| b.inspect_token(&token).join(" / "))
    }
    pub fn integrity(ctx: &mut HostCtx, uid: i64) -> f64 {
        with(ctx, |b| b.find(uid as u32).map_or(-1.0, |i| f64::from(1.0 - b.pieces[i].wear)))
    }
    /// Sets the edge of a piece (for tests, and for the trades that grind and polish).
    pub fn set_edge(ctx: &mut HostCtx, uid: i64, edge: f64) {
        with(ctx, |b| {
            if let Some(i) = b.find(uid as u32) {
                b.pieces[i].edge = (edge as f32).clamp(0.0, 1.0);
                b.touch();
            }
        });
    }
    /// The tier of a piece, 0 Copper to 7 Platinum (what a Grade ember raises), its name and its colour for a frame ("#ff7333"). -1 and empty when there is no such piece.
    pub fn tier(ctx: &mut HostCtx, uid: i64) -> i64 {
        with(ctx, |b| b.find(uid as u32).map_or(-1, |i| i64::from(b.tier_of(i))))
    }
    pub fn tier_name(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| b.find(uid as u32).map(|i| rules::tier_name(b.tier_of(i)).to_string()).unwrap_or_default())
    }
    pub fn tier_colour(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| b.find(uid as u32).map(|i| rules::tier_colour(b.tier_of(i)).to_string()).unwrap_or_default())
    }
    /// How many Grade embers the hero carries, and whether the piece can take one (empty when it can, else why not).
    pub fn ember_count(ctx: &mut HostCtx) -> i64 {
        with(ctx, |b| i64::from(b.count(rules::EMBER)))
    }
    pub fn why_not_raise(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| b.find(uid as u32).map_or("Nothing there".into(), |i| b.why_not_raise(i)))
    }
    /// Works a Grade ember into the piece: the ember is used up and the piece goes up one tier. Empty when it was done, else why not.
    pub fn raise(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| match b.find(uid as u32) {
            Some(i) => b.raise(i).err().unwrap_or_default(),
            None => "Nothing there".into(),
        })
    }
    /// What the whetstone can do for this piece now: "Sharpen", "Polish" or empty. Whether the hero carries a whetstone.
    pub fn whet_action(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| b.find(uid as u32).and_then(|i| b.whet_action(i)).map(|a| a.label().to_string()).unwrap_or_default())
    }
    pub fn has_whetstone(ctx: &mut HostCtx) -> bool {
        with(ctx, |b| b.whetstone().is_some())
    }
    /// Puts the piece to the whetstone: its edge (or finish) comes back and the stone takes a little metal. Empty when it was done, else why not.
    pub fn whet(ctx: &mut HostCtx, uid: i64) -> String {
        with(ctx, |b| match b.find(uid as u32) {
            Some(i) => b.whet(i).err().unwrap_or_default().to_string(),
            None => "Nothing there".into(),
        })
    }
    /// The edge of a piece comes back whole (a smith's mending).
    pub fn regrind(ctx: &mut HostCtx, uid: i64) {
        with(ctx, |b| {
            if let Some(i) = b.find(uid as u32) {
                b.regrind(i);
            }
        });
    }
    /// The hero took a blow of this much: a piece of armour wears. The name of the piece if it broke just now, else empty.
    pub fn armour_hit(ctx: &mut HostCtx, blow: f64) -> String {
        with(ctx, |b| b.armour_hit(blow as f32).unwrap_or_default())
    }
    /// What lies on the ground within `reach` metres of the hero (the nearest one's name), empty when nothing.
    pub fn ground_near(ctx: &mut HostCtx, reach: f64) -> String {
        with(ctx, |b| b.ground_near(reach as f32).map(|i| b.pieces[i].shown()).unwrap_or_default())
    }
    /// Picks the nearest thing on the ground within `reach` metres up into the bag, without opening it: its name, or empty when there was nothing or the bag is full (the reason is then in `pick_up_why`).
    pub fn pick_up_near(ctx: &mut HostCtx, reach: f64) -> String {
        with(ctx, |b| {
            let Some(i) = b.ground_near(reach as f32) else { return String::new() };
            let name = b.pieces[i].shown();
            match b.pick_up(i) {
                Ok(_) => name,
                Err(why) => {
                    b.why = why;
                    String::new()
                }
            }
        })
    }
    pub fn pick_up_why(ctx: &mut HostCtx) -> String {
        with(ctx, |b| std::mem::take(&mut b.why))
    }
    /// The item data is loaded.
    pub fn ready(ctx: &mut HostCtx) -> bool {
        with(ctx, |b| b.ready)
    }
    /// The save was read (what is in the bag is what the player has).
    pub fn loaded(ctx: &mut HostCtx) -> bool {
        with(ctx, |b| b.is_loaded())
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
