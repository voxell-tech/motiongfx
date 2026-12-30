<p align="center">
  <img src="assets/logo/motiongfx-logo-dark.svg#gh-dark-mode-only" alt="MotionGfx" width="160">
  <img src="assets/logo/motiongfx-logo-light.svg#gh-light-mode-only" alt="MotionGfx" width="160">
</p>

# MotionGfx

[![License](https://img.shields.io/badge/license-MIT%2FApache-blue.svg)](https://github.com/voxell-tech/motiongfx#license)
[![Crates.io](https://img.shields.io/crates/v/motiongfx.svg)](https://crates.io/crates/motiongfx)
[![Downloads](https://img.shields.io/crates/d/motiongfx.svg)](https://crates.io/crates/motiongfx)
[![Docs](https://docs.rs/motiongfx/badge.svg)](https://docs.rs/motiongfx/latest/motiongfx/)
[![CI](https://github.com/voxell-tech/motiongfx/workflows/CI/badge.svg)](https://github.com/voxell-tech/motiongfx/actions)
[![Discord](https://img.shields.io/discord/442334985471655946.svg?label=&logo=discord&logoColor=ffffff&color=7389D8&labelColor=6A7EC2)](https://discord.gg/Mhnyp6VYEQ)

[**MotionGfx**](https://motiongfx.voxell.dev) is a backend-agnostic motion graphics creation framework.
Free and open-source forever.

https://github.com/user-attachments/assets/3f49367d-6163-449d-9f5a-581436443eb2

## Features

- **Backend agnostic**: MotionGfx describes what changes and leaves
  drawing to the backend.
- **Just code**: Animations are plain Rust, built with loops,
  functions and variables.
- **Or a document**: A scene can be a file that people and agents
  change together while it plays.
- **A function of time**: Play at any speed, in either direction, or
  jump to any frame without re-simulating.
- **Always open**: Change a timeline while it plays. What starts takes
  over from what runs, at the speed it has.
- **Batteries included**: Springs and common easing and interpolation
  functions are built in.

## Example

```rust
// Move a ball up, then back down.
let bounce = [
    act(ball, path!(Ball.y), to(30.0))
        .with_ease(ease::quad::ease_out)
        .play(ms(600)),
    act(ball, path!(Ball.y), to(140.0))
        .with_ease(ease::quad::ease_in)
        .play(ms(600)),
]
.ord_chain();
let mut timeline = Timeline::from(bounce);
```

<p align="center">
  <img src="assets/example.webp" alt="A ball rises with an ease-out, then falls with an ease-in.">
</p>

## Where Next

- [Website](https://motiongfx.voxell.dev): guides and live demos.
- [`motiongfx`](crates/motiongfx): the core crate, with a full
  walkthrough.
- [`motiongfx_scene`](crates/motiongfx_scene): animations as
  documents.
- [`bevy_motiongfx`](crates/bevy_motiongfx): the Bevy backend.
- [Migrating](MIGRATING.md): from 0.5 to 0.6.
- [Moxie](https://github.com/voxell-tech/moxie): a visual editor for
  MotionGfx.

## Performance

What users do with timelines is measured in
[`benches/timeline`](crates/motiongfx/benches/timeline), from the
first frame to clips that change while they play.

```sh
cargo bench -p motiongfx                      # what everything costs
cargo bench -p motiongfx -- "all move"        # only some of it
cargo bench -p motiongfx -- --against main    # better or worse than a commit
cargo bench -p motiongfx -- --against 0.5     # or than that release
cargo bench -p motiongfx -- --help            # JSON, and more
cargo bench -p benchmark                      # scenes, and frames of a Bevy app
```

It takes about a minute, and a few for a comparison, as the other
version is built first. Both are run in turn, and compared by what the
computer cannot disturb: instructions, allocations and bytes stay the
same however busy it is. Cycles are compared as well, as only they
have the time that memory takes, but only a large difference counts.
It fails if anything became worse. On Linux the counters need
`kernel.perf_event_paranoid` at 2 or less.

What has to stay exactly so, such as that a frame allocates nothing,
is in [`cost.rs`](crates/motiongfx/tests/cost.rs) with the other
tests.

## Inspirations and Similar Projects

- [Motion Canvas](https://motioncanvas.io/)
- [Manim](https://www.manim.community/)

## License

`motiongfx` is dual-licensed under either:

- MIT License ([LICENSE-MIT](LICENSE-MIT) or
  [http://opensource.org/licenses/MIT](http://opensource.org/licenses/MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  [http://www.apache.org/licenses/LICENSE-2.0](http://www.apache.org/licenses/LICENSE-2.0))

This means you can select the license you prefer! This dual-licensing
approach is the de-facto standard in the Rust ecosystem and there are
[very good reasons](https://github.com/bevyengine/bevy/issues/2373) to
include both.
