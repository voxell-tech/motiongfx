//! A ball that goes where one clicks. Click again while it moves: it
//! takes the new way from where it is, at the speed it has.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_motiongfx::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, BevyMotionGfxPlugin))
        .add_systems(Startup, setup)
        .add_systems(Update, go_there)
        .run();
}

#[derive(Component)]
struct Ball;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    commands.spawn(Camera2d);
    commands.spawn((
        Ball,
        Mesh2d(meshes.add(Circle::new(30.0))),
        MeshMaterial2d(materials.add(Color::WHITE)),
        Transform::default(),
    ));
}

fn go_there(
    ball: Single<Entity, With<Ball>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut motion: ResMut<LiveMotion>,
) {
    let (camera, transform) = *camera;
    if buttons.just_pressed(MouseButton::Left)
        && let Some(cursor) = window.cursor_position()
        && let Ok(at) = camera.viewport_to_world_2d(transform, cursor)
    {
        let position = path!(Transform.translation);
        motion.cue(
            act(*ball, position, to(at.extend(0.0)))
                .spring(Spring::BOUNCY),
        );
    }
}
