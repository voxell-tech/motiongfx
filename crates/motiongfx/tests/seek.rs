//! Going anywhere: what is shown at a moment is the same, wherever
//! the playhead came from.

use motiongfx::prelude::*;

mod common;
use common::{
    CUBE, Transform, Vec3, World, assert_near, cube_at, vec3,
    world_starting_at,
};

fn move_x(x: f32) -> Fragment<World> {
    act(CUBE, path!(Transform.translation.x), to(x)).play(s(1))
}

/// 0 to 10 in [0, 1], a pause, then to 20 in [2, 3].
fn there_and_on() -> Timeline<World> {
    [move_x(10.0), Fragment::silent(s(1)), move_x(20.0)]
        .ord_chain()
        .into()
}

#[test]
fn a_jump_shows_that_moment_whichever_way_it_goes() {
    let mut timeline = there_and_on();
    let mut world = world_starting_at(Vec3::default());
    let mut playhead = Playhead::new();
    let mut at = |time| {
        cube_at(&mut timeline, &mut playhead, &mut world, time).x
    };

    assert_near(at(s(3)), 20.0);
    assert_near(at(ms(500)), 5.0);
    // Straight into a pause: it shows how the clip before it ended.
    assert_near(at(s(9)), 20.0);
    assert_near(at(ms(1500)), 10.0);
    assert_near(at(ms(2500)), 15.0);
    assert_near(at(s(0)), 0.0);
}

#[test]
fn a_field_at_rest_is_free_for_something_else() {
    let mut timeline = there_and_on();
    let mut world = world_starting_at(Vec3::default());
    let mut playhead = Playhead::new();
    timeline.apply(playhead.seek(ms(1200)), &mut world);
    let writes = world.writes;
    world.subjects.get_mut(&CUBE).unwrap().translation.x = 99.0;

    timeline.apply(playhead.seek(ms(1400)), &mut world);
    // Something is planned for later on the same field.
    timeline.insert(s(8), move_x(5.0));
    timeline.apply(playhead.seek(ms(1600)), &mut world);
    assert_eq!(world.subjects[&CUBE].translation.x, 99.0);
    assert_eq!(world.writes, writes);

    // The next clip takes it back.
    timeline.apply(playhead.seek(ms(2500)), &mut world);
    assert_near(world.subjects[&CUBE].translation.x, 15.0);
}

#[test]
fn a_playhead_rests_where_a_section_ends() {
    let jump = |x| {
        act(CUBE, path!(Transform.translation.x), to(x)).play(ms(0))
    };
    let mut timeline = Timeline::from_sections([
        move_x(10.0),
        [jump(50.0), move_x(60.0)].ord_chain(),
        move_x(0.0),
    ]);
    let mut world = world_starting_at(Vec3::default());
    let mut playhead = Playhead::new();

    playhead.advance(&timeline, ms(400));
    assert!(!playhead.is_at_section_end(&timeline));
    playhead.advance(&timeline, s(5));
    assert_eq!(playhead.time(), s(1));
    assert!(playhead.is_at_section_end(&timeline));
    assert!(!playhead.is_at_end(&timeline));
    timeline.apply(&mut playhead, &mut world);
    // What the next section begins with has not happened yet.
    assert_eq!(world.subjects[&CUBE].translation.x, 10.0);

    playhead.advance(&timeline, s(5));
    assert_eq!(
        (playhead.time(), playhead.section(&timeline)),
        (s(1), 0)
    );

    playhead.enter_section(&timeline, 1, SectionEnd::Start);
    timeline.apply(&mut playhead, &mut world);
    assert_eq!(world.subjects[&CUBE].translation.x, 50.0);
    assert_eq!(
        (playhead.time(), playhead.section(&timeline)),
        (s(1), 1)
    );
    playhead.advance(&timeline, ms(500)).rewind(&timeline, s(3));
    assert_eq!(
        (playhead.time(), playhead.section(&timeline)),
        (s(1), 1)
    );

    playhead.enter_section(&timeline, 9, SectionEnd::End);
    assert_eq!(playhead.section(&timeline), 2);
    assert!(playhead.is_at_end(&timeline));
}

#[test]
fn several_can_look_at_different_moments() {
    let mut timeline = there_and_on();
    let mut worlds = [ms(500), ms(2500)]
        .map(|_| world_starting_at(vec3(0.0, 4.0, 0.0)));
    timeline.capture(&worlds[0]);
    timeline.bake();
    let mut playheads = [Playhead::new(), Playhead::new()];
    playheads[1].seek(ms(2500));
    playheads[0].seek(ms(500));
    let shared = &timeline;
    for (playhead, world) in playheads.iter_mut().zip(&mut worlds) {
        shared.sample(playhead, world);
    }
    let x = |nr: usize| worlds[nr].subjects[&CUBE].translation;
    assert_eq!(x(0), vec3(5.0, 4.0, 0.0));
    assert_eq!(x(1), vec3(15.0, 4.0, 0.0));
}

