//! When something moves and how: a [`Clip`] is one motion of one
//! field, from a moment on.

use core::num::NonZeroU32;
use core::time::Duration;

use motiongfx_interp::ease::EaseFn;
use motiongfx_interp::spring::Spring;

use crate::time::nanos;

/// Identifies a clip within its [`Timeline`](crate::timeline::Timeline).
/// It is never used again for another one.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct ClipId(pub(crate) u64);

/// How often the lead of a curve fits into its duration. As often as
/// can be with a share below 1: the nearer the lead, the faster a
/// rotation can turn and still be less than half a turn from it.
const LEADS: u32 = 6;

/// How a clip goes from its first value to its last.
#[derive(Clone, Copy, Debug)]
pub enum Motion {
    /// Along a curve, in a given time.
    ///
    /// A curve that starts at rest, as `ease_in` and `ease_in_out` do,
    /// starts at the speed its field has when it takes over from
    /// another clip. One that starts moving has a speed of its own.
    Ease { duration: Duration, ease: EaseFn },
    /// As a spring, from whatever speed its field has.
    Spring(Spring),
}

impl From<Spring> for Motion {
    fn from(spring: Spring) -> Self {
        Self::Spring(spring)
    }
}

impl Motion {
    pub fn duration(&self) -> Duration {
        match self {
            Self::Ease { duration, .. } => *duration,
            Self::Spring(spring) => spring.duration(),
        }
    }

    /// The time a clip's lead is ahead, when it starts at the speed its
    /// field has; `None` when it has its own speed.
    pub(crate) fn lead(&self) -> Option<Duration> {
        match self {
            Self::Ease { duration, ease } => {
                const H: f32 = 1.0 / 1024.0;
                let speed = (ease(2.0 * H) - ease(H)) / H;
                (!duration.is_zero() && speed.abs() < 0.1)
                    .then_some(*duration / LEADS)
            }
            Self::Spring(spring) => {
                Some(Duration::from_secs_f32(spring.lead_secs()))
            }
        }
    }

    /// What the clip's value is in `phase`, as shares of its last
    /// value and of its lead. The rest is its first value's share.
    pub(crate) fn weights(
        &self,
        phase: Phase,
        has_lead: bool,
    ) -> (f32, f32) {
        let progress = phase.progress;
        match self {
            Self::Ease { ease, .. } => {
                // Leaves at a speed of 1, and has no effect on where
                // the clip ends or how fast it is there.
                let left = 1.0 - progress;
                let lead = if has_lead {
                    LEADS as f32 * progress * left * left
                } else {
                    0.0
                };
                (ease(progress), lead)
            }
            Self::Spring(spring) => {
                let secs = progress * phase.once.as_secs_f32();
                // What is left of it at the end is faded out, so it
                // ends exactly on its last value.
                let squared = progress * progress;
                let fourth = squared * squared;
                let fade = 1.0 - fourth * fourth;
                let (first, lead) = spring.weights(secs);
                let (first, lead) = (first * fade, lead * fade);
                if has_lead {
                    (1.0 - first - lead, lead)
                } else {
                    // With no speed the lead is the first value.
                    (1.0 - first - lead, 0.0)
                }
            }
        }
    }

    /// What [`Self::weights`] would be `by` later if they went on at
    /// the speed they have in `phase`.
    pub(crate) fn weights_ahead(
        &self,
        phase: Phase,
        has_lead: bool,
        by: Duration,
    ) -> (f32, f32) {
        // Measured from a bit before to a bit after, both within the
        // time it plays once: it can start again somewhere else.
        const BIT: f32 = 1.0 / 1024.0;
        let at = |progress| {
            self.weights(Phase { progress, ..phase }, has_lead)
        };
        let first = (phase.progress - BIT).max(0.0);
        let last = (phase.progress + BIT).min(1.0);
        let secs = (last - first) * phase.once.as_secs_f32();
        let times = by.as_secs_f32() / secs;
        let times = if phase.is_backward { -times } else { times };
        let (now, a, b) = (at(phase.progress), at(first), at(last));
        (now.0 + (b.0 - a.0) * times, now.1 + (b.1 - a.1) * times)
    }
}

/// How often a clip plays, one time after another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repeat {
    /// `None` is until another clip takes over.
    pub times: Option<NonZeroU32>,
    /// Whether every second time goes backward.
    pub is_alternating: bool,
}

impl Repeat {
    pub const ONCE: Self = Self {
        times: Some(NonZeroU32::MIN),
        is_alternating: false,
    };

    /// At least once.
    pub const fn times(times: u32) -> Self {
        Self {
            times: Some(match NonZeroU32::new(times) {
                Some(times) => times,
                None => NonZeroU32::MIN,
            }),
            is_alternating: false,
        }
    }

    /// Until another clip takes over.
    pub const fn forever() -> Self {
        Self {
            times: None,
            is_alternating: false,
        }
    }

    pub const fn alternating(mut self) -> Self {
        self.is_alternating = true;
        self
    }
}

impl Default for Repeat {
    fn default() -> Self {
        Self::ONCE
    }
}

/// One motion of one field: when it starts and how it goes.
///
/// It holds its last value from its end on, until the next clip on
/// the field starts. That one takes over, wherever this one is then.
#[derive(Clone, Copy, Debug)]
pub struct Clip {
    pub start: Duration,
    pub motion: Motion,
    pub repeat: Repeat,
    /// Holds the value it has at this moment, from then on.
    pub stops_at: Option<Duration>,
}

