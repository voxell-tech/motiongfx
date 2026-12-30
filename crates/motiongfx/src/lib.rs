#![doc = include_str!("../README.md")]
#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]

extern crate alloc;

pub mod act;
mod blocks;
pub mod clip;
pub mod fragment;
mod lane;
pub mod live;
pub mod playhead;
mod store;
pub mod subject;
pub mod time;
pub mod timeline;
pub mod transition;
pub mod world;

pub use field_path;
pub use motiongfx_interp;

pub mod prelude {
    pub use field_path::path::Path;
    pub use motiongfx_interp::ease::{self, EaseFn};
    pub use motiongfx_interp::interpolation::{
        InterpFn, Interpolation,
    };
    pub use motiongfx_interp::spring::Spring;

    pub use crate::ThreadSafe;
    pub use crate::act::{
        Act, Action, act, act_step, act_with, by, to,
    };
    pub use crate::clip::{Clip, ClipId, Motion, Repeat};
    pub use crate::fragment::{Fragment, FragmentOrdering};
    pub use crate::live::LiveTimeline;
    pub use crate::path;
    pub use crate::playhead::{Moment, Playhead, SectionEnd};
    pub use crate::subject::SubjectId;
    pub use crate::time::{cs, ms, ns, s};
    pub use crate::timeline::{Marker, Timeline};
    pub use crate::transition::Transition;
    pub use crate::world::SubjectSource;
}

/// See [`field_path::path!`].
///
/// This macro just forwards the tokens to the mentioned macro.
///
/// ## Example
///
/// ```
/// use motiongfx::path;
///
/// struct Foo(u32);
///
/// let path = path!(Foo.0);
/// ```
#[macro_export]
macro_rules! path {
    ($($t:tt)*) => {
        $crate::field_path::path!($($t)*)
    };
}

/// Auto trait for types that implements [`Send`] + [`Sync`] +
/// `'static`.
pub trait ThreadSafe: Send + Sync + 'static {}

impl<T> ThreadSafe for T where T: Send + Sync + 'static {}
