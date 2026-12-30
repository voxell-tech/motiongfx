#![doc = include_str!("../README.md")]
#![no_std]

extern crate alloc;

use bevy_app::prelude::*;
use bevy_ecs::prelude::*;

pub mod interpolation;
pub mod live;
pub mod player;
pub mod world;

#[cfg(feature = "scene")]
pub mod scene;

pub mod prelude {
    pub use motiongfx::prelude::*;

    pub use crate::BevyMotionGfxPlugin;
    pub use crate::live::LiveMotion;
    pub use crate::player::{
        BevyPlayhead, BevyTimeline, Clock, Player, SectionEnded,
    };
    pub use crate::world::BevyWorld;

    #[cfg(feature = "scene")]
    pub use crate::scene::{
        BevyScene, BevySceneRegistry, MarkReached, MotionScene,
        SceneSubject,
    };
}

pub use motiongfx;
#[cfg(feature = "scene")]
pub use motiongfx_scene;

/// The code in the guide is tested.
#[cfg(doctest)]
#[doc = include_str!("../../../MIGRATING.md")]
struct Migrating;

pub struct BevyMotionGfxPlugin;

impl Plugin for BevyMotionGfxPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            PostUpdate,
            (
                MotionGfxSystems::Advance,
                #[cfg(not(feature = "transform"))]
                MotionGfxSystems::Apply,
                #[cfg(feature = "transform")]
                MotionGfxSystems::Apply.before(
                    bevy_transform::TransformSystems::Propagate,
                ),
            )
                .chain(),
        );
        app.add_plugins((player::PlayerPlugin, live::LivePlugin));
        #[cfg(feature = "scene")]
        app.add_plugins(scene::ScenePlugin);
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum MotionGfxSystems {
    /// Playheads go on.
    Advance,
    /// What timelines make of their fields is written.
    Apply,
}
