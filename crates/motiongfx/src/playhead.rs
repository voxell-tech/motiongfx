//! Where in a timeline one is.

use alloc::vec::Vec;
use core::cmp::Ordering;
use core::time::Duration;

use crate::blocks::{Blocks, Merge};
use crate::lane::Write;
use crate::subject::SubjectId;
use crate::time::nanos;
use crate::timeline::Timeline;

/// A point in time, on one side of what happens at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub time: Duration,
    /// Before the clips that start at `time` have started: where a
    /// section ends, and not where the next begins.
    pub is_before: bool,
}

impl Moment {
    pub const fn after(time: Duration) -> Self {
        Self {
            time,
            is_before: false,
        }
    }

    pub const fn before(time: Duration) -> Self {
        Self {
            time,
            is_before: true,
        }
    }

    /// Whether what starts at `start` has by then.
    pub(crate) fn has_started(self, start: Duration) -> bool {
        start < self.time || (start == self.time && !self.is_before)
    }
}

impl Ord for Moment {
    fn cmp(&self, other: &Self) -> Ordering {
        let key = |at: &Self| (at.time, !at.is_before);
        key(self).cmp(&key(other))
    }
}

impl PartialOrd for Moment {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl From<Duration> for Moment {
    fn from(time: Duration) -> Self {
        Self::after(time)
    }
}

/// From when until when something does not move. The moments are
/// counted in half nanoseconds, which is quicker to compare: the first
/// half of each is before what happens at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Still {
    from: u64,
    until: u64,
}

impl Still {
    pub const NEVER: Self = Self {
        from: u64::MAX,
        until: 0,
    };

    /// `None` for what is centuries away.
    pub fn count(at: Moment) -> Option<u64> {
        let half = u64::from(!at.is_before);
        nanos(at.time)?.checked_mul(2)?.checked_add(half)
    }

    /// Without the moment `until`, which can be never.
    pub fn new(from: Moment, until: Option<Moment>) -> Self {
        Self {
            from: Self::count(from).unwrap_or(u64::MAX),
            until: until.and_then(Self::count).unwrap_or(u64::MAX),
        }
    }

    /// `at` is a [`Self::count`].
    pub fn contains(self, at: u64) -> bool {
        self.from <= at && at < self.until
    }
}

impl Merge for Still {
    /// Always.
    const NOTHING: Self = Self {
        from: 0,
        until: u64::MAX,
    };

    /// When both are still.
    fn merge(self, other: Self) -> Self {
        Self {
            from: self.from.max(other.from),
            until: self.until.min(other.until),
        }
    }

    fn has_effect(self, all: Self) -> bool {
        self.from == all.from || self.until == all.until
    }
}

/// What a world was written with last.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    pub at: Moment,
    /// The [`Timeline`]'s own number.
    pub timeline: usize,
    pub revision: u64,
}

/// What is known of the subjects of a store from the frames before, so
/// that the next one only looks at what moves in it.
#[derive(Default)]
pub(crate) struct Shown {
    /// When each is still, around what was seen last.
    pub still: Blocks<Still>,
    /// Those to write anew, as the world did not have them when they
    /// were to be written.
    pub missed: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Memory {
    /// Of each store.
    pub shown: Vec<Shown>,
    /// Kept to spare allocations.
    pub writes: Vec<Write>,
}

/// Which end of a section to be at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionEnd {
    Start,
    End,
}

/// How a playhead has come to where it is.
#[derive(Clone, Copy, Debug, Default)]
enum Arrival {
    /// It starts from there: it is new, or has entered a section.
    #[default]
    Start,
    /// It was put there.
    Sought,
    /// It has played there.
    Played {
        /// The [`Timeline`]'s own number.
        timeline: usize,
        /// The end of the section it rests at.
        rests: Option<SectionEnd>,
        /// Whether it did not rest there before.
        has_come: bool,
    },
}

/// Where one viewer is in a [`Timeline`], and what that viewer's world
/// was written with last.
///
/// Many of them can be in one timeline, each with a world of its own.
/// A timeline with stops is made of sections: a playhead rests at the
/// end of each until it enters another, like a talk from slide to
/// slide.
#[derive(Default)]
pub struct Playhead {
    at: Option<Moment>,
    arrival: Arrival,
    pub(crate) seen: Option<Seen>,
    pub(crate) memory: Memory,
}

impl Playhead {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn moment(&self) -> Moment {
        self.at.unwrap_or(Moment::after(Duration::ZERO))
    }

    pub fn time(&self) -> Duration {
        self.moment().time
    }

    /// Goes to any moment, past stops and past the end.
    pub fn seek(&mut self, to: impl Into<Moment>) -> &mut Self {
        self.at = Some(to.into());
        self.arrival = Arrival::Sought;
        self
    }

