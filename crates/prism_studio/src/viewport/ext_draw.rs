//! What an extension's viewport tool draws (K2): lines, circles, boxes and handles from the tool's
//! `draw` function, over the viewport. Shapes of the *preview layer* are dimmer, for what the tool
//! is about to do.

use bevy::math::Isometry3d;
use bevy::prelude::*;
use prism_studio_core::ext::{Gizmo, Shape};

use super::{OverlayGizmos, Rt};
use crate::ext_ui::ExtState;

fn colour(g: &Gizmo) -> Color {
    let [r, gr, b, a] = g.color;
    Color::srgba(r, gr, b, if g.preview { a * 0.55 } else { a })
}

pub(super) fn draw(mut over: Gizmos<OverlayGizmos>, rt: Res<Rt>, st: NonSend<ExtState>) {
    if !rt.surface || rt.shown.is_none() || (st.gizmos.is_empty() && st.overlay.is_empty()) {
        return;
    }
    let view = rt.view();
    for g in st.overlay.iter().chain(&st.gizmos) {
        let col = colour(g);
        match &g.shape {
            Shape::Line { a, b } => {
                over.line(Vec3::from(*a), Vec3::from(*b), col);
            }
            Shape::Circle { center, radius } => {
                over.circle(
                    Isometry3d::new(
                        Vec3::from(*center),
                        Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                    ),
                    *radius,
                    col,
                );
            }
            Shape::Box { center, size } => {
                over.cube(
                    Transform::from_translation(Vec3::from(*center)).with_scale(Vec3::from(*size)),
                    col,
                );
            }
            Shape::Handle { at, .. } => {
                let p = Vec3::from(*at);
                let k = view.world_per_px(p) * view.dpi;
                over.circle(Isometry3d::new(p, rt.cam.rotation()), k * 6.0, col);
                over.cross(Isometry3d::from_translation(p), k * 3.0, col);
            }
        }
    }
}
