//! Motion tokens: every transition in the app takes its timing from here
//! (`DESIGN.md`, "Motion"). What moves lands at once when the system asks for less motion.

use std::time::Duration;

use nsh_core::{
    element::{LayoutCurve, LayoutTransition},
    prelude::*,
};

/// Hover washes, press feedback.
const FAST: Duration = Duration::from_millis(120);
/// Selection moving in the sidebar, tabs, segmented controls.
const MOVE: Duration = Duration::from_millis(200);
/// Pages and panels appearing.
pub(crate) const ENTER: Duration = Duration::from_millis(240);
/// The scale of a pressed control.
pub(crate) const PRESS_SCALE: f32 = 0.97;

/// How far below its place a page starts, in points.
const RISE: f32 = 8.0;
/// How large a panel starts, next to its full size.
const PANEL_SCALE: f32 = 0.98;

/// `duration` as the engine takes it.
pub(crate) const fn millis(duration: Duration) -> f32 {
    duration.as_secs_f32() * 1000.0
}

/// Whether what moves may glide to its place.
pub(crate) fn is_on() -> bool {
    !untracked(reduce_motion)
}

/// How long a control takes to show that it is hovered or pressed: pass it to `.duration(..)`.
pub(crate) fn feedback() -> f32 {
    if reduce_motion() { 0.0 } else { millis(FAST) }
}

/// How a selection's mark moves to another option: pass it to `.follow_transition(..)`.
pub(crate) fn slide() -> Option<LayoutTransition> {
    (!reduce_motion()).then(|| LayoutTransition::new(LayoutCurve::EaseOut, millis(MOVE)))
}

/// The timing of what appears.
fn entrance() -> MotionSpec {
    MotionSpec::new(KeyframeTiming::new(millis(ENTER)).easing(Easing::EaseOut))
}

/// A page appearing: it fades in while it rises into place. Call while building, once per page.
pub(crate) fn page() -> Motion {
    motion()
        .entering(entrance().values(MotionChannel::Opacity, [0.0, 1.0]).values(MotionChannel::TranslateY, [RISE, 0.0]))
}

/// A panel appearing over the page: it fades in while it grows to its size.
pub(crate) fn panel() -> Motion {
    motion().entering(
        entrance().values(MotionChannel::Opacity, [0.0, 1.0]).values(MotionChannel::Scale, [PANEL_SCALE, 1.0]),
    )
}

/// What dims the page behind a panel appearing, up to `opacity`.
pub(crate) fn scrim(opacity: f32) -> Motion {
    motion().entering(entrance().values(MotionChannel::Opacity, [0.0, opacity]))
}
