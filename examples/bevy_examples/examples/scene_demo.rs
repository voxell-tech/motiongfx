//! Plays `assets/scenes/cube.mgx.json`. Change the file while it runs:
//! the scene goes on from where it is.

use bevy::prelude::*;
use bevy_motiongfx::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, BevyMotionGfxPlugin))
        .add_systems(Startup, setup)
        .add_systems(Update, play_again)
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 0.0, 15.0),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(3.0, 10.0, 5.0)
            .looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        // What the scene calls it.
        SceneSubject::new("cube"),
        Mesh3d(meshes.add(Cuboid::default())),
        MeshMaterial3d(
            materials.add(StandardMaterial::from_color(Srgba::BLUE)),
        ),
        Transform::default(),
    ));
    commands
        .spawn(BevyScene::new(assets.load("scenes/cube.mgx.json")));
}

/// Space plays it again.
fn play_again(
    mut playhead: Single<&mut BevyPlayhead>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    if keys.just_pressed(KeyCode::Space) {
        playhead.seek(s(0));
    }
}
