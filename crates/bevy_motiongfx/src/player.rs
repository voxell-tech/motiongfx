//! Timelines on entities, and what plays them.

use core::time::Duration;

use bevy_app::prelude::*;
use bevy_derive::{Deref, DerefMut};
use bevy_ecs::change_detection::DetectChangesMut as _;
use bevy_ecs::component::Mutable;
use bevy_ecs::prelude::*;
use bevy_time::prelude::*;
use motiongfx::prelude::*;

use crate::MotionGfxSystems;
use crate::world::BevyWorld;

pub(crate) struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        add_playable::<BevyTimeline>(app);
    }
}

/// Lets a [`Player`] play entities with a `T`.
pub(crate) fn add_playable<T: Playable>(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            advance::<T>.in_set(MotionGfxSystems::Advance),
            apply::<T>.in_set(MotionGfxSystems::Apply),
        ),
    );
}

/// What a [`Player`] can play.
pub(crate) trait Playable:
    Component<Mutability = Mutable> + Default
{
    fn timeline(&self) -> &Timeline<BevyWorld>;
    fn apply(
        &mut self,
        playhead: &mut Playhead,
        world: &mut BevyWorld,
    );

    /// Says what a [`Player`] on `entity` has reached, playing on from
    /// one time to another.
    fn say_reached(
        &mut self,
        _entity: Entity,
        _from: Duration,
        _to: Duration,
        _commands: &mut Commands,
    ) {
    }
}

/// A [`Timeline`] that a [`Player`] on its entity plays, from the
/// start and right away if it does not say otherwise.
///
/// It can be changed at any time.
#[derive(Component, Default, Deref, DerefMut)]
#[require(BevyPlayhead, Player)]
pub struct BevyTimeline(pub Timeline<BevyWorld>);

impl BevyTimeline {
    pub fn new(timeline: impl Into<Timeline<BevyWorld>>) -> Self {
        Self(timeline.into())
    }
}

impl Playable for BevyTimeline {
    fn timeline(&self) -> &Timeline<BevyWorld> {
        &self.0
    }

    fn apply(
        &mut self,
        playhead: &mut Playhead,
        world: &mut BevyWorld,
    ) {
        self.0.apply(playhead, world);
    }
}

/// Where in its timeline an entity is.
#[derive(Component, Default, Deref, DerefMut)]
pub struct BevyPlayhead(pub Playhead);

/// Moves the [`BevyPlayhead`] of its entity. It rests at the end of
/// every section until something else moves it on
/// ([`Playhead::enter_section`]).
#[derive(Component, Debug, Clone)]
pub struct Player {
    pub is_playing: bool,
    /// 1 is as fast as the timeline says; below 0 it plays backward.
    /// Infinity is at the end of the section at once, and what is no
    /// number is 0.
    pub speed: f64,
    pub clock: Clock,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            is_playing: true,
            speed: 1.0,
            clock: Clock::Time,
        }
    }
}

impl Player {
    pub fn paused() -> Self {
        Self {
            is_playing: false,
            ..Self::default()
        }
    }

    /// Plays one frame of a recording after another, however long each
    /// takes to make.
    pub fn recording(fps: u32) -> Self {
        Self {
            clock: Clock::Frames { fps, frame: 0 },
            ..Self::default()
        }
    }

    pub fn with_speed(mut self, speed: f64) -> Self {
        self.speed = speed;
        self
    }
}

/// What time a [`Player`] goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    /// Bevy's [`Time`].
    Time,
    /// The frames that were played, at so many a second.
    Frames { fps: u32, frame: u64 },
}

impl Clock {
    /// How much later it is than when it was asked last.
    fn tick(&mut self, time: &Time) -> Duration {
        match self {
            Self::Time => time.delta(),
            Self::Frames { fps, frame } => {
                // From the count, so that nothing adds up over a long
                // recording.
                let fps = *fps;
                let at = |frame| match fps {
                    0 => Duration::ZERO,
                    fps => s(frame) / fps,
                };
                *frame += 1;
                at(*frame) - at(*frame - 1)
            }
        }
    }
}

/// A [`Player`] has come to rest at the end of a section, or, playing
/// backward, at its start.
///
/// The last section has no end while something in the timeline repeats
/// forever.
#[derive(EntityEvent, Debug, Clone, Copy)]
pub struct SectionEnded {
    pub entity: Entity,
    pub section: usize,
    pub end: SectionEnd,
    /// Whether it is the end, or the start, of the whole timeline.
    pub is_last: bool,
}

fn advance<T: Playable>(
    mut commands: Commands,
    mut players: Query<(
        Entity,
        &mut T,
        &mut BevyPlayhead,
        &mut Player,
    )>,
    time: Res<Time>,
) {
    for (entity, mut playable, mut playhead, mut player) in
        &mut players
    {
        if !player.is_playing {
            continue;
        }
        let by = player.clock.tick(&time).as_secs_f64()
            * player.speed.abs();
        // Any speed there is can be too fast for a time.
        let by = Duration::try_from_secs_f64(by).unwrap_or({
            match by > 0.0 {
                true => Duration::MAX,
                false => Duration::ZERO,
            }
        });
        if by.is_zero() {
            continue;
        }
        let timeline = playable.timeline();
        let before = playhead.moment();
        let (end, is_at_end) = if player.speed > 0.0 {
            let was_at_end = playhead.is_at_section_end(timeline);
            playhead.advance(timeline, by);
            let is_at_end = playhead.is_at_section_end(timeline);
            (SectionEnd::End, is_at_end && !was_at_end)
        } else {
            playhead.rewind(timeline, by);
            let section = playhead.section(timeline);
            let start = Moment::after(timeline.section(section).0);
            let now = playhead.moment();
            (SectionEnd::Start, now == start && before != start)
        };
        let ended = is_at_end.then(|| {
            let section = playhead.section(timeline);
            let last = match end {
                SectionEnd::Start => 0,
                SectionEnd::End => timeline.stops().count(),
            };
            SectionEnded {
                entity,
                section,
                end,
                is_last: section == last,
            }
        });
        playable.bypass_change_detection().say_reached(
            entity,
            before.time,
            playhead.time(),
            &mut commands,
        );
        if let Some(ended) = ended {
            commands.trigger(ended);
        }
    }
}

/// Timelines can move anything in the world, so each is taken out of
/// it while it does.
fn apply<T: Playable>(
    world: &mut World,
    entities: &mut QueryState<Entity, (With<T>, With<BevyPlayhead>)>,
    playables: &mut QueryState<(&mut T, &mut BevyPlayhead)>,
) {
    let entities =
        entities.iter(world).collect::<alloc::vec::Vec<_>>();
    for entity in entities {
        let Ok((mut playable, mut playhead)) =
            playables.get_mut(world, entity)
        else {
            continue;
        };
        let mut taken = (
            core::mem::take(playable.bypass_change_detection()),
            core::mem::take(playhead.bypass_change_detection()),
        );
        taken.0.apply(&mut taken.1, BevyWorld::from_mut(world));
        if let Ok((mut playable, mut playhead)) =
            playables.get_mut(world, entity)
        {
            *playable.bypass_change_detection() = taken.0;
            *playhead.bypass_change_detection() = taken.1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_recording_does_not_drift() {
        let time = Time::default();
        for fps in [0, 3, 24, 30, 60] {
            let mut clock = Clock::Frames { fps, frame: 0 };
            let hour = u64::from(fps) * 3600;
            let ticks = (0..hour).map(|_| clock.tick(&time));
            let expected = if fps == 0 { 0 } else { 3600 };
            assert_eq!(ticks.sum::<Duration>(), s(expected));
        }
    }
}
