//! `prism.nameplate`: a runtime package. It adds
//!
//! * the reflected component [`Nameplate`],
//! * the Gobo host module `nameplate` (`describe`, `health`, `show`, `pulse`, `focus`, `status`, `clear_statuses`), and
//! * [`PrismPackagePlugin`], the plugin the generated `prism_packages` crate adds.
use bevy::image::{ImageLoaderSettings, ImageSampler};
use bevy::prelude::*;
use bevy::text::LineHeight;
use bevy_gobo::{GoboAppExt, GoboRuntime, HostCtx};
use gobo::EntityId;
use gobo::core::schema::Value;

/// A plate over an entity: tag with a gem, level and a health bar.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[reflect(Component, Default)]
pub struct Nameplate {
    /// Metres above the origin of the entity where the plate stands.
    pub height: f32,
    /// The plate shows when the focus is this close (metres).
    pub within: f32,
    /// Health, 0 to 1. Below 1 the plate always shows.
    pub fraction: f32,
    pub level: i32,
    /// Colour of the gem and the tag, red green blue from 0 to 1.
    pub colour: Vec3,
    pub shown: bool,
    /// Seconds left of being picked (shows the plate whatever the distance).
    pub awake: f32,
}

impl Default for Nameplate {
    fn default() -> Self {
        Nameplate { height: 2.0, within: 12.0, fraction: 1.0, level: 1, colour: Vec3::splat(0.8), shown: true, awake: 0.0 }
    }
}

/// The name shown before the level ("Moss Boar"). Empty shows only the level; a level of 0 or less shows only the name (no bar, and no grade line unless it has a word or a status icon).
#[derive(Component, Default, Clone, Debug)]
pub struct NameplateName(pub String);

/// The word beside the gem (a grade, a rank). A string does not cross into Gobo, so it lives apart from `Nameplate`.
#[derive(Component, Default, Clone, Debug)]
pub struct NameplateTag(pub String);

/// Where the player is: plates of things near this show.
/// Screen rectangles (left, top, right, bottom as fractions of the screen) that plates keep out of: the game's HUD.
#[derive(Resource, Default)]
pub struct NameplateClear(Vec<[f32; 4]>);

/// While it is on, no plate is drawn (a whole screen or a translucent sheet is up over the world: a far plate must not show through it).
#[derive(Resource, Default)]
pub struct NameplateMute(bool);

#[derive(Resource, Default)]
pub struct NameplateFocus {
    pub at: Option<Vec3>,
}

/// The small icons after the grade on its line, on the second line of the plate: poison, a bleed, a stun… Scripts refresh each one while it lasts (see `nameplate::status`);
/// one that is not refreshed for a moment goes away.
#[derive(Component, Default, Clone, Debug)]
pub struct NameplateStatuses(Vec<Chip>);

impl NameplateStatuses {
    /// Adds an icon, or renews the one with the same picture (its place stays).
    pub fn set(&mut self, icon: &str, fraction: f32, colour: Vec3) {
        let chip = Chip { icon: icon.to_string(), fraction, colour, seen: 0.0 };
        match self.0.iter_mut().find(|c| c.icon == icon) {
            Some(same) => *same = chip,
            None => self.0.push(chip),
        }
    }
    /// The pictures shown, in order.
    pub fn icons(&self) -> Vec<&str> {
        self.0.iter().map(|c| c.icon.as_str()).collect()
    }
}

#[derive(Clone, Debug)]
struct Chip {
    icon: String,
    /// Time left, 1 to 0: the ring around the icon.
    fraction: f32,
    colour: Vec3,
    /// Seconds since a script last asked for it.
    seen: f32,
}

/// How long a chip stays after the last time a script asked for it.
const CHIP_GRACE: f32 = 0.35;

#[derive(Component)]
struct PlateOf(Entity);

#[derive(Component)]
struct Plate {
    level: Entity,
    tag: Entity,
    gem: Entity,
    fill: Entity,
    chip: Entity,
    /// The grade line and the bar: a plate that shows the name alone hides them.
    grade: Entity,
    bar: Entity,
    trail: f32,
    /// Where the status icons go, and the ones drawn now.
    row: Entity,
    shown: Vec<ChipUi>,
}

