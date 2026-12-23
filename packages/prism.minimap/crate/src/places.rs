//! The places of a world that a map learns as the player gets to know them: heard of (faded) and visited (in colour).
//!
//! A game adds the places it has (`MapPlaces::add`, or `minimap::place_add` from a script). They stay off the map until the
//! player hears of one (`hear`) or walks up to it (the package marks a place visited when the middle of the map comes within
//! its `reach`). What is known goes to the save as text (`MapPlaces::save`) and comes back with `load`, in any order with `add`.
use std::collections::HashMap;

use bevy::math::Vec2;
use bevy::prelude::*;

type Colour = [u8; 3];

/// Not known yet, heard of (shown faded), visited (shown in colour).
pub const UNKNOWN: u8 = 0;
pub const HEARD: u8 = 1;
pub const VISITED: u8 = 2;

/// One place. `kind` is what it is (`smithy`) and names its icon too.
#[derive(Clone, Debug)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub at: Vec2,
    /// Metres from `at` at which standing there counts as a visit.
    pub reach: f32,
    pub state: u8,
    /// Metres of the circle a rumour draws round the place on a sheet (0: none).
    pub circle: f32,
}

#[derive(Resource, Default)]
pub struct MapPlaces {
    pub list: Vec<Place>,
    /// Goes up whenever what is known changes: a game saves when it does.
    pub version: u32,
    /// The place under the pointer on a map that asks for it (`Minimap::hover`).
    pub hovered: Option<usize>,
    /// Where the hovered place's icon is on the screen (logical pixels).
    pub hover_at: Vec2,
    /// The place the player picked from a list: a sheet frames it.
    pub selected: Option<usize>,
    /// What a save said before the places were added.
    pending: HashMap<String, u8>,
}

impl MapPlaces {
    /// Adds a place (or moves and renames the one with this id). It keeps what is known of it.
    pub fn add(&mut self, id: &str, name: &str, kind: &str, at: Vec2, reach: f32) {
        let state = self.pending.remove(id).unwrap_or(UNKNOWN);
        match self.list.iter_mut().find(|p| p.id == id) {
            Some(p) => {
                p.name = name.into();
                p.kind = kind.into();
                p.at = at;
                p.reach = reach;
            }
            None => {
                self.list.push(Place { id: id.into(), name: name.into(), kind: kind.into(), at, reach, state, circle: 0.0 });
                if state != UNKNOWN {
                    self.version += 1;
                }
            }
        }
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.list.iter().position(|p| p.id == id)
    }

    pub fn state(&self, id: &str) -> u8 {
        self.find(id).map_or(UNKNOWN, |i| self.list[i].state)
    }

    /// Raises what is known of a place; true when that was news.
    pub fn know(&mut self, id: &str, state: u8) -> bool {
        let Some(i) = self.find(id) else {
            let old = self.pending.get(id).copied().unwrap_or(UNKNOWN);
            if state > old {
                self.pending.insert(id.into(), state);
            }
            return false;
        };
        if self.list[i].state >= state {
            return false;
        }
        self.list[i].state = state;
        self.version += 1;
        true
    }

    pub fn hear(&mut self, id: &str) -> bool {
        self.know(id, HEARD)
    }

    pub fn visit(&mut self, id: &str) -> bool {
        self.know(id, VISITED)
    }

    /// The closest place of a kind to a point, or none.
    pub fn nearest(&self, kind: &str, to: Vec2) -> Option<&Place> {
        self.list.iter().filter(|p| p.kind == kind).min_by(|a, b| a.at.distance_squared(to).total_cmp(&b.at.distance_squared(to)))
    }

    /// What is known, as text for a save: `id=2,id=1`.
    pub fn save(&self) -> String {
        let mut known: Vec<String> = self.list.iter().filter(|p| p.state != UNKNOWN).map(|p| format!("{}={}", p.id, p.state)).collect();
        let mut waiting: Vec<String> = self.pending.iter().map(|(id, s)| format!("{id}={s}")).collect();
        waiting.sort();
        known.extend(waiting);
        known.join(",")
    }

    /// Takes what `save` wrote. What is known now stays known.
    pub fn load(&mut self, text: &str) {
        for part in text.split(',').filter(|p| !p.is_empty()) {
            if let Some((id, state)) = part.split_once('=')
                && let Ok(state) = state.parse::<u8>()
            {
                self.know(id, state.min(VISITED));
            }
        }
    }

    /// Forgets every place and what was known.
    pub fn clear(&mut self) {
        self.list.clear();
        self.pending.clear();
        self.hovered = None;
        self.selected = None;
        self.version += 1;
    }
}

/// Marks a place visited when the middle of the map comes within its reach.
pub fn visit_near(view: Res<crate::MapView>, mut places: ResMut<MapPlaces>) {
    let here = view.centre.xz();
    let mut news = false;
    for p in places.list.iter_mut().filter(|p| p.state != VISITED) {
        if p.at.distance(here) <= p.reach {
            p.state = VISITED;
            news = true;
        }
    }
    if news {
        places.version += 1;
    }
}

