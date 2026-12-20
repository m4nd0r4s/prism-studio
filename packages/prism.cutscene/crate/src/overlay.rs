//! What the cutscene draws over the picture with the interface of Bevy: letterbox bars, a fade to a colour, text cards and a subtitle.
//! Sizes are in percent of the short side of the screen, so a wide frame and a tall one read the same. The text uses the game's
//! default font.
use bevy::prelude::*;
use bevy::ui::widget::TextShadow;
use bevy::ui::GlobalZIndex;

use crate::Cinema;

#[derive(Component)]
pub struct CinemaUi;
#[derive(Component)]
pub struct BarTop;
#[derive(Component)]
pub struct BarBottom;
#[derive(Component)]
pub struct FadeRect;
#[derive(Component)]
pub struct CardUi(pub u32);
#[derive(Component)]
pub struct CardText;

/// What a card is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    /// Big, in the middle: a title, a logo, a place.
    Title,
    /// Small, low on the left: what the next shot is about.
    Caption,
    /// Small, high on the left.
    Tag,
    /// A line to read, in the middle.
    Quote,
}

impl CardKind {
    pub const ALL: [CardKind; 4] = [CardKind::Title, CardKind::Caption, CardKind::Tag, CardKind::Quote];

    pub fn from_index(i: i64) -> CardKind {
        CardKind::ALL.get(i.max(0) as usize).copied().unwrap_or(CardKind::Title)
    }
}

pub const CREAM: Color = Color::srgb(1.0, 0.984, 0.878);
pub const GOLD: Color = Color::srgb(0.851, 0.643, 0.255);
const SHADOW: Color = Color::srgba(0.043, 0.102, 0.118, 0.9);

pub struct CardState {
    pub id: u32,
    pub kind: CardKind,
    pub text: String,
    pub sub: String,
    pub age: f32,
    pub seconds: f32,
}

impl CardState {
    /// 0 to 1: it fades in, stays and fades out.
    pub fn alpha(&self) -> f32 {
        let fade = (self.seconds * 0.3).clamp(0.05, 0.7);
        (self.age / fade).min(1.0).min(((self.seconds - self.age) / fade).max(0.0))
    }
}

pub struct SubtitleState {
    pub speaker: String,
    pub text: String,
    pub age: f32,
    pub seconds: f32,
}

fn text(commands: &mut ChildSpawnerCommands, words: &str, size: f32, color: Color, width: Option<f32>) {
    let mut node = Node { max_width: width.map_or(Val::Auto, Val::Percent), margin: UiRect::bottom(Val::VMin(size * 0.18)), ..default() };
    node.align_self = AlignSelf::Center;
    commands.spawn((Text::new(words), TextFont::from_font_size(FontSize::VMin(size)), TextColor(color), TextLayout::justify(Justify::Center), TextShadow { offset: Vec2::splat(size * 0.1 * 6.0).min(Vec2::splat(7.0)), color: SHADOW }, node, CardText));
}