struct ChipUi {
    icon: String,
    ring: Entity,
    top: Entity,
    drawn: f32,
}

/// Height of the grade line, of the status icons on it and of the gem: they are all the same.
const LINE: f32 = 17.0;
const RING: f32 = LINE;
const RING_WIDTH: f32 = 1.0;
/// The plate is as wide as its widest line but never narrower than this; the three lines (name, grade, bar) share its width.
const MIN_WIDTH: f32 = 112.0;
/// Both lines read at 16 px, the least the screens allow (`ui_audit`); the plate is a card of the same ink as the HUD's, so they are legible over any ground.
const NAME_SIZE: f32 = 16.0;
const GRADE_SIZE: f32 = 16.0;
const BAR_HEIGHT: f32 = 10.0;
const INK: Color = Color::srgb(1.0, 0.984, 0.878);

/// How the plate lines up: all three lines at the left edge, or all centred. Insert it before the plates spawn.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameplateStyle {
    pub centered: bool,
}

impl Default for NameplateStyle {
    fn default() -> Self {
        NameplateStyle { centered: false }
    }
}

fn spawn(mut commands: Commands, style: Option<Res<NameplateStyle>>, new: Query<Entity, (With<Nameplate>, Without<Plate>)>) {
    let style = style.map(|s| *s).unwrap_or_default();
    let along = if style.centered { JustifyContent::Center } else { JustifyContent::FlexStart };
    for owner in &new {
        let text = |commands: &mut Commands, size: f32| {
            commands
                .spawn((Text::new(""), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(INK), LineHeight::Px(size)))
                .id()
        };
        let level = text(&mut commands, NAME_SIZE);
        let tag = text(&mut commands, GRADE_SIZE);
        // the gem is a square turned on its corner: as tall as a capital of the grade word
        let gem = commands
            .spawn((
                Node { width: Val::Px(7.0), height: Val::Px(7.0), border: UiRect::all(Val::Px(1.0)), margin: UiRect::horizontal(Val::Px(4.0)), ..default() },
                BorderColor::all(Color::BLACK),
                BackgroundColor(Color::WHITE),
                UiTransform::from_rotation(Rot2::degrees(45.0)),
            ))
            .id();
        // line 1: the name and level; line 2: the grade (gem and word) with the status icons after it; line 3: the bar
        let head = commands.spawn(Node { justify_content: along, ..default() }).add_child(level).id();
        let chip = commands.spawn((Node { position_type: PositionType::Absolute, height: Val::Percent(100.0), width: Val::Percent(100.0), ..default() }, BackgroundColor(Color::srgb(0.95, 0.9, 0.8)))).id();
        let fill = commands.spawn((Node { position_type: PositionType::Absolute, height: Val::Percent(100.0), width: Val::Percent(100.0), ..default() }, BackgroundColor(Color::srgb(0.82, 0.16, 0.2)))).id();
        // the status icons grow to the right of the grade; they take no room, so the plate does not change width with them
        let row = commands
            .spawn(Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(100.0),
                top: Val::Px(0.0),
                margin: UiRect::left(Val::Px(3.0)),
                height: Val::Px(LINE),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(1.0),
                ..default()
            })
            .id();
        let grade_words = commands.spawn(Node { height: Val::Px(LINE), align_items: AlignItems::Center, ..default() }).add_children(&[gem, tag, row]).id();
        let grade = commands.spawn(Node { justify_content: along, ..default() }).add_child(grade_words).id();
        let bar = commands
            .spawn((
                Node { height: Val::Px(BAR_HEIGHT), border: UiRect::all(Val::Px(1.0)), ..default() },
                BorderColor::all(Color::BLACK),
                BackgroundColor(Color::srgb(0.1, 0.05, 0.08)),
            ))
            .add_children(&[chip, fill])
            .id();
        let root = commands
            .spawn((
                PlateOf(owner),
                Name::new("Nameplate"),
                Node {
                    position_type: PositionType::Absolute,
                    min_width: Val::Px(MIN_WIDTH),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Stretch,
                    row_gap: Val::Px(2.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    ..default()
                },
                // the card of the HUD: the same ink and the same teal edge
                BackgroundColor(Color::srgba(0.043, 0.102, 0.118, 0.91)),
                BorderColor::all(Color::srgb(0.153, 0.314, 0.298)),
                // the bottom middle of the plate stands at the anchor
                UiTransform { translation: Val2::percent(-50.0, -100.0), ..default() },
                GlobalZIndex(1),
                Visibility::Hidden,
            ))
            .add_children(&[head, grade, bar])
            .id();
        commands.entity(owner).insert(Plate { level, tag, gem, fill, chip, grade, bar, trail: 1.0, row, shown: vec![] });
        commands.entity(owner).insert(PlateRoot(root));
    }
}

