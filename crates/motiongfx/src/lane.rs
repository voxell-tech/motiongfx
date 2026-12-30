//! One field of one subject: its clips in the order they take over
//! from each other, and what each does to the field.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::time::Duration;

use field_path::lens::Lens;
use field_path::path::Path;
use motiongfx_interp::interpolation::InterpFn;

use crate::ThreadSafe;
use crate::act::Action;
use crate::clip::{Clip, ClipId};
use crate::playhead::{Moment, Seen, Still};
use crate::transition::Transition;

/// What a clip does to a field of `S`, whatever the field's type.
pub(crate) trait Body<S>: ThreadSafe {
    /// Takes its first value from `source`, and works out its last.
    fn bake(&mut self, source: &S);
    /// Lets it start at a speed, which would take it to where it is in
    /// `source`.
    fn lead_to(&mut self, source: &S);
    /// Lets it start at the speed it has, with a lead that is `to`
    /// ahead and not `from`.
    fn move_lead(&mut self, from: Duration, to: Option<Duration>);
    /// Writes the value it has at `at` into `source`.
    fn write(&self, clip: &Clip, at: Duration, source: &mut S);
    /// Writes where the speed it has at `at` would take it in `by`, if
    /// it has one.
    fn write_ahead(
        &self,
        clip: &Clip,
        at: Duration,
        by: Duration,
        source: &mut S,
    );
}

pub(crate) struct TypedBody<S, T, F> {
    lens: Lens<S, T>,
    action: F,
    interp: InterpFn<T>,
    transition: Option<Transition<T>>,
}

impl<S, T, F> TypedBody<S, T, F> {
    pub fn new(
        path: Path<S, T>,
        action: F,
        interp: InterpFn<T>,
    ) -> Self {
        Self {
            lens: path.lens,
            action,
            interp,
            transition: None,
        }
    }
}

impl<S, T, F> Body<S> for TypedBody<S, T, F>
where
    S: ThreadSafe,
    T: Clone + ThreadSafe,
    F: Action<T>,
{
    fn bake(&mut self, source: &S) {
        let first = self.lens.get_ref(source).clone();
        self.transition = Some(Transition {
            to: (self.action)(&first),
            from: first,
            lead: None,
        });
    }

    fn lead_to(&mut self, source: &S) {
        if let Some(transition) = &mut self.transition {
            transition.lead = Some(self.lens.get_ref(source).clone());
        }
    }

    fn move_lead(&mut self, from: Duration, to: Option<Duration>) {
        let Some(transition) = &mut self.transition else {
            return;
        };
        let lead = transition.lead.take().zip(to);
        transition.lead = lead.map(|(lead, to)| {
            let times = to.as_secs_f32() / from.as_secs_f32();
            (self.interp)(&transition.from, &lead, times)
        });
    }

    fn write(&self, clip: &Clip, at: Duration, source: &mut S) {
        let Some(transition) = &self.transition else {
            return;
        };
        let value = transition.at(clip, at, self.interp);
        *self.lens.get_mut(source) = value;
    }

    fn write_ahead(
        &self,
        clip: &Clip,
        at: Duration,
        by: Duration,
        source: &mut S,
    ) {
        let Some(transition) = &self.transition else {
            return;
        };
        let value = transition
            .ahead(clip, at, by, self.interp)
            .unwrap_or_else(|| transition.at(clip, at, self.interp));
        *self.lens.get_mut(source) = value;
    }
}

/// Copies a field from one `S` to another, whatever the field's type.
pub(crate) trait CopyField<S>: ThreadSafe {
    fn copy(&self, from: &S, to: &mut S);
}

impl<S: 'static, T: Clone + 'static> CopyField<S> for Lens<S, T>
where
    Lens<S, T>: ThreadSafe,
{
    fn copy(&self, from: &S, to: &mut S) {
        *self.get_mut(to) = self.get_ref(from).clone();
    }
}

/// The order in which clips take over from each other: when they
/// start, then their order, then which was added first.
pub(crate) type Key = (Duration, u64, ClipId);

/// A clip in its place on a lane.
pub(crate) struct Placed<S> {
    pub id: ClipId,
    /// Of two clips that start together, the one with the higher
    /// order takes over from the other.
    pub order: u64,
    clip: Clip,
    /// [`Clip::end`], which every frame asks for.
    end: Duration,
    pub body: Box<dyn Body<S>>,
}

