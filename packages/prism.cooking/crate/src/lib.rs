//! `prism.cooking`: food that takes heat slice by slice. A runtime package with no screen:
//!
//! * `food`: the ingredients, the `Piece` (a flat cut of one, eight layers deep that keep their own heat, water, softness and crust) and `cut`;
//! * `stove`: firewood, fire, the hot plate (hotter in the middle, can be pulled off the fire), oil, steam, the pot of water and the stock it builds;
//! * `taste`: what a mouth finds in a piece, and `dish`: what a plate or a pot of stew is worth.
//!
//! No dice: the same fire and the same hands give the same dish. A game draws the kitchen, moves the pieces about and calls `Stove::step`.
use bevy::prelude::*;

pub mod food;
pub mod stove;
pub mod taste;

pub use food::{AMB, CM, Face, Heat, Ingredient, K, Kind, Piece, Poly, area, centre, cut, ingredient, shape, shortest, warm};
pub use stove::{Fire, Flavour, Stove};
pub use taste::{Crust, Dish, Done, Grade, Taste, dish, taste};

/// What a game keeps while someone cooks: the stove with its pan and pot, and the plate that is served from.
#[derive(Resource, Default)]
pub struct Cooking {
    pub stove: Stove,
    pub plate: Vec<Piece>,
}

#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cooking>();
    }
}

#[cfg(test)]
mod tests;