// ---- the icons

/// An icon: seven rows of seven letters. `.` is empty, `#` the ink round it, `a`, `b` and `c` the colours of its palette.
pub struct Icon {
    pub kind: &'static str,
    rows: [&'static str; 7],
    palette: [Colour; 3],
}

const INK: Colour = [0x0b, 0x1a, 0x1e];
const FADED_INK: Colour = [0x55, 0x4d, 0x42];
const FADED: Colour = [0xf4, 0xea, 0xcf];

/// What a game can call a place: the kind is also the name of the icon. Anything else gets the flag.
pub const ICONS: &[Icon] = &[
    // an anvil
    Icon { kind: "smithy", rows: ["#######", "#bbbaa#", ".#aaaa#", "..#aa#.", "..#aa#.", ".#aaaa#", "#######"], palette: [[0x8a, 0x9a, 0xa8], [0xd6, 0xdf, 0xe6], [0xff, 0x8a, 0x2a]] },
    // a loaf
    Icon { kind: "bakery", rows: [".......", ".#####.", "#bbabb#", "#babba#", "#aaaaa#", ".#####.", "......."], palette: [[0xd6, 0x8a, 0x32], [0xf6, 0xc8, 0x6a], [0xff, 0xfb, 0xe0]] },
    // a bed with a pillow
    Icon { kind: "tavern", rows: ["#......", "#cc####", "#aaaaa#", "#aaaaa#", "#######", "#.....#", "......."], palette: [[0xc2, 0x4a, 0x3a], [0xe8, 0x8a, 0x6a], [0xff, 0xfb, 0xe0]] },
    // a stall with an awning
    Icon { kind: "market", rows: ["#######", "#ababa#", "#######", ".#ccc#.", ".#ccc#.", ".#####.", "......."], palette: [[0xc2, 0x4a, 0x3a], [0xff, 0xfb, 0xe0], [0xd6, 0xa4, 0x41]] },
    // a scroll
    Icon { kind: "archive", rows: [".#####.", "#bbbbb#", "#bcccb#", "#bbbbb#", "#bcccb#", "#bbbbb#", ".#####."], palette: [[0xff, 0xfb, 0xe0], [0xe8, 0xd8, 0xb8], [0x7a, 0x5a, 0x3a]] },
    // a temple
    Icon { kind: "temple", rows: ["...#...", "..#b#..", ".#bbb#.", "#######", ".#b#b#.", ".#b#b#.", "#######"], palette: [[0xe8, 0xd8, 0xb8], [0xff, 0xfb, 0xe0], [0xd6, 0xa4, 0x41]] },
    // a cross
    Icon { kind: "healing", rows: ["..###..", "..#b#..", "###b###", "#bbbbb#", "###b###", "..#b#..", "..###.."], palette: [[0x4a, 0xb0, 0x6a], [0xb9, 0xf0, 0x8a], [0xff, 0xfb, 0xe0]] },
    // a shield
    Icon { kind: "guard", rows: ["#######", "#aabaa#", "#aabaa#", "#bbbbb#", ".#aba#.", "..#a#..", "...#..."], palette: [[0x3a, 0x6a, 0xc2], [0xff, 0xd9, 0x4a], [0xff, 0xfb, 0xe0]] },
    // a star
    Icon { kind: "master", rows: ["...#...", "..#b#..", "#######", ".#bbb#.", "..#b#..", ".#b#b#.", ".#...#."], palette: [[0xa0, 0x6a, 0xd6], [0xff, 0xd9, 0x4a], [0xff, 0xfb, 0xe0]] },
    // a keyhole: what a game hides (a secret found, or only heard of)
    Icon { kind: "secret", rows: ["#######", "#aabaa#", "#abbba#", "#aabaa#", "#aabaa#", "#aaaaa#", "#######"], palette: [[0x6a, 0x4a, 0x8a], [0xff, 0xd9, 0x4a], [0xff, 0xfb, 0xe0]] },
    // a mine mouth under timber
    Icon { kind: "mine", rows: [".#####.", "#aaaaa#", "#a###a#", "#a#b#a#", "#a#b#a#", "#a#b#a#", "#######"], palette: [[0x8a, 0x82, 0x7a], [0x2a, 0x22, 0x1e], [0xd6, 0xa4, 0x41]] },
    // a rock slope with a seam
    Icon { kind: "quarry", rows: ["...#...", "..#a#..", ".#aab#.", ".#abba#", "#aabaa#", "#aaaab#", "#######"], palette: [[0x9a, 0x94, 0x8c], [0xc2, 0x6a, 0x3a], [0xff, 0xfb, 0xe0]] },
    // mud with an iron nodule
    Icon { kind: "bog", rows: [".......", "..###..", ".#bbb#.", "#aabaa#", "#aaaaa#", ".#####.", "......."], palette: [[0x5a, 0x46, 0x36], [0xb0, 0x58, 0x3a], [0xff, 0xfb, 0xe0]] },
    // a lump of clay beside water
    Icon { kind: "clay", rows: [".......", "..###..", ".#aaa#.", "#aaaaa#", "#######", "#bbbbb#", "#######"], palette: [[0xc4, 0x9a, 0x6c], [0x4a, 0x7a, 0x96], [0xff, 0xfb, 0xe0]] },
    // salt crystals
    Icon { kind: "salt", rows: ["...#...", "..#a#..", ".#aaa#.", "#aabaa#", "#a#a#a#", "#######", "......."], palette: [[0xf4, 0xf0, 0xe6], [0xc9, 0xd2, 0xda], [0xff, 0xfb, 0xe0]] },
    // a vein named for the miner: a gem in the rock
    Icon { kind: "vein", rows: ["#######", "#aaaaa#", "#aabaa#", "#abbba#", "#aabaa#", "#aaaaa#", "#######"], palette: [[0x6a, 0x66, 0x62], [0xe0, 0x45, 0x3a], [0xff, 0xfb, 0xe0]] },
    // anything else: a flag
    // the grower's gardens: a sprout over a bed of soil
    Icon { kind: "garden", rows: ["...#...", "..#b#..", ".#bbb#.", "..#b#..", "#######", "#aaaaa#", "#######"], palette: [[0x7a, 0x56, 0x36], [0x6a, 0xc0, 0x4a], [0xff, 0xfb, 0xe0]] },
    Icon { kind: "flag", rows: ["#####..", "#bbbaa.", "#bbbaa.", "#aaaa#.", "#####..", "#......", "#......"], palette: [[0xc2, 0x4a, 0x3a], [0xff, 0xd9, 0x4a], [0xff, 0xfb, 0xe0]] },
];

/// The pixels of an icon: offsets from its middle and a colour. A visited place is in colour; one only heard of is faded: its
/// ink goes grey and its colours wash out.
pub fn icon_texels(kind: &str, state: u8) -> Vec<(i32, i32, Colour)> {
    let icon = ICONS.iter().find(|i| i.kind == kind).unwrap_or(&ICONS[ICONS.len() - 1]);
    let mut out = vec![];
    for (y, row) in icon.rows.iter().enumerate() {
        for (x, c) in row.bytes().enumerate() {
            let colour = match c {
                b'#' => {
                    if state >= VISITED {
                        INK
                    } else {
                        FADED_INK
                    }
                }
                b'a' | b'b' | b'c' => {
                    let own = icon.palette[(c - b'a') as usize];
                    if state >= VISITED {
                        own
                    } else {
                        // the colour washed out towards the paper
                        [0, 1, 2].map(|k| ((own[k] as u16 + FADED[k] as u16 * 2) / 3) as u8)
                    }
                }
                _ => continue,
            };
            out.push((x as i32 - 3, y as i32 - 3, colour));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_seven_by_seven() {
        for icon in ICONS {
            assert!(icon.rows.iter().all(|r| r.len() == 7), "{}", icon.kind);
        }
    }

    #[test]
    fn heard_of_is_faded_and_visited_is_in_colour() {
        let heard = icon_texels("smithy", HEARD);
        let visited = icon_texels("smithy", VISITED);
        assert_eq!(heard.len(), visited.len());
        assert!(heard.iter().all(|t| t.2 != INK));
        assert!(heard.iter().zip(&visited).any(|(a, b)| a.2 != b.2));
        assert!(visited.iter().any(|t| t.2 == [0xff, 0x8a, 0x2a] || t.2 == [0x8a, 0x9a, 0xa8]));
    }

    #[test]
    fn what_is_known_goes_to_the_save_and_comes_back_in_any_order() {
        let mut places = MapPlaces::default();
        places.load("bakery.2=1,smithy.1=2,gone=2");
        places.add("smithy.1", "Smithy", "smithy", Vec2::new(10.0, 0.0), 8.0);
        places.add("bakery.2", "Bakery", "bakery", Vec2::new(-10.0, 0.0), 8.0);
        assert_eq!(places.state("smithy.1"), VISITED);
        assert_eq!(places.state("bakery.2"), HEARD);
        assert!(!places.hear("smithy.1"), "no news: it is visited");
        assert!(places.visit("bakery.2"));
        let text = places.save();
        let mut other = MapPlaces::default();
        other.add("smithy.1", "Smithy", "smithy", Vec2::ZERO, 8.0);
        other.add("bakery.2", "Bakery", "bakery", Vec2::ZERO, 8.0);
        other.load(&text);
        assert_eq!(other.state("bakery.2"), VISITED);
        assert_eq!(other.nearest("smithy", Vec2::new(99.0, 0.0)).map(|p| p.id.as_str()), Some("smithy.1"));
    }
}
