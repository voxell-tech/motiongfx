use bevy::camera::Hdr;
use bevy::color::palettes;
use bevy::prelude::*;
use bevy_motiongfx::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, BevyMotionGfxPlugin))
        .add_systems(Startup, (setup, spawn_timeline))
        .add_systems(Update, slide_movement)
        .run();
}

fn spawn_timeline(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    const X_OFFSET: f32 = 2.0;

    // Spawn 3d models.
    let cube_mat_handle = materials.add(
        StandardMaterial::from_color(palettes::tailwind::LIME_200),
    );
    let cube_mat_id = cube_mat_handle.id().untyped();
    let cube = commands
        .spawn((
            Mesh3d(meshes.add(Cuboid::default())),
            Transform::default().with_scale(Vec3::splat(0.0)),
            MeshMaterial3d(cube_mat_handle),
        ))
        .id();

    let sphere = commands
        .spawn((
            Mesh3d(meshes.add(Sphere::default())),
            Transform::default()
                .with_translation(Vec3::X * X_OFFSET)
                .with_scale(Vec3::splat(0.0)),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: palettes::tailwind::CYAN_300.into(),
                ..default()
            })),
        ))
        .id();

    // Build the timeline.
    // Generate slide sequences.
    let slide0 = act(cube, path!(Transform.scale), to(Vec3::ONE))
        .with_ease(ease::cubic::ease_out)
        .play(s(1));

    let slide1 = [
        [
            act(cube, path!(Transform.translation.x), to(-X_OFFSET))
                .with_ease(ease::cubic::ease_out)
                .play(s(1)),
            act(
                cube_mat_id,
                path!(StandardMaterial.base_color),
                to(palettes::tailwind::ZINC_700.into()),
            )
            .with_ease(ease::cubic::ease_out)
            .play(s(1)),
        ]
        .ord_all(),
        act(sphere, path!(Transform.scale), to(Vec3::ONE))
            .with_ease(ease::cubic::ease_out)
            .play(s(1)),
    ]
    .ord_flow(cs(10));

    let timeline = Timeline::from_sections([slide0, slide1]);
    commands.spawn(BevyTimeline::new(timeline));
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera {
            clear_color: Color::BLACK.into(),
            ..default()
        },
        Camera3d::default(),
        Hdr,
        Transform::from_xyz(0.0, 0.0, 15.0),
    ));

    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(3.0, 10.0, 5.0)
            .looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn slide_movement(
    mut players: Query<(
        &BevyTimeline,
        &mut BevyPlayhead,
        &mut Player,
    )>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    for (timeline, mut playhead, mut player) in &mut players {
        let section = playhead.section(timeline);
        let start = timeline.section(section).0;
        let next = section + 1;
        let last = section.saturating_sub(1);

        if keys.just_pressed(KeyCode::ArrowRight) {
            playhead.enter_section(timeline, next, SectionEnd::Start);
            player.is_playing = false;
        }

        if keys.just_pressed(KeyCode::ArrowLeft) {
            playhead.enter_section(timeline, last, SectionEnd::Start);
            player.is_playing = false;
        }

        if keys.just_pressed(KeyCode::Space) {
            player.is_playing = true;
            let shift = [KeyCode::ShiftLeft, KeyCode::ShiftRight];
            if keys.any_pressed(shift) {
                player.speed = -1.0;
                if playhead.moment() == start.into() && section > 0 {
                    let end = SectionEnd::End;
                    playhead.enter_section(timeline, last, end);
                }
            } else {
                player.speed = 1.0;
                if playhead.is_at_section_end(timeline)
                    && !playhead.is_at_end(timeline)
                {
                    let start = SectionEnd::Start;
                    playhead.enter_section(timeline, next, start);
                }
            }
        }

        if keys.just_pressed(KeyCode::Escape) {
            player.is_playing = false;
        }
    }
}
