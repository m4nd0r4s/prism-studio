//! Typed drag and drop (H1, §6.9 and §9.5): one **payload** for every drag in the Studio, and one
//! table that says what each target does with it.
//!
//! Sources: a row of the Hierarchy (entities, the selection if the row is selected) and a cell of
//! Assets (assets, with their kind from the library). Targets: a Hierarchy row, the Hierarchy's
//! empty area, the Scene view (a point on the ground) and an asset field of Details. The panels
//! keep the raw drag where they started it ([`crate::browser::Browser::drag`],
//! [`crate::scene_model::SceneState::drag`]); [`Studio::payload`] makes it a [`DragPayload`] and
//! [`plan`] turns a payload and a target into commands, or into the reason the target refuses it.

use bevy::math::Vec2;
use prism_scene::Value;
use prism_studio_core::scene::Place;

use crate::commands::StudioCommand;
use crate::model::Studio;
use crate::scene_model::{SceneCmd, pretty_name};
use crate::ui_editor::model::{DropAt, PaletteItem, UiCmd};

/// How far, in logical pixels, a pressed pointer has to move before the press is a drag.
///
/// Bevy starts a drag on the first move of a pressed pointer, however small, and on release it
/// drops on whatever is under the pointer *except the pressed entity*: a click with a trackpad's
/// jitter on a row dropped the row on the list behind it, which is the root. Nothing is dragged
/// (no payload, no ghost, no drop) until the pointer has moved this far, so a click never edits.
pub const DRAG_THRESHOLD: f32 = 6.0;

/// Whether a pointer that has moved `distance` since the press is dragging.
pub fn is_drag(distance: Vec2) -> bool {
    distance.length() >= DRAG_THRESHOLD
}

/// What is being dragged.
#[derive(Clone, Debug, PartialEq)]
pub enum DragPayload {
    /// Entities of the scene (ids).
    Entities(Vec<String>),
    /// Assets of the project: `(path, kind)`, the kind as the library says (`Scene`, `Model`,
    /// `Material`, `Texture`, `Audio`, `Script`, …).
    Assets(Vec<(String, String)>),
    /// A widget of the UI editor's palette (U2).
    Widget(PaletteItem),
}

impl DragPayload {
    /// What the drag ghost says: a name, or a count.
    pub fn label(&self) -> String {
        match self {
            DragPayload::Entities(v) if v.len() > 1 => format!("{} entities", v.len()),
            DragPayload::Entities(v) => v.first().cloned().unwrap_or_default(),
            DragPayload::Assets(v) if v.len() > 1 => format!("{} items", v.len()),
            DragPayload::Assets(v) => v.first().map(|a| a.0.clone()).unwrap_or_default(),
            DragPayload::Widget(i) => i.label(),
        }
    }
}

/// Where a drag is dropped in the scene.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A row of the Hierarchy (it becomes the new parent).
    Row(String),
    /// The Hierarchy's empty area (the root).
    Root,
    /// The Scene view, at this point on the ground.
    Viewport([f32; 3]),
}

/// What the scene knows about the entities a plan looks at.
pub struct Context<'a> {
    /// The selection (a dragged row that is selected drags all of it).
    pub selection: &'a [String],
    /// The type names of the components of an entity.
    pub components: &'a dyn Fn(&str) -> Vec<String>,
    /// Where the edit camera looks, for a drop that has no point of its own.
    pub focus: [f32; 3],
    /// The behaviours a script asset declares (their stable names: `ship::Ship`).
    pub scripts: &'a dyn Fn(&str) -> Vec<String>,
    /// The document is a UI document: a widget or a UI asset is added as a widget.
    pub ui: bool,
}

