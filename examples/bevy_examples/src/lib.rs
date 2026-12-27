use bevy::prelude::*;
use bevy_motiongfx::prelude::*;

/// Lets the keys move every timeline.
pub fn timeline_movement(
    mut players: Query<(
        &BevyTimeline,
        &mut BevyPlayhead,
        &mut Player,
    )>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
) {
    for (timeline, mut playhead, mut player) in &mut players {
        if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
            player.is_playing = false;
            playhead.advance(timeline, time.delta());
        }

        if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
            player.is_playing = false;
            playhead.rewind(timeline, time.delta());
        }

        if keys.just_pressed(KeyCode::Space) {
            let is_back = keys.pressed(KeyCode::ShiftLeft);
            player.speed = if is_back { -1.0 } else { 1.0 };
            player.is_playing = true;
        }

        if keys.just_pressed(KeyCode::Escape) {
            player.is_playing = false;
        }
    }
}
