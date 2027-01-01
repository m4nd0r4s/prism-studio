//! The component types of a **game**, for a Studio that does not link it (bead `prism-studio-nq1.67`).
//!
//! The game's binary reads its own registry with [`crate::schema`] and writes what it finds
//! (`StudioLink`, with `PRISM_DUMP_SCHEMA`); the Studio reads the file back and shows the fields of a
//! game's component as it shows Bevy's: in declaration order, with docs, ranges, choices and defaults.

use bevy::ecs::reflect::ReflectComponent;
use bevy::reflect::TypeRegistry;
use serde::{Deserialize, Serialize};

use crate::Value;
use crate::reflect::{default_value, find_type};
use crate::schema::{ComponentInfo, Ty, components, read_ty};

/// A component type of the game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameType {
    /// Its name, docs and crate.
    pub info: ComponentInfo,
    /// Its fields.
    pub ty: Ty,
    /// Its default value, as RON.
    default: Option<String>,
}

impl GameType {
    /// The default value, if the type has one.
    pub fn default_value(&self) -> Option<Value> {
        Value::parse(self.default.as_deref()?).ok()
    }
}

/// The component types of a game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GameTypes(Vec<GameType>);

impl GameTypes {
    /// Reads them from the registry of this process: every component but Bevy's own, which the Studio
    /// has too.
    pub fn read(registry: &TypeRegistry) -> Self {
        Self(
            components(registry)
                .into_iter()
                .filter(|i| !i.category.starts_with("bevy_"))
                .filter_map(|info| {
                    let reg = find_type(registry, &info.path).ok()?;
                    reg.data::<ReflectComponent>()?;
                    Some(GameType {
                        ty: read_ty(registry, reg.type_id()),
                        default: default_value(reg).map(|v| v.to_ron()),
                        info,
                    })
                })
                .collect(),
        )
    }

    /// The text of the file.
    pub fn to_text(&self) -> Result<String, String> {
        ron::to_string(self).map_err(|e| e.to_string())
    }

    /// Reads the file.
    pub fn parse(text: &str) -> Result<Self, String> {
        ron::from_str(text).map_err(|e| e.to_string())
    }

    /// The type a scene calls `name` (a short or a full path). `None` when the game has no such type, or
    /// more than one.
    pub fn get(&self, name: &str) -> Option<&GameType> {
        if let Some(t) = self.0.iter().find(|t| t.info.path == name) {
            return Some(t);
        }
        let mut found = self.0.iter().filter(|t| t.info.short == name);
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::*;

    /// How a door moves.
    #[derive(Component, Reflect)]
    #[reflect(Component, Default)]
    struct Door {
        /// Seconds to open.
        #[reflect(@std::ops::RangeInclusive::<f32>::new(0.1, 5.0))]
        seconds: f32,
        style: Style,
        key: Option<String>,
        at: Vec3,
    }
    impl Default for Door {
        fn default() -> Self {
            Self {
                seconds: 1.5,
                style: Style::Slide { far: 2.0 },
                key: None,
                at: Vec3::Y,
            }
        }
    }
    #[derive(Reflect)]
    enum Style {
        Swing,
        Slide { far: f32 },
    }

    #[test]
    fn a_game_type_is_the_same_after_the_file() {
        let mut r = TypeRegistry::default();
        r.register::<Door>();
        r.register::<Transform>();
        let text = GameTypes::read(&r).to_text().unwrap();
        let types = GameTypes::parse(&text).unwrap();
        assert!(types.get("Transform").is_none(), "Bevy's are the Studio's");
        let door = types.get("Door").expect("by its short name");
        assert_eq!(types.get(&door.info.path), Some(door));
        assert_eq!(
            (&door.info, &door.ty),
            (
                &crate::schema::component(&r, "Door").unwrap().0,
                &crate::schema::component(&r, "Door").unwrap().1
            )
        );
        assert_eq!(
            door.default_value(),
            default_value(find_type(&r, "Door").unwrap())
        );
        let Ty::Struct { fields, .. } = &door.ty else {
            panic!("a struct")
        };
        assert_eq!(fields[0].name, "seconds");
        assert_eq!(fields[0].range.map(|r| r.1), Some(5.0));
        // the docs are in when the build has `reflect_documentation`
        assert_eq!(fields[0].docs.as_deref(), Some("Seconds to open."));
    }
}
