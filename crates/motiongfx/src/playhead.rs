//! Where in a timeline one is.

use alloc::vec::Vec;
use core::cmp::Ordering;
use core::time::Duration;

use crate::lane::Key;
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

/// What a world was written with last.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    pub at: Moment,
    pub revision: u64,
}

/// Kept from one frame to the next to spare allocations.
#[derive(Default)]
pub(crate) struct Scratch {
    pub is_moved: Vec<bool>,
    /// The lanes to write, by what has each.
    pub writes: Vec<(Option<Key>, usize)>,
}

/// Which end of a section to be at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionEnd {
    Start,
    End,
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
    pub(crate) seen: Option<Seen>,
    pub(crate) scratch: Scratch,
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
        self
    }

    /// Goes forward, as far as the end of the section.
    pub fn advance<W: 'static>(
        &mut self,
        timeline: &Timeline<W>,
        by: Duration,
    ) -> &mut Self {
        let at = self.moment();
        if at.is_before {
            return self;
        }
        let to = at.time.saturating_add(by);
        let stop = timeline.stops().find(|stop| *stop > at.time);
        self.seek(match stop {
            Some(stop) if to >= stop => Moment::before(stop),
            _ => to.min(timeline.duration().max(at.time)).into(),
        })
    }

    /// Goes backward, as far as the start of the section.
    pub fn rewind<W: 'static>(
        &mut self,
        timeline: &Timeline<W>,
        by: Duration,
    ) -> &mut Self {
        let at = self.moment();
        let (start, _) = timeline.section(self.section(timeline));
        self.seek(at.time.saturating_sub(by).max(start))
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
    pub fn enter_section<W: 'static>(
        &mut self,
        timeline: &Timeline<W>,
        section: usize,
        end: SectionEnd,
    ) -> &mut Self {
        let last = timeline.stops().count();
        let section = section.min(last);
        let (from, to) = timeline.section(section);
        self.seek(match end {
            SectionEnd::Start => Moment::after(from),
            SectionEnd::End if section == last => Moment::after(to),
            SectionEnd::End => Moment::before(to),
        })
    }

    /// Whether it rests at the end of its section.
    pub fn is_at_section_end<W: 'static>(
        &self,
        timeline: &Timeline<W>,
    ) -> bool {
        self.moment().is_before || self.is_at_end(timeline)
    }

    /// Whether it rests at the end of the timeline.
    pub fn is_at_end<W: 'static>(
        &self,
        timeline: &Timeline<W>,
    ) -> bool {
        let at = self.moment();
        !at.is_before && at.time >= timeline.duration()
    }

    /// Writes every field the next time, for a world that was made
    /// anew or that something else has written.
    pub fn forget_world(&mut self) {
        self.seen = None;
    }
}
