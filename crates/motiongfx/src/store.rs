//! Every subject of one kind: what its source was before anything
//! moved it, and a lane for each field that moves.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::any::Any;
use core::time::Duration;

use field_path::field::UntypedField;
use field_path::lens::Lens;
use hashbrown::HashMap;

use crate::ThreadSafe;
use crate::blocks::{Blocks, Merge};
use crate::clip::{Clip, ClipId};
use crate::lane::{
    Alias, Changed, CopyField, Key, Lane, Placed, Write, is_aliasing,
};
use crate::playhead::{Moment, Seen, Shown, Still};
use crate::subject::SubjectId;
use crate::world::SubjectSource;

/// Where a clip is: small, as every clip has one.
#[derive(Clone, Copy)]
pub(crate) struct Location {
    pub store: u32,
    pub subject: u32,
    pub lane: u32,
}

struct Subject<I, S> {
    id: I,
    /// Its source as it was when its first clip was added: what a
    /// field is before its first clip starts.
    baseline: Option<S>,
    /// Whether something else may have moved its free fields since the
    /// baseline was captured.
    is_released: bool,
    lanes: Vec<Lane<S>>,
    /// Whether two of its lanes have a part of the same field.
    is_overlapping: bool,
}

/// What is asked of all subjects together, kept up to date by baking.
#[derive(Clone, Copy, PartialEq)]
struct Times {
    /// When the last clip ends.
    rests: Duration,
    /// The same, with what repeats forever counted once.
    ends: Duration,
    /// When there is something to forget, at the earliest.
    forgets: Duration,
}

impl Times {
    /// Of a subject without a clip.
    const AT_REST: Self = Self {
        forgets: Duration::MAX
            .saturating_sub(Duration::from_nanos(1)),
        ..Self::NOTHING
    };

    /// Whether there is no subject in a place, or in none of several.
    fn is_nothing(self) -> bool {
        self.forgets == Duration::MAX
    }
}

impl Merge for Times {
    const NOTHING: Self = Self {
        rests: Duration::ZERO,
        ends: Duration::ZERO,
        forgets: Duration::MAX,
    };

    fn merge(self, other: Self) -> Self {
        Self {
            rests: self.rests.max(other.rests),
            ends: self.ends.max(other.ends),
            forgets: self.forgets.min(other.forgets),
        }
    }

    fn has_effect(self, all: Self) -> bool {
        self.rests == all.rests
            || self.ends == all.ends
            || self.forgets == all.forgets
    }
}

/// Which subjects have changed, for playheads that have seen what was
/// before.
#[derive(Default)]
struct Changes {
    /// Everything after this revision is in `all`.
    complete_since: u64,
    /// The revision and the subject, in order.
    all: Vec<(u64, usize)>,
}

impl Changes {
    /// Those after `revision`; `None` if that is not known anymore.
    fn since(&self, revision: u64) -> Option<&[(u64, usize)]> {
        (self.complete_since <= revision).then(|| {
            let first = self.all.partition_point(|c| c.0 <= revision);
            &self.all[first..]
        })
    }
}

/// A field that moves in some of the subjects.
struct FieldOf<S> {
    field: UntypedField,
    lens: Box<dyn CopyField<S>>,
}

pub(crate) struct SourceStore<I, S> {
    indices: HashMap<I, usize>,
    /// `None` once removed, so the others keep their place, until
    /// another one takes it.
    subjects: Vec<Option<Subject<I, S>>>,
    fields: Vec<FieldOf<S>>,
    /// Of each subject.
    times: Blocks<Times>,
    changes: Changes,
    /// The subjects to bake.
    dirty: Vec<usize>,
    /// The subjects that need a baseline, or a new one.
    new: Vec<usize>,
    /// The places without a subject.
    free: Vec<usize>,
}

impl<I, S> Default for SourceStore<I, S> {
    fn default() -> Self {
        Self {
            indices: HashMap::default(),
            subjects: Vec::new(),
            fields: Vec::new(),
            times: Blocks::default(),
            changes: Changes::default(),
            dirty: Vec::new(),
            new: Vec::new(),
            free: Vec::new(),
        }
    }
}

