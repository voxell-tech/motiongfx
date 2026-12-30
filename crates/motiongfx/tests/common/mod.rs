//! Shared `World`/`Transform` fixture for integration tests.

#![allow(dead_code)]

use std::collections::HashMap;
use std::time::Duration;

use motiongfx::prelude::*;

pub mod model;

pub const CUBE: u32 = 0;
pub const BALL: u32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

impl Interpolation<()> for Vec3 {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        vec3(lerp(a.x, b.x), lerp(a.y, b.y), lerp(a.z, b.z))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Transform {
    pub translation: Vec3,
    pub scale: f32,
}

#[derive(Debug, Clone, Default)]
pub struct World {
    pub subjects: HashMap<u32, Transform>,
    /// How often a subject was written.
    pub writes: usize,
}

impl SubjectSource<u32, Transform> for World {
    fn get_source(&self, id: u32) -> Option<&Transform> {
        self.subjects.get(&id)
    }

    fn apply_source<R>(
        &mut self,
        id: u32,
        f: impl FnOnce(&mut Transform) -> R,
    ) -> Option<R> {
        self.writes += 1;
        self.subjects.get_mut(&id).map(f)
    }
}

pub fn world_starting_at(translation: Vec3) -> World {
    let transform = Transform {
        translation,
        scale: 1.0,
    };
    World {
        subjects: HashMap::from([
            (CUBE, transform),
            (BALL, transform),
        ]),
        writes: 0,
    }
}

/// Where the cube is at `time`, in a world that shows the timeline
/// from one moment to the next.
pub fn cube_at(
    timeline: &mut Timeline<World>,
    playhead: &mut Playhead,
    world: &mut World,
    time: Duration,
) -> Vec3 {
    timeline.apply(playhead.seek(time), world);
    world.subjects[&CUBE].translation
}

#[track_caller]
pub fn assert_near(a: f32, b: f32) {
    assert!((a - b).abs() < 2e-3, "{a} is not {b}");
}
