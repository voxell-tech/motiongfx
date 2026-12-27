//! Two actions on one `Transform` whose field paths overlap in memory
//! (`translation` and `translation.x`).
//!
//! - top cube: the two actions are chained, so they never overlap in
//!   time. `translation.x` starts from the `x`
//!   that `translation` left, so the motion is continuous.
//! - bottom cube: the `translation.x` action starts while
//!   `translation` still runs. It takes `x` over from where it is, at
//!   the speed it has, and the cube goes on rising.

use bevy::color::palettes::tailwind;
use bevy::prelude::*;
use bevy_examples::timeline_movement;
use bevy_motiongfx::prelude::*;

const START: Vec3 = Vec3::new(-6.0, 0.0, 0.0);

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, BevyMotionGfxPlugin))
        .add_systems(Startup, (setup, spawn_timeline))
        .add_systems(Update, (timeline_movement, loop_timeline))
        .run();
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Camera {
            clear_color: Color::from(tailwind::SLATE_900).into(),
            ..default()
        },
        AmbientLight {
            brightness: 400.0,
            ..default()
        },
        Transform::from_xyz(1.0, 1.0, 20.0)
            .looking_at(Vec3::new(1.0, 0.0, 0.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 6_000.0,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, 8.0)
            .looking_at(Vec3::ZERO, Vec3::Y),
    ));

    commands.spawn((
        Text::new(
            "top: translation, then translation.x goes on from it\n\
             bottom: translation.x takes over x while translation runs\n\
             space = play,  A/Left | D/Right = scrub",
        ),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(12.0),
            left: Val::Px(12.0),
            ..default()
        },
    ));
}

fn spawn_cube(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    lane_y: f32,
    color: Srgba,
) -> Entity {
    commands
        .spawn((
            Mesh3d(meshes.add(Cuboid::from_length(1.8))),
            MeshMaterial3d(
                materials.add(StandardMaterial::from_color(color)),
            ),
            Transform::from_translation(
                START + Vec3::new(0.0, lane_y, 0.0),
            ),
        ))
        .id()
}

fn spawn_timeline(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let compose = spawn_cube(
        &mut commands,
        &mut meshes,
        &mut materials,
        3.0,
        tailwind::LIME_300,
    );
    let conflict = spawn_cube(
        &mut commands,
        &mut meshes,
        &mut materials,
        -3.0,
        tailwind::ROSE_300,
    );

    let ease = ease::cubic::ease_in_out;

    // Top: chained, so no time overlap. `translation` lifts the cube,
    // then `translation.x` continues x from the composed position.
    let compose_track = [
        act(
            compose,
            path!(Transform.translation),
            to(START + Vec3::new(3.0, 6.0, 0.0)),
        )
        .with_ease(ease)
        .play(s(2)),
        act(
            compose,
            path!(Transform.translation.x),
            to(START.x + 10.0),
        )
        .with_ease(ease)
        .play(s(2)),
    ]
    .ord_chain();

    // Bottom: `translation.x` starts one second in, while
    // `translation` runs, and takes over `x` alone.
    let conflict_track = [
        act(
            conflict,
            path!(Transform.translation),
            to(START + Vec3::new(3.0, 6.0, 0.0)),
        )
        .with_ease(ease)
        .play(s(4)),
        act(
            conflict,
            path!(Transform.translation.x),
            to(START.x + 10.0),
        )
        .with_ease(ease)
        .play(s(3)),
    ]
    .ord_flow(s(1));

    let track = [compose_track, conflict_track].ord_all();

    commands.spawn(BevyTimeline::new(track));
}

fn loop_timeline(
    mut players: Query<(&BevyTimeline, &mut BevyPlayhead)>,
) {
    for (timeline, mut playhead) in &mut players {
        if playhead.is_at_end(timeline) {
            playhead.seek(s(0));
        }
    }
}
