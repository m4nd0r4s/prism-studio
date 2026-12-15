//! Tab overflow (UX1b): the tabs of a strip that do not fit go to a `⋯` menu, and the active tab
//! is always visible.
//!
//! A strip (a dock's tab bar, the document tabs) is a row that does not wrap. Its tabs carry a
//! [`StripTab`]; the strip carries a [`TabStrip`] and holds an [`OverflowButton`]. Every frame
//! [`overflow`] measures the strip, remembers each tab's width (a hidden tab has no layout, so the
//! width is kept from when it showed), keeps the pinned tab and the active one, then adds the
//! others in order while they fit. The rest are `Display::None` and are listed by the button.
//! The decision depends on the remembered widths and the strip's width only, so it does not flap.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use bevy_prism::inspector::fonts::Icon;
use bevy_prism::inspector::theme::{PrismTheme, token};
use bevy_prism::inspector::widgets::kit::{MenuChosen, MenuEntry, MenuItem, Tooltip};

use crate::commands::StudioCommand;
use crate::ui;

/// Width reserved for the overflow button, logical px.
pub const MORE_W: f32 = 28.0;
/// What an unmeasured tab is assumed to need, logical px.
const GUESS_W: f32 = 110.0;

/// A strip that folds the tabs that do not fit.
#[derive(Component, Debug)]
pub struct TabStrip {
    /// The overflow button, a child of the strip.
    pub more: Entity,
}

/// A tab of a [`TabStrip`].
#[derive(Component, Clone, Debug)]
pub struct StripTab {
    /// The name in the overflow menu.
    pub title: String,
    /// The icon in the overflow menu.
    pub icon: Option<Icon>,
    /// The shown tab: never folded.
    pub active: bool,
    /// Never folded (the Game tab).
    pub pinned: bool,
    /// What choosing the tab does.
    pub command: StudioCommand,
    /// The width the tab had the last time it showed, physical px (0: never measured).
    width: f32,
}

impl StripTab {
    /// A tab.
    pub fn new(
        title: impl Into<String>,
        icon: Option<Icon>,
        active: bool,
        command: StudioCommand,
    ) -> Self {
        StripTab {
            title: title.into(),
            icon,
            active,
            pinned: false,
            command,
            width: 0.0,
        }
    }

    /// A tab that is never folded.
    pub fn pinned(mut self) -> Self {
        self.pinned = true;
        self
    }
}

/// The `⋯` button of a strip: the tabs that are folded now.
#[derive(Component, Debug)]
pub struct OverflowButton {
    /// The folded tabs, in order.
    pub hidden: Vec<Entity>,
}

/// Spawns the overflow button into `strip` and marks the strip. Call it after the strip's tabs (the
/// button sits right after them); hidden until something folds.
pub fn make_strip(c: &mut Commands, theme: &PrismTheme, strip: Entity) -> Entity {
    let more = ui::action_row(
        c,
        theme,
        strip,
        Node {
            width: Val::Px(MORE_W),
            height: Val::Px(22.0),
            flex_shrink: 0.0,
            align_self: AlignSelf::Center,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border_radius: BorderRadius::all(Val::Px(4.0)),
            display: Display::None,
            ..default()
        },
    );
    c.entity(more).insert((
        OverflowButton { hidden: Vec::new() },
        Tooltip::new("More tabs"),
        ui::tid("studio.tabs.more"),
    ));
    ui::icon(c, theme, more, Icon::More, 14.0, token::TEXT_SECONDARY);
    c.entity(strip).insert(TabStrip { more });
    more
}

/// Registers the system and the observers.
pub fn plugin(app: &mut App) {
    app.add_observer(on_more)
        .add_observer(on_chosen)
        .add_systems(PostUpdate, overflow.after(bevy::ui::UiSystems::Layout));
}

/// Which of `widths` show, given `avail` and the room `more` the overflow button takes: pinned and
/// active tabs always, the rest in order while they fit. `None` when every tab fits.
pub fn plan(widths: &[f32], keep: &[bool], avail: f32, more: f32) -> Option<Vec<bool>> {
    if widths.iter().sum::<f32>() <= avail {
        return None;
    }
    let budget = avail - more;
    let mut show: Vec<bool> = keep.to_vec();
    let mut used: f32 = widths
        .iter()
        .zip(keep)
        .filter(|(_, k)| **k)
        .map(|(w, _)| *w)
        .sum();
    for i in 0..widths.len() {
        if show[i] {
            continue;
        }
        if used + widths[i] <= budget {
            show[i] = true;
            used += widths[i];
        } else {
            break;
        }
    }
    Some(show)
}

