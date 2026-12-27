//! A timeline that grows as it plays.

use alloc::vec::Vec;
use core::time::Duration;

use crate::clip::ClipId;
use crate::fragment::Fragment;
use crate::playhead::Playhead;
use crate::timeline::Timeline;

/// A [`Timeline`] with a present: for motion that is decided as it
/// happens.
///
/// What has been shown stays as it was. Clips are only added from now
/// on, and only what has not started is taken back. So what was seen
/// can be seen again, by someone who comes later or by the same viewer
/// going back, and it is the same.
pub struct LiveTimeline<W> {
    timeline: Timeline<W>,
    now: Duration,
}

impl<W: 'static> Default for LiveTimeline<W> {
    fn default() -> Self {
        Self::new()
    }
}

impl<W: 'static> LiveTimeline<W> {
    pub fn new() -> Self {
        Self::from_timeline(Timeline::new(), Duration::ZERO)
    }

    /// Goes on from `now` with what is on `timeline`.
    pub fn from_timeline(
        timeline: Timeline<W>,
        now: Duration,
    ) -> Self {
        Self { timeline, now }
    }

    pub fn now(&self) -> Duration {
        self.now
    }

    pub fn advance(&mut self, by: Duration) {
        self.now = self.now.saturating_add(by);
    }

    /// Goes on to `now`, for a clock kept elsewhere. Never back.
    pub fn advance_to(&mut self, now: Duration) {
        self.now = self.now.max(now);
    }

    /// Plays `fragment` from now on. It takes over the fields it
    /// moves, from where they are and at the speed they have.
    pub fn cue(&mut self, fragment: Fragment<W>) -> Vec<ClipId> {
        self.timeline.insert(self.now, fragment)
    }

    /// Plays `fragment` from `at` on, or from now on if that is past.
    pub fn cue_at(
        &mut self,
        at: Duration,
        fragment: Fragment<W>,
    ) -> Vec<ClipId> {
        self.timeline.insert(at.max(self.now), fragment)
    }

    /// Takes back a clip that has not started. Returns whether it did.
    pub fn take_back(&mut self, id: ClipId) -> bool {
        let clip = self.timeline.clip(id);
        clip.is_some_and(|placed| placed.clip.start > self.now)
            && self.timeline.remove(id)
    }

    /// Takes back everything that has not started; what runs goes on
    /// to its end. Returns the ids.
    pub fn interrupt(&mut self) -> Vec<ClipId> {
        self.timeline.remove_after(self.now)
    }

    /// Takes back everything that has not started, and holds what runs
    /// where it is now.
    pub fn freeze(&mut self) -> Vec<ClipId> {
        self.timeline.stop_running(self.now);
        self.interrupt()
    }

    /// Whether anything runs or is still to come.
    pub fn is_moving(&self) -> bool {
        !self.timeline.is_at_rest_from(self.now)
    }

    /// Drops what was done before the last `length`, which is as far
    /// as one can still go back. Returns the ids.
    pub fn forget_all_but(
        &mut self,
        length: Duration,
    ) -> Vec<ClipId> {
        let before = self.now.saturating_sub(length);
        self.timeline.forget_before(before)
    }

    /// Lets go of everything that is at rest, or gone from `world`:
    /// for a world that other things move too, where nobody goes back.
    /// See [`Timeline::release`].
    pub fn release(&mut self, world: &W) -> Vec<ClipId> {
        self.timeline.release(self.now, world)
    }

    /// Writes into `world` what every field is now.
    pub fn apply(&mut self, playhead: &mut Playhead, world: &mut W) {
        playhead.seek(self.now);
        self.timeline.apply(playhead, world);
    }

    /// The timeline so far, to look at an earlier moment of it with
    /// [`Timeline::sample`].
    pub fn timeline(&self) -> &Timeline<W> {
        &self.timeline
    }

    pub fn into_timeline(self) -> Timeline<W> {
        self.timeline
    }
}