/// How far through a clip is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Phase {
    /// From 0 at its first value to 1 at its last.
    pub progress: f32,
    /// Whether it plays for the first time.
    pub is_first: bool,
    /// Whether it goes from its last value to its first.
    pub is_backward: bool,
    /// How long it plays each time.
    pub once: Duration,
}

/// How often `once` fits into `elapsed`, and the rest as a share of
/// it.
fn rounds(elapsed: Duration, once: Duration) -> (u128, f32) {
    if let Some((elapsed, once)) = nanos(elapsed).zip(nanos(once)) {
        let round = elapsed / once;
        let rest = elapsed - round * once;
        return (round.into(), (rest as f64 / once as f64) as f32);
    }
    let (elapsed, once) = (elapsed.as_nanos(), once.as_nanos());
    let round = elapsed / once;
    let rest = elapsed - round * once;
    (round, (rest as f64 / once as f64) as f32)
}

impl Clip {
    pub const fn new(motion: Motion) -> Self {
        Self {
            start: Duration::ZERO,
            motion,
            repeat: Repeat::ONCE,
            stops_at: None,
        }
    }

    /// When it comes to rest by itself: [`Duration::MAX`] if it never
    /// does. Saturating, so an absurd duration is a long timeline and
    /// no panic during playback.
    pub fn end(&self) -> Duration {
        let once = self.motion.duration();
        let end = match self.repeat.times {
            Some(times) => self
                .start
                .saturating_add(once.saturating_mul(times.get())),
            None if once.is_zero() => self.start,
            None => Duration::MAX,
        };
        match self.stops_at {
            Some(at) => end.min(at.max(self.start)),
            None => end,
        }
    }

    /// Like [`Self::end`], with a clip that repeats until something
    /// takes over counted once.
    pub(crate) fn end_of_one_round(&self) -> Duration {
        let end = self.end();
        match self.repeat.times {
            Some(_) => end,
            None => {
                let once = self.motion.duration();
                end.min(self.start.saturating_add(once))
            }
        }
    }

    pub(crate) fn phase(&self, at: Duration) -> Phase {
        let at = at.min(self.stops_at.unwrap_or(Duration::MAX));
        let once = self.motion.duration();
        let elapsed = at.saturating_sub(self.start);
        let last = self
            .repeat
            .times
            .map(|times| u128::from(times.get()) - 1);
        let (round, rest) = if once.is_zero() {
            // Done as soon as it starts.
            (last.unwrap_or(0), 1.0)
        } else {
            match (rounds(elapsed, once), last) {
                ((round, _), Some(last)) if round > last => {
                    (last, 1.0)
                }
                (playing, _) => playing,
            }
        };
        let is_backward =
            self.repeat.is_alternating && round % 2 == 1;
        Phase {
            progress: if is_backward { 1.0 - rest } else { rest },
            is_first: round == 0,
            is_backward,
            once,
        }
    }
}

#[cfg(test)]
mod tests {
    use motiongfx_interp::ease;

    use super::*;
    use crate::time::{cs, s};

    fn clip(start: Duration, duration: Duration) -> Clip {
        let ease = ease::linear;
        Clip {
            start,
            ..Clip::new(Motion::Ease { duration, ease })
        }
    }

    fn progress(clip: &Clip, at: Duration) -> f32 {
        clip.phase(at).progress
    }

    #[test]
    fn progress_spans_the_clip_and_no_more() {
        let clip = clip(cs(100), cs(200));
        assert_eq!(progress(&clip, cs(100)), 0.0);
        assert_eq!(progress(&clip, cs(200)), 0.5);
        assert_eq!(progress(&clip, cs(300)), 1.0);
        assert_eq!(progress(&clip, Duration::ZERO), 0.0);
        assert_eq!(progress(&clip, s(60)), 1.0);
    }

    #[test]
    fn a_clip_without_a_duration_is_done_at_once() {
        let clip = clip(cs(100), Duration::ZERO);
        assert_eq!(progress(&clip, cs(100)), 1.0);
        assert_eq!(clip.end(), cs(100));
    }

    #[test]
    fn an_absurd_duration_saturates() {
        assert_eq!(
            clip(Duration::MAX, Duration::MAX).end(),
            Duration::MAX
        );
    }

    #[test]
    fn repeating_starts_again_or_goes_back() {
        let mut clip = clip(s(1), s(2));
        clip.repeat = Repeat::times(3);
        assert_eq!(clip.end(), s(7));
        assert_eq!(progress(&clip, s(4)), 0.5);
        assert_eq!(progress(&clip, s(9)), 1.0);

        clip.repeat = Repeat::times(2).alternating();
        assert_eq!(progress(&clip, cs(350)), 0.75);
        assert_eq!(progress(&clip, s(9)), 0.0, "back at its start");

        clip.repeat = Repeat::forever();
        assert_eq!(clip.end(), Duration::MAX);
        assert_eq!(progress(&clip, s(1_000_002)), 0.5);
    }

    #[test]
    fn a_stopped_clip_holds_what_it_had() {
        let mut clip = clip(s(1), s(2));
        clip.stops_at = Some(s(2));
        assert_eq!(clip.end(), s(2));
        assert_eq!(progress(&clip, s(5)), 0.5);
    }
}