/// Two branches move the same fields, each another one first: what is
/// shown does not depend on which branch is listed first.
#[test]
fn parallel_branches_are_the_same_in_any_order() {
    let to_ = |path: Path<Transform, f32>, value: f32| {
        act(CUBE, path, to(value)).play::<World>(ms(500))
    };
    let x = path!(Transform.translation.x);
    let y = path!(Transform.translation.y);
    let gap = || Fragment::silent(ms(500));
    let a = || [to_(x, 1.0), gap(), to_(y, 1.0)].ord_chain();
    let b = || [to_(y, 2.0), gap(), to_(x, 2.0)].ord_chain();

    for branches in [[a(), b()], [b(), a()]] {
        let mut timeline = Timeline::from(branches.ord_all());
        let mut world = world_starting_at(Vec3::default());
        let mut playhead = Playhead::new();
        for (time, x, y) in [
            (250, 0.5, 1.0),
            (750, 1.0, 2.0),
            (1250, 1.5, 1.5),
            (1500, 2.0, 1.0),
            (250, 0.5, 1.0),
        ] {
            let place = cube_at(
                &mut timeline,
                &mut playhead,
                &mut world,
                ms(time),
            );
            assert_near(place.x, x);
            assert_near(place.y, y);
        }
    }
}

/// It has no end to rest at, until something takes over.
#[test]
fn a_playhead_goes_on_while_something_repeats_forever() {
    let pulse = act(CUBE, path!(Transform.translation.x), to(10.0))
        .with_repeat(Repeat::forever().alternating())
        .play(s(1));
    let mut timeline = Timeline::from(pulse);
    let mut world = world_starting_at(Vec3::default());
    let mut playhead = Playhead::new();
    let mut shown = [0.0; 6];
    for x in &mut shown {
        playhead.advance(&timeline, ms(500));
        timeline.apply(&mut playhead, &mut world);
        *x = world.subjects[&CUBE].translation.x;
    }
    assert_eq!(shown, [5.0, 10.0, 5.0, 0.0, 5.0, 10.0]);
    assert!(!playhead.is_at_end(&timeline));

    timeline.insert(s(4), move_x(0.0));
    playhead.advance(&timeline, s(60));
    assert_eq!(playhead.time(), s(5));
    assert!(playhead.is_at_end(&timeline));
}

fn two_sections() -> Timeline<World> {
    Timeline::from_sections([move_x(10.0), move_x(20.0)])
}

#[test]
fn to_rewind_by_nothing_stays_in_the_section() {
    let timeline = two_sections();
    let mut playhead = Playhead::new();
    let at = playhead.advance(&timeline, s(5)).moment();
    assert_eq!(playhead.rewind(&timeline, s(0)).moment(), at);
    assert_eq!(playhead.section(&timeline), 0);
}

#[test]
fn a_playhead_goes_on_when_its_stop_is_gone() {
    let mut timeline = two_sections();
    let mut playhead = Playhead::new();
    playhead.advance(&timeline, s(1));
    assert!(playhead.is_at_section_end(&timeline));
    timeline.clear_markers();
    assert!(!playhead.is_at_section_end(&timeline));
    playhead.advance(&timeline, ms(500));
    assert_eq!(playhead.time(), ms(1500));
}

/// However it gets there, so that whoever waits for it does not wait
/// for good.
#[test]
fn a_playhead_comes_to_rest_once() {
    let comes = |playhead: &mut Playhead, timeline: &_| {
        let frames = [(); 4].map(|()| {
            playhead.advance(timeline, ms(600)).has_come_to_rest()
        });
        frames.into_iter().filter(|comes| *comes).count()
    };
    let mut timeline = two_sections();
    let mut playhead = Playhead::new();
    assert_eq!(comes(&mut playhead, &timeline), 1);
    playhead.enter_section(&timeline, 1, SectionEnd::Start);
    assert_eq!(comes(&mut playhead, &timeline), 1);
    // Back, and there again.
    let frames = [(); 3].map(|()| {
        playhead.rewind(&timeline, ms(600)).has_come_to_rest()
    });
    assert_eq!(frames, [false, true, false]);
    assert_eq!(comes(&mut playhead, &timeline), 1);

    // It becomes longer, and shorter than where it is.
    let more = timeline.insert(s(2), move_x(30.0));
    assert_eq!(comes(&mut playhead, &timeline), 1);
    let more_yet = timeline.insert(s(3), move_x(40.0));
    playhead.advance(&timeline, ms(500));
    assert!(!playhead.has_come_to_rest());
    timeline.remove(more_yet[0]);
    timeline.remove(more[0]);
    assert_eq!(comes(&mut playhead, &timeline), 1);
    assert_eq!(playhead.time(), ms(3500));

    // It is put there, or beyond.
    for at in [Moment::before(s(1)), s(2).into(), s(9).into()] {
        assert_eq!(comes(playhead.seek(at), &timeline), 0, "{at:?}");
    }
    playhead.enter_section(&timeline, 0, SectionEnd::End);
    assert_eq!(comes(&mut playhead, &timeline), 0);
    assert_eq!(comes(playhead.seek(ms(1500)), &timeline), 1);

    // Another timeline, in which it is done at once.
    let nothing = Timeline::new();
    assert_eq!(comes(&mut playhead, &nothing), 1);
    assert_eq!(comes(&mut Playhead::new(), &nothing), 1);
    playhead.enter_section(&nothing, 0, SectionEnd::Start);
    assert_eq!(comes(&mut playhead, &nothing), 1);
}

#[test]
fn a_subject_can_be_forgotten_in_another_timeline() {
    let mut world = world_starting_at(Vec3::default());
    let mut timeline = there_and_on();
    let mut playhead = Playhead::new();
    timeline.apply(&mut playhead, &mut world);
    let mut other = Timeline::<World>::new();
    for id in 5..40 {
        let scale = act(id, path!(Transform.scale), to(1.0));
        other.insert(s(0), scale.play(s(1)));
    }
    playhead.forget_subject(&other, &30_u32);
    timeline.apply(playhead.seek(ms(500)), &mut world);
    assert_near(world.subjects[&CUBE].translation.x, 5.0);
}
