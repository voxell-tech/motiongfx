# Migrating

## From 0.5 to 0.6

The timeline, the scene format and the Bevy backend are new. A timeline
is a function of time that can change while it plays, so there is no
builder, registry or baking to keep in step with it.

### Building a timeline

```rust,ignore
// 0.5
let mut registry = Registry::new();
let mut b = registry.create_builder::<World>();
let track = [
    b.act(ball, path!(Ball.x), |x| x + 10.0).play(s(1)),
    b.act(ball, path!(Ball.x), |_| 0.0).play(s(1)),
]
.ord_chain()
.compile();
let mut timeline = b.compile(track);
timeline.bake_actions(&registry, &world);
```

```rust
# use bevy_motiongfx::prelude::*;
# use bevy::prelude::Transform as Ball;
# type World = BevyWorld;
# let mut world = bevy::prelude::World::new();
# let ball = world.spawn(Ball::default()).id();
# let world = BevyWorld::from_mut(&mut world);
// 0.6
let clips: Fragment<World> = [
    act(ball, path!(Ball.translation.x), by(10.0)).play(s(1)),
    act(ball, path!(Ball.translation.x), to(0.0)).play(s(1)),
]
.ord_chain();
let mut timeline = Timeline::from(clips);
let mut playhead = Playhead::new();
timeline.apply(playhead.seek(ms(500)), world);
```

| 0.5 | 0.6 |
|---|---|
| `Registry`, `TimelineBuilder` | Not needed. |
| `b.act(..)`, `b.act_step(..)` | `act(..)`, `act_step(..)` |
| `b.act_builder(..).with_interp(..)` | `act_with(..)`, with the interpolation as the last argument |
| `\|x\| x + 6.0`, `\|_\| 10.0` | The same, or `by(6.0)`, `to(10.0)`. A closure for `act` can need its type: `\|x: &f32\| x + 6.0`. |
| `b.unact(id)` | Leave the fragment out, or `timeline.remove(id)`. |
| `TrackFragment`, `TrackOrdering` | `Fragment`, `FragmentOrdering` |
| `fragment.compile()`, `b.compile(track)` | `Timeline::from(fragment)` |
| `b.compile([intro, outro])`, `TrackList` | `Timeline::from_sections([intro, outro])` |
| `bake_actions`, `queue_actions`, `sample_queued_actions` | `timeline.apply(&mut playhead, &mut world)` |
| `set_target_time`, `advance_time`, `rewind_time` | `Playhead::seek`, `advance`, `rewind` |
| `set_target_track` | `Playhead::enter_section` |
| `curr_time`, `curr_index` | `Playhead::time`, `section` |
| `is_track_end`, `is_complete` | `Playhead::is_at_section_end`, `is_at_end` |
| `ActionId` | `ClipId`, which `Timeline::insert` returns |
| `conflicts()`, the `diagnostics` feature | `PlacedClip::taken_over_at`, see below. |
| `time::Range` | Gone. |
| The `tracing` feature | Gone. Take it out of `features` in your `Cargo.toml`. |

One thing plays in another way than before, without an error: two clips
on the same field at the same time. The one that was written first was
dropped. Now a clip has its field until the next one starts, and that
one takes over from where the field is. `Timeline::clips` says of each
clip when that is. If its curve starts at rest, like `ease_in_out`, or
if it is a spring, it also goes on at the speed the field has there. One
clip after another, as in a chain, plays as it did.

### Bevy

```rust,ignore
// 0.5
fn play(mut commands: Commands, mut motiongfx: ResMut<MotionGfxManager>) {
    let mut b = motiongfx.create_builder();
    let track = b
        .act(entity, path!(Transform.translation.x), |x| x + 6.0)
        .play(s(1))
        .compile();
    let timeline = b.compile(track);
    commands.spawn((
        motiongfx.add_timeline(timeline),
        RealtimePlayer::new().with_playing(true).with_time_scale(2.0),
    ));
}

fn on_complete(done: Query<Entity, Added<TimelineComplete>>) {}
```

```rust
# use bevy::prelude::*;
# use bevy_motiongfx::prelude::*;
# #[derive(Component)] struct Cube;
// 0.6
fn play(mut commands: Commands, cube: Single<Entity, With<Cube>>) {
    let x = path!(Transform.translation.x);
    commands
        .spawn((
            BevyTimeline::new(act(*cube, x, by(6.0)).play(s(1))),
            Player::default().with_speed(2.0),
        ))
        .observe(|ended: On<SectionEnded>| {
            if ended.is_last { /* .. */ }
        });
}
```

| 0.5 | 0.6 |
|---|---|
| `MotionGfxManager`, `TimelineId` | `BevyTimeline` is a component. |
| `RealtimePlayer` | `Player`, which **plays by default**: `Player::paused()` does not. |
| `with_time_scale` | `with_speed` |
| `FixedRatePlayer::new(60)` | `Player::recording(60)` |
| `PassivePlayer` | `Player::paused()`, and `seek` the `BevyPlayhead` of the entity |
| `TimelineComplete` | The event `SectionEnded`, with `is_last`. It comes when a player comes to rest by itself, and not after a `seek`. |
| `MotionGfxSystems::Controller` | `MotionGfxSystems::Advance` |
| `MotionGfxSystems::Sample` | `MotionGfxSystems::Apply` |
| The features `tracing` and `diagnostics` | Gone. |

A timeline ends when its entity is despawned. For motion that a game
decides as it goes, there is `LiveMotion`.

### Scenes

A `.mgx.ron` scene of 0.5 cannot be read, and nothing converts it: write
it anew as `.mgx.json`.
[`FORMAT.md`](https://github.com/voxell-tech/motiongfx/blob/main/crates/motiongfx_scene/FORMAT.md)
is the whole format on a page.

| 0.5 | 0.6 |
|---|---|
| `Stage`, `Subject`, `FieldSeed` | `stage`: fields by the names of their subjects |
| `Block`, `Combinator` | A node of kind `chain`, `all` or `flow`, and now also `any` |
| `Node::action(ActionCmd { .. })` | A node of kind `act` |
| `Node::draft` | A node of kind `pause`, with a `name` |
| `ValuePool` and its ids | Values are where they are used. |
| `Op`, `register_op` | `to` and `by`. `Field::additive` lets a field have `by`. |
| `SceneBackend` | A `SubjectSource<SubjectName, S>` for your world |
| `register_field` | `SceneRegistry::add_field` |
| `Scene::compile` | `SceneTimeline::new`, and `update` when the scene changes |
| `SceneError` | `SceneTimeline::problems`: the rest plays. |
| `MotionGfxScene`, a manager and a player | `BevyScene`, which plays the asset `MotionScene` |
| `BackendRegistry` | The resource `BevySceneRegistry` |
| `EntityUid` | `SceneSubject` |
