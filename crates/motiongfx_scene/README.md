# MotionGfx Scene

[![License](https://img.shields.io/badge/license-MIT%2FApache-blue.svg)](https://github.com/voxell-tech/motiongfx#license)
[![Crates.io](https://img.shields.io/crates/v/motiongfx_scene.svg)](https://crates.io/crates/motiongfx_scene)
[![Downloads](https://img.shields.io/crates/d/motiongfx_scene.svg)](https://crates.io/crates/motiongfx_scene)
[![Docs](https://docs.rs/motiongfx_scene/badge.svg)](https://docs.rs/motiongfx_scene/latest/motiongfx_scene/)
[![CI](https://github.com/voxell-tech/motiongfx/workflows/CI/badge.svg)](https://github.com/voxell-tech/motiongfx/actions)
[![Discord](https://img.shields.io/discord/442334985471655946.svg?label=&logo=discord&logoColor=ffffff&color=7389D8&labelColor=6A7EC2)](https://discord.gg/Mhnyp6VYEQ)

**MotionGfx Scene** is an animation as a document: people and agents
write it, change it together while it plays, and it is played by
[MotionGfx](https://crates.io/crates/motiongfx).

- **Made to be written.** Fields, subjects and springs go by their
  names, values are where they are used, and what is not said has a
  sensible default. [`FORMAT.md`](FORMAT.md) says all of it on one
  page, and is `motiongfx_scene::FORMAT` in the code: give it to an
  agent.
- **Made to be changed by several at once.** A scene is a map of small
  values with no list in it, so changes to different things never get
  in each other's way, whatever keeps the copies together.
- **Always plays.** Any JSON object is a scene. What comes of two
  changes can make no sense, such as a group inside itself, and so can
  what somebody writes. Then the rest plays, and
  [`SceneTimeline::problems`] says what does not and why. Nothing that
  is in the file is lost: it is written back as it was.
- **Plays on.** A [`SceneTimeline`] takes up a change where it is, and
  touches only the clips that are different.
- **Made of others.** A scene can play other scenes, on whatever they
  are to move there: [`Scene::expanded`].

With the feature `schemars` a [`Scene`] has a JSON Schema, for editors
and for agents that are held to one.

## Playing one

The app says once which fields scenes can move. A scene names its
subjects by a [`SubjectName`], so that is what the world finds them by:

```rust
use motiongfx::prelude::*;
use motiongfx_scene::prelude::*;

#[derive(Clone)]
struct Card { x: f32, opacity: f32 }

struct World(Card);

impl SubjectSource<SubjectName, Card> for World {
    fn get_source(&self, id: SubjectName) -> Option<&Card> {
        (&*id == "title").then_some(&self.0)
    }

    fn apply_source<R>(
        &mut self,
        id: SubjectName,
        f: impl FnOnce(&mut Card) -> R,
    ) -> Option<R> {
        (&*id == "title").then(|| f(&mut self.0))
    }
}

let mut registry = SceneRegistry::new();
registry
    // `additive` lets a scene say `by` as well as `to`.
    .add_field("x", Field::new(path!(Card.x)).additive())
    .add_field("opacity", Field::new(path!(Card.opacity)));

let mut scene: Scene = serde_json::from_str(r#"{
    "stage": { "title": { "opacity": 0 } },
    "nodes": {
        "intro": { "kind": "all" },
        "fade": {
            "kind": "act", "in": "intro", "order": "a",
            "subject": "title", "field": "opacity", "to": 1,
            "motion": { "secs": 1, "ease": "linear" }
        }
    }
}"#).unwrap();

let mut world = World(Card { x: 0.0, opacity: 1.0 });
let mut timeline = SceneTimeline::new(&scene, &registry);
let mut playhead = Playhead::new();
timeline.apply(playhead.seek(ms(500)), &mut world);
assert_eq!(world.0.opacity, 0.5);

// Someone adds to it while it plays.
let slide = Branch::act("title", "x").by(10).ease(1.0, "linear");
let intro = Some("intro".into());
scene.insert(intro, None, slide, &mut Ids::new(1)).unwrap();
timeline.update(&scene, &registry);
timeline.apply(&mut playhead, &mut world);
assert_eq!(world.0.x, 5.0);
```

A mark can have an event for the app, such as a sound to play. Those
that a playhead has reached are in [`SceneTimeline::marks_between`].

## Changing one

[`Scene::apply`] makes an [`Edit`], which can come as JSON from
anywhere. It returns the edit that takes it back, or says why it makes
no sense:

```rust
# use motiongfx_scene::prelude::*;
# let mut scene = Scene::default();
# let mut ids = Ids::new(1);
let edit: Edit = serde_json::from_str(r#"{
    "edit": "insert",
    "node": { "kind": "act", "subject": "title", "field": "x" }
}"#).unwrap();
let refused = scene.apply(edit, &mut ids).unwrap_err();
assert!(refused.to_string().ends_with("it has neither `to` nor `by`"));
```

A session where several work at once keeps the scene in whatever it
keeps everything else in: each property of each node is a value of its
own. Give each of them [`Ids`] with a number of their own, so they
never call two nodes the same.

## Looking at one

[`Layout::outline`] is the scene as a text, with the time of
everything and what is wrong. [`SceneTimeline::value_at`] is what a
field is at any moment, without showing it. With these an agent can
check its work without looking at a picture:

```text
   0.00 -   1.24  chain `intro`
   0.00 -   0.40    act `title-in`: title opacity to 1, {"secs":0.4}
   0.00 -   0.93    act `logo-in`, -0.4 s: logo x by 9, bouncy
   0.93 -   1.43    pause `x7wk3m9q` "the logo goes here"
```

[`Layout::outline`]: layout::Layout::outline
[`SceneTimeline`]: timeline::SceneTimeline
[`SceneTimeline::marks_between`]: timeline::SceneTimeline::marks_between
[`SceneTimeline::problems`]: timeline::SceneTimeline::problems
[`SceneTimeline::value_at`]: timeline::SceneTimeline::value_at
[`SubjectName`]: names::SubjectName
[`Scene::apply`]: scene::Scene::apply
[`Scene::expanded`]: scene::Scene::expanded
[`Scene`]: scene::Scene
[`Edit`]: edit::Edit
[`Ids`]: names::Ids

## Join the community!

You can join us on the [Voxell discord server](https://discord.gg/Mhnyp6VYEQ).

## License

`motiongfx_scene` is dual-licensed under either:

- MIT License ([LICENSE-MIT](../../LICENSE-MIT) or [http://opensource.org/licenses/MIT](http://opensource.org/licenses/MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](../../LICENSE-APACHE) or [http://www.apache.org/licenses/LICENSE-2.0](http://www.apache.org/licenses/LICENSE-2.0))

This means you can select the license you prefer!
This dual-licensing approach is the de-facto standard in the Rust ecosystem and there are [very good reasons](https://github.com/bevyengine/bevy/issues/2373) to include both.
