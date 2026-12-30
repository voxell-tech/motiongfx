//! One [`Clip`] by itself, without a timeline: where its value comes
//! from and where it goes.

use core::time::Duration;

use motiongfx_interp::interpolation::InterpFn;

use crate::clip::{Clip, Phase};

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
/// let from = first.at(&up, s(1), f32::interp);
/// let ahead = |by| first.ahead(&up, s(1), by, f32::interp);
/// let then = Transition::new(&down, from, ahead, |_| 0.0);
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

impl<T: Clone> Transition<T> {
    /// The one of `clip`, which starts with `from` and goes to what
    /// `to` returns for it.
    ///
    /// `ahead` is where the value would be in a while if it went on at
    /// the speed it has when `clip` starts, and `None` if it has none:
    /// [`Self::ahead`] of the clip that it takes over from.
    pub fn new(
        clip: &Clip,
        from: T,
        ahead: impl FnOnce(Duration) -> Option<T>,
        to: impl FnOnce(&T) -> T,
    ) -> Self {
        Self {
            to: to(&from),
            from,
            lead: clip.motion.lead().and_then(ahead),
        }
    }

    /// The value at `time`, from the start of `clip` on.
    pub fn at(
        &self,
        clip: &Clip,
        time: Duration,
        interp: InterpFn<T>,
    ) -> T {
        let phase = clip.phase(time);
        let lead = self.lead_in(phase);
        let weights = clip.motion.weights(phase, lead.is_some());
        // Exact at both ends, whatever the curve's rounding.
        let is_there = |share: f32| (weights.0 - share).abs() < 1e-4;
        if phase.progress == 1.0 && is_there(1.0) {
            self.to.clone()
        } else if phase.progress == 0.0 && is_there(0.0) {
            self.from.clone()
        } else {
            self.mix(weights, lead, interp)
        }
    }

    /// Where the value would be `by` later if it went on at the speed
    /// it has at `time`. `None` if it has none by then, as `clip` is
    /// done, or not yet, as it only starts.
    pub fn ahead(
        &self,
        clip: &Clip,
        time: Duration,
        by: Duration,
        interp: InterpFn<T>,
    ) -> Option<T> {
        if time <= clip.start || clip.end() <= time {
            return None;
        }
        let phase = clip.phase(time);
        let lead = self.lead_in(phase);
        let has_lead = lead.is_some();
        let weights = clip.motion.weights_ahead(phase, has_lead, by);
        Some(self.mix(weights, lead, interp))
    }

    fn lead_in(&self, phase: Phase) -> Option<&T> {
        self.lead.as_ref().filter(|_| phase.is_first)
    }

    /// What has these shares of the last value and of `lead`.
    fn mix(
        &self,
        (to_last, to_lead): (f32, f32),
        lead: Option<&T>,
        interp: InterpFn<T>,
    ) -> T {
        let still = interp(&self.from, &self.to, to_last);
        let Some(lead) = lead else {
            return still;
        };
        // From where it is without that speed, as far as the lead is
        // from the first value: a parallelogram, by its center. Never
        // a long way between two values, as there are two ways round
        // to a rotation.
        let center = interp(lead, &still, 0.5);
        let moved = interp(&self.from, &center, 2.0);
        interp(&still, &moved, to_lead)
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
                let at = clip.start;
                let from = last
                    .as_ref()
                    .map(|(clip, all)| all.at(clip, at, f32::interp));
                let ahead = |by| {
                    let (clip, all) = last.as_ref()?;
                    all.ahead(clip, at, by, f32::interp)
                };
                let from = from.unwrap_or(1.0);
                let new =
                    Transition::new(clip, from, ahead, |_| *goal);
                last = Some((*clip, new));
            }
            let (clip, all) = last.as_ref().unwrap();
            let value = all.at(clip, time, f32::interp);
            let expected = timeline.source_at(&1, time);
            assert_eq!(Some(Number(value)), expected, "at {time:?}");
        }
    }
}
