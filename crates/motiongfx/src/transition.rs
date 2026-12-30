//! One [`Clip`] by itself, without a timeline: where its value comes
//! from and where it goes.

use core::time::Duration;

use motiongfx_interp::interpolation::InterpFn;

use crate::clip::Clip;

/// How far to each side of a clip's start the speed is measured that
/// its field has there.
const SPEED_OVER: Duration = Duration::from_millis(2);

/// What the value of a [`Clip`] goes from and to.
///
/// A [`Timeline`](crate::timeline::Timeline) has one for each of its
/// clips and works it out from those before. By itself it is for an
/// app that has its own state, to save it, send it, or go back to it:
/// with this and the clip that has the field now, nothing that came
/// before has to be known.
///
/// ```
/// use motiongfx::prelude::*;
///
/// let ease = Motion::Ease { duration: s(2), ease: ease::linear };
/// let up = Clip::new(ease);
/// let first = Transition { from: 0.0, to: 10.0, lead: None };
/// assert_eq!(first.at(&up, s(1), f32::interp), 5.0);
///
/// // A spring takes over after a second, at the speed it has then.
/// let down = Clip { start: s(1), ..Clip::new(Spring::SMOOTH.into()) };
/// let before = |time| first.at(&up, time, f32::interp);
/// let then =
///     Transition::new(&down, Some(up.start), before, |_| 0.0, f32::interp);
/// assert_eq!(then.at(&down, s(1), f32::interp), 5.0);
/// assert!(then.at(&down, ms(1002), f32::interp) > 5.0, "still going up");
/// assert_eq!(then.at(&down, s(9), f32::interp), 0.0);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Transition<T> {
    pub from: T,
    pub to: T,
    /// Where the speed at its start would have taken the value, a
    /// time after that depends on the motion. `None`: it starts at
    /// rest, or at a speed of its own.
    pub lead: Option<T>,
}

/// When to look at a value to know its speed at the start of a clip.
#[derive(Clone, Copy)]
pub(crate) struct Sides {
    pub before: Duration,
    pub after: Duration,
    /// How far the clip's lead is from `before`, with `after` at 1.
    pub ahead: f32,
}

impl Sides {
    /// `moving_since` is when the clip started that it takes over
    /// from.
    pub fn of(clip: &Clip, moving_since: Duration) -> Option<Self> {
        let lead = clip.motion.lead()?;
        let before =
            clip.start.saturating_sub(SPEED_OVER).max(moving_since);
        let after = clip.start.saturating_add(SPEED_OVER);
        let span = (after - before).as_secs_f64();
        let ahead = (clip.start - before + lead).as_secs_f64();
        Some(Self {
            before,
            after,
            ahead: (ahead / span) as f32,
        })
    }
}

impl<T: Clone> Transition<T> {
    /// The one of `clip`, which goes to what `to` returns for the
    /// value it starts with.
    ///
    /// `value` is what the value would be at any time without it.
    /// `moving_since` is the start of the clip it takes over from, if
    /// that is still running when this one starts.
    pub fn new(
        clip: &Clip,
        moving_since: Option<Duration>,
        value: impl Fn(Duration) -> T,
        to: impl FnOnce(&T) -> T,
        interp: InterpFn<T>,
    ) -> Self {
        let from = value(clip.start);
        let sides =
            moving_since.and_then(|since| Sides::of(clip, since));
        let lead = sides.map(|sides| {
            let (a, b) = (value(sides.before), value(sides.after));
            interp(&a, &b, sides.ahead)
        });
        Self {
            to: to(&from),
            from,
            lead,
        }
    }