impl<I: SubjectId, S: Clone + ThreadSafe> SourceStore<I, S> {
    /// The lane of a field, which is made if there is none.
    pub fn lane<T: Clone + ThreadSafe>(
        &mut self,
        id: I,
        field: UntypedField,
        lens: Lens<S, T>,
    ) -> (usize, usize) {
        let mut fields = self.fields.iter();
        let nr = fields.position(|known| known.field == field);
        let nr = nr.unwrap_or_else(|| {
            let lens = Box::new(lens);
            self.fields.push(FieldOf { field, lens });
            self.fields.len() - 1
        });
        let at =
            *self.indices.entry(id.clone()).or_insert_with(|| {
                let at = self.free.pop().unwrap_or_else(|| {
                    self.subjects.push(None);
                    self.times.push(Times::NOTHING);
                    self.subjects.len() - 1
                });
                self.subjects[at] = Some(Subject {
                    id,
                    baseline: None,
                    is_released: false,
                    lanes: Vec::new(),
                    is_overlapping: false,
                });
                self.new.push(at);
                at
            });
        let subject = self.subjects[at].as_mut();
        let subject = subject.expect("an indexed subject");
        (at, subject.lane(nr, &self.fields))
    }

    pub fn place(
        &mut self,
        subject: usize,
        lane: usize,
        placed: Placed<S>,
    ) {
        self.dirty.push(subject);
        if let Some(to) = &mut self.subjects[subject] {
            let lane = &mut to.lanes[lane];
            if to.is_released && lane.is_free {
                self.new.push(subject);
            }
            lane.insert(placed);
        }
    }

    pub fn set_baseline(&mut self, id: &I, source: S) -> bool {
        let Some(&at) = self.indices.get(id) else {
            return false;
        };
        self.dirty.push(at);
        if let Some(subject) = &mut self.subjects[at] {
            subject.baseline = Some(source);
            subject.is_released = false;
            for lane in &mut subject.lanes {
                lane.mark_dirty(Duration::ZERO);
            }
        }
        true
    }

    pub fn source_at(&self, id: &I, at: Moment) -> Option<S> {
        let nr = *self.indices.get(id)?;
        let subject = self.subjects[nr].as_ref()?;
        let baseline = subject.baseline.as_ref()?;
        let mut source = baseline.clone();
        let mut started = subject
            .lanes
            .iter()
            .filter_map(|lane| lane.at(at))
            .collect::<Vec<_>>();
        started.sort_unstable_by_key(|placed| placed.key());
        for placed in started {
            placed.write(at.time, &mut source);
        }
        Some(source)
    }

    pub fn remove_subject(&mut self, id: &I) -> Vec<ClipId> {
        let subject = self.indices.remove(id).and_then(|nr| {
            self.free.push(nr);
            self.times.set(nr, Times::NOTHING);
            self.subjects[nr].take()
        });
        subject
            .into_iter()
            .flat_map(|subject| subject.lanes)
            .flat_map(|lane| lane.clips)
            .map(|placed| placed.id)
            .collect()
    }

    /// Writes all of a subject that a world did not have before.
    /// Returns whether it does now.
    fn show_anew<W: SubjectSource<I, S>>(
        &self,
        subject: usize,
        to: Moment,
        world: &mut W,
    ) -> bool {
        let Some(subject) = &self.subjects[subject] else {
            return true;
        };
        let id = subject.id.clone();
        if world.get_source(id.clone()).is_none() {
            return false;
        }
        let Some(made) = self.source_at(&id, to) else {
            return true;
        };
        world.apply_source(id, |source| {
            for lane in &subject.lanes {
                if subject.is_written(lane, lane.nr_at(to)) {
                    let field = &self.fields[lane.field as usize];
                    field.lens.copy(&made, source);
                }
            }
        });
        true
    }

