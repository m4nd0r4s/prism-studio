//! Where everything of the workshop stands, in centimetres. The floor is y = 0, the camera looks from +z (the smith stands on that side), +x is the right of the screen.
//! The four stations stand in a row along the back wall; the camera slides from one to the next.
use bevy::math::Vec3;

/// The middle of each station along the row.
pub const FIRE_X: f32 = 0.0;
pub const ANVIL_X: f32 = 120.0;
pub const TUB_X: f32 = 240.0;
pub const STONE_X: f32 = 360.0;
pub const HAFT_X: f32 = 480.0;
pub const MOUNT_X: f32 = 600.0;

/// The back wall and the walls of the sides: the room is open on the camera's side.
pub const WALL_Z: f32 = -70.0;
pub const ROOM_X: (f32, f32) = (-170.0, 700.0);
pub const ROOM_FRONT: f32 = 150.0;

/// The hearth: the table, the bed of coals and how high the bar rests in it.
pub const HEARTH_TOP: f32 = 47.0;
pub const BED_Y: f32 = 38.0;
pub const BED_X: (f32, f32) = (-20.0, 30.0);
pub const BED_Z: (f32, f32) = (-30.0, 22.0);
pub const BAR_FIRE_Y: f32 = 46.0;
/// The bellows lie on the left of the hearth, the nozzle pointing into the coals.
pub const BELLOWS_AT: Vec3 = Vec3::new(-52.0, HEARTH_TOP, -28.0);

/// The anvil: its face (the bar lies on it) and the length of it. The horn goes on to the right of the face.
pub const FACE_Y: f32 = 78.0;
pub const FACE_X: (f32, f32) = (ANVIL_X - 32.0, ANVIL_X + 32.0);
pub const FACE_HALF_WIDTH: f32 = 8.5;
pub const HORN_X: f32 = ANVIL_X + 52.0;

/// The tub: the water, and the radius of it.
pub const WATER_Y: f32 = 50.0;
pub const TUB_RADIUS: f32 = 31.0;

/// The grindstone: the axis of the roller (along x), its radius and its length.
pub const ROLLER_Y: f32 = 64.0;
pub const ROLLER_R: f32 = 14.0;
pub const ROLLER_HALF: f32 = 20.0;
/// Half the length of the grinding bench, the radius and width of the grinding wheel, and the heights of its rail and of its fork (cm).
pub const BENCH_HALF: f32 = 62.0;
pub const WHEEL_R: f32 = 10.0;
pub const WHEEL_W: f32 = 5.0;
pub const WHEEL_RAIL_Y: f32 = 120.0;
pub const WHEEL_FORK: f32 = 30.0;

/// The camera: what it looks at on each station (y matters: it moves the picture up and down).
pub fn look_at(station: crate::Station) -> Vec3 {
    use crate::Station::*;
    match station {
        Fire => Vec3::new(FIRE_X + 6.0, 54.0, -8.0),
        Anvil => Vec3::new(ANVIL_X - 12.0, 74.0, 2.0),
        Tub => Vec3::new(TUB_X, 54.0, 0.0),
        Stone => Vec3::new(STONE_X, 88.0, 2.0),
        Haft => Vec3::new(HAFT_X, 66.0, 2.0),
        Mount => Vec3::new(MOUNT_X, 70.0, 2.0),
    }
}

/// How the camera stands over the workshop, in degrees over the floor, and how much of it is seen (half of the height, in centimetres).
pub const PITCH: f32 = 46.0;
/// The pitch of the camera at a station: the stone is seen from nearly above, so that the wheel does not stand in front of the bar and the bevel can be seen.
pub fn pitch(station: crate::Station) -> f32 {
    match station {
        crate::Station::Stone => 72.0,
        _ => PITCH,
    }
}

/// How much of the workshop is seen at each station (half of the height, in centimetres).
pub fn zoom_cm(station: crate::Station) -> f32 {
    use crate::Station::*;
    match station {
        Fire => 18.0,
        Anvil => 20.0,
        Tub => 24.0,
        Stone => 24.0,
        Haft => 26.0,
        Mount => 40.0,
    }
}

/// The bench of the haft and of the mounting: the top the stick lies on, and the vise that holds it.
pub const BENCH_TOP: f32 = 62.0;
/// Where the stick lies on its bench (its hand end, along x, from the middle of the bench).
pub fn haft_base(length: f32) -> f32 {
    HAFT_X - length / 2.0
}
/// At the mounting the stick lies with its hand end here, and the dummy post stands at its far end.
pub fn mount_base(length: f32) -> f32 {
    MOUNT_X - length / 2.0 - 8.0
}
/// The same when something sticks out beyond the end of the stick (the blade of a piece held by its tang, `beyond` cm): the whole piece is centred.
pub fn mount_base_with(length: f32, beyond: f32) -> f32 {
    MOUNT_X - (length + beyond) / 2.0 - 8.0
}
/// How tall the dummy post is, and how thick.
pub const DUMMY_R: f32 = 8.0;
