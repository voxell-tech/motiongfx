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
use crate::clip::{Clip, ClipId};
use crate::lane::{
    Changed, CopyField, Key, Lane, Placed, is_aliasing,
};
use crate::playhead::{Moment, Scratch, Seen};
use crate::subject::SubjectId;
use crate::transition::Sides;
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
    lanes: Vec<Lane<S>>,
}

/// When a subject moves, to pass over it in every other frame. Kept
/// apart from the subjects, so passing over many is quick.
#[derive(Clone, Copy)]
struct Span {
    /// The last revision that changed it.
    revision: u64,
    /// When its first clip starts.
    starts: Duration,
    /// When it comes to rest for good.
    rests: Duration,
    /// Like `rests`, with what repeats forever counted once.
    ends: Duration,
}

impl Span {
    const EMPTY: Self = Self {
        revision: 0,
        starts: Duration::MAX,
        rests: Duration::ZERO,
        ends: Duration::ZERO,
    };

    /// Whether the subject is at `to` what it was when it was last
    /// written.
    fn is_still(&self, seen: Seen, to: Moment) -> bool {
        self.revision <= seen.revision
            && (seen.at.max(to) < Moment::after(self.starts)
                || seen.at.min(to) >= Moment::after(self.rests))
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
    /// One for each subject, up to date once baked.
    spans: Vec<Span>,
    /// The subjects to bake.
    dirty: Vec<usize>,
    /// The subjects without a baseline.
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
            spans: Vec::new(),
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
                    self.spans.push(Span::EMPTY);
                    self.subjects.len() - 1
                });
                self.subjects[at] = Some(Subject {
                    id,
                    baseline: None,
                    lanes: Vec::new(),
                });
                self.new.push(at);
                at
            });
        let subject =
            self.subjects[at].as_mut().expect("an indexed subject");
        (at, subject.lane(nr, &self.fields))
    }

    pub fn place(
        &mut self,
        subject: usize,
        lane: usize,
        placed: Placed<S>,
    ) {
        self.dirty.push(subject);
        if let Some(subject) = &mut self.subjects[subject] {
            subject.lanes[lane].insert(placed);
        }
    }

    pub fn set_baseline(&mut self, id: &I, source: S) -> bool {
        let Some(&at) = self.indices.get(id) else {
            return false;
        };
        self.dirty.push(at);
        if let Some(subject) = &mut self.subjects[at] {
            subject.baseline = Some(source);
            for lane in &mut subject.lanes {
                lane.mark_dirty(Duration::ZERO);
            }
        }
        true
    }

    pub fn source_at(&self, id: &I, at: Moment) -> Option<S> {
        let subject =
            self.subjects[*self.indices.get(id)?].as_ref()?;
        let baseline = subject.baseline.as_ref()?;
        let mut source = baseline.clone();
        let mut started = subject
            .lanes
            .iter()
            .filter_map(|lane| lane.at(at))
            .collect::<Vec<_>>();
        started.sort_unstable_by_key(|placed| placed.key());
        for placed in started {
            placed.body.write(&placed.clip, at.time, &mut source);
        }
        Some(source)
    }

    pub fn remove_subject(&mut self, id: &I) -> Vec<ClipId> {
        let subject = self.indices.remove(id).and_then(|at| {
            self.spans[at] = Span::EMPTY;
            self.free.push(at);
            self.subjects[at].take()
        });
        subject
            .into_iter()
            .flat_map(|subject| subject.lanes)
            .flat_map(|lane| lane.clips)
            .map(|placed| placed.id)
            .collect()
    }
}

/// Kept from one subject to the next while baking.
#[derive(Default)]
struct Todo {
    /// The clips to bake: the lane and the place on it.
    clips: Vec<(Key, usize, usize)>,
    /// What a clip takes over from, likewise.
    earlier: Vec<(Key, usize, usize)>,
}

impl<I, S: Clone + ThreadSafe> Subject<I, S> {
    fn lane(&mut self, field: usize, fields: &[FieldOf<S>]) -> usize {
        let existing =
            self.lanes.iter().position(|lane| lane.field == field);
        existing.unwrap_or_else(|| {
            let nr = self.lanes.len();
            let path = |nr: usize| fields[nr].field.field_path();
            let mut aliases = Vec::new();
            for (other, lane) in self.lanes.iter_mut().enumerate() {
                if is_aliasing(path(lane.field), path(field)) {
                    lane.aliases.push(nr);
                    aliases.push(other);
                }
            }
            if self.lanes.is_empty() {
                // Many have one, and there can be many of them.
                self.lanes.reserve_exact(1);
            }
            self.lanes.push(Lane {
                field,
                clips: Vec::new(),
                aliases,
                dirty_from: None,
                changed: Changed::default(),
            });
            nr
        })
    }