    /// Writes what has moved of a subject since `seen`. Returns from
    /// when until when it is what it is then, and `None` if the world
    /// does not have it.
    fn show<W: SubjectSource<I, S>>(
        &self,
        subject: usize,
        seen: Option<Seen>,
        to: Moment,
        world: &mut W,
        writes: &mut Vec<Write>,
    ) -> Option<Still> {
        // One that is still missing has changed once it is there.
        let Some(subject) = &self.subjects[subject] else {
            return Some(Still::NOTHING);
        };
        let Some(baseline) = &subject.baseline else {
            return Some(Still::NOTHING);
        };
        writes.clear();
        let is_another_time =
            seen.is_none_or(|seen| seen.at.time != to.time);
        let mut still = Still::NOTHING;
        for (nr, lane) in subject.lanes.iter().enumerate() {
            let clip = lane.nr_at(to);
            let mut now = lane.still(clip, to);
            let mut has_moved = (now == Still::NEVER
                && is_another_time)
                || seen.is_none_or(|s| lane.has_moved(clip, s, to));
            if subject.is_overlapping
                && let Some(from) = subject.covered_at(lane, clip, to)
            {
                now = lane.still_covered(clip, from);
                // Only so that what covers it is written, over what
                // another clip has left there.
                has_moved =
                    seen.is_none_or(|s| lane.is_another(clip, s, to));
            }
            still = still.merge(now);
            if has_moved && subject.is_written(lane, clip) {
                writes.push(Write { lane: nr, clip });
            }
        }
        if writes.is_empty() {
            return Some(still);
        }
        if subject.is_overlapping {
            subject.add_aliases(to, writes);
        }
        world.apply_source(subject.id.clone(), |source| {
            for &Write { lane, clip } in &*writes {
                let lane = &subject.lanes[lane];
                match clip {
                    Some(clip) => {
                        lane.clips[clip].write(to.time, source);
                    }
                    None => {
                        let field = &self.fields[lane.field as usize];
                        field.lens.copy(baseline, source);
                    }
                }
            }
        })?;
        Some(still)
    }
}

/// Kept from one subject to the next, to spare allocations.
#[derive(Default)]
struct Todo {
    /// The clips to bake or to forget: the lane and the place on it.
    clips: Vec<(Key, usize, usize)>,
    /// What a clip takes over from, likewise.
    earlier: Vec<(Key, usize, usize)>,
}

impl<I, S: Clone + ThreadSafe> Subject<I, S> {
    fn lane(&mut self, field: usize, fields: &[FieldOf<S>]) -> usize {
        let existing =
            self.lanes.iter().position(|l| l.field as usize == field);
        existing.unwrap_or_else(|| {
            let nr = self.lanes.len();
            let path = |nr: usize| fields[nr].field.field_path();
            let mut aliases = Vec::new();
            for (other, lane) in self.lanes.iter_mut().enumerate() {
                let (own, others) =
                    (path(field), path(lane.field as usize));
                if is_aliasing(own, others) {
                    lane.aliases.push(Alias {
                        lane: nr as u32,
                        is_whole: own.len() < others.len(),
                    });
                    aliases.push(Alias {
                        lane: other as u32,
                        is_whole: others.len() < own.len(),
                    });
                    self.is_overlapping = true;
                }
            }
            if self.lanes.is_empty() {
                // Many have one, and there can be many of them.
                self.lanes.reserve_exact(1);
            }
            self.lanes.push(Lane {
                field: field as u32,
                is_settled: false,
                is_free: true,
                clips: Vec::new(),
                aliases,
                dirty_from: None,
                changed: Changed::default(),
                forgotten: 0,
            });
            nr
        })
    }

    /// Whether a field is written while `clip` has it. One that is
    /// released is the world's until the next one starts.
    fn is_written(
        &self,
        lane: &Lane<S>,
        clip: Option<usize>,
    ) -> bool {
        !self.is_released || !lane.is_free || clip.is_some()
    }

    /// Takes `source` for what its free fields are.
    fn renew(&mut self, source: &S, fields: &[FieldOf<S>]) {
        let mut baseline = source.clone();
        for lane in &mut self.lanes {
            if let Some(old) = &self.baseline
                && !lane.is_free
            {
                let field = &fields[lane.field as usize];
                field.lens.copy(old, &mut baseline);
            } else if let Some(first) = lane.clips.first() {
                lane.mark_dirty(first.start());
            }
        }
        self.baseline = Some(baseline);
        self.is_released = false;
    }

