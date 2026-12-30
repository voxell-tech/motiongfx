//! The speed at which a clip takes over from another one.

use std::f32::consts::{PI, TAU};
use std::fmt::Debug;
use std::time::Duration;

use motiongfx::prelude::*;

/// Something that is nothing but a value.
struct World<T>(T);

impl<T: Clone + ThreadSafe> SubjectSource<(), T> for World<T> {
    fn get_source(&self, _: ()) -> Option<&T> {
        Some(&self.0)
    }

    fn apply_source<R>(
        &mut self,
        _: (),
        f: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        Some(f(&mut self.0))
    }
}

fn eased(duration: Duration, ease: EaseFn) -> Motion {
    Motion::Ease { duration, ease }
}

/// An angle, which goes the short way round as rotations do.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Turn(f32);

impl Turn {
    fn to(self, other: Self) -> f32 {
        (other.0 - self.0 + PI).rem_euclid(TAU) - PI
    }
}

impl Interpolation<()> for Turn {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        Self(a.0 + a.to(*b) * t)
    }
}

/// However far it would get at that speed: the short way there can be
/// the other way round.
#[test]
fn a_rotation_goes_on_the_way_it_was_turning() {
    for rate in [1.0, 3.0, 6.0] {
        let turn = |to_| act((), path!(Turn), to(Turn(to_)));
        let quarter = Duration::from_secs_f32(1.5 / rate);
        let mut timeline =
            Timeline::from(turn(1.5).play::<World<Turn>>(quarter));
        let back = eased(s(2), ease::cubic::ease_in_out);
        timeline.insert(quarter / 2, turn(0.0).with_motion(back));
        timeline.capture(&World(Turn(0.0)));

        let mut angle =
            |at| timeline.source_at::<(), Turn>(&(), at).unwrap();
        let speed = angle(quarter / 2).to(angle(quarter / 2 + ms(1)));
        let speed = speed * 1000.0;
        assert!(
            (speed / rate - 1.0).abs() < 0.02,
            "{speed} is not {rate}"
        );
    }
}
