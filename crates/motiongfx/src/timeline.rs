//! What every field is at every moment, open to changes at any time.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::any::{Any, TypeId};
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;

use field_path::field::UntypedField;
use hashbrown::HashMap;

use crate::ThreadSafe;
use crate::clip::{Clip, ClipId, Motion};
use crate::fragment::Fragment;
use crate::playhead::{Memory, Moment, Playhead, Seen, Shown};
use crate::store::{Info, Location, SourceStore, Store};
use crate::subject::SubjectId;
use crate::world::SubjectSource;

/// A named moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    pub at: Duration,
    pub name: Option<String>,
    /// Whether a [`Playhead`] rests here: it ends a section.
    pub is_stop: bool,
}

/// A clip on a [`Timeline`].
#[derive(Clone, Copy, Debug)]
pub struct PlacedClip {
    pub id: ClipId,
    pub clip: Clip,
    /// Of two clips that start together, the one with the higher
    /// order takes over from the other.
    pub order: u64,
    pub field: UntypedField,
    /// When a later clip takes its whole field over, if that is
    /// before this one is done. For a clip on `position.x` that can
    /// be one on `position` as well. Of a clip on `position`, one on
    /// `position.x` takes over only that part, which is not told
    /// here: the rest of it goes on.
    pub taken_over_at: Option<Duration>,
}

impl From<Info> for PlacedClip {
    fn from(info: Info) -> Self {
        Self {
            id: info.id,
            clip: info.clip,
            order: info.order,
            field: info.field,
            taken_over_at: info.taken_over_at,
        }
    }
}

/// What every animated field of a world is, at every moment.
///
/// - **It is a function of time.** What it writes at a moment depends
///   on its clips and on that moment, and on nothing that was shown
///   before. Every viewer sees the same, wherever they came from.
/// - **It is always open.** Clips are added, moved and removed while
///   it plays, and only what a change has an effect on is worked out
///   again.
/// - **A clip has its field until the next one starts.** That one
///   takes over from where the field is, at the speed it has
///   ([`Motion`]). A field and its parts are one in this: a clip on
///   `position` takes `position.x` over, and the other way around.
///
/// The value of a field before anything moved it is the timeline's
/// own copy ([`Self::capture`]): a clip can be added to a world that
/// the timeline is moving already.
pub struct Timeline<W> {
    stores: Vec<(TypeId, Box<dyn Store<W>>)>,
    locations: HashMap<ClipId, Location>,
    /// By time.
    markers: Vec<Marker>,
    next_id: u64,
    /// Another one for every timeline.
    pub(crate) nr: usize,
    revision: u64,
    is_dirty: bool,
    /// Whether the world had no source yet for one of its subjects.
    is_missing_sources: bool,
    /// The end of the last pause that was added after clips.
    reserved: Duration,
    /// [`Self::duration`], while nothing has changed.
    end: Option<Duration>,
}

impl<W: 'static> Default for Timeline<W> {
    fn default() -> Self {
        Self::new()
    }
}

impl<W: 'static> From<Fragment<W>> for Timeline<W> {
    fn from(fragment: Fragment<W>) -> Self {
        let mut timeline = Self::new();
        timeline.insert(Duration::ZERO, fragment);
        timeline
    }
}

