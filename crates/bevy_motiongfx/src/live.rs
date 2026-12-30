//! Motion that is decided as the game goes.

use bevy_app::prelude::*;
use bevy_derive::{Deref, DerefMut};
use bevy_ecs::prelude::*;
use bevy_time::prelude::*;
use motiongfx::prelude::*;

use crate::MotionGfxSystems;
use crate::world::BevyWorld;

pub(crate) struct LivePlugin;

impl Plugin for LivePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LiveMotion>().add_systems(
            PostUpdate,
            (
                advance.in_set(MotionGfxSystems::Advance),
                apply.in_set(MotionGfxSystems::Apply),
            ),
        );
    }
}

/// Moves anything from now on, from any system:
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_motiongfx::prelude::*;
/// # #[derive(Component)] struct Door;
/// fn open(door: Single<Entity, With<Door>>, mut motion: ResMut<LiveMotion>) {
///     let height = path!(Transform.translation.y);
///     motion.cue(act(*door, height, to(3.0)).spring(Spring::SMOOTH));
/// }
/// ```
///
/// A cue takes over from whatever moves the field, at the speed it
/// has, so it can come at any time. What has come to rest is free for
/// the game to move: the next cue goes from where it is then.
#[derive(Resource, Default, Deref, DerefMut)]
pub struct LiveMotion(pub LiveTimeline<BevyWorld>);

fn advance(mut motion: ResMut<LiveMotion>, time: Res<Time>) {
    motion.advance(time.delta());
}

fn apply(world: &mut World, mut playhead: Local<Playhead>) {
    world.resource_scope(|world, mut motion: Mut<LiveMotion>| {
        let world = BevyWorld::from_mut(world);
        motion.apply(&mut playhead, world);
        motion.release(world);
    });
}