    fn span(&self, revision: u64) -> Span {
        let clips = || self.lanes.iter().map(|lane| &lane.clips);
        let first = clips().filter_map(|clips| clips.first());
        let last = || clips().filter_map(|clips| clips.last());
        Span {
            revision,
            starts: first
                .map(|placed| placed.clip.start)
                .min()
                .unwrap_or(Duration::MAX),
            rests: last()
                .map(|placed| placed.clip.end())
                .max()
                .unwrap_or_default(),
            ends: last()
                .map(|placed| placed.clip.end_of_one_round())
                .max()
                .unwrap_or_default(),
        }
    }

    /// Works out the values of every clip that a change can have an
    /// effect on: those that start after it, on the fields it touches.
    fn bake(&mut self, revision: u64, todo: &mut Todo) {
        let Some(baseline) = &self.baseline else {
            return;
        };
        while let Some((lane, from)) = self.next_to_dirty() {
            self.lanes[lane].mark_dirty(from);
        }
        todo.clips.clear();
        for (nr, lane) in self.lanes.iter().enumerate() {
            let Some(from) = lane.dirty_from else {
                continue;
            };
            let first = lane
                .clips
                .partition_point(|placed| placed.clip.start < from);
            let clips = lane.clips.iter().enumerate().skip(first);
            todo.clips
                .extend(clips.map(|(at, clip)| (clip.key(), nr, at)));
        }
        todo.clips.sort_unstable();
        // Only what takes over from something needs a source of its
        // own, to see what that makes of it.
        let mut source = None;
        for &(key, nr, at) in &todo.clips {
            self.earlier(key, nr, &mut todo.earlier);
            if todo.earlier.is_empty() {
                self.lanes[nr].clips[at].body.bake(baseline);
                continue;
            }
            let source =
                source.get_or_insert_with(|| baseline.clone());
            let show = |lanes: &[Lane<S>], time, source: &mut S| {
                for &(_, nr, at) in &todo.earlier {
                    let Placed { clip, body, .. } =
                        &lanes[nr].clips[at];
                    body.write(clip, time, source);
                }
            };
            let start = key.0;
            show(&self.lanes, start, source);
            let runs = |clip: &Clip| {
                clip.start < start && start < clip.end()
            };
            let since = todo
                .earlier
                .iter()
                .map(|&(_, nr, at)| self.lanes[nr].clips[at].clip)
                .filter(runs)
                .map(|clip| clip.start)
                .min();
            let Placed { clip, body, .. } =
                &mut self.lanes[nr].clips[at];
            body.bake(source);
            let sides =
                since.and_then(|since| Sides::of(clip, since));
            if let Some(sides) = sides {
                show(&self.lanes, sides.before, source);
                self.lanes[nr].clips[at].body.lead_from(source);
                show(&self.lanes, sides.after, source);
                let body = &mut self.lanes[nr].clips[at].body;
                body.lead_to(source, sides.ahead);
            }
        }
        for lane in &mut self.lanes {
            if let Some(from) = lane.dirty_from.take() {
                lane.changed = Changed {
                    revision,
                    previous: lane.changed.revision,
                    from,
                };
            }
        }
    }

    /// A lane that is dirty from earlier than it knows, because one
    /// with a part of the same field is.
    fn next_to_dirty(&self) -> Option<(usize, Duration)> {
        self.lanes.iter().find_map(|lane| {
            let from = lane.dirty_from?;
            lane.aliases.iter().copied().find_map(|other| {
                self.lanes[other]
                    .dirty_from
                    .is_none_or(|dirty| dirty > from)
                    .then_some((other, from))
            })
        })
    }

    /// What has a part of the field of `lane` just before the clip
    /// with `key` starts on it, in the order they started.
    fn earlier(
        &self,
        key: Key,
        lane: usize,
        earlier: &mut Vec<(Key, usize, usize)>,
    ) {
        earlier.clear();
        let aliases = self.lanes[lane].aliases.iter().copied();
        for nr in aliases.chain([lane]) {
            let clips = &self.lanes[nr].clips;
            let count =
                clips.partition_point(|placed| placed.key() < key);
            if let Some(before) = clips[..count].last() {
                earlier.push((before.key(), nr, count - 1));
            }
        }
        earlier.sort_unstable();
    }

