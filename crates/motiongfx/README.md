# MotionGfx

[![License](https://img.shields.io/badge/license-MIT%2FApache-blue.svg)](https://github.com/voxell-tech/motiongfx#license)
[![Crates.io](https://img.shields.io/crates/v/motiongfx.svg)](https://crates.io/crates/motiongfx)
[![Downloads](https://img.shields.io/crates/d/motiongfx.svg)](https://crates.io/crates/motiongfx)
[![Docs](https://docs.rs/motiongfx/badge.svg)](https://docs.rs/motiongfx/latest/motiongfx/)
[![CI](https://github.com/voxell-tech/motiongfx/workflows/CI/badge.svg)](https://github.com/voxell-tech/motiongfx/actions)
[![Discord](https://img.shields.io/discord/442334985471655946.svg?label=&logo=discord&logoColor=ffffff&color=7389D8&labelColor=6A7EC2)](https://discord.gg/Mhnyp6VYEQ)

[**MotionGfx**](https://motiongfx.voxell.dev) is a backend-agnostic motion graphics framework. It
provides a modular foundation for procedural animations.

## Key Features

- **Backend agnostic**: Works with any rendering backend.
- **Procedural**: Write animations with code - loops, functions,
  logic.
- **A function of time**: What a timeline shows depends on the moment
  and on nothing else. Play it forward, backward or from the middle;
  every viewer sees the same.
- **Always open**: Clips are added, moved and removed while a timeline
  plays. A new clip takes over its field from where the field is, at
  the speed it has.
- **Any type**: Animate any field of any type, found by its
  [path](https://github.com/voxell-tech/field_path).
- **Batteries included**: Packed with springs and common easing and
  interpolation functions.

## Quick Start

```rust
use motiongfx::prelude::*;

// A world is where you hold all your animatable subjects.
struct World(Vec<f32>);

// Teach `motiongfx` how to read and write `f32` subjects from `World`.
impl SubjectSource<usize, f32> for World {
    fn get_source(&self, id: usize) -> Option<&f32> {
        self.0.get(id)
    }

    fn apply_source<R>(
        &mut self,
        id: usize,
        f: impl FnOnce(&mut f32) -> R,
    ) -> Option<R> {
        self.0.get_mut(id).map(f)
    }
}

let mut world = World(vec![0.0]);

// Animate subject 0 from what it is to 10 more, in a second.
let up = act(0, path!(f32), by(10.0)).play(s(1));
let mut timeline = Timeline::from(up);

// Show it at t = 0.5.
let mut playhead = Playhead::new();
timeline.apply(playhead.seek(ms(500)), &mut world);

assert_eq!(world.0[0], 5.0);
```

## Creating your first animation

### The World

Think of a **world** as a container for everything you want to
animate. Each item inside it (called a **subject**) has an ID so
`motiongfx` can find it. To connect your world to `motiongfx`,
implement `SubjectSource` with two methods, as above: one to read a
subject by ID, and one to write to it.

Because of Rust's orphan rule, `SubjectSource` must be implemented on
a type local to your crate. If you cannot own the type directly, wrap
it in a newtype.

### Clips

An **act** says what to animate: a field of a subject, and what it
becomes. Give it a motion to get a **fragment**, which holds the
**clip**:

```rust
# use motiongfx::prelude::*;
# #[derive(Clone)] struct Ball { y: f32, radius: f32 }
# struct World(Ball);
# impl SubjectSource<u8, Ball> for World {
#     fn get_source(&self, _: u8) -> Option<&Ball> { Some(&self.0) }
#     fn apply_source<R>(
#         &mut self, _: u8, f: impl FnOnce(&mut Ball) -> R,
#     ) -> Option<R> { Some(f(&mut self.0)) }
# }
# let ball = 0;
let rise: Fragment<World> = act(ball, path!(Ball.y), to(30.0))
    .with_ease(ease::quad::ease_out)
    .play(ms(600));

// As long as the spring takes.
let settle: Fragment<World> =
    act(ball, path!(Ball.y), to(140.0)).spring(Spring::BOUNCY);

// Any function of the value it starts from.
let pulse: Fragment<World> =
    act(ball, path!(Ball.radius), |radius: &f32| radius * 1.2)
        .with_repeat(Repeat::forever().alternating())
        .play(ms(400));
```

### Fragments

Fragments are put together into larger ones:

| | |
|---|---|
| `[a, b].ord_chain()` | `b` plays after `a`. |
| `[a, b].ord_all()` | Together, done when both are. |
| `[a, b].ord_any()` | Together, done when either is. |
| `[a, b].ord_flow(ms(50))` | `b` starts 50 ms after `a` does. |

`Fragment::silent(s(1))` is a pause.

### The Timeline

A `Timeline` holds the clips of any number of fragments and what they
make of every field. It keeps a copy of each subject as it was before
anything moved it, so it can be changed at any time, in a world that
it is moving:

```rust
# use motiongfx::prelude::*;
# struct World(f32);
# impl SubjectSource<u8, f32> for World {
#     fn get_source(&self, _: u8) -> Option<&f32> { Some(&self.0) }
#     fn apply_source<R>(
#         &mut self, _: u8, f: impl FnOnce(&mut f32) -> R,
#     ) -> Option<R> { Some(f(&mut self.0)) }
# }
# let mut world = World(0.0);
# let mut playhead = Playhead::new();
let x_to = |x| act(0, path!(f32), to(x)).play::<World>(s(1));

let mut timeline = Timeline::from(x_to(10.0));
timeline.apply(playhead.seek(ms(500)), &mut world);
assert_eq!(world.0, 5.0);

// Somewhere else instead, from where it is now.
let ids = timeline.insert(ms(500), x_to(0.0));
timeline.apply(playhead.seek(s(1)), &mut world);
assert_eq!(world.0, 2.5);

// Or not after all.
timeline.remove(ids[0]);
timeline.apply(&mut playhead, &mut world);
assert_eq!(world.0, 10.0);
```

One rule says what happens when two clips move the same field: **a
clip has its field until the next one starts**. That one takes over
from the value the field has then, and at the speed it has: springs
always do, and so do curves that start at rest, like `ease_in_out`. A
curve that starts moving, like `linear`, has a speed of its own. A
field and its parts are one in this: a clip on `position.x` takes
over that part of what a clip on `position` moves.

### The Playhead

A `Playhead` is where one viewer is, and there can be many. `seek`
goes anywhere; `advance` and `rewind` go on and back.

A timeline can have stops, where playheads rest until they are sent
on, like the slides of a talk:

```rust
# use motiongfx::prelude::*;
# type World = ();
# let (title, first_point) =
#     (Fragment::<World>::silent(s(1)), Fragment::silent(s(1)));
let timeline = Timeline::from_sections([title, first_point]);

let mut playhead = Playhead::new();
playhead.advance(&timeline, s(5));
assert_eq!(playhead.time(), s(1));

playhead.enter_section(&timeline, 1, SectionEnd::Start);
playhead.advance(&timeline, s(5));
assert_eq!(playhead.time(), s(2));
```

### Live

For motion that is decided as it happens, a `LiveTimeline` is a
timeline with a present. What was shown stays as it was: clips are
added from now on, and only what has not started is taken back. So
someone who joins later sees the same past, and so does a recording:

```rust
# use motiongfx::prelude::*;
# struct World(f32);
# impl SubjectSource<u8, f32> for World {
#     fn get_source(&self, _: u8) -> Option<&f32> { Some(&self.0) }
#     fn apply_source<R>(
#         &mut self, _: u8, f: impl FnOnce(&mut f32) -> R,
#     ) -> Option<R> { Some(f(&mut self.0)) }
# }
# let mut world = World(0.0);
# let mut playhead = Playhead::new();
let mut live = LiveTimeline::<World>::new();
live.cue(act(0, path!(f32), to(10.0)).spring(Spring::SNAPPY));

// Every frame.
live.advance(ms(16));
live.apply(&mut playhead, &mut world);

// Changed its mind on the way: goes back without a jolt.
live.cue(act(0, path!(f32), to(0.0)).spring(Spring::SNAPPY));

// A session of hours stays small.
live.forget_all_but(s(60));
```

### In a simulation

An app with a state of its own, which it saves, sends to others or
goes back to, has no use for a second one in a timeline. It keeps the
`Clip` that has a value now and that clip's `Transition`: together
they are the value at any time from its start on, and all that the
next clip has to know to take over. The feature `serde` is for writing
it down, and with the feature `deterministic`
the results are the same on every platform, bit by bit.

## Officially Supported Backends

- [Bevy MotionGfx](https://crates.io/crates/bevy_motiongfx)

## Join the community!

You can join us on the [Voxell discord server](https://discord.gg/Mhnyp6VYEQ).

## Inspirations and Similar Projects

- [Motion Canvas](https://motioncanvas.io/)
- [Manim](https://www.manim.community/)

## License

`motiongfx` is dual-licensed under either:

- MIT License ([LICENSE-MIT](../../LICENSE-MIT) or [http://opensource.org/licenses/MIT](http://opensource.org/licenses/MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or [http://www.apache.org/licenses/LICENSE-2.0](http://www.apache.org/licenses/LICENSE-2.0))

This means you can select the license you prefer!
This dual-licensing approach is the de-facto standard in the Rust ecosystem and there are [very good reasons](https://github.com/bevyengine/bevy/issues/2373) to include both.
