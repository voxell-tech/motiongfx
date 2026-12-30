//! Clips on a field and on a part of it: whichever starts later has
//! what they share, and goes on from what the other made of it.

use std::time::Duration;

use motiongfx::fragment::delay;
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

/// When each clip has none of its field any more.
fn taken_over_at(clips: Vec<Fragment<World>>) -> Vec<Option<u64>> {
    let timeline = Timeline::from(clips.ord_all());
    let clips = timeline.clips().into_iter();
    let millis = |at: Duration| at.as_millis() as u64;
    clips
        .map(|placed| placed.taken_over_at.map(millis))
        .collect()
}

/// A clip on `translation.x` ends with the next one that has all of
/// `x`, on whichever field that is.
#[test]
fn a_clip_knows_when_all_of_its_field_is_taken_over() {
    let one = vec3(1.0, 1.0, 1.0);
    let x = |from: u64, secs: u64| delay(s(from), only_x(1.0, secs));
    let xyz = |from: u64, secs: u64| delay(s(from), whole(one, secs));
    assert_eq!(
        taken_over_at(vec![x(0, 4), xyz(2, 1)]),
        [Some(2000), None]
    );
    // The first of both.
    let both = vec![x(0, 9), xyz(2, 1), x(3, 1), xyz(5, 1)];
    assert_eq!(taken_over_at(both), [Some(2000), None, None, None]);
    let both = vec![x(0, 9), x(2, 9), xyz(3, 1)];
    assert_eq!(taken_over_at(both), [Some(2000), Some(3000), None]);
    // It was done by then.
    assert_eq!(taken_over_at(vec![x(0, 2), xyz(2, 1)]), [None, None]);
    // One that starts with it has its field from the beginning.
    assert_eq!(
        taken_over_at(vec![x(0, 2), xyz(0, 1)]),
        [Some(0), None]
    );
    assert_eq!(taken_over_at(vec![xyz(0, 2), x(0, 1)]), [None, None]);
}

/// The rest of the whole goes on.
#[test]
fn a_clip_is_not_taken_over_by_one_on_a_part_of_its_field() {
    let whole = whole(vec3(8.0, 8.0, 8.0), 4);
    let x = delay(s(1), only_x(1.0, 1));
    let y = act(CUBE, path!(Transform.translation.y), to(1.0));
    let y = delay(s(2), y.play(s(1)));
    assert_eq!(taken_over_at(vec![whole, x, y]), [None; 3]);
}