    /// The lanes to write at `to`, in the order in which they take
    /// over from each other, each with the clip that has it.
    fn writes(
        &self,
        seen: Option<Seen>,
        to: Moment,
        scratch: &mut Scratch,
    ) {
        let Scratch { is_moved, writes } = scratch;
        writes.clear();
        is_moved.clear();
        is_moved.extend(self.lanes.iter().map(|lane| match seen {
            Some(seen) => has_moved(lane, seen, to),
            None => true,
        }));
        if !is_moved.contains(&true) {
            return;
        }
        // What is written over a part of another field puts that part
        // out of place, until the field is written again.
        spread(&self.lanes, is_moved);
        for (nr, lane) in self.lanes.iter().enumerate() {
            if is_moved[nr] {
                writes.push((
                    lane.at(to).map(|placed| placed.key()),
                    nr,
                ));
            }
        }
        // Those that have not started come first.
        writes.sort_unstable();
    }

    fn forget_before(
        &mut self,
        at: Duration,
        forgotten: &mut Vec<ClipId>,
    ) {
        let Some(baseline) = &mut self.baseline else {
            return;
        };
        let now = Moment::after(at);
        // One at rest stays as long as one with a part of its field
        // does, which would be written over it.
        let mut stays = self
            .lanes
            .iter()
            .map(|lane| {
                let placed = lane.at(now);
                placed.is_some_and(|placed| placed.clip.end() > at)
            })
            .collect::<Vec<_>>();
        spread(&self.lanes, &mut stays);
        let mut done = self
            .lanes
            .iter()
            .zip(&stays)
            .filter(|(_, stays)| !**stays)
            .filter_map(|(lane, _)| lane.at(now))
            .collect::<Vec<_>>();
        done.sort_unstable_by_key(|placed| placed.key());
        for placed in done {
            placed.body.write(&placed.clip, at, baseline);
        }
        for (lane, stays) in self.lanes.iter_mut().zip(stays) {
            let started = lane
                .clips
                .partition_point(|placed| placed.clip.start <= at);
            let count = started.saturating_sub(usize::from(stays));
            forgotten.extend(
                lane.clips.drain(..count).map(|placed| placed.id),
            );
        }
    }
}

/// Marks the lanes that share a part of their field with a marked one,
/// and those that share one with these.
fn spread<S>(lanes: &[Lane<S>], marked: &mut [bool]) {
    while let Some(next) = (0..lanes.len()).find(|&nr| {
        !marked[nr] && lanes[nr].aliases.iter().any(|&a| marked[a])
    }) {
        marked[next] = true;
    }
}

/// Whether the value of a lane at `to` can be another than what was
/// written last.
fn has_moved<S>(lane: &Lane<S>, seen: Seen, to: Moment) -> bool {
    let changed = lane.changed;
    let last = seen.at.time.max(to.time);
    if changed.revision > seen.revision
        && (seen.revision < changed.previous || changed.from <= last)
    {
        return true;
    }
    match (lane.at(seen.at), lane.at(to)) {
        (None, None) => false,
        (Some(then), Some(now)) if then.id == now.id => {
            seen.at.time != to.time
                && seen.at.time.min(to.time) < now.clip.end()
        }
        _ => true,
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
        scratch: &mut Scratch,
    );
    fn remove(&mut self, at: Location, id: ClipId);
    fn edit(
        &mut self,
        at: Location,
        id: ClipId,
        edit: &mut dyn FnMut(&mut Clip, &mut u64),
    );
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
    fn release(
        &mut self,
        at: Duration,
        world: &W,
        released: &mut Vec<ClipId>,
    );
    fn end(&self) -> Duration;
    fn is_at_rest_from(&self, at: Duration) -> bool;
}

