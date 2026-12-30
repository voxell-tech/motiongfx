//! Saying what moves: an [`Act`] is an action on a field of a subject.
//! Playing it makes a [`Fragment`].

use alloc::boxed::Box;
use core::time::Duration;

use field_path::field::UntypedField;
use field_path::lens::Lens;
use field_path::path::Path;
use motiongfx_interp::ease::{self, EaseFn};
use motiongfx_interp::interpolation::{InterpFn, Interpolation};
use motiongfx_interp::spring::Spring;

use crate::ThreadSafe;
use crate::clip::{Clip, ClipId, Motion, Repeat};
use crate::fragment::Fragment;
use crate::lane::{Placed, TypedBody};
use crate::store::{Location, SourceStore};
use crate::subject::SubjectId;
use crate::timeline::Timeline;
use crate::world::SubjectSource;

/// Returns a field's last value from its first.
pub trait Action<T>: ThreadSafe + Fn(&T) -> T {}

impl<T, U> Action<T> for U where U: ThreadSafe + Fn(&T) -> T {}

/// The action that goes to `value`.
pub fn to<T: Clone + ThreadSafe>(value: T) -> impl Action<T> {
    move |_| value.clone()
}

/// The action that goes `delta` further.
pub fn by<T>(delta: T) -> impl Action<T>
where
    T: Clone + ThreadSafe + core::ops::Add<Output = T>,
{
    move |first| first.clone() + delta.clone()
}

/// An action on a field, to be given its time with [`Self::play`] or
/// [`Self::spring`].
pub struct Act<I, S, T, F> {
    subject: I,
    path: Path<S, T>,
    action: F,
    interp: InterpFn<T>,
    ease: EaseFn,
    repeat: Repeat,
}

/// Animates the field at `path` of `subject` to what `action` returns
/// for the value it has when it starts.
pub fn act<I, S, T, M, F>(
    subject: I,
    path: Path<S, T>,
    action: F,
) -> Act<I, S, T, F>
where
    T: Interpolation<M>,
    F: Action<T>,
{
    act_with(subject, path, action, T::interp)
}

/// Like [`act`], with a value that jumps at the clip's end: for what
/// has nothing in between.
pub fn act_step<I, S, T, F>(
    subject: I,
    path: Path<S, T>,
    action: F,
) -> Act<I, S, T, F>
where
    T: Clone,
    F: Action<T>,
{
    fn step<T: Clone>(first: &T, last: &T, t: f32) -> T {
        if t < 1.0 { first.clone() } else { last.clone() }
    }
    act_with(subject, path, action, step)
}

/// Like [`act`], with an interpolation of its own.
pub fn act_with<I, S, T, F>(
    subject: I,
    path: Path<S, T>,
    action: F,
    interp: InterpFn<T>,
) -> Act<I, S, T, F>
where
    F: Action<T>,
{
    Act {
        subject,
        path,
        action,
        interp,
        ease: ease::linear,
        repeat: Repeat::ONCE,
    }
}

impl<I, S, T, F> Act<I, S, T, F> {
    /// The curve it follows when it is [played](Self::play).
    pub fn with_ease(mut self, ease: EaseFn) -> Self {
        self.ease = ease;
        self
    }

    pub fn with_interp(mut self, interp: InterpFn<T>) -> Self {
        self.interp = interp;
        self
    }

    pub fn with_repeat(mut self, repeat: Repeat) -> Self {
        self.repeat = repeat;
        self
    }
}

impl<I, S, T, F> Act<I, S, T, F>
where
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    F: Action<T>,
{
    /// Takes `duration`, along its curve.
    pub fn play<W: SubjectSource<I, S> + 'static>(
        self,
        duration: Duration,
    ) -> Fragment<W> {
        let ease = self.ease;
        self.with_motion(Motion::Ease { duration, ease })
    }

    /// Goes there as `spring` does, for as long as that takes.
    pub fn spring<W: SubjectSource<I, S> + 'static>(
        self,
        spring: Spring,
    ) -> Fragment<W> {
        self.with_motion(Motion::Spring(spring))
    }

    pub fn with_motion<W: SubjectSource<I, S> + 'static>(
        self,
        motion: Motion,
    ) -> Fragment<W> {
        let clip = Clip {
            repeat: self.repeat,
            ..Clip::new(motion)
        };
        Fragment::single(
            clip,
            Box::new(TypedUnplaced {
                subject: self.subject,
                field: self.path.field.untyped(),
                lens: self.path.lens,
                body: TypedBody::new(
                    self.path,
                    self.action,
                    self.interp,
                ),
            }),
        )
    }
}

/// What a clip in a [`Fragment`] does, which knows its types.
pub(crate) trait Unplaced<W>: ThreadSafe {
    fn place(
        self: Box<Self>,
        timeline: &mut Timeline<W>,
        id: ClipId,
        order: u64,
        clip: Clip,
    ) -> Location;
}

struct TypedUnplaced<I, S, T, F> {
    subject: I,
    field: UntypedField,
    lens: Lens<S, T>,
    body: TypedBody<S, T, F>,
}

impl<W, I, S, T, F> Unplaced<W> for TypedUnplaced<I, S, T, F>
where
    W: SubjectSource<I, S> + 'static,
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    F: Action<T>,
{
    fn place(
        self: Box<Self>,
        timeline: &mut Timeline<W>,
        id: ClipId,
        order: u64,
        clip: Clip,
    ) -> Location {
        let (store, typed) = timeline.store::<I, S>();
        let (subject, lane) =
            typed.lane(self.subject, self.field, self.lens);
        SourceStore::place(
            typed,
            subject,
            lane,
            Placed {
                id,
                order,
                clip,
                body: Box::new(self.body),
            },
        );
        Location {
            store: store as u32,
            subject: subject as u32,
            lane: lane as u32,
        }
    }
}