/// Changes.
impl<W: 'static> Timeline<W> {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        Self {
            stores: Vec::new(),
            locations: HashMap::default(),
            markers: Vec::new(),
            next_id: 0,
            nr: COUNT.fetch_add(1, Ordering::Relaxed),
            revision: 0,
            is_dirty: false,
            is_missing_sources: false,
            reserved: Duration::ZERO,
            end: None,
        }
    }

    /// One fragment after another, with a stop between each two.
    pub fn from_sections(
        sections: impl IntoIterator<Item = Fragment<W>>,
    ) -> Self {
        let mut timeline = Self::new();
        for (nr, section) in sections.into_iter().enumerate() {
            let at = timeline.duration();
            if nr > 0 {
                timeline.add_marker(Marker {
                    at,
                    name: None,
                    is_stop: true,
                });
            }
            timeline.insert(at, section);
        }
        timeline
    }

    /// Adds the clips of `fragment`, with their times counted from
    /// `at`. Returns their ids, in the fragment's order.
    pub fn insert(
        &mut self,
        at: Duration,
        fragment: Fragment<W>,
    ) -> Vec<ClipId> {
        let duration = at.saturating_add(fragment.duration());
        let mut end = Duration::ZERO;
        self.changed();
        self.locations.reserve(fragment.clips.len());
        let clips = fragment.clips.into_iter();
        let ids = clips.map(|(mut clip, body)| {
            clip.start = clip.start.saturating_add(at);
            clip.stops_at =
                clip.stops_at.map(|time| time.saturating_add(at));
            end = end.max(clip.end_of_one_round());
            let id = ClipId(self.next_id);
            self.next_id += 1;
            let location = body.place(self, id, id.0, clip);
            self.locations.insert(id, location);
            id
        });
        let ids = ids.collect();
        if duration > end {
            self.reserved = self.reserved.max(duration);
        }
        ids
    }

    /// Whether there was one. Its field is then what it was before
    /// that clip, or what an earlier one makes of it. A pause that was
    /// added after it stays ([`Self::set_least_duration`]).
    pub fn remove(&mut self, id: ClipId) -> bool {
        let Some(location) = self.locations.remove(&id) else {
            return false;
        };
        self.changed();
        self.stores[location.store as usize].1.remove(location, id);
        true
    }

    fn edit(
        &mut self,
        id: ClipId,
        mut edit: impl FnMut(&mut Clip),
    ) -> bool {
        let Some(&location) = self.locations.get(&id) else {
            return false;
        };
        self.changed();
        let store = &mut self.stores[location.store as usize].1;
        store.edit(location, id, &mut edit);
        true
    }

    /// Lets a clip start at another time.
    pub fn move_to(&mut self, id: ClipId, start: Duration) -> bool {
        self.edit(id, |clip| clip.start = start)
    }

    pub fn set_motion(&mut self, id: ClipId, motion: Motion) -> bool {
        self.edit(id, |clip| clip.motion = motion)
    }

    /// Lets it hold the value it has at `at`, from then on.
    pub fn stop(&mut self, id: ClipId, at: Duration) -> bool {
        self.edit(id, |clip| clip.stops_at = Some(at))
    }

    /// Which of two clips that start together takes over from the
    /// other: the one with the higher order. By itself it is the one
    /// that was added later.
    pub fn set_order(&mut self, id: ClipId, to: u64) -> bool {
        let Some(&location) = self.locations.get(&id) else {
            return false;
        };
        self.changed();
        let store = &mut self.stores[location.store as usize].1;
        store.set_order(location, id, to);
        true
    }

    /// Removes every clip that starts after `at`: what was planned
    /// and has not happened. What runs then goes on to its end.
    /// Returns the ids.
    pub fn remove_after(&mut self, at: Duration) -> Vec<ClipId> {
        let mut removed = Vec::new();
        for (_, store) in &mut self.stores {
            store.remove_after(at, &mut removed);
        }
        self.reserved = self.reserved.min(at);
        self.markers.retain(|marker| marker.at <= at);
        self.is_dirty |= !removed.is_empty();
        self.drop_locations(&removed);
        removed
    }

    /// Lets everything that runs at `at` hold the value it has then.
    pub fn stop_running(&mut self, at: Duration) {
        self.changed();
        for (_, store) in &mut self.stores {
            store.stop_running(at);
        }
    }

    /// Drops the clips that have no part in any moment from `at` on,
    /// so a timeline that goes on for hours stays as small as what
    /// moves in it. What they made of their fields stays, and what
    /// took over from them keeps the value and the speed that it
    /// started with. Returns their ids; the moments before `at` are
    /// lost.
    pub fn forget_before(&mut self, at: Duration) -> Vec<ClipId> {
        self.bake();
        self.reserved = self.reserved.max(at.min(self.duration()));
        let mut forgotten = Vec::new();
        for (_, store) in &mut self.stores {
            store.forget_before(at, &mut forgotten);
        }
        self.drop_locations(&forgotten);
        forgotten
    }

    /// Like [`Self::forget_before`], for a world that other things
    /// move too: also lets go of every subject that is at rest from
    /// `at` on, or gone from `world`. One that something moves later
    /// goes from what `world` made of it.
    ///
    /// A world that is made anew then lacks what they had become.
    pub fn release(
        &mut self,
        at: Duration,
        world: &W,
    ) -> Vec<ClipId> {
        self.capture(world);
        self.bake();
        self.reserved = self.reserved.max(at.min(self.duration()));
        let mut released = Vec::new();
        for (_, store) in &mut self.stores {
            self.is_missing_sources |=
                store.release(at, world, &mut released);
        }
        self.drop_locations(&released);
        released
    }

    /// Drops a subject with all its clips, once its world has.
    pub fn remove_subject<I, S>(&mut self, id: &I) -> Vec<ClipId>
    where
        W: SubjectSource<I, S>,
        I: SubjectId,
        S: Clone + ThreadSafe,
    {
        let removed = self.store::<I, S>().1.remove_subject(id);
        self.drop_locations(&removed);
        removed
    }

    /// No change by itself: what the others make of their fields is
    /// what it was.
    fn drop_locations(&mut self, ids: &[ClipId]) {
        for id in ids {
            self.locations.remove(id);
        }
        self.end = None;
    }

    fn changed(&mut self) {
        self.is_dirty = true;
        self.end = None;
    }

    /// Lets it last until `until`, with a pause after what is done
    /// before that. Instead of the pauses that were added with clips.
    pub fn set_least_duration(&mut self, until: Duration) {
        self.end = None;
        self.reserved = until;
    }

    pub fn add_marker(&mut self, marker: Marker) {
        self.end = None;
        let at = self
            .markers
            .partition_point(|other| other.at <= marker.at);
        self.markers.insert(at, marker);
    }

    pub fn clear_markers(&mut self) {
        self.end = None;
        self.markers.clear();
    }

    /// The store of a kind of subject, which is made if there is none.
    pub(crate) fn store<I, S>(
        &mut self,
    ) -> (usize, &mut SourceStore<I, S>)
    where
        W: SubjectSource<I, S>,
        I: SubjectId,
        S: Clone + ThreadSafe,
    {
        let kind = TypeId::of::<SourceStore<I, S>>();
        let nr = self.stores.iter().position(|(id, _)| *id == kind);
        let nr = nr.unwrap_or_else(|| {
            let store = Box::new(SourceStore::<I, S>::default());
            self.stores.push((kind, store));
            self.stores.len() - 1
        });
        let store: &mut dyn Any = &mut *self.stores[nr].1;
        let store = store.downcast_mut();
        (nr, store.expect("the store of its types"))
    }
}