#[derive(Component)]
struct PlateRoot(Entity);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn place(
    mut commands: Commands,
    time: Res<Time<Real>>,
    focus: Res<NameplateFocus>,
    clear: Res<NameplateClear>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut owners: Query<(&mut Nameplate, Option<&NameplateTag>, Option<&NameplateName>, Option<&NameplateStatuses>, &GlobalTransform, &mut Plate, &PlateRoot)>,
    sizes: Query<(&ComputedNode, &ComputedUiRenderTargetInfo)>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    mut colours: Query<&mut TextColor>,
    mut backgrounds: Query<&mut BackgroundColor>,
    mut visibility: Query<&mut Visibility>,
    plates: Query<(Entity, &PlateOf)>,
    alive: Query<(), With<Nameplate>>,
    mute: Res<NameplateMute>,
) {
    let dt = time.delta_secs();
    for (root, of) in &plates {
        if alive.get(of.0).is_err() {
            commands.entity(root).despawn();
        }
    }
    let Some((camera, camera_at)) = camera.iter().find(|(c, _)| c.is_active) else { return };
    for (mut np, tag, name, statuses, at, mut plate, root) in &mut owners {
        np.awake = (np.awake - dt).max(0.0);
        let anchor = at.translation() + Vec3::Y * np.height;
        let near = focus.at.is_some_and(|f| f.distance(at.translation()) <= np.within);
        let wanted = np.shown && !mute.0 && (np.fraction < 0.999 || np.awake > 0.0 || near || statuses.is_some_and(|s| !s.0.is_empty()));
        // the plate follows the creature, not its anchor: a creature on the screen whose anchor (above its head) lies past the edge still has its plate, kept inside the screen below
        let feet = camera.world_to_ndc(camera_at, at.translation());
        let ndc = camera.world_to_ndc(camera_at, anchor).filter(|n| on_screen(*n, feet));
        let Ok(mut visible) = visibility.get_mut(root.0) else { continue };
        let in_hud = |x: f32, y: f32| clear.0.iter().any(|r| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]);
        let under_hud = ndc.is_some_and(|n| in_hud(n.x * 0.5 + 0.5, 0.5 - n.y * 0.5));
        let Some(ndc) = ndc.filter(|_| wanted && !under_hud) else {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        };
        // the bottom middle of the plate stands at the anchor; a creature at the edge of the screen has its plate drawn whole, inside it, not half out of it
        let Ok((computed, target)) = sizes.get(root.0) else { continue };
        let vp = layout_size(target, computed);
        let (half, height) = if computed.size().x > 1.0 { (computed.size().x * computed.inverse_scale_factor() * 0.5, computed.size().y * computed.inverse_scale_factor()) } else { (MIN_WIDTH * 0.5, 60.0) };
        let anchor = Vec2::new((ndc.x * 0.5 + 0.5) * vp.x, (0.5 - ndc.y * 0.5) * vp.y);
        let middle = keep_out(Vec2::new(anchor.x, anchor.y - height * 0.5), Vec2::new(half, height * 0.5), vp, &[]);
        let bottom = Vec2::new(middle.x, middle.y + height * 0.5);
        // pushed in, it may lie under the HUD now: then it waits
        if in_hud(bottom.x / vp.x, bottom.y / vp.y) {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        }
        visible.set_if_neq(Visibility::Inherited);
        if let Ok(mut node) = nodes.get_mut(root.0) {
            node.left = Val::Px(bottom.x);
            node.top = Val::Px(bottom.y);
        }
        let colour = Color::srgb(np.colour.x, np.colour.y, np.colour.z);
        if let Ok(mut t) = texts.get_mut(plate.level) {
            // a level of 0 or less is a plate that shows the name alone (somebody whose level is not known)
            let s = match (name.map(|n| n.0.as_str()).filter(|n| !n.is_empty()), np.level > 0) {
                (Some(n), true) => format!("{n}  Lv {}", np.level),
                (Some(n), false) => n.to_string(),
                (None, true) => format!("Lv {}", np.level),
                (None, false) => String::new(),
            };
            if t.0 != s {
                t.0 = s;
            }
        }
        if let Ok(mut t) = texts.get_mut(plate.tag) {
            let word = tag.map(|t| t.0.as_str()).unwrap_or("");
            if t.0 != word {
                t.0 = word.to_string();
            }
        }
        if let Ok(mut c) = colours.get_mut(plate.tag) {
            c.0 = colour;
        }
        if let Ok(mut c) = backgrounds.get_mut(plate.gem) {
            c.0 = colour;
        }
        // the name alone (a level of 0 or less): no bar, and the grade line only while it has a word or a status icon
        let alone = np.level <= 0;
        let grade_line = !alone || tag.is_some_and(|t| !t.0.is_empty()) || statuses.is_some_and(|s| !s.0.is_empty());
        for (entity, shows) in [(plate.grade, grade_line), (plate.bar, !alone)] {
            if let Ok(mut n) = nodes.get_mut(entity) {
                let display = if shows { Display::Flex } else { Display::None };
                if n.display != display {
                    n.display = display;
                }
            }
        }
        let f = np.fraction.clamp(0.0, 1.0);
        plate.trail = if plate.trail < f { f } else { (plate.trail - dt * 0.6).max(f) };
        if let Ok(mut n) = nodes.get_mut(plate.fill) {
            n.width = Val::Percent(f * 100.0);
        }
        if let Ok(mut n) = nodes.get_mut(plate.chip) {
            n.width = Val::Percent(plate.trail * 100.0);
        }
    }
}