    /// Goes forward, as far as the end of the section. The last one
    /// has none while something in it repeats until something takes
    /// over.
    pub fn advance<W: 'static>(
        &mut self,
        timeline: &Timeline<W>,
        by: Duration,
    ) -> &mut Self {
        let at = self.moment();
        if self.is_at_stop(timeline) {
            return self.play_to(timeline, at, SectionEnd::End);
        }
        let to = at.time.saturating_add(by);
        let stop = timeline.stops().find(|stop| *stop > at.time);
        let end = timeline.duration();
        let to = match stop {
            Some(stop) if to >= stop => Moment::before(stop),
            _ if to > end && timeline.is_at_rest_from(end) => {
                end.max(at.time).into()
            }
            _ => to.into(),
        };
        self.play_to(timeline, to, SectionEnd::End)
    }

    /// Whether it rests before a stop that is still there.
    fn is_at_stop<W: 'static>(&self, timeline: &Timeline<W>) -> bool {
        let at = self.moment();
        at.is_before && timeline.stops().any(|stop| stop == at.time)
    }

    /// Goes backward, as far as the start of the section.
    pub fn rewind<W: 'static>(
        &mut self,
        timeline: &Timeline<W>,
        by: Duration,
    ) -> &mut Self {
        if by.is_zero() {
            if let Arrival::Played { has_come, .. } =
                &mut self.arrival
            {
                *has_come = false;
            }
            return self;
        }
        let at = self.moment();
        let (start, _) = timeline.section(self.section(timeline));
        let to = at.time.saturating_sub(by).max(start);
        self.play_to(timeline, to.into(), SectionEnd::Start)
    }

    /// Goes to `to` on the way to one end of the section.
    fn play_to<W: 'static>(
        &mut self,
        timeline: &Timeline<W>,
        to: Moment,
        end: SectionEnd,
    ) -> &mut Self {
        let has_rested = match self.arrival {
            Arrival::Start => false,
            Arrival::Sought => self.rests_at(timeline, end),
            Arrival::Played {
                timeline: nr,
                rests,
                ..
            } => nr == timeline.nr && rests == Some(end),
        };
        let has_moved = self.moment() != to;
        self.at = Some(to);
        let is_resting = self.rests_at(timeline, end);
        self.arrival = Arrival::Played {
            timeline: timeline.nr,
            rests: is_resting.then_some(end),
            has_come: is_resting && (has_moved || !has_rested),
        };
        self
    }

    fn rests_at<W: 'static>(
        &self,
        timeline: &Timeline<W>,
        end: SectionEnd,
    ) -> bool {
        match end {
            SectionEnd::Start => {
                let section = self.section(timeline);
                let (start, _) = timeline.section(section);
                self.moment() == start.into()
            }
            SectionEnd::End => self.is_at_section_end(timeline),
        }
    }

    /// Whether the last [`Self::advance`] has come to rest at the end
    /// of a section, or the last [`Self::rewind`] at its start: it got
    /// there, there was nothing to play, or the timeline has become
    /// shorter than where it is.
    ///
    /// Not if it rested there before, or was put there with
    /// [`Self::seek`].
    pub fn has_come_to_rest(&self) -> bool {
        matches!(self.arrival, Arrival::Played { has_come: true, .. })
    }

    /// The number of the section it is in, from 0.
    pub fn section<W: 'static>(
        &self,
        timeline: &Timeline<W>,
    ) -> usize {
        let at = self.moment();
        timeline
            .stops()
            .filter(|stop| Moment::after(*stop) <= at)
            .count()
    }

    /// Goes to one end of a section; the last one if there are fewer.
    ///
    /// From the start of one where there is nothing to play, it comes
    /// to rest as it plays on ([`Self::has_come_to_rest`]).
    pub fn enter_section<W: 'static>(
        &mut self,
        timeline: &Timeline<W>,
        section: usize,
        end: SectionEnd,
    ) -> &mut Self {
        let last = timeline.stops().count();
        let section = section.min(last);
        let (from, to) = timeline.section(section);
        match end {
            SectionEnd::Start => {
                self.seek(from);
                self.arrival = Arrival::Start;
                self
            }
            SectionEnd::End if section == last => self.seek(to),
            SectionEnd::End => self.seek(Moment::before(to)),
        }
    }

    /// Whether it rests at the end of its section.
    pub fn is_at_section_end<W: 'static>(
        &self,
        timeline: &Timeline<W>,
    ) -> bool {
        self.is_at_stop(timeline) || self.is_at_end(timeline)
    }

    /// Whether it rests at the end of the timeline, with nothing that
    /// goes on after it.
    pub fn is_at_end<W: 'static>(
        &self,
        timeline: &Timeline<W>,
    ) -> bool {
        let at = self.moment();
        !at.is_before
            && at.time >= timeline.duration()
            && timeline.is_at_rest_from(at.time)
    }

    /// Writes every field the next time, for a world that was made
    /// anew or that something else has written.
    pub fn forget_world(&mut self) {
        self.seen = None;
    }

    /// Writes every field of one subject the next time, for one that
    /// was made anew. While it is at rest that goes unnoticed.
    pub fn forget_subject<W: 'static, I: SubjectId>(
        &mut self,
        timeline: &Timeline<W>,
        id: &I,
    ) {
        // Of another timeline everything is written anyway.
        if self.seen.is_none_or(|seen| seen.timeline != timeline.nr) {
            return;
        }
        let places = timeline.places(id);
        for (shown, nr) in self.memory.shown.iter_mut().zip(places) {
            if let Some(nr) =
                nr.filter(|nr| !shown.missed.contains(nr))
            {
                shown.missed.push(nr);
            }
        }
    }
}