    fn times(&self) -> Times {
        let mut times = Times::AT_REST;
        for lane in &self.lanes {
            let ([first, ..], [.., last]) =
                (&lane.clips[..], &lane.clips[..])
            else {
                continue;
            };
            let next = lane.clips.get(1).map(Placed::start);
            let covered =
                |by: &Placed<S>| self.covered_from(lane, by);
            let ends =
                lane.clips.iter().map(Placed::end_of_one_round);
            times = times.merge(Times {
                rests: last.end().min(covered(last)),
                ends: ends.max().unwrap_or_default(),
                forgets: first
                    .end()
                    .min(next.unwrap_or(Duration::MAX))
                    .min(covered(first)),
            });
        }
        times
    }

    /// When all of the field that a clip has is taken over from it on
    /// another lane.
    fn covered_from(
        &self,
        lane: &Lane<S>,
        by: &Placed<S>,
    ) -> Duration {
        self.next_over(lane, by).unwrap_or(Duration::MAX)
    }

    fn next_over(
        &self,
        lane: &Lane<S>,
        by: &Placed<S>,
    ) -> Option<Duration> {
        let wholes = lane.aliases.iter().filter(|a| a.is_whole);
        let next = wholes.filter_map(|alias| {
            let clips = &self.lanes[alias.lane as usize].clips;
            let nr = clips.partition_point(|p| p.key() < by.key());
            clips.get(nr).map(Placed::start)
        });
        next.min()
    }

    /// Since when nothing is seen of `clip`, which has `lane` at `at`,
    /// if that is so then.
    fn covered_at(
        &self,
        lane: &Lane<S>,
        clip: Option<usize>,
        at: Moment,
    ) -> Option<Duration> {
        let clip = clip.filter(|_| !lane.aliases.is_empty())?;
        let from = self.next_over(lane, &lane.clips[clip])?;
        at.has_started(from).then_some(from)
    }

    /// The clip of `lane` at `at`, as others see it.
    fn info_of(
        &self,
        lane: &Lane<S>,
        at: usize,
        fields: &[FieldOf<S>],
    ) -> Info {
        let placed = &lane.clips[at];
        let next = lane.clips.get(at + 1).map(Placed::start);
        let next = next
            .unwrap_or(Duration::MAX)
            .min(self.covered_from(lane, placed));
        Info {
            id: placed.id,
            clip: *placed.clip(),
            order: placed.order,
            field: fields[lane.field as usize].field,
            taken_over_at: (next < placed.end()).then_some(next),
        }
    }

    /// Works out the values of every clip that a change can have an
    /// effect on: those that start after it, on the fields it touches.
    fn bake(&mut self, revision: u64, todo: &mut Todo) {
        let Some(baseline) = &self.baseline else {
            return;
        };
        while self.is_overlapping
            && let Some((lane, from)) = self.next_to_dirty()
        {
            self.lanes[lane].mark_dirty(from);
        }
        todo.clips.clear();
        for (nr, lane) in self.lanes.iter().enumerate() {
            let Some(from) = lane.dirty_from else {
                continue;
            };
            let first = lane
                .clips
                .partition_point(|placed| placed.start() < from)
                .max(usize::from(lane.is_settled));
            let clips = lane.clips.iter().enumerate().skip(first);
            todo.clips
                .extend(clips.map(|(at, clip)| (clip.key(), nr, at)));
        }
        if self.is_overlapping {
            todo.clips.sort_unstable();
        }
        // Only what takes over from something needs a source of its
        // own, to see what that makes of it.
        let mut source = None;
        for &(key, nr, at) in &todo.clips {
            self.earlier(key, nr, at, &mut todo.earlier);
            if todo.earlier.is_empty() {
                self.lanes[nr].clips[at].body.bake(baseline);
                continue;
            }
            let source =
                source.get_or_insert_with(|| baseline.clone());
            let start = key.0;
            for &(_, nr, at) in &todo.earlier {
                self.lanes[nr].clips[at].write(start, source);
            }
            self.lanes[nr].clips[at].body.bake(source);
            self.last_to_move(start, &mut todo.earlier);
            let is_moving =
                todo.earlier.iter().any(|&(_, nr, at)| {
                    start < self.lanes[nr].clips[at].end()
                });
            if !is_moving {
                continue;
            }
            let clip = self.lanes[nr].clips[at].clip();
            let Some(lead) = clip.motion.lead() else {
                continue;
            };
            for &(_, nr, at) in &todo.earlier {
                let placed = &self.lanes[nr].clips[at];
                placed.write_ahead(start, lead, source);
            }
            self.lanes[nr].clips[at].body.lead_to(source);
        }
        for lane in &mut self.lanes {
            if let Some(from) = lane.dirty_from.take() {
                let from = Still::count(Moment::before(from));
                lane.changed = Changed {
                    revision,
                    previous: lane.changed.revision,
                    from: from.unwrap_or(0),
                };
            }
        }
    }

