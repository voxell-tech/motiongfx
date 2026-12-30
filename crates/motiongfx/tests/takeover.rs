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

/// A clip that starts again from its first value jumps there, and that
/// is no speed.
#[test]
fn a_repeating_clip_is_left_at_the_speed_of_its_round() {
    let round = |motion| {
        act((), path!(f32), to(360.0))
            .with_repeat(Repeat::forever())
            .with_motion::<World<f32>>(motion)
    };
    for at in [ms(2999), s(3), ms(3001)] {
        let mut timeline =
            Timeline::from(round(eased(s(1), ease::linear)));
        let back = act((), path!(f32), to(0.0));
        timeline.insert(at, back.spring(Spring::SMOOTH));
        timeline.capture(&World(0.0));

        let mut value =
            |at| timeline.source_at::<(), f32>(&(), at).unwrap();
        let a_bit = Duration::from_micros(100);
        let speed = (value(at + a_bit) - value(at)) * 10_000.0;
        assert!((speed - 360.0).abs() < 10.0, "{at:?}: {speed}");
    }
}

/// Which cannot be seen from one frame to the next: a counter is at
/// the same number for a while.
#[test]
fn a_whole_number_goes_on_at_its_speed() {
    #[derive(Clone)]
    struct Both {
        whole: i32,
        float: f32,
    }

    let count = eased(s(1), ease::linear);
    let back = eased(s(2), ease::cubic::ease_in_out);
    for at in (400..600).step_by(7).map(ms) {
        let mut timeline = Timeline::<World<Both>>::new();
        for (at, goal, motion) in [(s(0), 100, count), (at, 0, back)]
        {
            let whole = act((), path!(Both.whole), to(goal));
            let float = act((), path!(Both.float), to(goal as f32));
            timeline.insert(at, whole.with_motion(motion));
            timeline.insert(at, float.with_motion(motion));
        }
        timeline.capture(&World(Both {
            whole: 0,
            float: 0.0,
        }));
        for later in (0..2000).step_by(10).map(ms) {
            let both =
                timeline.source_at::<(), Both>(&(), at + later);
            let Both { whole, float } = both.unwrap();
            assert!(
                (whole as f32 - float).abs() < 2.5,
                "{whole} is not {float}, {later:?} after {at:?}"
            );
        }
    }
}

/// Nothing but a very long one, which is no reason to panic.
#[test]
fn a_curve_without_an_end_can_take_over() {
    let up = act((), path!(f32), to(10.0));
    let mut timeline = Timeline::<World<f32>>::from(up.play(s(1)));
    let on = eased(Duration::MAX, ease::cubic::ease_in_out);
    let on = act((), path!(f32), to(0.0)).with_motion(on);
    timeline.insert(ms(500), on);
    timeline.capture(&World(0.0));
    let value = timeline.source_at::<(), f32>(&(), ms(1500));
    // At 10 a second, for a second.
    assert!((value.unwrap() - 15.0).abs() < 0.01, "{value:?}");
}

/// The first of two cues in a frame has moved nothing when the second
/// takes over, so the speed is that of the clip before both.
#[test]
fn of_two_cues_in_one_frame_the_first_changes_nothing() {
    let go = |goal| act((), path!(f32), to(goal));
    let path = |goals: &[f32]| {
        let mut timeline =
            Timeline::<World<f32>>::from(go(10.0).play(s(1)));
        for goal in goals {
            let cue = go(*goal).spring(Spring::SMOOTH);
            timeline.insert(ms(500), cue);
        }
        timeline.capture(&World(0.0));
        let times = (500..1500).step_by(20).map(ms);
        let value =
            |at| timeline.source_at::<(), f32>(&(), at).unwrap();
        times.map(value).collect::<Vec<_>>()
    };
    assert_eq!(path(&[-20.0]), path(&[30.0, 50.0, -20.0]));

    // One that is there at once has moved it, and stopped it.
    let mut timeline =
        Timeline::<World<f32>>::from(go(10.0).play(s(1)));
    timeline.insert(ms(500), go(3.0).play(s(0)));
    timeline.insert(ms(500), go(3.0).spring(Spring::SMOOTH));
    timeline.capture(&World(0.0));
    assert_eq!(
        timeline.source_at::<(), f32>(&(), ms(550)),
        Some(3.0)
    );
}