fn overflow(
    strips: Query<(&TabStrip, &ComputedNode, &Children)>,
    mut tabs: Query<(&mut StripTab, &ComputedNode, &mut Node), Without<OverflowButton>>,
    mut buttons: Query<(&mut OverflowButton, &mut Node), Without<StripTab>>,
    others: Query<&ComputedNode, (Without<StripTab>, Without<OverflowButton>)>,
) {
    for (strip, computed, kids) in &strips {
        let scale = computed.inverse_scale_factor.max(0.0001);
        let inner = computed.content_box().width();
        if inner <= 0.0 {
            continue;
        }
        let more_w = MORE_W / scale;
        // the tabs, in order, with the width each one needs (kept while it is folded)
        let mut order: Vec<Entity> = Vec::new();
        let mut widths: Vec<f32> = Vec::new();
        let mut keep: Vec<bool> = Vec::new();
        for k in kids.iter() {
            if let Ok((mut tab, c, node)) = tabs.get_mut(k) {
                if node.display != Display::None
                    && c.size.x > 0.0
                    && (tab.width - c.size.x).abs() > 0.5
                {
                    tab.width = c.size.x;
                }
                order.push(k);
                widths.push(if tab.width > 0.0 {
                    tab.width
                } else {
                    GUESS_W / scale
                });
                keep.push(tab.active || tab.pinned);
            }
        }
        let avail = (inner - fixed_controls(&others, kids, strip.more)).max(0.0);
        let show = plan(&widths, &keep, avail, more_w);
        for (i, e) in order.iter().enumerate() {
            let want = show.as_ref().is_none_or(|s| s[i]);
            if let Ok((_, _, mut node)) = tabs.get_mut(*e) {
                let d = if want { Display::Flex } else { Display::None };
                if node.display != d {
                    node.display = d;
                }
            }
        }
        if let Ok((mut b, mut node)) = buttons.get_mut(strip.more) {
            let hidden: Vec<Entity> = show.as_ref().map_or_else(Vec::new, |s| {
                order
                    .iter()
                    .zip(s)
                    .filter(|(_, on)| !**on)
                    .map(|(e, _)| *e)
                    .collect()
            });
            let d = if hidden.is_empty() {
                Display::None
            } else {
                Display::Flex
            };
            if node.display != d {
                node.display = d;
            }
            if b.hidden != hidden {
                b.hidden = hidden;
            }
        }
    }
}

/// The width of the fixed controls of a strip that are not tabs (the bottom dock's chevron), in
/// physical px. A child that only fills (a spacer) has no content and counts for nothing.
fn fixed_controls(
    others: &Query<&ComputedNode, (Without<StripTab>, Without<OverflowButton>)>,
    kids: &Children,
    more: Entity,
) -> f32 {
    kids.iter()
        .filter(|k| *k != more)
        .filter_map(|k| others.get(k).ok())
        .filter(|c| c.content_size.x > 0.0)
        .map(|c| c.size.x)
        .sum()
}

fn on_more(
    ev: On<Activate>,
    buttons: Query<&OverflowButton>,
    tabs: Query<&StripTab>,
    mut commands: Commands,
) {
    let Ok(b) = buttons.get(ev.entity) else {
        return;
    };
    let items: Vec<MenuItem> = b
        .hidden
        .iter()
        .enumerate()
        .filter_map(|(i, e)| tabs.get(*e).ok().map(|t| (i, t)))
        .map(|(i, t)| {
            let mut e = MenuEntry::new(format!("tab:{i}"), t.title.clone());
            e.icon = t.icon;
            e.into()
        })
        .collect();
    let target = ev.entity;
    commands.queue(move |w: &mut World| {
        crate::details_ui::open_below_end(w, target, items, false, 200.0);
    });
}

fn on_chosen(
    ev: On<MenuChosen>,
    buttons: Query<&OverflowButton>,
    tabs: Query<&StripTab>,
    mut out: MessageWriter<StudioCommand>,
) {
    let Ok(b) = buttons.get(ev.entity) else {
        return;
    };
    let Some(i) = ev
        .id
        .strip_prefix("tab:")
        .and_then(|i| i.parse::<usize>().ok())
    else {
        return;
    };
    if let Some(t) = b.hidden.get(i).and_then(|e| tabs.get(*e).ok()) {
        out.write(t.command.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_folds_nothing() {
        assert_eq!(plan(&[50.0, 50.0], &[false, true], 100.0, 28.0), None);
    }

    #[test]
    fn the_active_tab_is_kept_and_the_rest_fill_in_order() {
        // five tabs of 60, room for 3 after the button: A B [E active]
        let w = [60.0; 5];
        let keep = [false, false, false, false, true];
        let s = plan(&w, &keep, 230.0, 28.0).unwrap();
        assert_eq!(s, vec![true, true, false, false, true]);
        // nothing else fits: the active one alone
        let s = plan(&w, &keep, 80.0, 28.0).unwrap();
        assert_eq!(s, vec![false, false, false, false, true]);
    }

    #[test]
    fn pinned_tabs_stay_and_a_wide_tab_does_not_let_a_later_one_jump_ahead() {
        let w = [40.0, 90.0, 30.0];
        let keep = [true, false, false];
        let s = plan(&w, &keep, 100.0, 28.0).unwrap();
        assert_eq!(
            s,
            vec![true, false, false],
            "the third is not shown past the second"
        );
    }
}