    /// The value at `time`, from the start of `clip` on.
    pub fn at(
        &self,
        clip: &Clip,
        time: Duration,
        interp: InterpFn<T>,
    ) -> T {
        let Self { from, to, lead } = self;
        let phase = clip.phase(time);
        let lead = lead.as_ref().filter(|_| phase.is_first);
        let (to_last, to_lead) =
            clip.motion.weights(phase, lead.is_some());
        // Exact at both ends, whatever the curve's rounding.
        let is_there = |share: f32| (to_last - share).abs() < 1e-4;
        if phase.progress == 1.0 && is_there(1.0) {
            to.clone()
        } else if phase.progress == 0.0 && is_there(0.0) {
            from.clone()
        } else if let Some(lead) = lead {
            // Where it is without that speed, and from there as far as
            // the lead is from the first value: a parallelogram, by its
            // center. Never a long way between two values, as there are
            // two ways round to a rotation.
            let still = interp(from, to, to_last);
            let center = interp(lead, &still, 0.5);
            let moved = interp(from, &center, 2.0);
            interp(&still, &moved, to_lead)
        } else {
            interp(from, to, to_last)
        }
    }
}

#[cfg(test)]
mod tests {
    use motiongfx_interp::ease;
    use motiongfx_interp::interpolation::Interpolation;
    use motiongfx_interp::spring::Spring;

    use super::*;
    use crate::act::{act, to};
    use crate::clip::{Motion, Repeat};
    use crate::path;
    use crate::time::{cs, ms, s};
    use crate::timeline::Timeline;
    use crate::world::SubjectSource;

    #[derive(Clone, Debug, PartialEq)]
    struct Number(f32);

    struct World(Number);

    impl SubjectSource<u32, Number> for World {
        fn get_source(&self, _: u32) -> Option<&Number> {
            Some(&self.0)
        }

        fn apply_source<R>(
            &mut self,
            _: u32,
            f: impl FnOnce(&mut Number) -> R,
        ) -> Option<R> {
            Some(f(&mut self.0))
        }
    }

    /// One after another, and only ever knowing the last, they are
    /// what a timeline makes of all of them.
    #[test]
    fn it_is_what_a_timeline_has() {
        let ease = |duration, ease| Motion::Ease { duration, ease };
        let motions = [
            (s(0), ease(s(2), ease::cubic::ease_in_out), 3.0),
            (cs(70), Spring::BOUNCY.into(), -1.0),
            (cs(75), ease(s(1), ease::linear), 8.0),
            (cs(130), ease(cs(40), ease::sine::ease_in), 2.0),
            (cs(170), Spring::SMOOTH.into(), 5.0),
            (s(4), Spring::SNAPPY.into(), 0.0),
        ];
        let mut timeline = Timeline::<World>::new();
        timeline.capture(&World(Number(1.0)));
        for (start, motion, goal) in motions {
            let act = act(1, path!(Number.0), to(goal));
            timeline.insert(start, act.with_motion(motion));
        }
        timeline.capture(&World(Number(1.0)));

        let clips = motions.map(|(start, motion, goal)| {
            let repeat = Repeat::ONCE;
            let stops_at = None;
            (
                Clip {
                    start,
                    motion,
                    repeat,
                    stops_at,
                },
                goal,
            )
        });
        let mut last = None::<(Clip, Transition<f32>)>;
        let mut next = clips.iter().peekable();
        for time in (0..600).map(|nr| ms(nr * 10)) {
            while let Some((clip, goal)) =
                next.next_if(|(clip, _)| clip.start <= time)
            {
                let since = last
                    .as_ref()
                    .map(|(clip, _)| clip)
                    .filter(|last| {
                        last.start < clip.start
                            && clip.start < last.end()
                    })
                    .map(|last| last.start);
                let before = |time| match &last {
                    Some((clip, all)) => {
                        all.at(clip, time, f32::interp)
                    }
                    None => 1.0,
                };
                let new = Transition::new(
                    clip,
                    since,
                    before,
                    |_| *goal,
                    f32::interp,
                );
                last = Some((*clip, new));
            }
            let (clip, all) = last.as_ref().unwrap();
            let value = all.at(clip, time, f32::interp);
            let expected = timeline.source_at(&1, time);
            assert_eq!(Some(Number(value)), expected, "at {time:?}");
        }
    }
}
