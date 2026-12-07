//! The user types of the stub game, shared by the game binary and by the offline schema dumper.
use bevy::prelude::*;

/// A plain component with ranges the editor would like to know about.
#[derive(Component, Reflect, Default, Debug, Clone)]
#[reflect(Component, Default)]
pub struct Health {
    /// Hit points.
    pub current: f32,
    /// Maximum hit points.
    pub max: f32,
}

/// An enum component.
#[derive(Component, Reflect, Default, Debug, Clone, PartialEq)]
#[reflect(Component, Default)]
pub enum Faction {
    /// Friendly.
    #[default]
    Player,
    /// Hostile, with an aggro radius.
    Enemy {
        /// Aggro radius.
        radius: f32,
    },
    /// Neutral with a tag.
    Neutral(String),
}

/// A nested struct inside a component, with a `Vec`, an `Option`, a tuple and a map.
#[derive(Reflect, Default, Debug, Clone)]
pub struct Loot {
    /// Item names.
    pub items: Vec<String>,
    /// A guaranteed drop.
    pub guaranteed: Option<String>,
    /// A drop weight per tier.
    pub weights: (f32, f32),
    /// Counts.
    pub counts: std::collections::HashMap<String, u32>,
}

/// A component holding the nested struct and an asset handle.
#[derive(Component, Reflect, Default, Debug, Clone)]
#[reflect(Component, Default)]
pub struct Chest {
    /// What is inside.
    pub loot: Loot,
    /// A mesh handle (an asset reference).
    pub lid: Handle<Mesh>,
    /// The entity it opens.
    pub opens: Option<Entity>,
}

/// A generic component (the registry must name each instantiation separately).
#[derive(Component, Reflect, Default, Debug, Clone)]
#[reflect(Component, Default)]
pub struct Tagged<T: Reflect + TypePath + Default + Clone> {
    /// The payload.
    pub value: T,
}

/// A component that is **not** reflected at all (invisible to any schema): the opaque-row case.
#[derive(Component, Default)]
pub struct NotReflected(pub u32);

/// A reflected component whose registration was forgotten (`register_type` not called).
#[derive(Component, Reflect, Default, Debug, Clone)]
#[reflect(Component, Default)]
pub struct Forgotten {
    /// A value.
    pub v: i32,
}

/// Registers the stub's types the way a game plugin would.
pub struct StubTypesPlugin;

impl Plugin for StubTypesPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<Health>()
            .register_type::<Faction>()
            .register_type::<Loot>()
            .register_type::<Chest>()
            .register_type::<Tagged<f32>>()
            .register_type::<Tagged<String>>();
        // `Forgotten` is deliberately not registered.
    }
}

/// The same JSON as BRP's `registry.schema`, computed without a server: the offline path.
///
/// `componentInfo` (storage, mutability) only exists for components the `World` has registered, which
/// a running game does by spawning them; offline we register every reflected component first so the
/// two outputs are identical.
pub fn dump_schema(world: &mut World) -> serde_json::Value {
    let registry = world.resource::<AppTypeRegistry>().clone();
    {
        let reg = registry.read();
        let comps: Vec<_> = reg.iter_with_data::<ReflectComponent>().map(|(_, rc)| rc.clone()).collect();
        drop(reg);
        for rc in comps {
            rc.register_component(world);
        }
    }
    bevy::remote::builtin_methods::export_registry_types(In(None), world).expect("schema")
}
