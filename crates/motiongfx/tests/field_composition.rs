//! Clips on a field and on a part of it: whichever starts later has
//! what they share, and goes on from what the other made of it.

use motiongfx::prelude::*;

mod common;
use common::{
    CUBE, Transform, Vec3, World, assert_near, cube_at, vec3,
    world_starting_at,
};

fn whole(to_: Vec3, secs: u64) -> Fragment<World> {
    act(CUBE, path!(Transform.translation), to(to_)).play(s(secs))
}

fn only_x(x: f32, secs: u64) -> Fragment<World> {
    act(CUBE, path!(Transform.translation.x), to(x)).play(s(secs))
}

fn at(fragment: Fragment<World>, from: Vec3, times: &[u64]) -> Vec3 {
    let mut timeline = Timeline::from(fragment);
    let mut world = world_starting_at(from);
    let mut playhead = Playhead::new();
    let shown = times.iter().map(|time| {
        cube_at(&mut timeline, &mut playhead, &mut world, ms(*time))
    });
    shown.last().unwrap()
}

#[test]
fn the_whole_goes_on_from_its_part() {
    let clips = [only_x(6.0, 2), whole(vec3(3.0, 1.0, 2.0), 2)];
    let now =
        at(clips.ord_chain(), vec3(0.0, 1.0, 0.0), &[2100, 3000]);
    assert_near(now.x, 4.5);
}

#[test]
fn a_part_goes_on_from_the_whole() {
    let clips = || [whole(vec3(5.0, 5.0, 5.0), 2), only_x(9.0, 2)];
    // Straight there as well as from one to the next.
    for times in [&[3000][..], &[2100, 3000]] {
        let now = at(clips().ord_chain(), Vec3::default(), times);
        assert_near(now.x, 7.0);
        assert_eq!((now.y, now.z), (5.0, 5.0));
    }
}

#[test]
fn neighbours_have_nothing_to_do_with_each_other() {
    let y = act(CUBE, path!(Transform.translation.y), to(8.0));
    let clips = [only_x(6.0, 4), y.play(s(4))];
    let now = at(clips.ord_all(), Vec3::default(), &[2000]);
    assert_eq!(now, vec3(3.0, 4.0, 0.0));
}

/// `x` starts while the whole still runs: it has its part from then
/// on, and the rest of the whole goes on.
#[test]
fn a_part_takes_over_only_what_it_moves() {
    let clips = || [whole(vec3(8.0, 8.0, 8.0), 4), only_x(10.0, 2)];
    let show = |times: &[u64]| {
        at(clips().ord_flow(s(1)), Vec3::default(), times)
    };
    // From where the whole was, 2, to 10.
    assert_eq!(show(&[2000]), vec3(6.0, 4.0, 4.0));
    // It is done at 3 and holds `x`, whichever way one gets here.
    for times in [&[3500][..], &[2000, 3500], &[3900, 3500]] {
        assert_eq!(show(times), vec3(10.0, 7.0, 7.0));
    }
    assert_eq!(show(&[3500, 500]), vec3(1.0, 1.0, 1.0));
}
