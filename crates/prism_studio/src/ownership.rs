//! The world-ownership rule (decision of S0 for S2, proposal "Deviations (S0)").
//!
//! **The Studio's own `World` is the Edit World.** The v0.8 panels (Materials, Textures, Compute,
//! VFX) read the `Assets` of the world they live in, and in the Studio that is the world the
//! viewport (S5) draws into. So:
//!
//! 1. Prism's panels read the Studio world's `Assets` **as they are**: what a user opens in the
//!    Edit World is listed, edited and saved by them like in a game.
//! 2. **Everything the Studio itself creates is the editor's, never the game's.** A pick proxy's
//!    material, the viewport's render target, a gizmo mesh, a thumbnail image: it is made through
//!    [`EditorAssets`] (the handle is marked as it is made) and the entities that carry it are
//!    spawned with [`EditorOwned`]. Prism's Materials, Textures and Buffers pages, the palette's
//!    "go to" entries and the VFX and Compute pages leave marked things out.
//! 3. Marking changes nothing about how an asset or entity works; it only hides it from the
//!    inspector's lists.
//!
//! [`OwnedAssets`] is the way to follow rule 2 without remembering it: a system parameter that
//! adds to an `Assets<A>` and marks in one call.
//!
//! ```ignore
//! fn spawn_gizmo(mut commands: Commands, mut meshes: OwnedAssets<Mesh>) {
//!     commands.spawn((EditorOwned, Mesh3d(meshes.add(Cuboid::default()))));
//! }
//! ```

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
pub use bevy_prism::prelude::{EditorAssets, EditorOwned};

/// `Assets<A>` plus the editor's marker: [`OwnedAssets::add`] adds and marks.
#[derive(SystemParam)]
pub struct OwnedAssets<'w, A: Asset> {
    editor: ResMut<'w, EditorAssets>,
    assets: ResMut<'w, Assets<A>>,
}

impl<A: Asset> OwnedAssets<'_, A> {
    /// Adds `value` and marks it as the editor's.
    pub fn add(&mut self, value: A) -> Handle<A> {
        self.editor.add(&mut self.assets, value)
    }

    /// The assets, for reading or changing one the editor made.
    pub fn assets(&mut self) -> &mut Assets<A> {
        &mut self.assets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick_one(mut owned: OwnedAssets<Image>, mut out: ResMut<Picked>) {
        out.0 = Some(owned.add(Image::default()));
    }

    #[derive(Resource, Default)]
    struct Picked(Option<Handle<Image>>);

    #[test]
    fn what_the_studio_adds_through_owned_assets_is_marked() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<EditorAssets>()
            .init_resource::<Picked>()
            .add_systems(Update, pick_one);
        app.update();
        let handle = app.world().resource::<Picked>().0.clone().unwrap();
        let editor = app.world().resource::<EditorAssets>();
        assert!(editor.contains(handle.id()));
        // An asset added the plain way (a game's, or a file the user opened) is not marked.
        let game = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default());
        assert!(!app.world().resource::<EditorAssets>().contains(game.id()));
    }
}