/// Draws the icons of `NameplateStatuses` after the grade on its line: a dark disc with the icon, in a ring that empties as the time runs out.
fn statuses(
    mut commands: Commands,
    time: Res<Time<Real>>,
    assets: Option<Res<AssetServer>>,
    mut owners: Query<(&mut NameplateStatuses, &mut Plate)>,
    mut gradients: Query<&mut BackgroundGradient>,
) {
    let Some(assets) = assets else { return };
    let dt = time.delta_secs();
    for (mut statuses, mut plate) in &mut owners {
        if statuses.0.is_empty() && plate.shown.is_empty() {
            continue;
        }
        for chip in &mut statuses.0 {
            chip.seen += dt;
        }
        statuses.0.retain(|c| c.seen < CHIP_GRACE);
        let same = statuses.0.len() == plate.shown.len() && statuses.0.iter().zip(&plate.shown).all(|(c, u)| c.icon == u.icon);
        if !same {
            for old in plate.shown.drain(..) {
                commands.entity(old.ring).despawn();
            }
            for chip in &statuses.0 {
                let image: Handle<Image> = assets.load_builder().with_settings(|s: &mut ImageLoaderSettings| s.sampler = ImageSampler::nearest()).load(chip.icon.clone());
                let top = commands.spawn(Node { width: Val::Px(RING - RING_WIDTH * 2.0), height: Val::Px(RING - RING_WIDTH * 2.0), ..default() }).insert(ImageNode::new(image)).id();
                let inner = commands
                    .spawn((
                        Node {
                            width: Val::Px(RING - RING_WIDTH * 2.0),
                            height: Val::Px(RING - RING_WIDTH * 2.0),
                            border_radius: BorderRadius::MAX,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.08, 0.05, 0.07)),
                    ))
                    .add_child(top)
                    .id();
                let ring = commands
                    .spawn((
                        Node {
                            width: Val::Px(RING),
                            height: Val::Px(RING),
                            border_radius: BorderRadius::MAX,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                        BackgroundGradient::from(ring_of(chip.colour, chip.fraction, 1.0)),
                    ))
                    .add_child(inner)
                    .id();
                commands.entity(plate.row).add_child(ring);
                plate.shown.push(ChipUi { icon: chip.icon.clone(), ring, top, drawn: chip.fraction });
            }
            continue;
        }
        let blink = if time.elapsed_secs().fract() < 0.5 { 1.0 } else { 0.45 };
        for (chip, ui) in statuses.0.iter().zip(plate.shown.iter_mut()) {
            // about to end: the ring blinks
            let alpha = if chip.fraction < 0.25 { blink } else { 1.0 };
            if (ui.drawn - chip.fraction).abs() > 0.004 || alpha < 1.0 || ui.drawn < 0.0 {
                ui.drawn = chip.fraction;
                if let Ok(mut gradient) = gradients.get_mut(ui.ring) {
                    *gradient = BackgroundGradient::from(ring_of(chip.colour, chip.fraction, alpha));
                }
            }
            let _ = ui.top;
        }
    }
}