    /// A lane that is dirty from earlier than it knows, because one
    /// with a part of the same field is.
    fn next_to_dirty(&self) -> Option<(usize, Duration)> {
        self.lanes.iter().find_map(|lane| {
            let from = lane.dirty_from?;
            lane.aliases().find_map(|other| {
                self.lanes[other]
                    .dirty_from
                    .is_none_or(|dirty| dirty > from)
                    .then_some((other, from))
            })
        })
    }

    /// What has a part of the field of `lane` just before its clip
    /// `at` with `key` starts on it, in the order they started.
    fn earlier(
        &self,
        key: Key,
        lane: usize,
        at: usize,
        earlier: &mut Vec<(Key, usize, usize)>,
    ) {
        earlier.clear();
        let own = &self.lanes[lane];
        if let Some(at) = at.checked_sub(1) {
            let before = &own.clips[at];
            earlier.push((before.key(), lane, at));
        }
        if own.aliases.is_empty() {
            return;
        }
        for nr in own.aliases() {
            let clips = &self.lanes[nr].clips;
            let count =
                clips.partition_point(|placed| placed.key() < key);
            if let Some(before) = clips[..count].last() {
                earlier.push((before.key(), nr, count - 1));
            }
        }
        earlier.sort_unstable();
    }

    /// Goes back from what a clip takes over from at `start` to what
    /// has moved until then: a clip that starts then as well has not,
    /// unless it is done at once. Without what is not seen.
    fn last_to_move(
        &self,
        start: Duration,
        earlier: &mut Vec<(Key, usize, usize)>,
    ) {
        earlier.retain_mut(|(key, nr, at)| {
            let clips = &self.lanes[*nr].clips;
            let before = clips[..=*at]
                .iter()
                .rposition(|p| p.start() < start || p.end() == start);
            before.is_some_and(|before| {
                (*key, *at) = (clips[before].key(), before);
                true
            })
        });
        earlier.sort_unstable();
        let mut nr = 0;
        while let Some((&(_, lane, _), later)) =
            earlier[nr..].split_first()
        {
            let aliases = &self.lanes[lane].aliases;
            let is_covered = later.iter().any(|(_, other, _)| {
                let is_it = |a: &Alias| a.lane as usize == *other;
                aliases.iter().any(|a| a.is_whole && is_it(a))
            });
            if is_covered {
                earlier.remove(nr);
            } else {
                nr += 1;
            }
        }
    }

    /// Adds the lanes that share a part of their field with one in
    /// `writes`: what is written over a part of another field puts
    /// that part out of place, until the field is written again. One
    /// without a clip then is nowhere over another, and neither is one
    /// that is covered. In the order in which they take over from each
    /// other.
    fn add_aliases(&self, to: Moment, writes: &mut Vec<Write>) {
        let mut next = 0;
        while let Some(&Write { lane, .. }) = writes.get(next) {
            for nr in self.lanes[lane].aliases() {
                let other = &self.lanes[nr];
                let clip = other.nr_at(to);
                if clip.is_some()
                    && writes.iter().all(|write| write.lane != nr)
                    && self.covered_at(other, clip, to).is_none()
                {
                    writes.push(Write { lane: nr, clip });
                }
            }
            next += 1;
        }
        // Those that have not started come first.
        writes.sort_unstable_by_key(|&Write { lane, clip }| {
            let clips = &self.lanes[lane].clips;
            (clip.map(|clip| clips[clip].key()), lane)
        });
    }