impl<S: 'static> Placed<S> {
    pub fn new(
        id: ClipId,
        order: u64,
        clip: Clip,
        body: Box<dyn Body<S>>,
    ) -> Self {
        Self {
            id,
            order,
            clip,
            end: clip.end(),
            body,
        }
    }

    pub fn clip(&self) -> &Clip {
        &self.clip
    }

    pub fn set_clip(&mut self, clip: Clip) {
        self.clip = clip;
        self.end = clip.end();
    }

    pub fn start(&self) -> Duration {
        self.clip.start
    }

    pub fn end(&self) -> Duration {
        self.end
    }

    /// [`Clip::end_of_one_round`].
    pub fn end_of_one_round(&self) -> Duration {
        match self.clip.repeat.times {
            Some(_) => self.end,
            None => self.clip.end_of_one_round(),
        }
    }

    /// The first moment at which it has its last value.
    pub fn rests_from(&self) -> Moment {
        Moment::after(self.start()).max(Moment::before(self.end))
    }

    pub fn key(&self) -> Key {
        (self.clip.start, self.order, self.id)
    }

    /// Changes it without a look at what it takes over from.
    pub fn change(&mut self, clip: Clip) {
        let (old, new) =
            (self.clip.motion.lead(), clip.motion.lead());
        if let Some(old) = old.filter(|_| old != new) {
            self.body.move_lead(old, new);
        }
        self.set_clip(clip);
    }

    /// Writes the value it has at `at` into `source`.
    pub fn write(&self, at: Duration, source: &mut S) {
        self.body.write(&self.clip, at, source);
    }

    /// Writes where the speed it has at `at` would take it in `by`, if
    /// it has one.
    pub fn write_ahead(
        &self,
        at: Duration,
        by: Duration,
        source: &mut S,
    ) {
        self.body.write_ahead(&self.clip, at, by, source);
    }
}

/// A lane to write, with the clip that has it, if one has started.
#[derive(Clone, Copy)]
pub(crate) struct Write {
    pub lane: usize,
    pub clip: Option<usize>,
}

/// The last change to what a lane's values are.
#[derive(Clone, Copy, Default)]
pub(crate) struct Changed {
    pub revision: u64,
    /// The revision before.
    pub previous: u64,
    /// The first moment whose value may be another now, as a
    /// [`Still::count`].
    pub from: u64,
}

/// Another lane with a part of the same field.
#[derive(Clone, Copy)]
pub(crate) struct Alias {
    pub lane: u32,
    /// Whether all of the field is in that lane's.
    pub is_whole: bool,
}

pub(crate) struct Lane<S> {
    /// Its number in the store.
    pub field: u32,
    /// Whether what its first clip took over from is forgotten. The
    /// clip keeps the value and the speed that it started with.
    pub is_settled: bool,
    /// Whether none of its clips had started when its subject was
    /// released: the world moves the field.
    pub is_free: bool,
    /// By [`Placed::key`].
    pub clips: Vec<Placed<S>>,
    /// The other lanes of the subject with a part of the same field.
    pub aliases: Vec<Alias>,
    /// Its clips from this moment on have to be baked.
    pub dirty_from: Option<Duration>,
    pub changed: Changed,
    /// Who has seen it before this [`Still::count`] and not since has
    /// something else in the field than what is left of what it was.
    pub forgotten: u64,
}

