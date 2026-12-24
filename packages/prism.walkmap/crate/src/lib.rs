//! `prism.walkmap`: the ground a game's people walk on.
//!
//! The package is generic: it knows turned rectangles on the ground and a graph of streets, not houses or a city. It gives a game
//!
//! * **obstacles** ([`Obstacles`], [`Blocker`]): a body is a circle that slides along whatever it meets and never goes through (`walk`), the closest free spot (`nearest_free`), a way to put
//!   a solid thing down and to take it away again (`put`, `remove`, `clear_circle`);
//! * **obstacles from the scene's objects** ([`WalkBlock`], with the engine feature): an entity with the component is a solid footprint of its width and depth, turned as the entity is turned
//!   (front +z); it goes into the map when it comes to the world, moves with it and goes when it is despawned. A house, a stall, a gate, the cart of a peddler;
//! * **routes** ([`Streets`], [`WalkMap::route`]): the shortest way through the streets (A*), with both ends moved out of anything solid, and straight when there are no streets near.
//!
//! The game owns a [`WalkMap`] (a resource of its own, or a field of its city) and tells the package where it is with [`WalkAccess`]; the Gobo module `walk` and the scene systems work through
//! it. With `default-features = false` the crate is only the rules: no engine, nothing but `std` (a game's server takes it so).
mod collision;
mod streets;

pub use collision::{Blocker, Obstacles};
pub use streets::Streets;

use std::sync::Arc;

/// The ground: what is solid and the streets.
#[derive(Default, Clone)]
#[cfg_attr(feature = "engine", derive(bevy::prelude::Resource))]
pub struct WalkMap {
    pub obstacles: Obstacles,
    pub streets: Arc<Streets>,
}

/// The radius of a person (metres): what a route keeps free at both ends.
pub const BODY: f32 = 0.3;

impl WalkMap {
    pub fn new(obstacles: Obstacles, streets: Streets) -> Self {
        WalkMap { obstacles, streets: Arc::new(streets) }
    }

    /// Can a body of this radius stand here?
    pub fn is_free(&self, x: f32, z: f32, radius: f32) -> bool {
        self.obstacles.is_free(x, z, radius)
    }

    /// Where a body of this radius ends when it walks `by` from a point, sliding along what is in the way.
    pub fn step(&self, from: [f32; 2], by: [f32; 2], radius: f32) -> [f32; 2] {
        let (x, z) = self.obstacles.walk(from[0], from[1], by[0], by[1], radius);
        [x, z]
    }

    /// The free point closest to a point.
    pub fn nearest_free(&self, at: [f32; 2], radius: f32) -> [f32; 2] {
        let (x, z) = self.obstacles.nearest_free(at[0], at[1], radius);
        [x, z]
    }

    /// The way from one point to another by the streets for a body of this radius. A start or an end that is inside something solid is moved to the closest free spot first, so a post put
    /// against a wall is still a place somebody can reach. The first point of the route is where it starts and the last is where it ends.
    pub fn route(&self, from: [f32; 2], to: [f32; 2], radius: f32) -> Vec<[f32; 2]> {
        let free = |p: [f32; 2]| if self.obstacles.is_free(p[0], p[1], radius) { p } else { self.nearest_free(p, radius) };
        self.streets.path(free(from), free(to))
    }

    /// How long a route is, in metres.
    pub fn length(route: &[[f32; 2]]) -> f32 {
        route.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
    }
}

#[cfg(feature = "engine")]
mod engine;
#[cfg(feature = "engine")]
pub use engine::{PrismPackagePlugin, WalkAccess, WalkApi, WalkBlock, collect_blocks, interface};
