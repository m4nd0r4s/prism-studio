//! **Ping** (I9): a click on the target of a reference field shows where the target is without
//! changing what is selected (so Properties stays on the entity that owns the field). The Assets
//! content list goes to the asset's folder and the Hierarchy opens the entity's ancestors; the list
//! scrolls the row into view and a pulse of the accent colour plays on it. A double click is what
//! opens the asset or selects the entity (refs.rs).
//!
//! The lists are virtual (a fixed pool of cells that are reused while scrolling), so the pulse is
//! one overlay entity that every frame is parented to the cell *currently* showing the row, for as
//! long as it plays.

use bevy::prelude::*;

use crate::model::Studio;
use bevy_prism::inspector::theme::{PrismTheme, token};

/// What is pinged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PingTarget {
    /// An asset by its project-relative library path (a folder's contents are shown too).
    Asset(String),
    /// An entity of the shown scene by its stable id.
    Entity(String),
}

/// A ping asked for and not yet picked up by the system that plays it.
#[derive(Clone, Debug)]
pub struct PingReq {
    /// What to show.
    pub target: PingTarget,
}

/// Where a row is in its list.
pub struct Locate {
    /// The scroll area.
    pub list: Entity,
    /// The row's top edge in the scrolled content, px.
    pub top: f32,
    /// The row's height, px.
    pub h: f32,
    /// The visible height of the scroll area, px.
    pub view_h: f32,
    /// The cell that shows the row now (the list may not have been filled yet).
    pub cell: Option<Entity>,
}

/// The ping being played.
#[derive(Resource, Default)]
pub struct PingState {
    /// What it is.
    pub active: Option<Playing>,
    /// How many pings were played to the end (a check counts them).
    pub done: u32,
    /// The last one that was played: its row, and whether the overlay was seen on a cell showing it.
    pub last: Option<Played>,
}

/// A ping under way.
#[derive(Clone, Debug)]
pub struct Playing {
    target: PingTarget,
    /// `Time` it began at (set when the row was scrolled into view).
    born: Option<f32>,
    /// Frames spent waiting for the list.
    waited: u32,
}

/// What a played ping did.
#[derive(Clone, Debug, Default)]
pub struct Played {
    /// The target.
    pub target: Option<PingTarget>,
    /// The row it was on.
    pub row: usize,
    /// How many frames the overlay was on a cell showing that row.
    pub frames_on_row: u32,
    /// The largest alpha the overlay had.
    pub peak_alpha: f32,
    /// The scroll area's position after it was scrolled into view.
    pub scrolled_to: f32,
}

/// The overlay: an accent wash over a row.
#[derive(Component)]
pub struct PingFlash;

/// How long a ping plays, seconds.
const LENGTH: f32 = 1.4;
/// Frames to wait for the list to exist and hold the row.
const PATIENCE: u32 = 90;

/// The scroll position that brings a row of `h` at `top` into a view of `view_h`: unchanged when it
/// is inside already, else the row centred (never below zero).
pub fn scroll_for(top: f32, h: f32, view_h: f32, now: f32) -> f32 {
    if top >= now + 2.0 && top + h <= now + view_h - 2.0 {
        now
    } else {
        (top - (view_h - h) / 2.0).max(0.0)
    }
}

/// The accent's alpha at `t` seconds: two pulses that fade.
pub fn alpha_at(t: f32) -> f32 {
    if !(0.0..LENGTH).contains(&t) {
        return 0.0;
    }
    let fade = 1.0 - t / LENGTH;
    let pulse = 0.5 - 0.5 * (t * std::f32::consts::TAU * 1.5).cos();
    (0.15 + 0.6 * pulse) * fade.sqrt()
}