    fn forget_before(
        &mut self,
        at: Duration,
        todo: &mut Todo,
        forgotten: &mut Vec<ClipId>,
    ) {
        let Todo { clips, earlier } = todo;
        clips.clear();
        // What starts at `at` can still be taken over then, at the
        // speed of what it took over from.
        for (nr, lane) in self.lanes.iter().enumerate() {
            if let Some(at) = lane.nr_at(Moment::before(at)) {
                clips.push((lane.clips[at].key(), nr, at));
            }
        }
        clips.sort_unstable();
        // One at rest stays as long as it is over a part of one that
        // stays, and none stays that is not seen.
        let kept = earlier;
        kept.clear();
        for &(key, nr, last) in &*clips {
            let lane = &self.lanes[nr];
            let placed = &lane.clips[last];
            if self.covered_from(lane, placed) < at {
                continue;
            }
            let is_kept = |lane| {
                kept.iter().any(|(_, other, _)| *other == lane)
            };
            if placed.end() > at || lane.aliases().any(is_kept) {
                kept.push((key, nr, last));
            }
        }
        // What the others made of their fields is what is there before
        // anything else moves them.
        clips.retain_mut(|(key, nr, last)| {
            if kept.iter().all(|(_, kept, _)| kept != nr) {
                return true;
            }
            let before = last.checked_sub(1);
            before.is_some_and(|before| {
                (*key, *last) =
                    (self.lanes[*nr].clips[before].key(), before);
                true
            })
        });
        clips.sort_unstable();
        let is_baked = self.baseline.is_some();
        for &(_, nr, last) in &*clips {
            let lane = &mut self.lanes[nr];
            let placed = &lane.clips[last];
            if let Some(baseline) = &mut self.baseline {
                placed.write(at, baseline);
            }
            let rests = placed.rests_from().min(Moment::after(at));
            lane.forgotten = Still::count(rests).unwrap_or(0);
            // Who is first now has not started from this yet.
            lane.is_settled = false;
            forgotten.extend(
                lane.clips.drain(..=last).map(|placed| placed.id),
            );
        }
        for &(_, nr, _) in &*kept {
            let lane = &mut self.lanes[nr];
            let is_lost = |lane| {
                clips.iter().any(|(_, other, _)| *other == lane)
            };
            lane.is_settled |= is_baked
                && (is_lost(nr) || lane.aliases().any(is_lost));
        }
    }
}

/// A clip as others see it.
pub(crate) struct Info {
    pub id: ClipId,
    pub clip: Clip,
    pub order: u64,
    pub field: UntypedField,
    pub taken_over_at: Option<Duration>,
}

/// What [`Store::capture`] did.
#[derive(Clone, Copy, Default)]
pub(crate) struct Captured {
    pub is_new: bool,
    pub is_missing: bool,
}

/// A [`SourceStore`], whatever its types.
pub(crate) trait Store<W>: Any + ThreadSafe {
    fn capture(&mut self, world: &W) -> Captured;
    fn bake(&mut self, revision: u64);
    fn sample(
        &self,
        seen: Option<Seen>,
        to: Moment,
        world: &mut W,
        shown: &mut Shown,
        writes: &mut Vec<Write>,
    );
    fn remove(&mut self, at: Location, id: ClipId);
    fn edit(
        &mut self,
        at: Location,
        id: ClipId,
        edit: &mut dyn FnMut(&mut Clip),
    );
    fn set_order(&mut self, at: Location, id: ClipId, to: u64);
    fn info(&self, at: Location, id: ClipId) -> Option<Info>;
    fn for_each(&self, call: &mut dyn FnMut(Info));
    /// Calls with the ids of the clips it removes.
    fn remove_after(
        &mut self,
        at: Duration,
        removed: &mut Vec<ClipId>,
    );
    fn stop_running(&mut self, at: Duration);
    fn forget_before(
        &mut self,
        at: Duration,
        forgotten: &mut Vec<ClipId>,
    );
    /// Returns whether it needs something of the world again.
    fn release(
        &mut self,
        at: Duration,
        world: &W,
        released: &mut Vec<ClipId>,
    ) -> bool;
    fn end(&self) -> Duration;
    fn is_at_rest_from(&self, at: Duration) -> bool;
    /// `None` for a subject that it does not have, or of another type.
    fn place_of(&self, id: &dyn Any) -> Option<usize>;
}

/// Every lane, with the number of its subject.
fn lanes_mut<I, S>(
    subjects: &mut [Option<Subject<I, S>>],
) -> impl Iterator<Item = (usize, &mut Lane<S>)> {
    subjects.iter_mut().enumerate().flat_map(|(nr, subject)| {
        let lanes = subject.iter_mut().flat_map(|s| &mut s.lanes);
        lanes.map(move |lane| (nr, lane))
    })
}

