#![doc = include_str!("../README.md")]
#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod branch;
pub mod edit;
pub mod layout;
pub mod motions;
pub mod names;
pub mod nested;
pub mod node;
mod order;
pub mod registry;
pub mod scene;
#[cfg(feature = "schemars")]
mod schema;
pub mod timeline;

/// How to write a scene and change it, for people and for agents: a
/// text to give to whoever does that without looking at this code.
///
#[doc = include_str!("../FORMAT.md")]
pub const FORMAT: &str = include_str!("../FORMAT.md");

pub mod prelude {
    pub use crate::branch::Branch;
    pub use crate::edit::{Edit, EditError, Place, Restore};
    pub use crate::layout::{Layout, Placed, Problem};
    pub use crate::motions::Motions;
    pub use crate::names::{Ids, NodeId, SubjectName};
    pub use crate::nested::Library;
    pub use crate::node::{Kind, MotionSpec, Node, RepeatSpec};
    pub use crate::registry::{Field, SceneRegistry};
    pub use crate::scene::Scene;
    pub use crate::timeline::{Mark, SceneTimeline};
}

pub use motiongfx;
pub use serde_json;