/// Plays the ping: takes a request, finds the row, scrolls, pulses.
pub fn tick(world: &mut World) {
    // a request: taken from the studio (only touched when there is one, so the resource does not
    // report a change every frame)
    if world.resource::<Studio>().ping.is_some()
        && let Some(req) = world.resource_mut::<Studio>().ping.take()
    {
        let mut st = world.resource_mut::<PingState>();
        st.active = Some(Playing {
            target: req.target,
            born: None,
            waited: 0,
        });
    }
    let Some(mut play) = world.resource::<PingState>().active.clone() else {
        return;
    };
    let now = world.resource::<Time>().elapsed_secs();
    let located = locate(world, &play.target);
    let Some((row, loc)) = located else {
        play.waited += 1;
        if play.waited > PATIENCE {
            finish(world, None);
        } else {
            world.resource_mut::<PingState>().active = Some(play);
        }
        return;
    };
    let born = match play.born {
        Some(b) => b,
        None => {
            let cur = world
                .get::<bevy::ui::ScrollPosition>(loc.list)
                .map_or(0.0, |s| s.y);
            let to = scroll_for(loc.top, loc.h, loc.view_h, cur);
            if let Some(mut sp) = world.get_mut::<bevy::ui::ScrollPosition>(loc.list) {
                sp.y = to;
            }
            let mut st = world.resource_mut::<PingState>();
            st.last = Some(Played {
                target: Some(play.target.clone()),
                row,
                scrolled_to: to,
                ..default()
            });
            play.born = Some(now);
            now
        }
    };
    let t = now - born;
    if t >= LENGTH {
        finish(world, Some(()));
        return;
    }
    // the overlay follows the cell that shows the row
    let alpha = alpha_at(t);
    if let Some(cell) = loc.cell {
        let color = world
            .resource::<PrismTheme>()
            .color_a(token::ACCENT_TOOLS, alpha);
        let flash = world
            .query_filtered::<Entity, With<PingFlash>>()
            .iter(world)
            .next();
        let flash = match flash {
            Some(f) => f,
            None => world
                .spawn((
                    PingFlash,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        right: Val::Px(0.0),
                        top: Val::Px(0.0),
                        bottom: Val::Px(0.0),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(5.0)),
                        ..default()
                    },
                    bevy::picking::Pickable::IGNORE,
                    BackgroundColor(Color::NONE),
                    BorderColor::all(Color::NONE),
                ))
                .id(),
        };
        if world.get::<ChildOf>(flash).map(|c| c.parent()) != Some(cell) {
            world.entity_mut(flash).insert(ChildOf(cell));
        }
        let border = world
            .resource::<PrismTheme>()
            .color_a(token::ACCENT_TOOLS, (alpha * 1.6).min(1.0));
        world.entity_mut(flash).insert((
            BackgroundColor(color),
            BorderColor::all(border),
            Visibility::Inherited,
        ));
        let mut st = world.resource_mut::<PingState>();
        if let Some(l) = st.last.as_mut() {
            l.frames_on_row += 1;
            l.peak_alpha = l.peak_alpha.max(alpha);
        }
    } else if let Some(f) = world
        .query_filtered::<Entity, With<PingFlash>>()
        .iter(world)
        .next()
    {
        world.entity_mut(f).insert(Visibility::Hidden);
    }
    world.resource_mut::<PingState>().active = Some(play);
}

fn finish(world: &mut World, played: Option<()>) {
    if let Some(f) = world
        .query_filtered::<Entity, With<PingFlash>>()
        .iter(world)
        .next()
    {
        world.entity_mut(f).despawn();
    }
    let mut st = world.resource_mut::<PingState>();
    st.active = None;
    if played.is_some() {
        st.done += 1;
    }
}

/// The row of the target and where it is on screen; `None` while the list is not there.
fn locate(world: &mut World, target: &PingTarget) -> Option<(usize, Locate)> {
    match target {
        PingTarget::Asset(path) => {
            let row = world
                .resource::<Studio>()
                .browser
                .rows
                .iter()
                .position(|r| &r.path == path)?;
            crate::assets_ui::locate_content(world, row).map(|l| (row, l))
        }
        PingTarget::Entity(id) => {
            let row = {
                let s = &world.resource::<Studio>().scene;
                let scene = s.scene.as_ref()?;
                s.rows
                    .iter()
                    .position(|r| scene.entities.get(r.index).is_some_and(|e| &e.id == id))?
            };
            crate::scene_ui::locate_row(world, row).map(|l| (row, l))
        }
    }
}

/// The plugin.
pub fn plugin(app: &mut App) {
    app.init_resource::<PingState>().add_systems(
        PostUpdate,
        tick.after(bevy::ui::UiSystems::Layout)
            .run_if(|s: Option<Res<Studio>>| s.is_some()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_in_view_does_not_scroll_and_one_out_of_view_is_centred() {
        assert_eq!(scroll_for(100.0, 24.0, 300.0, 50.0), 50.0);
        assert_eq!(scroll_for(1000.0, 24.0, 300.0, 0.0), 1000.0 - 138.0);
        assert_eq!(scroll_for(10.0, 24.0, 300.0, 200.0), 0.0);
    }

    #[test]
    fn the_pulse_fades_to_nothing() {
        assert!(alpha_at(0.2) > 0.1);
        assert_eq!(alpha_at(LENGTH + 0.1), 0.0);
        assert!(alpha_at(0.33) > alpha_at(1.3));
    }
}
