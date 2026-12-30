//! A world of cards, and the names a scene has for what they are.

#![allow(dead_code)]

use std::collections::HashMap;
use std::time::Duration;

use motiongfx::prelude::*;
use motiongfx_scene::prelude::*;
use serde_json::Value;

pub mod random;

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub at: [f32; 2],
    pub opacity: f32,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct World(pub HashMap<String, Card>);

impl World {
    pub fn new() -> Self {
        let card = Card {
            at: [0.0, 0.0],
            opacity: 1.0,
            text: "Hello".into(),
        };
        let names = ["title", "point", "logo"];
        Self(names.map(|name| (name.into(), card.clone())).into())
    }
}

impl SubjectSource<SubjectName, Card> for World {
    fn get_source(&self, id: SubjectName) -> Option<&Card> {
        self.0.get(&*id)
    }

    fn apply_source<R>(
        &mut self,
        id: SubjectName,
        f: impl FnOnce(&mut Card) -> R,
    ) -> Option<R> {
        self.0.get_mut(&*id).map(f)
    }
}

pub fn registry() -> SceneRegistry<World> {
    let mut registry = SceneRegistry::new();
    let at = Field::with(path!(Card.at), |a, b, t| {
        [0, 1].map(|nr| f32::interp(&a[nr], &b[nr], t))
    });
    let at = at.with_by(|at, by| [at[0] + by[0], at[1] + by[1]]);
    registry
        .add_field("at", at)
        .add_field(
            "opacity",
            Field::new(path!(Card.opacity)).additive(),
        )
        .add_field("text", Field::step(path!(Card.text)));
    registry
}

pub fn scene(json: Value) -> Scene {
    serde_json::from_value(json).unwrap()
}

/// A world that was just made, at a moment of the scene.
pub fn world_at(scene: &Scene, time: Duration) -> World {
    let mut world = World::new();
    let mut timeline = SceneTimeline::new(scene, &registry());
    timeline.apply(Playhead::new().seek(time), &mut world);
    world
}