impl Studio {
    /// What is being dragged now, if anything.
    pub fn payload(&self) -> Option<DragPayload> {
        if let Some(item) = &self.ui.palette_drag {
            return Some(DragPayload::Widget(item.clone()));
        }
        if let Some(id) = &self.scene.drag {
            let ids = if self.scene.is_selected(id) {
                self.scene.selection.clone()
            } else {
                vec![id.clone()]
            };
            return Some(DragPayload::Entities(ids));
        }
        let paths = self.browser.drag.as_ref()?;
        let session = self.session()?;
        let assets = session
            .with_library(|lib| {
                paths
                    .iter()
                    .map(|p| {
                        let kind = lib
                            .files()
                            .get(p)
                            .map(|i| i.kind.as_str().to_string())
                            .unwrap_or_default();
                        (p.clone(), kind)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Some(DragPayload::Assets(assets))
    }

    /// What dropping the drag on `target` does, or why it cannot (`None`: nothing is dragged).
    pub fn drop_plan(&self, target: &Target) -> Option<Result<Vec<StudioCommand>, String>> {
        let payload = self.payload()?;
        if self.bound() {
            // PM1: the running world is not the scene; its structure waits for Stop
            return Some(Err(
                "The game is running: switch Source to the scene document to edit the scene".into(),
            ));
        }
        let comps = |id: &str| -> Vec<String> {
            self.scene
                .scene
                .as_ref()
                .and_then(|s| s.get(id))
                .map(|e| e.components.iter().map(|c| c.ty.clone()).collect())
                .unwrap_or_default()
        };
        let scripts = |path: &str| self.behaviours_of(path);
        let ctx = Context {
            selection: &self.scene.selection,
            components: &comps,
            focus: self.viewport.focus.to_array(),
            scripts: &scripts,
            ui: self.ui_doc().is_some(),
        };
        Some(plan(&payload, target, &ctx))
    }

    /// The behaviours the script asset `path` declares, by stable name.
    pub fn behaviours_of(&self, path: &str) -> Vec<String> {
        let Some(abs) = self.session().and_then(|s| s.asset_abs(path)) else {
            return Vec::new();
        };
        self.scripts
            .table
            .behaviours
            .iter()
            .filter(|b| b.file.as_deref() == Some(abs.as_path()))
            .map(|b| b.name.clone())
            .collect()
    }

    /// Whether everything being dragged is a script (Details' body takes only those).
    pub fn dragging_scripts(&self) -> bool {
        matches!(self.payload(), Some(DragPayload::Assets(a))
            if !a.is_empty() && a.iter().all(|(_, k)| k == "Script"))
    }

    /// The asset an asset field of handle type `handle` takes from the drag, or why not.
    pub fn field_drop(&self, handle: &str) -> Option<Result<String, String>> {
        Some(field_drop(&self.payload()?, handle))
    }
}

/// The asset an asset field of handle type `handle` takes from `payload` (the reference field's
/// rule, [`crate::refs::accepts`]).
pub fn field_drop(payload: &DragPayload, handle: &str) -> Result<String, String> {
    crate::refs::accepts(payload, &crate::refs::RefKind::Asset(handle.to_string()))
}

fn scene(c: SceneCmd) -> StudioCommand {
    StudioCommand::Scene(c)
}

/// A position worth writing: not the origin.
fn point(p: [f32; 3]) -> Option<[f32; 3]> {
    (p.iter().map(|x| x * x).sum::<f32>() > 1e-4).then_some(p)
}

fn is_mesh(ty: &str) -> bool {
    let short = ty.rsplit("::").next().unwrap_or(ty);
    matches!(
        short,
        "PrimitiveMesh" | "ShapeMesh" | "Mesh3d" | "DynamicMaterial3d"
    )
}

/// What dropping `payload` on `target` does.
pub fn plan(
    payload: &DragPayload,
    target: &Target,
    ctx: &Context,
) -> Result<Vec<StudioCommand>, String> {
    match payload {
        DragPayload::Entities(ids) => match target {
            Target::Row(parent) => Ok(reparent(ids, Some(parent))),
            Target::Root => Ok(reparent(ids, None)),
            Target::Viewport(_) => Err(
                "Entities are moved with the gizmo; drop them on the Hierarchy to reparent".into(),
            ),
        },
        DragPayload::Widget(item) => {
            let parent = match target {
                Target::Row(p) => Some(p.clone()),
                Target::Root => None,
                Target::Viewport(_) => {
                    return Err("Drop a widget on the UI canvas or on a Hierarchy row".into());
                }
            };
            Ok(vec![StudioCommand::Ui(UiCmd::Add {
                item: item.clone(),
                at: DropAt {
                    parent,
                    before: None,
                },
            })])
        }
        DragPayload::Assets(assets) => {
            let mut out = Vec::new();
            let mut why = None;
            for (path, kind) in assets {
                match asset_on(path, kind, target, ctx) {
                    Ok(mut c) => out.append(&mut c),
                    Err(e) => why = Some(e),
                }
            }
            match (out.is_empty(), why) {
                (true, Some(e)) => Err(e),
                _ => Ok(out),
            }
        }
    }
}

fn reparent(ids: &[String], parent: Option<&String>) -> Vec<StudioCommand> {
    ids.iter()
        .filter(|id| Some(*id) != parent)
        .map(|id| {
            scene(SceneCmd::Reparent {
                id: id.clone(),
                parent: parent.cloned(),
                place: Place::Last,
            })
        })
        .collect()
}

/// One asset dropped on a row, the empty area or the viewport.
fn asset_on(
    path: &str,
    kind: &str,
    target: &Target,
    ctx: &Context,
) -> Result<Vec<StudioCommand>, String> {
    let (parent, at) = match target {
        Target::Row(id) => (Some(id.clone()), None),
        Target::Root => (None, point(ctx.focus)),
        Target::Viewport(p) => (None, point(*p)),
    };
    let name = pretty_name(path);
    // in a UI document a UI prefab is a widget of the tree
    if ctx.ui && kind == "Ui" {
        return Ok(vec![StudioCommand::Ui(UiCmd::Add {
            item: PaletteItem::Prefab(path.to_string()),
            at: DropAt {
                parent: match target {
                    Target::Row(id) => Some(id.clone()),
                    _ => None,
                },
                before: None,
            },
        })]);
    }
    match kind {
        // a prefab or a variant: an instance
        "Prefab" => Ok(vec![scene(SceneCmd::Instantiate {
            of: path.to_string(),
            parent,
            at,
        })]),
        // a scene is not instanced: dropping one opens it (F2)
        "Scene" => Ok(vec![StudioCommand::Assets(crate::browser::AssetCmd::Open(
            path.to_string(),
        ))]),
        "Model" => Ok(vec![scene(SceneCmd::CreateFrom {
            name,
            components: vec![(
                "SceneRoot".into(),
                Value::Tuple(None, vec![Value::Str(format!("{path}#Scene0"))]),
            )],
            parent,
            at,
        })]),
        "Texture" => match target {
            Target::Row(id) => {
                if (ctx.components)(id).iter().any(|t| t.ends_with("Sprite")) {
                    Ok(vec![scene(SceneCmd::SetField {
                        id: id.clone(),
                        ty: "Sprite".into(),
                        path: vec!["image".into()],
                        value: Value::Str(path.to_string()),
                        gesture: None,
                    })])
                } else {
                    Err("A texture goes on an entity that has a Sprite".into())
                }
            }
            _ => Ok(vec![scene(SceneCmd::CreateFrom {
                name,
                components: vec![(
                    "Sprite".into(),
                    Value::Struct(None, vec![("image".into(), Value::Str(path.to_string()))]),
                )],
                parent,
                at,
            })]),
        },
        "Material" => match target {
            Target::Row(id) => {
                let ids: Vec<String> = if ctx.selection.contains(id) {
                    ctx.selection.to_vec()
                } else {
                    vec![id.clone()]
                };
                let ids: Vec<String> = ids
                    .into_iter()
                    .filter(|i| (ctx.components)(i).iter().any(|t| is_mesh(t)))
                    .collect();
                if ids.is_empty() {
                    return Err("A material goes on an entity with a mesh".into());
                }
                let value = Value::Tuple(None, vec![Value::Str(path.to_string())]);
                Ok(vec![
                    scene(SceneCmd::AddComponentTo {
                        ids: ids.clone(),
                        ty: "DynamicMaterial3d".into(),
                        value: value.clone(),
                    }),
                    scene(SceneCmd::SetComponent {
                        ids,
                        ty: "DynamicMaterial3d".into(),
                        value,
                        label: format!("Set Material to {name}"),
                    }),
                ])
            }
            _ => Err("Drop a material on a row of the Hierarchy".into()),
        },
        // a script: its behaviour is added to the entity (S11), the way Add component adds it
        "Script" => match target {
            Target::Row(id) => {
                let names = (ctx.scripts)(path);
                if names.is_empty() {
                    return Err(format!("{name} declares no behaviour"));
                }
                let ids: Vec<String> = if ctx.selection.contains(id) {
                    ctx.selection.to_vec()
                } else {
                    vec![id.clone()]
                };
                let mut out = Vec::new();
                for ty in names {
                    let ids: Vec<String> = ids
                        .iter()
                        .filter(|i| {
                            !(ctx.components)(i)
                                .iter()
                                .any(|t| prism_scene::sdm::same_type(t, &ty))
                        })
                        .cloned()
                        .collect();
                    if !ids.is_empty() {
                        out.push(scene(SceneCmd::AddComponentTo {
                            ids,
                            ty,
                            value: Value::Struct(None, Vec::new()),
                        }));
                    }
                }
                if out.is_empty() {
                    Err(format!("The entity already has {name}"))
                } else {
                    Ok(out)
                }
            }
            _ => Err("Drop a script on an entity of the Hierarchy, or on Details".into()),
        },
        "" => Err("That asset is not in the library yet".into()),
        other => Err(format!("A {other} cannot be dropped here")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_that_barely_moves_is_a_click_not_a_drag() {
        use bevy::math::Vec2;
        assert!(!is_drag(Vec2::ZERO));
        assert!(!is_drag(Vec2::new(2.0, 1.0)));
        assert!(!is_drag(Vec2::new(-3.0, 3.0)));
        assert!(is_drag(Vec2::new(0.0, DRAG_THRESHOLD)));
        assert!(is_drag(Vec2::new(8.0, 8.0)));
    }

    fn assets(kind: &str) -> DragPayload {
        DragPayload::Assets(vec![("a/b.thing".into(), kind.into())])
    }

    #[test]
    fn each_target_takes_what_fits_and_says_why_it_does_not() {
        let comps = |id: &str| match id {
            "ship" => vec!["PrimitiveMesh".to_string()],
            "icon" => vec!["Sprite".to_string()],
            _ => vec![],
        };
        let sel = vec!["ship".to_string()];
        let c = Context {
            selection: &sel,
            components: &comps,
            focus: [0.0; 3],
            scripts: &|_| vec!["ship::Ship".to_string()],
            ui: false,
        };
        let row = |s: &str| Target::Row(s.into());
        // a prefab becomes an instance under the row, at a point in the viewport
        assert!(matches!(
            plan(&assets("Prefab"), &row("ship"), &c).unwrap()[..],
            [StudioCommand::Scene(SceneCmd::Instantiate {
                parent: Some(_),
                at: None,
                ..
            })]
        ));
        assert!(matches!(
            plan(&assets("Prefab"), &Target::Viewport([1.0, 0.0, 2.0]), &c).unwrap()[..],
            [StudioCommand::Scene(SceneCmd::Instantiate {
                parent: None,
                at: Some(_),
                ..
            })]
        ));
        // a scene is not instanced, it opens
        assert!(matches!(
            plan(&assets("Scene"), &row("ship"), &c).unwrap()[..],
            [StudioCommand::Assets(crate::browser::AssetCmd::Open(_))]
        ));
        // a material needs a mesh
        assert!(plan(&assets("Material"), &row("ship"), &c).is_ok());
        assert!(plan(&assets("Material"), &row("icon"), &c).is_err());
        assert!(plan(&assets("Material"), &Target::Viewport([1.0; 3]), &c).is_err());
        // a texture sets a Sprite's image, or makes a Sprite entity
        assert!(plan(&assets("Texture"), &row("icon"), &c).is_ok());
        assert!(plan(&assets("Texture"), &row("ship"), &c).is_err());
        assert!(matches!(
            plan(&assets("Texture"), &Target::Root, &c).unwrap()[..],
            [StudioCommand::Scene(SceneCmd::CreateFrom { .. })]
        ));
        // a script adds its behaviour to the entity, once
        assert!(matches!(
            plan(&assets("Script"), &row("ship"), &c).unwrap()[..],
            [StudioCommand::Scene(SceneCmd::AddComponentTo { .. })]
        ));
        assert!(plan(&assets("Script"), &Target::Root, &c).is_err());
        // audio goes nowhere in the scene
        assert!(plan(&assets("Audio"), &Target::Root, &c).is_err());
        // entities reparent, are not placed in the viewport and are not a field's value
        let ents = DragPayload::Entities(vec!["ship".into(), "icon".into()]);
        assert_eq!(
            plan(&ents, &row("ship"), &c).unwrap().len(),
            1,
            "not onto itself"
        );
        assert_eq!(plan(&ents, &Target::Root, &c).unwrap().len(), 2);
        assert!(plan(&ents, &Target::Viewport([0.0; 3]), &c).is_err());
        assert!(field_drop(&ents, "Image").is_err());
        // a field takes one asset of its type
        assert_eq!(
            field_drop(&assets("Texture"), "Image"),
            Ok("a/b.thing".into())
        );
        assert!(field_drop(&assets("Audio"), "Image").is_err());
    }
}