/// The ring: the colour from the top round to `fraction` of the circle, dark for the rest.
fn ring_of(colour: Vec3, fraction: f32, alpha: f32) -> ConicGradient {
    let on = Color::srgba(colour.x, colour.y, colour.z, alpha);
    let off = Color::srgb(0.18, 0.12, 0.14);
    let end = (fraction.clamp(0.02, 1.0)) * std::f32::consts::TAU;
    ConicGradient::new(UiPosition::CENTER, vec![AngularColorStop::new(on, 0.0), AngularColorStop::new(on, end), AngularColorStop::new(off, end), AngularColorStop::new(off, std::f32::consts::TAU)])
}

/// The size of the screen the interface is laid out on, in the pixels `Node` values are given in (read from a root node of it: the camera of a pixel-art game draws the world into a smaller picture, and the interface may
/// be drawn on a target of its own, so neither the window nor the camera says it).
fn layout_size(target: &ComputedUiRenderTargetInfo, node: &ComputedNode) -> Vec2 {
    let size = target.physical_size().as_vec2() * node.inverse_scale_factor();
    if size.x < 1.0 || size.y < 1.0 { Vec2::new(1280.0, 720.0) } else { size }
}

/// Has a thing with its anchor at `anchor` (normalised device coordinates) a plate to show? It has when the anchor is in front of the camera and either on the screen or the thing itself (`feet`) is: a tall creature at the top of the
/// screen has its anchor above the edge, and its plate comes in. A thing whose feet are off the screen too, or behind the camera, has none.
fn on_screen(anchor: Vec3, feet: Option<Vec3>) -> bool {
    const WITHIN: f32 = 1.05;
    let inside = |n: Vec3| n.x.abs() <= WITHIN && n.y.abs() <= WITHIN && n.z > 0.0;
    anchor.z > 0.0 && (inside(anchor) || feet.is_some_and(inside))
}

/// Margin (layout pixels) a plate or a popup keeps from the edge of the screen.
const EDGE: f32 = 6.0;

