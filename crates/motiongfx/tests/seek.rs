//! Scrubbing the playhead: a seek can land anywhere, in either
//! direction, and the sampled state must match that instant exactly,
//! not whatever the timeline last happened to visit.

use core::time::Duration;

use motiongfx::prelude::*;
use motiongfx::track::delay;

mod common;
use common::{
    CUBE, Transform, Vec3, World, lerp_f32, lerp_vec3, sample_at,
    world_starting_at,
};

/// Two chained clips on the same field: jump to the end, then jump
/// straight back into the middle of the first one.
#[test]
fn backward_jump_resamples_an_earlier_clip() {
    let mut registry = Registry::new();
    let mut builder = registry.create_builder::<World>();

    let track = [
        builder
            .act_builder(CUBE, path!(Transform.translation), |_| {
                Vec3 {
                    x: 10.0,
                    ..Default::default()
                }
            })
            .with_interp(lerp_vec3)
            .play(s(2)),
        builder
            .act_builder(CUBE, path!(Transform.translation), |_| {
                Vec3 {
                    x: 20.0,
                    ..Default::default()
                }
            })
            .with_interp(lerp_vec3)
            .play(s(2)),
    ]
    .ord_chain();

    let mut timeline = builder.compile(track.compile());
    let mut world = world_starting_at(Vec3::default());
    timeline.bake_actions(&registry, &world);

    let end = sample_at(&registry, &mut timeline, &mut world, s(4));
    assert!((end.x - 20.0).abs() < 1e-3, "end.x = {}", end.x);

    // t = 1 sits halfway through the first clip: x should ease
    // 0 -> 10, landing at 5, not stay at the forward pass's 20.
    let back = sample_at(&registry, &mut timeline, &mut world, s(1));
    assert!(
        (back.x - 5.0).abs() < 1e-3,
        "backward jump into an earlier clip did not resample: x = {}",
        back.x
    );
}

/// A gap that sits after an earlier clip must show that clip's end
/// state, even when the seek that lands there never traverses the
/// clip itself - jumping straight back from well past a later clip.
/// Both clips act on `translation.x`, an inner sub-field action, the
/// case reported as "not being sampled" when scrubbing backward.
#[test]
fn backward_jump_into_a_gap_holds_the_preceding_clips_end() {
    let mut registry = Registry::new();
    let mut builder = registry.create_builder::<World>();

    // A: [0,1] -> x=10.  gap [1,2].  B: [2,3] -> x=20.
    let track = [
        builder
            .act_builder(CUBE, path!(Transform.translation.x), |_| {
                10.0
            })
            .with_interp(lerp_f32)
            .play(s(1)),
        TrackFragment::silent(s(1)),
        builder
            .act_builder(CUBE, path!(Transform.translation.x), |_| {
                20.0
            })
            .with_interp(lerp_f32)
            .play(s(1)),
    ]
    .ord_chain();

    let mut timeline = builder.compile(track.compile());
    let mut world = world_starting_at(Vec3::default());
    timeline.bake_actions(&registry, &world);

    let end = sample_at(&registry, &mut timeline, &mut world, s(3));
    assert!((end.x - 20.0).abs() < 1e-3, "end.x = {}", end.x);

    // t = 1.5 is the gap right after A ends: x should hold A's end
    // (10), not B's end (20) left over from the forward pass.
    let back =
        sample_at(&registry, &mut timeline, &mut world, ms(1500));
    assert!(
        (back.x - 10.0).abs() < 1e-3,
        "backward jump into the gap after an earlier clip did not \
         resample: x = {}",
        back.x
    );
}

/// Parallel branches play the same whichever is listed first, even
/// when they animate the same fields in a different order.
#[test]
fn parallel_branch_order_does_not_change_playback() {
    let play = |a_first: bool| {
        let mut registry = Registry::new();
        let mut builder = registry.create_builder::<World>();
        let mut move_to = |path: Path<Transform, f32>, value: f32| {
            builder
                .act_builder(CUBE, path, move |_| value)
                .with_interp(lerp_f32)
                .play(ms(500))
        };

        // `a` moves x now and y at 1s; `b` moves y now and x at 1s.
        let a = [
            move_to(path!(Transform.translation.x), 1.0),
            delay(
                ms(500),
                move_to(path!(Transform.translation.y), 1.0),
            ),
        ]
        .ord_chain();
        let b = [
            move_to(path!(Transform.translation.y), 2.0),
            delay(
                ms(500),
                move_to(path!(Transform.translation.x), 2.0),
            ),
        ]
        .ord_chain();
        let track = if a_first { [a, b] } else { [b, a] }.ord_all();

        let mut timeline = builder.compile(track.compile());
        let mut world = world_starting_at(Vec3::default());
        timeline.bake_actions(&registry, &world);

        // Forward through both moves, then backward to the start.
        [250, 500, 1250, 1500, 750, 0].map(|millis| {
            let position = sample_at(
                &registry,
                &mut timeline,
                &mut world,
                ms(millis),
            );
            (position.x, position.y)
        })
    };

    let expected = [
        (0.5, 1.0),
        (1.0, 2.0),
        (1.5, 1.5),
        (2.0, 1.0),
        (1.0, 2.0),
        (0.0, 0.0),
    ];
    for a_first in [true, false] {
        for ((x, y), (ex, ey)) in
            play(a_first).into_iter().zip(expected)
        {
            assert!(
                (x - ex).abs() < 1e-3 && (y - ey).abs() < 1e-3,
                "a_first = {a_first}: ({x}, {y}), expected ({ex}, {ey})"
            );
        }
    }
}

/// A clip sharing its start with a zero-duration clip still plays,
/// starting from the value the zero-duration clip set.
#[test]
fn zero_duration_clip_does_not_hide_a_clip_at_the_same_start() {
    for instant_first in [true, false] {
        let mut registry = Registry::new();
        let mut builder = registry.create_builder::<World>();
        let mut move_to = |value: f32, duration| {
            builder
                .act_builder(
                    CUBE,
                    path!(Transform.translation.x),
                    move |_| value,
                )
                .with_interp(lerp_f32)
                .play(duration)
        };

        // The long move has the smaller action id.
        let long = move_to(20.0, s(1));
        let instant = move_to(10.0, Duration::ZERO);
        let track = if instant_first {
            [instant, long]
        } else {
            [long, instant]
        }
        .ord_all();

        let mut timeline = builder.compile(track.compile());
        let mut world = world_starting_at(Vec3::default());
        timeline.bake_actions(&registry, &world);

        // Forward, then backward.
        for (millis, expected) in [
            (0, 10.0),
            (500, 15.0),
            (750, 17.5),
            (1000, 20.0),
            (250, 12.5),
        ] {
            let x = sample_at(
                &registry,
                &mut timeline,
                &mut world,
                ms(millis),
            )
            .x;
            assert!(
                (x - expected).abs() < 1e-3,
                "instant_first = {instant_first}, {millis}ms: \
                 {x}, expected {expected}"
            );
        }
    }
}
