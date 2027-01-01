//! The bones of a humanoid, in the order a [`Rig`](crate::Rig) takes its joints. The last two are what the hands carry.
#[rustfmt::skip]
pub const NAMES: [&str; COUNT] = [
    "hips", "spine", "chest", "neck", "head",
    "armL", "foreL", "handL", "fAL", "fBL", "thAL", "thBL", "legL", "shinL", "footL", "toeL",
    "armR", "foreR", "handR", "fAR", "fBR", "thAR", "thBR", "legR", "shinR", "footR", "toeR",
    "itemL", "itemR",
];
/// The bone each one hangs from (the hips from none).
#[rustfmt::skip]
pub const PARENT: [Option<usize>; COUNT] = [
    None, Some(HIPS), Some(SPINE), Some(CHEST), Some(NECK),
    Some(CHEST), Some(5), Some(6), Some(HAND_L), Some(8), Some(HAND_L), Some(10), Some(HIPS), Some(12), Some(13), Some(14),
    Some(CHEST), Some(16), Some(17), Some(HAND_R), Some(19), Some(HAND_R), Some(21), Some(HIPS), Some(23), Some(24), Some(25),
    Some(HAND_L), Some(HAND_R),
];
pub const COUNT: usize = 29;
/// Bones a clip moves: all but the two items.
pub const MOVED: usize = COUNT - 2;

pub const HIPS: usize = 0;
pub const SPINE: usize = 1;
pub const CHEST: usize = 2;
pub const NECK: usize = 3;
pub const HEAD: usize = 4;
pub const ARM_L: usize = 5;
pub const HAND_L: usize = 7;
pub const LEG_L: usize = 12;
pub const FOOT_L: usize = 14;
pub const TOE_L: usize = 15;
pub const ARM_R: usize = 16;
pub const HAND_R: usize = 18;
pub const LEG_R: usize = 23;
pub const FOOT_R: usize = 25;
pub const TOE_R: usize = 26;

pub fn is_leg(bone: usize) -> bool {
    (LEG_L..=TOE_L).contains(&bone) || (LEG_R..=TOE_R).contains(&bone)
}