/// Moves a thing that stands at `p` (logical pixels, y down) and reaches `reach` each way, so that it lies inside the screen `vp` and clear of the rectangles `clear` (fractions of the screen: left,
/// top, right, bottom): out of one it goes by the nearest side that is not the edge of the screen. A thing that fits nowhere stays where it was put.
fn keep_out(mut p: Vec2, reach: Vec2, vp: Vec2, clear: &[[f32; 4]]) -> Vec2 {
    let inside = |p: Vec2| Vec2::new(p.x.clamp(reach.x + EDGE, (vp.x - reach.x - EDGE).max(reach.x + EDGE)), p.y.clamp(reach.y + EDGE, (vp.y - reach.y - EDGE).max(reach.y + EDGE)));
    p = inside(p);
    for _ in 0..4 {
        let Some(r) = clear.iter().map(|r| [r[0] * vp.x - reach.x, r[1] * vp.y - reach.y, r[2] * vp.x + reach.x, r[3] * vp.y + reach.y]).find(|r| p.x > r[0] && p.x < r[2] && p.y > r[1] && p.y < r[3]) else {
            return p;
        };
        // the sides of the rectangle (grown by what the thing reaches) that are on the screen, and how far each is
        let mut ways: Vec<(f32, Vec2)> = Vec::new();
        for (d, to) in [(p.x - r[0], Vec2::new(r[0], p.y)), (r[2] - p.x, Vec2::new(r[2], p.y)), (p.y - r[1], Vec2::new(p.x, r[1])), (r[3] - p.y, Vec2::new(p.x, r[3]))] {
            if (inside(to) - to).length() < 0.5 {
                ways.push((d, to));
            }
        }
        match ways.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((_, to)) => p = to,
            None => return p,
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    const VP: Vec2 = Vec2::new(1280.0, 720.0);
    /// The game's HUD: the slot bar below, the stats at the top left, the map and quest at the right.
    const HUD: [[f32; 4]; 3] = [[0.27, 0.86, 0.73, 1.0], [0.0, 0.0, 0.34, 0.34], [0.76, 0.0, 1.0, 0.66]];

    #[test]
    fn a_thing_in_the_open_stays_where_it_is() {
        let p = Vec2::new(640.0, 360.0);
        assert_eq!(keep_out(p, Vec2::new(50.0, 20.0), VP, &HUD), p);
    }

    #[test]
    fn a_creature_whose_anchor_is_past_the_edge_but_whose_feet_are_not_has_a_plate() {
        // pavio-jogo-ckp: the anchor above the head is past the top edge (y 1.3), the feet are on the screen
        assert!(on_screen(Vec3::new(0.2, 1.3, 0.5), Some(Vec3::new(0.2, 0.9, 0.5))));
        // the anchor on the screen is as before
        assert!(on_screen(Vec3::new(0.2, 0.3, 0.5), None));
        // both past the edge, or behind the camera: no plate
        assert!(!on_screen(Vec3::new(0.2, 1.6, 0.5), Some(Vec3::new(0.2, 1.2, 0.5))));
        assert!(!on_screen(Vec3::new(0.2, 0.3, -0.5), Some(Vec3::new(0.2, 0.2, 0.5))));
        // and one beside the screen with its feet on it
        assert!(on_screen(Vec3::new(1.2, 0.0, 0.5), Some(Vec3::new(0.9, -0.2, 0.5))));
    }

    #[test]
    fn a_thing_at_the_edge_of_the_screen_comes_in() {
        let p = keep_out(Vec2::new(1290.0, 700.0), Vec2::new(60.0, 30.0), VP, &HUD);
        assert!(p.x <= VP.x - 60.0 - EDGE + 0.01 && p.y <= VP.y - 30.0 - EDGE + 0.01, "{p:?}");
        let p = keep_out(Vec2::new(-30.0, 100.0), Vec2::new(60.0, 30.0), VP, &[]);
        assert!(p.x >= 60.0 + EDGE - 0.01 && p.y >= 30.0 + EDGE - 0.01, "{p:?}");
    }

    #[test]
    fn a_thing_on_the_hud_is_put_beside_it_not_off_the_screen() {
        let reach = Vec2::new(40.0, 14.0);
        for p in [Vec2::new(200.0, 100.0), Vec2::new(1100.0, 300.0), Vec2::new(640.0, 680.0), Vec2::new(400.0, 200.0)] {
            let q = keep_out(p, reach, VP, &HUD);
            for r in HUD {
                let inside = q.x > r[0] * VP.x - reach.x && q.x < r[2] * VP.x + reach.x && q.y > r[1] * VP.y - reach.y && q.y < r[3] * VP.y + reach.y;
                assert!(!inside, "{p:?} went to {q:?}, which is in {r:?}");
            }
            assert!(q.x >= reach.x && q.x <= VP.x - reach.x && q.y >= reach.y && q.y <= VP.y - reach.y, "{p:?} went off the screen to {q:?}");
        }
    }
}

/// A line of text that rises from a point in the world and fades.
#[derive(Component)]
struct Popup {
    at: Vec3,
    age: f32,
    life: f32,
    colour: Color,
    /// How many characters it has, for how wide it is.
    chars: usize,
}

impl Popup {
    /// About how wide the line is (logical pixels): a character is a little over half as wide as the type is tall.
    fn text_width(&self, size: f32) -> f32 {
        (self.chars as f32 * size * 0.6).min(160.0)
    }
}

fn popups(
    mut commands: Commands,
    time: Res<Time<Real>>,
    clear: Res<NameplateClear>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut popups: Query<(Entity, &mut Popup, &mut Node, &ComputedNode, &ComputedUiRenderTargetInfo, &TextFont, &mut TextColor, &mut Visibility)>,
) {
    let Some((camera, camera_at)) = camera.iter().find(|(c, _)| c.is_active) else { return };
    for (entity, mut popup, mut node, computed, target, font, mut colour, mut visibility) in &mut popups {
        let vp = layout_size(target, computed);
        popup.age += time.delta_secs();
        let k = popup.age / popup.life;
        if k >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let Some(ndc) = camera.world_to_ndc(camera_at, popup.at).filter(|n| n.z > 0.0) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        let rise = 40.0 * (1.0 - (1.0 - k).powi(2));
        let size = match font.font_size {
            FontSize::Px(px) => px,
            _ => 24.0,
        };
        // the middle of the line, kept inside the screen and out of the HUD's panels (a damage number must not be read as a figure of the HUD, nor hide one)
        let middle = Vec2::new((ndc.x * 0.5 + 0.5) * vp.x, (0.5 - ndc.y * 0.5) * vp.y - rise - 12.0 + size * 0.5);
        let at = keep_out(middle, Vec2::new(popup.text_width(size) * 0.5, size * 0.6), vp, &clear.0);
        node.left = Val::Px(at.x);
        node.top = Val::Px(at.y - size * 0.5);
        node.margin.top = Val::Px(0.0);
        colour.0 = popup.colour.with_alpha(1.0 - k.powi(4));
    }
}

/// A `Vec3` argument: a script hands one over as a vector, or as a struct with x, y and z (a field of `Transform`).
fn vec3(value: &Value) -> Vec3 {
    let number = |v: &Value| match v {
        Value::Float(x) => *x as f32,
        Value::Int(x) => *x as f32,
        _ => 0.0,
    };
    match value {
        Value::Vec(v) if v.len() >= 3 => Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32),
        Value::Struct(fields) if fields.len() >= 3 => Vec3::new(number(&fields[0].1), number(&fields[1].1), number(&fields[2].1)),
        _ => Vec3::ONE,
    }
}