/// Makes and updates the nodes of everything the cinema shows.
pub fn sync(mut commands: Commands, cinema: Res<Cinema>, roots: Query<Entity, With<CinemaUi>>, mut top: Query<&mut Node, (With<BarTop>, Without<BarBottom>, Without<FadeRect>)>, mut bottom: Query<&mut Node, (With<BarBottom>, Without<BarTop>, Without<FadeRect>)>, mut fade: Query<&mut BackgroundColor, With<FadeRect>>, cards: Query<(Entity, &CardUi)>, mut texts: Query<(&mut TextColor, &mut TextShadow), With<CardText>>, children: Query<&Children>) {
    if roots.is_empty() {
        if cinema.active || cinema.ended {
            commands
                .spawn((CinemaUi, Name::new("Cinema"), Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, GlobalZIndex(9000), Pickable::IGNORE))
                .with_children(|root| {
                    root.spawn((FadeRect, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(Color::NONE), GlobalZIndex(9000), Pickable::IGNORE));
                    root.spawn((BarTop, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(0.0), top: Val::Px(0.0), ..default() }, BackgroundColor(Color::BLACK), GlobalZIndex(9050), Pickable::IGNORE));
                    root.spawn((BarBottom, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(0.0), bottom: Val::Px(0.0), ..default() }, BackgroundColor(Color::BLACK), GlobalZIndex(9050), Pickable::IGNORE));
                });
        }
        return;
    }
    let Ok(root) = roots.single() else { return };
    let bars = cinema.letterbox.value;
    for mut n in &mut top {
        n.height = Val::Percent(bars);
    }
    for mut n in &mut bottom {
        n.height = Val::Percent(bars);
    }
    for mut c in &mut fade {
        let [r, g, b] = cinema.fade_color;
        c.0 = Color::srgba(r, g, b, cinema.fade.value);
    }
    let mut seen = vec![];
    for (_, c) in &cards {
        seen.push(c.0);
    }
    let alpha_of = |id: u32| cinema.cards.iter().find(|c| c.id == id).map(CardState::alpha);
    // new cards
    for card in &cinema.cards {
        if seen.contains(&card.id) {
            continue;
        }
        let (size_main, size_sub) = match card.kind {
            CardKind::Title => (13.0, 3.8),
            CardKind::Caption => (5.6, 3.0),
            CardKind::Tag => (3.8, 2.4),
            CardKind::Quote => (5.8, 3.2),
        };
        let (justify, align, edges) = match card.kind {
            CardKind::Title | CardKind::Quote => (JustifyContent::Center, AlignItems::Center, UiRect::default()),
            CardKind::Caption => (JustifyContent::FlexEnd, AlignItems::FlexStart, UiRect { left: Val::Percent(6.0), bottom: Val::Percent(3.2), ..default() }),
            CardKind::Tag => (JustifyContent::FlexStart, AlignItems::FlexStart, UiRect { left: Val::Percent(6.0), top: Val::Percent(3.2), ..default() }),
        };
        let wide = match card.kind {
            CardKind::Quote => Some(70.0),
            CardKind::Title => Some(92.0),
            _ => Some(80.0),
        };
        let main_color = if card.kind == CardKind::Tag { GOLD } else { CREAM };
        commands.entity(root).with_children(|parent| {
            parent
                .spawn((CardUi(card.id), Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), flex_direction: FlexDirection::Column, justify_content: justify, align_items: align, padding: edges, ..default() }, GlobalZIndex(9100), Pickable::IGNORE))
                .with_children(|column| {
                    text(column, &card.text, size_main, main_color, wide);
                    if !card.sub.is_empty() {
                        text(column, &card.sub, size_sub, if card.kind == CardKind::Title { GOLD } else { CREAM }, wide);
                    }
                });
        });
    }
    // fade the ones on screen, take away the ones that are over
    for (entity, c) in &cards {
        match alpha_of(c.0) {
            None => commands.entity(entity).despawn(),
            Some(a) => {
                let mut stack = vec![entity];
                while let Some(e) = stack.pop() {
                    if let Ok((mut color, mut shadow)) = texts.get_mut(e) {
                        color.0 = color.0.with_alpha(a);
                        shadow.color = SHADOW.with_alpha(0.9 * a);
                    }
                    if let Ok(kids) = children.get(e) {
                        stack.extend(kids.iter());
                    }
                }
            }
        }
    }
}

#[derive(Component)]
pub struct SubtitleUi;

/// The subtitle: who speaks, in gold, and what is said, over the lower bar.
pub fn sync_subtitle(mut commands: Commands, cinema: Res<Cinema>, roots: Query<Entity, With<CinemaUi>>, shown: Query<Entity, With<SubtitleUi>>, mut colors: Query<(&mut TextColor, &mut TextShadow, &CardText)>, children: Query<&Children>, mut last: Local<Option<String>>) {
    let Ok(root) = roots.single() else { return };
    let wanted = cinema.subtitle.as_ref().map(|s| format!("{}|{}", s.speaker, s.text));
    if wanted != *last {
        for e in &shown {
            commands.entity(e).despawn();
        }
        if let Some(s) = &cinema.subtitle {
            let bars = cinema.letterbox.value;
            commands.entity(root).with_children(|parent| {
                parent
                    .spawn((SubtitleUi, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), bottom: Val::Percent(bars + 3.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, ..default() }, GlobalZIndex(9100), Pickable::IGNORE))
                    .with_children(|column| {
                        if !s.speaker.is_empty() {
                            text(column, &s.speaker, 2.4, GOLD, Some(80.0));
                        }
                        text(column, &s.text, 3.6, CREAM, Some(78.0));
                    });
            });
        }
        *last = wanted;
    }
    let alpha = cinema.subtitle.as_ref().map_or(0.0, |s| (s.age / 0.2).min(1.0).min(((s.seconds - s.age) / 0.25).max(0.0)));
    for e in &shown {
        let mut stack = vec![e];
        while let Some(e) = stack.pop() {
            if let Ok((mut color, mut shadow, _)) = colors.get_mut(e) {
                color.0 = color.0.with_alpha(alpha);
                shadow.color = SHADOW.with_alpha(0.9 * alpha);
            }
            if let Ok(kids) = children.get(e) {
                stack.extend(kids.iter());
            }
        }
    }
}