impl<I: SubjectId, S: Clone + ThreadSafe> SourceStore<I, S> {
    fn lanes(&self) -> impl Iterator<Item = &Lane<S>> {
        let subjects = self.subjects.iter().flatten();
        subjects.flat_map(|subject| &subject.lanes)
    }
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

impl<I: SubjectId, S: Clone + ThreadSafe> SourceStore<I, S> {
    fn info_of(&self, lane: &Lane<S>, at: usize) -> Info {
        let placed = &lane.clips[at];
        Info {
            id: placed.id,
            clip: placed.clip,
            order: placed.order,
            field: self.fields[lane.field].field,
            taken_over_at: lane
                .clips
                .get(at + 1)
                .map(|next| next.clip.start)
                .filter(|start| *start < placed.clip.end()),
        }
    }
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
            if subject.baseline.is_none() {
                subject.baseline =
                    world.get_source(subject.id.clone()).cloned();
                if subject.baseline.is_some() {
                    self.dirty.push(at);
                    is_new = true;
                }
            }
            subject.baseline.is_none()
        });
        Captured {
            is_new,
            is_missing: !self.new.is_empty(),
        }
    }

    fn bake(&mut self, revision: u64) {
        let mut todo = Todo::default();
        for at in self.dirty.drain(..) {
            let Some(subject) = &mut self.subjects[at] else {
                continue;
            };
            let mut lanes = subject.lanes.iter();
            if !lanes.any(|lane| lane.dirty_from.is_some()) {
                continue;
            }
            // Without a baseline it is dirty again once it has one.
            if subject.baseline.is_some() {
                subject.bake(revision, &mut todo);
                self.spans[at] = subject.span(revision);
            } else {
                self.spans[at].ends = subject.span(revision).ends;
            }
        }
    }

    fn sample(
        &self,
        seen: Option<Seen>,
        to: Moment,
        world: &mut W,
        scratch: &mut Scratch,
    ) {
        for (span, subject) in self.spans.iter().zip(&self.subjects) {
            if seen.is_some_and(|seen| span.is_still(seen, to)) {
                continue;
            }
            let Some(subject) = subject else { continue };
            let Some(baseline) = &subject.baseline else {
                continue;
            };
            subject.writes(seen, to, scratch);
            if scratch.writes.is_empty() {
                continue;
            }
            world.apply_source(subject.id.clone(), |source| {
                for &(_, nr) in &scratch.writes {
                    let lane = &subject.lanes[nr];
                    match lane.at(to) {
                        Some(placed) => placed.body.write(
                            &placed.clip,
                            to.time,
                            source,
                        ),
                        None => {
                            let field = &self.fields[lane.field];
                            field.lens.copy(baseline, source);
                        }
                    }
                }
            });
        }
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
        edit: &mut dyn FnMut(&mut Clip, &mut u64),
    ) {
        let (subject, lane) = (at.subject as usize, at.lane as usize);
        self.dirty.push(subject);
        if let Some(subject) = &mut self.subjects[subject] {
            let lane = &mut subject.lanes[lane];
            if let Some(mut placed) = lane.remove(id) {
                edit(&mut placed.clip, &mut placed.order);
                lane.insert(placed);
            }
        }
    }

    fn info(&self, at: Location, id: ClipId) -> Option<Info> {
        let subject = self.subjects[at.subject as usize].as_ref()?;
        let lane = &subject.lanes[at.lane as usize];
        let at =
            lane.clips.iter().position(|placed| placed.id == id)?;
        Some(self.info_of(lane, at))
    }

    fn for_each(&self, call: &mut dyn FnMut(Info)) {
        for lane in self.lanes() {
            for at in 0..lane.clips.len() {
                call(self.info_of(lane, at));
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
                .partition_point(|placed| placed.clip.start <= at);
            if let Some(first) = lane.clips.get(kept) {
                lane.mark_dirty(first.clip.start);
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
                .partition_point(|placed| placed.clip.start <= at);
            let running = lane.clips[..started].last_mut();
            if let Some(placed) =
                running.filter(|placed| at < placed.clip.end())
            {
                placed.clip.stops_at = Some(at);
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
        let subjects = self.subjects.iter_mut();
        for (span, subject) in self.spans.iter_mut().zip(subjects) {
            if span.starts > at {
                continue;
            }
            if let Some(subject) = subject {
                subject.forget_before(at, forgotten);
                *span = subject.span(span.revision);
            }
        }
    }

    fn release(
        &mut self,
        at: Duration,
        world: &W,
        released: &mut Vec<ClipId>,
    ) {
        Store::<W>::forget_before(self, at, released);
        for nr in 0..self.subjects.len() {
            let Some(subject) = &mut self.subjects[nr] else {
                continue;
            };
            if subject.baseline.is_none() {
                continue;
            }
            let lanes = &mut subject.lanes;
            let is_done = lanes.iter().all(|l| l.clips.is_empty());
            if is_done
                || world.get_source(subject.id.clone()).is_none()
            {
                let id = subject.id.clone();
                released.extend(self.remove_subject(&id));
            } else if self.spans[nr].starts > at {
                subject.baseline = None;
                for lane in lanes {
                    lane.mark_dirty(Duration::ZERO);
                }
                self.new.push(nr);
            }
        }
    }

    fn end(&self) -> Duration {
        if self.dirty.is_empty() {
            let ends = self.spans.iter().map(|span| span.ends);
            return ends.max().unwrap_or_default();
        }
        self.lanes()
            .filter_map(|lane| lane.clips.last())
            .map(|placed| placed.clip.end_of_one_round())
            .max()
            .unwrap_or_default()
    }

    fn is_at_rest_from(&self, at: Duration) -> bool {
        let mut last = self.lanes().filter_map(|l| l.clips.last());
        last.all(|placed| placed.clip.end() <= at)
    }
}
