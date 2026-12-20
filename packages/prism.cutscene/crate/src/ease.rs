//! Easing curves for the camera, the fades and the cards. `t` goes from 0 to 1, the result too.

/// How a move starts and ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ease {
    Linear,
    /// Slow start, quick end.
    In,
    /// Quick start, slow end.
    Out,
    InOut,
    /// A longer, softer `InOut` (smootherstep): what a dolly wants.
    #[default]
    Soft,
}

impl Ease {
    pub const ALL: [Ease; 5] = [Ease::Linear, Ease::In, Ease::Out, Ease::InOut, Ease::Soft];

    pub fn from_index(i: i64) -> Ease {
        Ease::ALL.get(i.max(0) as usize).copied().unwrap_or_default()
    }

    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::In => t * t * t,
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::InOut => t * t * (3.0 - 2.0 * t),
            Ease::Soft => t * t * t * (t * (t * 6.0 - 15.0) + 10.0),
        }
    }
}