impl<W, I, S> Store<W> for SourceStore<I, S>
where
    W: SubjectSource<I, S>,
    I: SubjectId,
    S: Clone + ThreadSafe,
{
    fn capture(&mut self, world: &W) -> Captured {
        let mut is_new = false;
        self.new.retain(|&at| {
            let Some(subject) = &mut self.subjects[at] else {
                return false;
            };
            if subject.baseline.is_some() && !subject.is_released {
                return false;
            }
            let source = world.get_source(subject.id.clone());
            if let Some(source) = source {
                subject.renew(source, &self.fields);
                self.dirty.push(at);
                is_new = true;
            }
            source.is_none()
        });
        Captured {
            is_new,
            is_missing: !self.new.is_empty(),
        }
    }

    fn bake(&mut self, revision: u64) {
        // So few that a playhead is quicker with them than without.
        let most = 64 + self.subjects.len() / 4;
        let changes = &mut self.changes;
        if changes.all.len() + self.dirty.len() > most {
            changes.all.clear();
            changes.complete_since = revision - 1;
        }
        let is_complete = self.dirty.len() <= most;
        let mut todo = Todo::default();
        for at in self.dirty.drain(..) {
            let Some(subject) = &mut self.subjects[at] else {
                continue;
            };
            let mut lanes = subject.lanes.iter();
            if !lanes.any(|lane| lane.dirty_from.is_some()) {
                continue;
            }
            self.times.set(at, subject.times());
            // Without a baseline it is dirty again once it has one.
            if subject.baseline.is_none() {
                continue;
            }
            subject.bake(revision, &mut todo);
            if is_complete {
                changes.all.push((revision, at));
            }
        }
        if !is_complete {
            changes.complete_since = revision;
        }
    }

    fn sample(
        &self,
        seen: Option<Seen>,
        to: Moment,
        world: &mut W,
        shown: &mut Shown,
        writes: &mut Vec<Write>,
    ) {
        let Shown { still, missed } = shown;
        if seen.is_none() {
            missed.clear();
        }
        let changes =
            seen.and_then(|seen| self.changes.since(seen.revision));
        if let Some(changes) = changes {
            while still.len() < self.subjects.len() {
                still.push(Still::NEVER);
            }
            for &(_, nr) in changes {
                still.set(nr, Still::NEVER);
            }
        } else {
            still.fill(self.subjects.len(), Still::NEVER);
        }
        missed.retain(|&nr| {
            let is_back = self.show_anew(nr, to, world);
            let known = match is_back {
                true => Still::NEVER,
                false => Still::NOTHING,
            };
            still.set(nr, known);
            !is_back
        });
        let at = Still::count(to);
        still.visit(
            |still| at.is_some_and(|at| still.contains(at)),
            |nr| {
                let shown = self.show(nr, seen, to, world, writes);
                shown.unwrap_or_else(|| {
                    missed.push(nr);
                    Still::NOTHING
                })
            },
        );
    }

    fn remove(&mut self, at: Location, id: ClipId) {
        let (subject, lane) = (at.subject as usize, at.lane as usize);
        self.dirty.push(subject);
        if let Some(subject) = &mut self.subjects[subject] {
            subject.lanes[lane].remove(id);
        }
    }

    fn edit(
        &mut self,
        at: Location,
        id: ClipId,
        edit: &mut dyn FnMut(&mut Clip),
    ) {
        let (subject, lane) = (at.subject as usize, at.lane as usize);
        self.dirty.push(subject);
        if let Some(subject) = &mut self.subjects[subject] {
            subject.lanes[lane].edit(id, edit);
        }
    }

    fn set_order(&mut self, at: Location, id: ClipId, to: u64) {
        let (subject, lane) = (at.subject as usize, at.lane as usize);
        self.dirty.push(subject);
        if let Some(subject) = &mut self.subjects[subject] {
            subject.lanes[lane].set_order(id, to);
        }
    }

    fn info(&self, at: Location, id: ClipId) -> Option<Info> {
        let subject = self.subjects[at.subject as usize].as_ref()?;
        let lane = &subject.lanes[at.lane as usize];
        let at =
            lane.clips.iter().position(|placed| placed.id == id)?;
        Some(subject.info_of(lane, at, &self.fields))
    }

    fn for_each(&self, call: &mut dyn FnMut(Info)) {
        for subject in self.subjects.iter().flatten() {
            for lane in &subject.lanes {
                for at in 0..lane.clips.len() {
                    call(subject.info_of(lane, at, &self.fields));
                }
            }
        }
    }

    fn remove_after(
        &mut self,
        at: Duration,
        removed: &mut Vec<ClipId>,
    ) {
        for (nr, lane) in lanes_mut(&mut self.subjects) {
            let kept = lane
                .clips
                .partition_point(|placed| placed.start() <= at);
            lane.is_settled &= kept > 0;
            if let Some(first) = lane.clips.get(kept) {
                lane.mark_dirty(first.start());
                self.dirty.push(nr);
                let clips = lane.clips.drain(kept..);
                removed.extend(clips.map(|placed| placed.id));
            }
        }
    }

    fn stop_running(&mut self, at: Duration) {
        for (nr, lane) in lanes_mut(&mut self.subjects) {
            let started = lane
                .clips
                .partition_point(|placed| placed.start() <= at);
            let running = lane.clips[..started].last_mut();
            if let Some(placed) =
                running.filter(|placed| at < placed.end())
            {
                placed.set_clip(Clip {
                    stops_at: Some(at),
                    ..*placed.clip()
                });
                lane.mark_dirty(at);
                self.dirty.push(nr);
            }
        }
    }

    fn forget_before(
        &mut self,
        at: Duration,
        forgotten: &mut Vec<ClipId>,
    ) {
        let mut todo = Todo::default();
        self.times.visit(
            |times| times.forgets > at,
            |nr| {
                let Some(subject) = &mut self.subjects[nr] else {
                    return Times::NOTHING;
                };
                // Who is still missing starts with all of it.
                if subject.baseline.is_some() {
                    subject.forget_before(at, &mut todo, forgotten);
                }
                subject.times()
            },
        );
    }

    fn release(
        &mut self,
        at: Duration,
        world: &W,
        released: &mut Vec<ClipId>,
    ) -> bool {
        Store::<W>::forget_before(self, at, released);
        let mut todo = Todo::default();
        let mut next = 0;
        loop {
            let nr = self.times.pass_over(next, Times::is_nothing);
            next = nr + 1;
            let Some(subject) = self.subjects.get_mut(nr) else {
                break;
            };
            let Some(subject) = subject else {
                continue;
            };
            let is_captured = subject.baseline.is_some();
            if !is_captured {
                // It can still come, for what goes on by then.
                subject.forget_before(at, &mut todo, released);
                self.times.set(nr, subject.times());
            }
            let mut lanes = subject.lanes.iter();
            let is_done = lanes.all(|lane| lane.clips.is_empty());
            let is_gone = is_captured
                && world.get_source(subject.id.clone()).is_none();
            if is_done || is_gone {
                let id = subject.id.clone();
                released.extend(self.remove_subject(&id));
                continue;
            }
            if !is_captured {
                continue;
            }
            subject.is_released = true;
            let mut is_waiting = false;
            for lane in &mut subject.lanes {
                let first = lane.clips.first();
                lane.is_free = first.is_none_or(|p| p.start() > at);
                is_waiting |= lane.is_free && first.is_some();
            }
            if is_waiting {
                // It starts from what its field is by then.
                self.new.push(nr);
            }
        }
        !self.new.is_empty()
    }

    fn end(&self) -> Duration {
        if self.dirty.is_empty() {
            return self.times.all().ends;
        }
        let subjects = self.subjects.iter().flatten();
        let ends = subjects.map(|subject| subject.times().ends);
        ends.max().unwrap_or_default()
    }

    fn is_at_rest_from(&self, at: Duration) -> bool {
        if self.dirty.is_empty() {
            return self.times.all().rests <= at;
        }
        let mut subjects = self.subjects.iter().flatten();
        subjects.all(|subject| subject.times().rests <= at)
    }

    fn place_of(&self, id: &dyn Any) -> Option<usize> {
        self.indices.get(id.downcast_ref::<I>()?).copied()
    }
}