/// Playing.
impl<W: 'static> Timeline<W> {
    /// Writes into `world` what every field is where `playhead` is.
    /// Fields that nothing has moved since the last time are left
    /// alone, so they are free for something else once their clips are
    /// done. A subject that `world` does not have is written once it
    /// does.
    pub fn apply(&mut self, playhead: &mut Playhead, world: &mut W) {
        self.capture(world);
        self.bake();
        self.sample(playhead, world);
    }

    /// The first of the steps of [`Self::apply`]: copies the sources
    /// of new subjects, which is what their fields are before anything
    /// moves them. One that `world` does not have yet is looked for
    /// again the next time.
    pub fn capture(&mut self, world: &W) {
        if !self.is_dirty && !self.is_missing_sources {
            return;
        }
        self.is_missing_sources = false;
        for (_, store) in &mut self.stores {
            let captured = store.capture(world);
            self.is_dirty |= captured.is_new;
            self.is_missing_sources |= captured.is_missing;
        }
    }

    /// The second step: works out the values of the clips that a
    /// change had an effect on. Does nothing if there was none.
    pub fn bake(&mut self) {
        if !self.is_dirty {
            return;
        }
        self.is_dirty = false;
        self.revision += 1;
        for (_, store) in &mut self.stores {
            store.bake(self.revision);
        }
        self.end = Some(self.duration());
    }

    /// The last step. Does not change the timeline, so several worlds
    /// can be written from it, each with a playhead of its own.
    pub fn sample(&self, playhead: &mut Playhead, world: &mut W) {
        let at = playhead.moment();
        let seen = playhead.seen;
        let seen = seen.filter(|seen| seen.timeline == self.nr);
        let Memory { shown, writes } = &mut playhead.memory;
        if seen.is_some_and(|seen| {
            seen.at == at && seen.revision == self.revision
        }) && shown.iter().all(|shown| shown.missed.is_empty())
        {
            return;
        }
        shown.resize_with(self.stores.len(), Shown::default);
        for ((_, store), shown) in self.stores.iter().zip(shown) {
            store.sample(seen, at, world, shown, writes);
        }
        playhead.seen = Some(Seen {
            at,
            timeline: self.nr,
            revision: self.revision,
        });
    }

    /// The place of a subject in each store.
    pub(crate) fn places<I: SubjectId>(
        &self,
        id: &I,
    ) -> impl Iterator<Item = Option<usize>> {
        self.stores.iter().map(|(_, store)| store.place_of(id))
    }

    /// Takes `source` for what a subject is before anything moves it.
    /// Returns whether the timeline has that subject.
    pub fn set_baseline<I, S>(&mut self, id: &I, source: S) -> bool
    where
        W: SubjectSource<I, S>,
        I: SubjectId,
        S: Clone + ThreadSafe,
    {
        self.changed();
        self.store::<I, S>().1.set_baseline(id, source)
    }

    /// A subject's source as the timeline makes it at `at`, without a
    /// world. `None` for one it does not have, and before it was
    /// [captured](Self::capture).
    pub fn source_at<I, S>(
        &mut self,
        id: &I,
        at: impl Into<Moment>,
    ) -> Option<S>
    where
        W: SubjectSource<I, S>,
        I: SubjectId,
        S: Clone + ThreadSafe,
    {
        self.bake();
        self.store::<I, S>().1.source_at(id, at.into())
    }
}

