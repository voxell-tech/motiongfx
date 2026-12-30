use bevy::prelude::*;
use bevy_motiongfx::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, BevyMotionGfxPlugin))
        .add_systems(Startup, (setup, build_timeline))
        // logs timeline complete
        .add_observer(log_complete)
        .run();
}

/// Spawns the camera and the directional light.
fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 0.0, 15.0),
    ));

    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(3.0, 10.0, 5.0)
            .looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn log_complete(ended: On<SectionEnded>) {
    if ended.is_last {
        info!("Timeline is complete");
    }
}

/// Creates the timeline and plays it.
fn build_timeline(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let cube_mat_handle =
        materials.add(StandardMaterial::from_color(Srgba::BLUE));
    let cube_mat_id = cube_mat_handle.id().untyped();
    // Spawns the cube.
    let cube_id = commands
        .spawn((
            Mesh3d(meshes.add(Cuboid::default())),
            MeshMaterial3d(cube_mat_handle),
            Transform::from_xyz(-3.0, 0.0, 0.0),
        ))
        .id();

    // Build the timeline.
    let track = [
        act(cube_id, path!(Transform.translation.x), by(6.0))
            .play(s(1)),
        act(
            cube_mat_id,
            path!(StandardMaterial.base_color),
            to(Srgba::RED.into()),
        )
        .play(s(1)),
    ]
    .ord_all();

    // Spawns the timeline and start playing.
    commands.spawn(BevyTimeline::new(track));
}