impl<S: 'static> Lane<S> {
    pub fn aliases(&self) -> impl Iterator<Item = usize> + '_ {
        self.aliases.iter().map(|alias| alias.lane as usize)
    }

    pub fn mark_dirty(&mut self, from: Duration) {
        self.dirty_from = Some(match self.dirty_from {
            Some(earlier) => earlier.min(from),
            None => from,
        });
    }

    /// The number of the clip that has the field at `at`: the last one
    /// to start.
    pub fn nr_at(&self, at: Moment) -> Option<usize> {
        let started = if at.is_before {
            self.clips.partition_point(|p| p.start() < at.time)
        } else {
            self.clips.partition_point(|p| p.start() <= at.time)
        };
        started.checked_sub(1)
    }

    pub fn at(&self, at: Moment) -> Option<&Placed<S>> {
        self.nr_at(at).map(|nr| &self.clips[nr])
    }

    /// When the clip after this one starts, the first one for `None`.
    fn next_start(&self, nr: Option<usize>) -> Option<Duration> {
        let next = nr.map_or(0, |nr| nr + 1);
        self.clips.get(next).map(Placed::start)
    }

    /// From when until when its value is what it is at `at`. `nr` is
    /// the clip that has it then.
    pub fn still(&self, nr: Option<usize>, at: Moment) -> Still {
        let from = match nr.map(|nr| &self.clips[nr]) {
            Some(placed) if at.time < placed.end() => {
                return Still::NEVER;
            }
            Some(placed) => placed.rests_from(),
            None => Moment::before(Duration::ZERO),
        };
        let until = self.next_start(nr).map(Moment::after);
        Still::new(from, until)
    }

    /// The same if nothing is seen of that clip since `covered`.
    pub fn still_covered(
        &self,
        nr: Option<usize>,
        covered: Duration,
    ) -> Still {
        let until = self.next_start(nr).map(Moment::after);
        Still::new(Moment::after(covered), until)
    }

    /// Whether its value at `to` can be another than what was written
    /// last. `nr` is the clip that has it at `to`.
    pub fn has_moved(
        &self,
        nr: Option<usize>,
        seen: Seen,
        to: Moment,
    ) -> bool {
        self.is_another(nr, seen, to)
            || nr.is_some_and(|nr| {
                seen.at.time != to.time
                    && seen.at.time.min(to.time)
                        < self.clips[nr].end()
            })
    }

    /// Whether what was written last is of another clip than `nr`, or
    /// was before a change to it.
    pub fn is_another(
        &self,
        nr: Option<usize>,
        seen: Seen,
        to: Moment,
    ) -> bool {
        let changed = self.changed;
        if changed.revision > seen.revision
            && (seen.revision < changed.previous
                || Still::count(seen.at.max(to))
                    .is_none_or(|last| changed.from <= last))
        {
            return true;
        }
        if self.forgotten > 0
            && Still::count(seen.at)
                .is_some_and(|at| at < self.forgotten)
        {
            return true;
        }
        let was_started = nr.is_none_or(|nr| {
            seen.at.has_started(self.clips[nr].start())
        });
        let was_over = self
            .next_start(nr)
            .is_some_and(|at| seen.at.has_started(at));
        !was_started || was_over
    }

    pub fn insert(&mut self, placed: Placed<S>) {
        self.mark_dirty(placed.start());
        let at = self
            .clips
            .partition_point(|other| other.key() < placed.key());
        if self.clips.is_empty() {
            // Nobody has seen what it is before its first clip.
            self.mark_dirty(Duration::ZERO);
            // Most have one, and many never get another.
            self.clips.reserve_exact(1);
        }
        self.is_settled &= at > 0;
        self.clips.insert(at, placed);
    }

    pub fn remove(&mut self, id: ClipId) -> Option<Placed<S>> {
        let at = self.position(id)?;
        self.is_settled &= at > 0;
        let placed = self.clips.remove(at);
        self.mark_dirty(placed.start());
        Some(placed)
    }

    fn position(&self, id: ClipId) -> Option<usize> {
        self.clips.iter().position(|placed| placed.id == id)
    }

    /// Moves a clip to where its key says, from where it was with
    /// another one. Returns whether that is somewhere else.
    fn sort(&mut self, at: usize) -> bool {
        let key = self.clips[at].key();
        let (before, [_, after @ ..]) = self.clips.split_at(at)
        else {
            return false;
        };
        let first = before.partition_point(|p| p.key() < key);
        let last = at + after.partition_point(|p| p.key() < key);
        self.clips[first..=at].rotate_right(1);
        self.clips[at..=last].rotate_left(1);
        // Who is first now has not taken over from what is forgotten.
        self.is_settled &= first > 0 || last == 0;
        first < at || at < last
    }

    pub fn edit(
        &mut self,
        id: ClipId,
        edit: &mut dyn FnMut(&mut Clip),
    ) {
        let Some(at) = self.position(id) else {
            return;
        };
        let placed = &mut self.clips[at];
        let mut clip = *placed.clip();
        let start = clip.start;
        edit(&mut clip);
        if self.is_settled && at == 0 {
            placed.change(clip);
        } else {
            placed.set_clip(clip);
        }
        self.sort(at);
        self.mark_dirty(start.min(clip.start));
    }

    /// Changes what its clips make of the field only if that puts it
    /// before or after another one.
    pub fn set_order(&mut self, id: ClipId, to: u64) {
        let Some(at) = self.position(id) else {
            return;
        };
        self.clips[at].order = to;
        let start = self.clips[at].start();
        // It can be so on another lane.
        if self.sort(at) || !self.aliases.is_empty() {
            self.mark_dirty(start);
        }
    }
}

/// Whether two field paths have a part in common: one leads to the
/// other, or they are the same. The whole source is `""`.
pub(crate) fn is_aliasing(a: &str, b: &str) -> bool {
    let (short, long) =
        if a.len() <= b.len() { (a, b) } else { (b, a) };
    long.strip_prefix(short)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_aliases_its_parts_and_not_its_neighbours() {
        for (a, b) in [
            ("", ".translation.x"),
            (".translation", ".translation.x"),
            (".translation", ".translation"),
        ] {
            assert!(is_aliasing(a, b) && is_aliasing(b, a));
        }
        assert!(!is_aliasing(".translation.x", ".translation.y"));
        assert!(!is_aliasing(".scale", ".scale_factor"));
    }
}
