//! Clips arranged in relation to each other, before they are put on a
//! [`Timeline`](crate::timeline::Timeline).

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use crate::act::Unplaced;
use crate::clip::Clip;

/// Clips with times of their own, from 0 on, and how long all of it
/// lasts.
pub struct Fragment<W> {
    pub(crate) clips: Vec<(Clip, Box<dyn Unplaced<W>>)>,
    duration: Duration,
}

impl<W> Fragment<W> {
    /// Without any clip.
    pub const fn new() -> Self {
        Self::silent(Duration::ZERO)
    }

    /// Without any clip, lasting `duration`: a pause, or the place of
    /// something still to be made.
    pub const fn silent(duration: Duration) -> Self {
        Self {
            clips: Vec::new(),
            duration,
        }
    }

    pub(crate) fn single(
        clip: Clip,
        body: Box<dyn Unplaced<W>>,
    ) -> Self {
        // One that goes on until something takes over counts once: what
        // comes after it is what takes over.
        let duration = match clip.repeat.times {
            Some(_) => clip.end(),
            None => clip.motion.duration(),
        };
        Self {
            clips: vec![(clip, body)],
            duration,
        }
    }

    /// The time the next fragment of a chain waits. Clips can go on
    /// for longer ([`any`]).
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// The clips, in the order they were added.
    pub fn clips(&self) -> impl ExactSizeIterator<Item = &Clip> {
        self.clips.iter().map(|(clip, _)| clip)
    }

    /// Adds the clips of `other`, with their times counted from `at`.
    fn append(&mut self, at: Duration, mut other: Self) {
        for (clip, _) in &mut other.clips {
            clip.start = clip.start.saturating_add(at);
            clip.stops_at =
                clip.stops_at.map(|time| time.saturating_add(at));
        }
        if self.clips.is_empty() {
            self.clips = other.clips;
        } else {
            self.clips.append(&mut other.clips);
        }
    }

    /// The fragments, each from where `start` puts it, given its
    /// place in the row and the durations so far.
    fn combine(
        fragments: impl IntoIterator<Item = Self>,
        mut start: impl FnMut(u32, Duration) -> Duration,
        mut last: impl FnMut(Option<Duration>, Duration) -> Duration,
    ) -> Self {
        let mut all = Self::new();
        let mut duration = None;
        for (nr, fragment) in (0..).zip(fragments) {
            let at = start(nr, duration.unwrap_or_default());
            let end = at.saturating_add(fragment.duration);
            duration = Some(last(duration, end));
            all.append(at, fragment);
        }
        all.duration = duration.unwrap_or_default();
        all
    }
}

impl<W> Default for Fragment<W> {
    fn default() -> Self {
        Self::new()
    }
}

/// One after another.
#[must_use]
pub fn chain<W>(
    fragments: impl IntoIterator<Item = Fragment<W>>,
) -> Fragment<W> {
    Fragment::combine(fragments, |_, end| end, |_, end| end)
}

/// Together, until all of them are done.
#[must_use]
pub fn all<W>(
    fragments: impl IntoIterator<Item = Fragment<W>>,
) -> Fragment<W> {
    Fragment::combine(
        fragments,
        |_, _| Duration::ZERO,
        |last, end| last.unwrap_or_default().max(end),
    )
}

/// Together, until one of them is done. The others go on, and what
/// comes next does not wait for them.
#[must_use]
pub fn any<W>(
    fragments: impl IntoIterator<Item = Fragment<W>>,
) -> Fragment<W> {
    Fragment::combine(
        fragments,
        |_, _| Duration::ZERO,
        |last, end| last.unwrap_or(Duration::MAX).min(end),
    )
}

/// Each `delay` after the one before it started.
#[must_use]
pub fn flow<W>(
    delay: Duration,
    fragments: impl IntoIterator<Item = Fragment<W>>,
) -> Fragment<W> {
    Fragment::combine(
        fragments,
        |nr, _| delay.saturating_mul(nr),
        |last, end| last.unwrap_or_default().max(end),
    )
}

/// `fragment`, after `delay`.
#[must_use]
pub fn delay<W>(
    delay: Duration,
    fragment: Fragment<W>,
) -> Fragment<W> {
    chain([Fragment::silent(delay), fragment])
}

/// The same, written after the fragments.
pub trait FragmentOrdering<W> {
    /// See [`chain`].
    fn ord_chain(self) -> Fragment<W>;
    /// See [`all`].
    fn ord_all(self) -> Fragment<W>;
    /// See [`any`].
    fn ord_any(self) -> Fragment<W>;
    /// See [`flow`].
    fn ord_flow(self, delay: Duration) -> Fragment<W>;
}

impl<W, T> FragmentOrdering<W> for T
where
    T: IntoIterator<Item = Fragment<W>>,
{
    fn ord_chain(self) -> Fragment<W> {
        chain(self)
    }

    fn ord_all(self) -> Fragment<W> {
        all(self)
    }

    fn ord_any(self) -> Fragment<W> {
        any(self)
    }

    fn ord_flow(self, delay: Duration) -> Fragment<W> {
        flow(delay, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::s;

    fn f(secs: u64) -> Fragment<()> {
        Fragment::silent(s(secs))
    }

    #[test]
    fn durations_add_up() {
        assert_eq!([f(1), f(2)].ord_chain().duration(), s(3));
        assert_eq!([f(1), f(4), f(2)].ord_all().duration(), s(4));
        assert_eq!([f(3), f(1), f(2)].ord_any().duration(), s(1));
        assert_eq!([f(5), f(1)].ord_flow(s(1)).duration(), s(5));
        assert_eq!([f(1), f(1)].ord_flow(s(3)).duration(), s(4));
        assert_eq!(delay(s(2), f(1)).duration(), s(3));
        assert_eq!(
            Vec::<Fragment<()>>::new().ord_any().duration(),
            s(0)
        );
    }
}