/// What is on it.
impl<W: 'static> Timeline<W> {
    /// The end of the last clip that is there, or of a pause that was
    /// added after one. Clips that repeat until something takes over
    /// count once.
    pub fn duration(&self) -> Duration {
        self.end.unwrap_or_else(|| {
            let ends = self.stores.iter().map(|(_, s)| s.end());
            let marker = self.markers.last().map(|marker| marker.at);
            ends.chain(marker)
                .fold(self.reserved, |last, end| last.max(end))
        })
    }

    /// Whether nothing runs at `at` or starts after it.
    pub fn is_at_rest_from(&self, at: Duration) -> bool {
        self.stores.iter().all(|(_, s)| s.is_at_rest_from(at))
    }

    pub fn is_empty(&self) -> bool {
        self.locations.is_empty()
    }

    pub fn clip(&self, id: ClipId) -> Option<PlacedClip> {
        let location = *self.locations.get(&id)?;
        let store = &self.stores[location.store as usize].1;
        store.info(location, id).map(PlacedClip::from)
    }

    /// Every clip, by when it starts.
    pub fn clips(&self) -> Vec<PlacedClip> {
        let mut clips = Vec::<PlacedClip>::new();
        for (_, store) in &self.stores {
            store.for_each(&mut |info| clips.push(info.into()));
        }
        clips.sort_unstable_by_key(|placed| {
            (placed.clip.start, placed.order, placed.id)
        });
        clips
    }

    /// By time.
    pub fn markers(&self) -> &[Marker] {
        &self.markers
    }

    /// Where playheads rest, by time.
    pub fn stops(&self) -> impl Iterator<Item = Duration> + '_ {
        self.markers
            .iter()
            .filter(|marker| marker.is_stop)
            .map(|marker| marker.at)
    }

    /// Where a section starts and ends. Sections are what is between
    /// two stops.
    pub fn section(&self, nr: usize) -> (Duration, Duration) {
        let mut stops = self.stops().skip(nr.saturating_sub(1));
        let start = if nr == 0 {
            Some(Duration::ZERO)
        } else {
            stops.next()
        };
        let end = self.duration();
        (start.unwrap_or(end), stops.next().unwrap_or(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;

    type World = Vec<f32>;

    impl SubjectSource<usize, f32> for World {
        fn get_source(&self, id: usize) -> Option<&f32> {
            self.get(id)
        }

        fn apply_source<R>(
            &mut self,
            id: usize,
            f: impl FnOnce(&mut f32) -> R,
        ) -> Option<R> {
            self.get_mut(id).map(f)
        }
    }

    /// Or a live timeline would never have a frame without one.
    #[test]
    fn what_is_forgotten_is_no_change() {
        let mut world = World::from([0.0, 0.0]);
        let to_one = |id: usize| act(id, path!(f32), to(1.0));
        let clips = [to_one(0).play(s(1)), to_one(1).play(s(2))];
        let mut timeline = Timeline::from(clips.ord_all());
        let mut playhead = Playhead::new();
        timeline.apply(playhead.seek(ms(1500)), &mut world);

        let revision = timeline.revision;
        assert_eq!(timeline.forget_before(ms(1100)).len(), 1);
        assert_eq!(timeline.remove_after(ms(1500)).len(), 0);
        assert_eq!(timeline.release(ms(1500), &world).len(), 0);
        timeline.apply(&mut playhead, &mut world);
        assert_eq!(timeline.revision, revision);
        assert_eq!(world, [1.0, 0.75]);
        assert_eq!(timeline.duration(), s(2));
    }
}
