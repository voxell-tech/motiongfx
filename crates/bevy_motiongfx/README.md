# Bevy MotionGfx

[![License](https://img.shields.io/badge/license-MIT%2FApache-blue.svg)](https://github.com/voxell-tech/motiongfx#license)
[![Crates.io](https://img.shields.io/crates/v/bevy_motiongfx.svg)](https://crates.io/crates/bevy_motiongfx)
[![Downloads](https://img.shields.io/crates/d/bevy_motiongfx.svg)](https://crates.io/crates/bevy_motiongfx)
[![Docs](https://docs.rs/bevy_motiongfx/badge.svg)](https://docs.rs/bevy_motiongfx/latest/bevy_motiongfx/)
[![CI](https://github.com/voxell-tech/motiongfx/workflows/CI/badge.svg)](https://github.com/voxell-tech/motiongfx/actions)
[![Discord](https://img.shields.io/discord/442334985471655946.svg?label=&logo=discord&logoColor=ffffff&color=7389D8&labelColor=6A7EC2)](https://discord.gg/Mhnyp6VYEQ)

An integration of the
[MotionGfx](https://github.com/voxell-tech/motiongfx) crate for the
[Bevy](https://bevyengine.org) game engine.

## Usage

### Initialization

The `BevyMotionGfxPlugin` must be added for timelines to play.

```rust,no_run
use bevy::prelude::*;
use bevy_motiongfx::BevyMotionGfxPlugin;

App::new()
    .add_plugins((DefaultPlugins, BevyMotionGfxPlugin))
    // Add systems here...
    .run();
```

### Create Animations

A `BevyTimeline` on an entity plays right away. For a more thorough
walkthrough on timelines, read the
[MotionGfx docs](https://docs.rs/motiongfx/latest/motiongfx).

```rust
use bevy::prelude::*;
use bevy_motiongfx::prelude::*;

fn slide(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let material =
        materials.add(StandardMaterial::from_color(Srgba::BLUE));
    let entity = commands
        .spawn((
            Transform::from_xyz(-3.0, 0.0, 0.0),
            MeshMaterial3d(material.clone()),
        ))
        .id();

    commands.spawn(BevyTimeline::new(
        [
            // A component of an entity.
            act(entity, path!(Transform.translation.x), by(6.0))
                .play(s(1)),
            // An asset, by its untyped id.
            act(
                material.id().untyped(),
                path!(StandardMaterial.base_color),
                to(Srgba::RED.into()),
            )
            .play(s(1)),
        ]
        .ord_all(),
    ));
}
```

The entity also has a `Player`, which says whether it plays, how fast
and by which clock (`Player::recording(60)` goes frame by frame), and a
`BevyPlayhead`, which says where it is. When the player comes to rest at
the end of a section by itself, the entity gets a `SectionEnded` event.

### Motion in a Game

What a game decides as it goes is cued on `LiveMotion`, from any
system. A cue can come at any time: it takes over from what moves the
field, at the speed it has. What has come to rest is free for the game
to move.

```rust
use bevy::prelude::*;
use bevy_motiongfx::prelude::*;

#[derive(Component)]
struct Selected;

fn grow(
    selected: On<Add<Selected>>,
    mut motion: ResMut<LiveMotion>,
) {
    let scale = path!(Transform.scale);
    let larger = act(selected.entity, scale, to(Vec3::splat(1.2)));
    motion.cue(larger.spring(Spring::BOUNCY));
}

fn shrink(
    selected: On<Remove<Selected>>,
    mut motion: ResMut<LiveMotion>,
) {
    let scale = path!(Transform.scale);
    let normal = act(selected.entity, scale, to(Vec3::ONE));
    motion.cue(normal.spring(Spring::SMOOTH));
}
```

### Scenes

With the `scene` feature, `BevyScene` plays a `.mgx.json` file: a
[scene](https://docs.rs/motiongfx_scene) that people and agents write.
Give the entities it moves a `SceneSubject` with the name they have in
it. `BevySceneRegistry` holds the fields that scenes can move; those of
`Transform` are there. A scene plays on where it is when its file
changes, and says in the log what is wrong with it. For a mark with an
event, such as a sound to play, the entity gets a `MarkReached` event.

A scene in it is another file, by its path as an asset. If it is played
with the subject `door`, the entity that is a `leaf` in that file has the
name `door/leaf`.

## Version Matrix

What changed from 0.5 to 0.6, and what to write instead, is in
[MIGRATING.md](../../MIGRATING.md).

| Bevy    | MotionGfx  | Bevy MotionGfx  |
| ------- | ---------- | --------------- |
| 0.20    | 0.6        | 0.6             |
| 0.20    | 0.5        | 0.5             |
| 0.19    | 0.3 - 0.4  | 0.3 - 0.4       |
| 0.18    | 0.2        | 0.2             |
| 0.17    | 0.1        | 0.1             |

## Join the community!

You can join us on the [Voxell discord server](https://discord.gg/Mhnyp6VYEQ).

## License

`bevy_motiongfx` is dual-licensed under either:

- MIT License ([LICENSE-MIT](../../LICENSE-MIT) or [http://opensource.org/licenses/MIT](http://opensource.org/licenses/MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or [http://www.apache.org/licenses/LICENSE-2.0](http://www.apache.org/licenses/LICENSE-2.0))

This means you can select the license you prefer!
This dual-licensing approach is the de-facto standard in the Rust ecosystem and there are [very good reasons](https://github.com/bevyengine/bevy/issues/2373) to include both.

