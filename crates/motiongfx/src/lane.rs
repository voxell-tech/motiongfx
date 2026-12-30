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
use crate::playhead::Moment;
use crate::transition::Transition;

/// What a clip does to a field of `S`, whatever the field's type.
pub(crate) trait Body<S>: ThreadSafe {
    /// Takes its first value from `source`, and works out its last.
    fn bake(&mut self, source: &S);
    /// Lets it start at a speed: where the field was a little before.
    fn lead_from(&mut self, before: &S);
    /// And where it would be a little after. `ahead` is how far the
    /// clip's lead is from the first, with the second at 1.
    fn lead_to(&mut self, after: &S, ahead: f32);
    /// Writes the value it has at `at` into `source`.
    fn write(&self, clip: &Clip, at: Duration, source: &mut S);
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

    fn lead_from(&mut self, before: &S) {
        if let Some(transition) = &mut self.transition {
            transition.lead = Some(self.lens.get_ref(before).clone());
        }
    }

    fn lead_to(&mut self, after: &S, ahead: f32) {
        let transition = self.transition.as_mut();
        if let Some(lead) = transition.and_then(|t| t.lead.as_mut()) {
            let after = self.lens.get_ref(after);
            *lead = (self.interp)(lead, after, ahead);
        }
    }

    fn write(&self, clip: &Clip, at: Duration, source: &mut S) {
        let Some(transition) = &self.transition else {
            return;
        };
        let value = transition.at(clip, at, self.interp);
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
    pub clip: Clip,
    pub body: Box<dyn Body<S>>,
}

impl<S> Placed<S> {
    pub fn key(&self) -> Key {
        (self.clip.start, self.order, self.id)
    }
}

/// The last change to what a lane's values are.
#[derive(Clone, Copy, Default)]
pub(crate) struct Changed {
    pub revision: u64,
    /// The revision before.
    pub previous: u64,
    /// The first moment whose value may be another now.
    pub from: Duration,
}

pub(crate) struct Lane<S> {
    /// Its number in the store.
    pub field: usize,
    /// By [`Placed::key`].
    pub clips: Vec<Placed<S>>,
    /// The other lanes of the subject with a part of the same field.
    pub aliases: Vec<usize>,
    /// Its clips from this moment on have to be baked.
    pub dirty_from: Option<Duration>,
    pub changed: Changed,
}

impl<S> Lane<S> {
    pub fn mark_dirty(&mut self, from: Duration) {
        self.dirty_from = Some(match self.dirty_from {
            Some(earlier) => earlier.min(from),
            None => from,
        });
    }

    /// The clip that has the field at `at`: the last one to start.
    pub fn at(&self, at: Moment) -> Option<&Placed<S>> {
        let started = self.clips.partition_point(|placed| {
            placed.clip.start < at.time
                || (placed.clip.start == at.time && !at.is_before)
        });
        self.clips[..started].last()
    }

    pub fn insert(&mut self, placed: Placed<S>) {
        self.mark_dirty(placed.clip.start);
        let at = self
            .clips
            .partition_point(|other| other.key() < placed.key());
        if self.clips.is_empty() {
            // Most have one, and many never get another.
            self.clips.reserve_exact(1);
        }
        self.clips.insert(at, placed);
    }

    pub fn remove(&mut self, id: ClipId) -> Option<Placed<S>> {
        let at =
            self.clips.iter().position(|placed| placed.id == id)?;
        let placed = self.clips.remove(at);
        self.mark_dirty(placed.clip.start);
        Some(placed)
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