fn entity_of(id: EntityId) -> Entity {
    Entity::from_bits(id.0)
}

/// The `nameplate` module: what scripts can call.
pub struct NameplateApi;
#[gobo::module(name = "nameplate", ctx = HostCtx)]
impl NameplateApi {
    /// Sets the level, the tag beside the gem and the colour (red green blue, 0 to 1) of a plate.
    #[gobo(values, sig = "(e: Entity, level: int, tag: string, colour: Vec3)")]
    pub fn describe(ctx: &mut HostCtx, e: EntityId, level: i64, tag: String, colour: Value) {
        let id = e;
        let colour = vec3(&colour);
        let Ok(mut owner) = ctx.world().get_entity_mut(entity_of(id)) else { return };
        if let Some(mut np) = owner.get_mut::<Nameplate>() {
            np.level = level as i32;
            np.colour = colour;
        }
        owner.insert(NameplateTag(tag));
    }
    /// The name shown before the level ("Moss Boar").
    pub fn name(ctx: &mut HostCtx, e: EntityId, name: String) {
        if let Ok(mut owner) = ctx.world().get_entity_mut(entity_of(e)) {
            owner.insert(NameplateName(name));
        }
    }
    /// Health of the plate's entity, 0 to 1.
    pub fn health(ctx: &mut HostCtx, e: EntityId, fraction: f64) {
        if let Some(mut np) = ctx.world().get_mut::<Nameplate>(entity_of(e)) {
            np.fraction = fraction as f32;
        }
    }
    /// Shows or hides the plate whatever its distance (a dead creature has none).
    pub fn show(ctx: &mut HostCtx, e: EntityId, shown: bool) {
        if let Some(mut np) = ctx.world().get_mut::<Nameplate>(entity_of(e)) {
            np.shown = shown;
        }
    }
    /// The entity is picked or struck: its plate shows for a few seconds.
    pub fn pulse(ctx: &mut HostCtx, e: EntityId) {
        if let Some(mut np) = ctx.world().get_mut::<Nameplate>(entity_of(e)) {
            np.awake = 4.0;
        }
    }
    /// A small icon after the grade on its line of the plate, with a ring that shows `fraction` of the time left (1 to 0): the status of a creature.
    /// `icon` is the path of a picture of the assets (12 by 12 pixels). Ask again every frame (or at least every 0.3 s) while the
    /// status lasts; icons keep their order, and one not asked for any more goes away by itself.
    #[gobo(values, sig = "(e: Entity, icon: string, fraction: float, colour: Vec3)")]
    pub fn status(ctx: &mut HostCtx, e: EntityId, icon: String, fraction: f64, colour: Value) {
        let colour = vec3(&colour);
        let Ok(mut owner) = ctx.world().get_entity_mut(entity_of(e)) else { return };
        if owner.get::<NameplateStatuses>().is_none() {
            owner.insert(NameplateStatuses::default());
        }
        let Some(mut statuses) = owner.get_mut::<NameplateStatuses>() else { return };
        statuses.set(&icon, fraction as f32, colour);
    }
    /// Takes every status icon off the plate at once (the creature fell).
    pub fn clear_statuses(ctx: &mut HostCtx, e: EntityId) {
        if let Some(mut statuses) = ctx.world().get_mut::<NameplateStatuses>(entity_of(e)) {
            statuses.0.clear();
        }
    }
    /// A line of text that rises from a point in the world and fades in about a second: a damage number, a gain.
    #[gobo(values, sig = "(at: Vec3, text: string, colour: Vec3, size: float)")]
    pub fn popup(ctx: &mut HostCtx, at: Value, text: String, colour: Value, size: f64) {
        let v3 = vec3;
        let colour = v3(&colour);
        let colour = Color::srgb(colour.x, colour.y, colour.z);
        ctx.world().spawn((
            Popup { at: v3(&at), age: 0.0, life: 1.0, colour, chars: text.chars().count() },
            Name::new("Popup"),
            Text::new(text),
            TextFont { font_size: FontSize::Px(size as f32), ..default() },
            TextColor(colour),
            TextLayout::justify(Justify::Center),
            TextShadow { offset: Vec2::splat(1.0), color: Color::BLACK },
            Node { position_type: PositionType::Absolute, width: Val::Px(160.0), margin: UiRect::left(Val::Px(-80.0)), ..default() },
            GlobalZIndex(6),
            Visibility::Hidden,
        ));
    }
    /// Plates keep out of this part of the screen (fractions 0 to 1 from the top left): the slot bar, the quest text. Call it once at the start.
    pub fn keep_clear(ctx: &mut HostCtx, left: f64, top: f64, right: f64, bottom: f64) {
        ctx.world().resource_mut::<NameplateClear>().0.push([left as f32, top as f32, right as f32, bottom as f32]);
    }
    /// Hides every plate while it is true (a sheet over the world is up). Call it when the sheet opens and closes, or once a frame.
    pub fn mute(ctx: &mut HostCtx, on: bool) {
        ctx.world().resource_mut::<NameplateMute>().0 = on;
    }
    /// Where the player is. Call it once a frame.
    #[gobo(values, sig = "(at: Vec3)")]
    pub fn focus(ctx: &mut HostCtx, at: Value) {
        ctx.world().resource_mut::<NameplateFocus>().at = Some(vec3(&at));
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<GoboRuntime>() {
            error!("prism.nameplate: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        }
        app.world_mut().resource_mut::<GoboRuntime>().add_module(NameplateApi::module());
        app.register_gobo_reflected::<Nameplate>()
            .init_resource::<NameplateFocus>()
            .init_resource::<NameplateClear>()
            .init_resource::<NameplateMute>()
            .add_systems(Update, spawn)
            .add_systems(PostUpdate, (place, statuses, popups).after(TransformSystems::Propagate));
    }
}

/// The text of `scripts/host.goboi`: the interface of `Nameplate` and `nameplate` for the language server.
pub fn interface() -> String {
    let mut app = App::new();
    app.register_type::<Nameplate>();
    let registry = app.world().resource::<AppTypeRegistry>().read();
    let np = bevy_gobo::ReflectCodec::goboi_of(&registry, std::any::TypeId::of::<Nameplate>()).expect("Nameplate crosses into Gobo");
    format!("// The interface of prism.nameplate (made by `cargo test` in crate/): the Nameplate component and the nameplate module.\n{np}{}", NameplateApi::module().goboi())
}
