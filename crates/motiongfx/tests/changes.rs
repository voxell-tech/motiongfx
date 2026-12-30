//! Changing a timeline while it plays.

use std::time::Duration;

use motiongfx::prelude::*;

mod common;
use common::{
    BALL, CUBE, Transform, Vec3, World, assert_near, cube_at, vec3,
    world_starting_at,
};

fn x_to(x: f32) -> impl Fn(Motion) -> Fragment<World> {
    let x = act(CUBE, path!(Transform.translation.x), to(x));
    let x = std::cell::Cell::new(Some(x));
    move |motion| x.take().unwrap().with_motion(motion)
}

fn eased(millis: u64, ease: EaseFn) -> Motion {
    Motion::Ease {
        duration: ms(millis),
        ease,
    }
}

fn x_at(timeline: &mut Timeline<World>, at: Duration) -> f32 {
    timeline.capture(&world_starting_at(Vec3::default()));
    let source = timeline.source_at::<_, Transform>(&CUBE, at);
    source.unwrap().translation.x
}

/// Per second, right after `at`.
fn speed_at(timeline: &mut Timeline<World>, at: Duration) -> f32 {
    let a_bit = Duration::from_micros(50);
    let by = x_at(timeline, at + a_bit) - x_at(timeline, at);
    by / a_bit.as_secs_f32()
}

/// What a clip in the random test is.
#[derive(Clone, Copy, Debug)]
struct Spec {
    id: ClipId,
    subject: u32,
    field: u64,
    target: f32,
    start: Duration,
    order: u64,
    motion: Motion,
    repeat: Repeat,
    stops_at: Option<Duration>,
}

impl Spec {
    fn fragment(&self) -> Fragment<World> {
        let Self {
            subject,
            target,
            repeat,
            motion,
            ..
        } = *self;
        let whole = vec3(target, target / 2.0, -target);
        macro_rules! play {
            ($path:expr, $action:expr) => {
                act(subject, $path, $action)
                    .with_repeat(repeat)
                    .with_motion(motion)
            };
        }
        match self.field {
            0 => play!(path!(Transform.translation), to(whole)),
            1 => play!(path!(Transform.translation.x), to(target)),
            2 => play!(path!(Transform.translation.y), by(target)),
            3 => play!(path!(Transform.scale), to(target)),
            _ => act_step(
                subject,
                path!(Transform),
                to(Transform {
                    translation: whole,
                    scale: target,
                }),
            )
            .with_motion(motion),
        }
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }

    fn time(&mut self) -> Duration {
        // Whole steps, so that clips often start or end together.
        ms(self.below(24) * 250)
    }

    fn spec(&mut self) -> Spec {
        let motion = match self.below(5) {
            0 => eased(0, ease::linear),
            1 => eased(250 * self.below(9), ease::linear),
            2 => eased(250 * self.below(9), ease::cubic::ease_in_out),
            3 => Motion::Spring(Spring::BOUNCY),
            _ => Motion::Spring(Spring::SMOOTH),
        };
        let repeat = match self.below(8) {
            0 => Repeat::times(3).alternating(),
            1 => Repeat::forever(),
            _ => Repeat::ONCE,
        };
        Spec {
            id: unplaced(),
            subject: self.below(2) as u32,
            field: self.below(5),
            target: self.below(100) as f32 - 50.0,
            start: self.time(),
            order: 0,
            motion,
            repeat,
            stops_at: None,
        }
    }
}

fn unplaced() -> ClipId {
    let mut timeline =
        Timeline::<World>::from(x_to(0.0)(eased(0, ease::linear)));
    let ids = timeline.remove_after(ms(0));
    assert!(ids.is_empty());
    timeline.clips()[0].id
}

/// Whatever is done to it, in whatever order: it is what it would be
/// had its clips been put on it at once, and a world that is written
/// along the way shows the same as one that was just made.
#[test]
fn a_changed_timeline_is_like_one_made_anew() {
    let start = world_starting_at(vec3(1.0, 2.0, 3.0));
    for seed in 1..=200 {
        let mut random = Random(seed * 0x9e37_79b9);
        let mut timeline = Timeline::<World>::new();
        let mut specs = Vec::<Spec>::new();
        let mut world = start.clone();
        let mut playhead = Playhead::new();
        for step in 0..40 {
            let any = |random: &mut Random, specs: &[Spec]| {
                (!specs.is_empty()).then(|| {
                    random.below(specs.len() as u64) as usize
                })
            };
            let nr = any(&mut random, &specs);
            match (random.below(8), nr) {
                (0, Some(nr)) => {
                    assert!(timeline.remove(specs.remove(nr).id));
                }
                (1, Some(nr)) => {
                    specs[nr].start = random.time();
                    let Spec { id, start, .. } = specs[nr];
                    assert!(timeline.move_to(id, start));
                }
                (2, Some(nr)) => {
                    specs[nr].stops_at = Some(random.time());
                    let at = specs[nr].stops_at.unwrap();
                    assert!(timeline.stop(specs[nr].id, at));
                }
                (3, Some(nr)) => {
                    specs[nr].order = random.below(9);
                    let Spec { id, order, .. } = specs[nr];
                    assert!(timeline.set_order(id, order));
                }
                (4, Some(_)) if random.below(4) == 0 => {
                    let at = random.time();
                    let mut removed = timeline.remove_after(at);
                    removed.sort_unstable();
                    let gone = specs.extract_if(.., |s| s.start > at);
                    let mut gone =
                        gone.map(|spec| spec.id).collect::<Vec<_>>();
                    gone.sort_unstable();
                    assert_eq!(removed, gone);
                }
                _ => {
                    let mut spec = random.spec();
                    let ids =
                        timeline.insert(spec.start, spec.fragment());
                    spec.id = ids[0];
                    spec.order = timeline.clip(ids[0]).unwrap().order;
                    specs.push(spec);
                }
            }
            let mut anew = Timeline::<World>::new();
            for spec in &specs {
                let id = anew.insert(spec.start, spec.fragment())[0];
                anew.set_order(id, spec.order);
                if let Some(at) = spec.stops_at {
                    anew.stop(id, at);
                }
            }
            for _ in 0..random.below(4) {
                let time = random.time() + ms(random.below(3) * 60);
                let at = match random.below(4) {
                    0 => Moment::before(time),
                    _ => Moment::after(time),
                };
                timeline.apply(playhead.seek(at), &mut world);
                let mut expected = start.clone();
                anew.apply(Playhead::new().seek(at), &mut expected);
                assert_eq!(
                    world.subjects, expected.subjects,
                    "seed {seed}, step {step}, {at:?}: {specs:#?}",
                );
            }
        }
    }
}

#[test]
fn a_clip_goes_on_at_the_speed_of_the_one_before() {
    for motion in [
        Motion::Spring(Spring::SMOOTH),
        Motion::Spring(Spring::BOUNCY),
        eased(800, ease::cubic::ease_in_out),
    ] {
        let mut timeline = Timeline::new();
        timeline.insert(ms(0), x_to(10.0)(eased(1000, ease::linear)));
        timeline.insert(ms(500), x_to(-20.0)(motion));
        let near = |a: f32, b: f32| (a - b).abs() < 0.3;
        assert!(near(speed_at(&mut timeline, ms(498)), 10.0));
        let speed = speed_at(&mut timeline, ms(500));
        assert!(near(speed, 10.0), "{speed}: {motion:?}");
        // No jump, and it gets there.
        assert_near(x_at(&mut timeline, ms(500)), 5.0);
        let end = timeline.duration();
        assert_eq!(x_at(&mut timeline, end), -20.0);
    }
}

/// The same when only a part of what moves is taken over, or more
/// than what moves.
#[test]
fn speed_carries_over_between_a_field_and_its_parts() {
    let spring = Motion::Spring(Spring::SMOOTH);
    let whole = |motion| {
        let to_ = to(vec3(10.0, 20.0, 0.0));
        act(CUBE, path!(Transform.translation), to_)
            .with_motion::<World>(motion)
    };
    let linear = eased(1000, ease::linear);
    for clips in [
        [whole(linear), x_to(0.0)(spring)],
        [x_to(10.0)(linear), whole(spring)],
    ] {
        let mut timeline = Timeline::from(clips.ord_flow(ms(500)));
        let speed = speed_at(&mut timeline, ms(500));
        assert!((speed - 10.0).abs() < 0.3, "{speed}");
    }
}

#[test]
fn a_curve_that_starts_moving_has_its_own_speed() {
    let mut timeline = Timeline::new();
    let linear = eased(1000, ease::linear);
    timeline.insert(ms(0), x_to(10.0)(linear));
    timeline.insert(ms(500), x_to(20.0)(linear));
    assert_near(x_at(&mut timeline, ms(500)), 5.0);
    assert_near(x_at(&mut timeline, ms(1000)), 12.5);
    assert_near(x_at(&mut timeline, ms(1500)), 20.0);
}

#[test]
fn a_subject_can_come_later_and_go_again() {
    let up = |id: u32| {
        act(id, path!(Transform.scale), by(1.0)).play::<World>(s(1))
    };
    let mut world = world_starting_at(Vec3::default());
    let ball = world.subjects.remove(&BALL).unwrap();
    let mut timeline = Timeline::from([up(CUBE), up(BALL)].ord_all());
    let mut playhead = Playhead::new();
    timeline.apply(playhead.seek(ms(500)), &mut world);
    assert_eq!(world.subjects[&CUBE].scale, 1.5);

    world.subjects.insert(BALL, ball);
    timeline.apply(playhead.seek(ms(750)), &mut world);
    assert_eq!(world.subjects[&BALL].scale, 1.75);

    assert_eq!(
        timeline.remove_subject::<_, Transform>(&CUBE).len(),
        1
    );
    timeline.apply(playhead.seek(s(1)), &mut world);
    assert_eq!(world.subjects[&CUBE].scale, 1.75);
    assert_eq!(world.subjects[&BALL].scale, 2.0);
}

/// Where the playhead rests, and whatever else changes until then.
#[test]
fn what_a_subject_misses_is_written_once_it_is_back() {
    let ease = |to| x_to(to)(eased(1000, ease::linear));
    let mut world = world_starting_at(vec3(1.0, 0.0, 0.0));
    let mut timeline = Timeline::from(ease(5.0));
    timeline.insert(s(3), ease(9.0));
    let mut playhead = Playhead::new();
    timeline.apply(&mut playhead, &mut world);
    let slides = [(ms(500), 3.0), (s(2), 5.0), (ms(3500), 7.0)];
    for (nr, (at, expected)) in slides.into_iter().enumerate() {
        let cube = world.subjects.remove(&CUBE).unwrap();
        timeline.apply(playhead.seek(at), &mut world);
        timeline.apply(&mut playhead, &mut world);
        if nr == 1 {
            timeline.insert(s(6), ease(0.0));
            timeline.apply(&mut playhead, &mut world);
        }
        assert!(!world.subjects.contains_key(&CUBE));

        world.subjects.insert(CUBE, Transform::default());
        timeline.apply(&mut playhead, &mut world);
        let made_anew = world.subjects[&CUBE];
        assert_eq!(made_anew.translation.x, expected, "{at:?}");
        // What nothing moves is nobody's.
        assert_eq!(made_anew.scale, 0.0);
        assert_eq!(cube.scale, f32::from(nr == 0));

        // Then it is at rest, or free, as before.
        world.writes = 0;
        timeline.apply(&mut playhead, &mut world);
        assert_eq!(world.writes, 0);
    }

    // At rest, somebody has to say so.
    timeline.apply(playhead.seek(s(5)), &mut world);
    world.subjects.insert(CUBE, Transform::default());
    world.writes = 0;
    timeline.apply(playhead.seek(ms(5500)), &mut world);
    assert_eq!(world.subjects[&CUBE], Transform::default());
    for id in [CUBE, CUBE, BALL, 77] {
        playhead.forget_subject(&timeline, &id);
    }
    timeline.apply(&mut playhead, &mut world);
    assert_eq!(world.subjects[&CUBE].translation.x, 9.0);
    assert_eq!(world.writes, 1);

    // Another timeline has subjects of its own.
    world.subjects.clear();
    timeline.apply(playhead.seek(s(4)), &mut world);
    let nothing = Fragment::<World>::default();
    Timeline::from(nothing).apply(&mut playhead, &mut world);
}

#[test]
fn a_timeline_lasts_as_long_without_a_subject() {
    let mut world = world_starting_at(Vec3::default());
    world.subjects.remove(&BALL);
    let mut timeline = Timeline::<World>::new();
    let up = act(BALL, path!(Transform.scale), by(1.0)).play(s(1));
    let ids = timeline.insert(s(0), up);
    timeline.move_to(ids[0], s(5));
    assert_eq!(timeline.duration(), s(6));
    timeline.apply(&mut Playhead::new(), &mut world);
    assert_eq!(timeline.duration(), s(6));
}

#[test]
fn a_clip_can_repeat_until_another_takes_over() {
    let scale = |repeat| {
        act(CUBE, path!(Transform.scale), to(3.0))
            .with_repeat(repeat)
            .play::<World>(s(1))
    };
    let still = act(CUBE, path!(Transform.scale), to(0.0)).play(s(0));
    let mut timeline = Timeline::from(
        [scale(Repeat::forever().alternating()), still]
            .ord_flow(s(100)),
    );
    let mut world = world_starting_at(Vec3::default());
    let mut playhead = Playhead::new();
    let mut at = |millis| {
        timeline.apply(playhead.seek(ms(millis)), &mut world);
        world.subjects[&CUBE].scale
    };
    assert_eq!([at(500), at(1000), at(1500)], [2.0, 3.0, 2.0]);
    assert_eq!([at(98_500), at(99_999 + 1)], [2.0, 0.0]);
}

/// The past stays what it was, whatever is cued, and is the same for
/// someone who comes later.
#[test]
fn what_was_shown_live_stays_that_way() {
    let mut random = Random(7);
    let start = world_starting_at(vec3(1.0, 2.0, 3.0));
    let mut live = LiveTimeline::<World>::new();
    let mut world = start.clone();
    let mut playhead = Playhead::new();
    let mut shown = Vec::new();
    let mut waiting = Vec::new();
    for _ in 0..600 {
        match random.below(12) {
            0..3 => {
                let spec = random.spec();
                let at = live.now() + random.time() / 8;
                waiting.extend(live.cue_at(at, spec.fragment()));
            }
            3 => {
                waiting.extend(live.cue(random.spec().fragment()));
            }
            4 => {
                if let Some(id) = waiting.pop() {
                    let clip = live.timeline().clip(id);
                    let has_started = clip.is_none_or(|clip| {
                        clip.clip.start <= live.now()
                    });
                    assert_eq!(live.take_back(id), !has_started);
                }
            }
            5 if random.below(3) == 0 => drop(live.interrupt()),
            6 if random.below(3) == 0 => drop(live.freeze()),
            _ => {}
        }
        // What is cued now has started now: show it, then go on.
        live.apply(&mut playhead, &mut world);
        shown.push((live.now(), world.subjects.clone()));
        live.advance(ms(16 + random.below(20)));
    }
    let timeline = live.into_timeline();
    let mut late = (start.clone(), Playhead::new());
    for (at, subjects) in shown.iter().rev() {
        timeline.sample(late.1.seek(*at), &mut late.0);
        assert_eq!(&late.0.subjects, subjects, "{at:?}");
    }
}

#[test]
fn what_a_long_session_forgets_changes_nothing_later() {
    let start = world_starting_at(vec3(1.0, 2.0, 3.0));
    for seed in 1..=60 {
        let mut random = Random(seed * 77);
        let mut whole = LiveTimeline::<World>::new();
        let mut short = LiveTimeline::<World>::new();
        let mut worlds = [start.clone(), start.clone()];
        let mut playheads = [Playhead::new(), Playhead::new()];
        for _ in 0..200 {
            if random.below(3) == 0 {
                let mut spec = random.spec();
                // Rests now and then.
                spec.repeat = Repeat::ONCE;
                whole.cue(spec.fragment());
                short.cue(spec.fragment());
            }
            let by = ms(random.below(400));
            for (nr, live) in
                [&mut whole, &mut short].into_iter().enumerate()
            {
                live.apply(&mut playheads[nr], &mut worlds[nr]);
                live.advance(by);
            }
            assert_eq!(worlds[0].subjects, worlds[1].subjects);
            short.forget_all_but(s(2));
            // As far back as it remembers.
            let back =
                short.now().saturating_sub(ms(random.below(2000)));
            let mut past = [start.clone(), start.clone()];
            whole
                .timeline()
                .sample(Playhead::new().seek(back), &mut past[0]);
            short
                .timeline()
                .sample(Playhead::new().seek(back), &mut past[1]);
            assert_eq!(past[0].subjects, past[1].subjects);
        }
        let count = short.timeline().clips().len();
        assert!(
            count < 30,
            "{count} of {}",
            whole.timeline().clips().len()
        );
    }
}

/// Someone who has not looked since a clip was forgotten that they
/// saw moving.
#[test]
fn who_is_behind_sees_what_was_forgotten() {
    let mut live = LiveTimeline::<World>::new();
    live.cue(x_to(10.0)(eased(1000, ease::linear)));
    let start = world_starting_at(Vec3::default());
    let mut now = (start.clone(), Playhead::new());
    let mut late = (start, Playhead::new());
    live.apply(&mut now.1, &mut now.0);
    live.timeline().sample(late.1.seek(ms(500)), &mut late.0);
    assert_eq!(late.0.subjects[&CUBE].translation.x, 5.0);

    live.advance(s(5));
    live.apply(&mut now.1, &mut now.0);
    assert_eq!(live.forget_all_but(s(1)).len(), 1);
    live.apply(&mut now.1, &mut now.0);
    live.timeline().sample(late.1.seek(s(5)), &mut late.0);
    assert_eq!(late.0.subjects[&CUBE].translation.x, 10.0);

    // Who has seen it is not told again: the field is free.
    let writes = [now.0.writes, late.0.writes];
    for world in [&mut now.0, &mut late.0] {
        world.subjects.get_mut(&CUBE).unwrap().translation.x = 3.0;
    }
    live.advance(s(1));
    live.apply(&mut now.1, &mut now.0);
    live.timeline().sample(late.1.seek(s(6)), &mut late.0);
    assert_eq!(writes, [now.0.writes, late.0.writes]);
}

/// What a clip took over from can be forgotten, and the clip still
/// starts with the value and the speed that it did.
#[test]
fn a_change_after_forgetting_is_the_same_as_before() {
    let start = world_starting_at(vec3(1.0, 2.0, 3.0));
    for seed in 1..=300 {
        let mut random = Random(seed * 0x9e37_79b9);
        let mut timelines = [Timeline::new(), Timeline::new()];
        for _ in 0..12 {
            let spec = random.spec();
            for timeline in &mut timelines {
                timeline.insert(spec.start, spec.fragment());
            }
        }
        let [whole, short] = &mut timelines;
        whole.capture(&start);
        short.capture(&start);
        let at = random.time();
        short.forget_before(at);
        let mut running = short.clips();
        running.retain(|placed| placed.clip.start <= at);
        for placed in running {
            if random.below(2) == 0 {
                let until = at + ms(9) + random.time() / 4;
                assert!(whole.stop(placed.id, until));
                assert!(short.stop(placed.id, until));
            }
        }
        let spec = random.spec();
        whole.insert(at + spec.start, spec.fragment());
        short.insert(at + spec.start, spec.fragment());
        for later in (0..12_000).step_by(300).map(ms) {
            let [whole, short] = [&mut *whole, &mut *short]
                .map(|t| {
                    [CUBE, BALL]
                        .map(|id| t.source_at(&id, at + later))
                })
                .map(|all: [Option<Transform>; 2]| all);
            assert_eq!(whole, short, "seed {seed}, {later:?}");
        }
    }
}

#[test]
fn what_runs_can_be_changed_after_forgetting() {
    let make = || {
        let linear = eased(1000, ease::linear);
        let mut timeline = Timeline::from(x_to(10.0)(linear));
        let on = eased(4000, ease::cubic::ease_in_out);
        let id = timeline.insert(ms(500), x_to(20.0)(on))[0];
        timeline.capture(&world_starting_at(Vec3::default()));
        (timeline, id)
    };
    let (mut whole, id) = make();
    let (mut short, _) = make();
    assert_eq!(short.forget_before(s(2)).len(), 1);
    for motion in [
        eased(3000, ease::cubic::ease_in_out),
        eased(9000, ease::cubic::ease_in_out),
        Motion::Spring(Spring::new(5.0, 1.0)),
    ] {
        whole.set_motion(id, motion);
        short.set_motion(id, motion);
        for at in (2000..9000).step_by(100).map(ms) {
            assert_near(x_at(&mut whole, at), x_at(&mut short, at));
        }
    }
    // Without it, the one before it would have got there by now.
    assert!(whole.remove(id) && short.remove(id));
    assert_eq!(
        [x_at(&mut whole, s(2)), x_at(&mut short, s(2))],
        [10.0; 2]
    );
}

/// A move from someone who dragged it before anything was planned for
/// it: what they made of it is what it starts from.
#[test]
fn a_timeline_moves_only_what_it_has_clips_for() {
    let mut world = world_starting_at(Vec3::default());
    let mut timeline = Timeline::new();
    let mut playhead = Playhead::new();
    timeline.insert(ms(0), x_to(10.0)(eased(1000, ease::linear)));
    let y = &mut world.subjects.get_mut(&CUBE).unwrap().translation.y;
    *y = 7.0;
    let shown =
        cube_at(&mut timeline, &mut playhead, &mut world, s(1));
    assert_eq!(shown, vec3(10.0, 7.0, 0.0));
}

/// In a game, a door is opened by a clip now and pushed by someone
/// else later.
#[test]
fn a_released_subject_goes_from_what_the_world_made_of_it() {
    let mut world = world_starting_at(Vec3::default());
    let mut live = LiveTimeline::<World>::new();
    let mut playhead = Playhead::new();
    let mut go = |live: &mut LiveTimeline<World>,
                  world: &mut World,
                  by: Duration| {
        live.advance(by);
        live.apply(&mut playhead, world);
        live.release(world);
    };
    let up = || act(CUBE, path!(Transform.scale), by(1.0)).play(s(1));
    live.cue(up());
    go(&mut live, &mut world, ms(500));
    assert_eq!(world.subjects[&CUBE].scale, 1.5);
    go(&mut live, &mut world, ms(500));
    assert_eq!(world.subjects[&CUBE].scale, 2.0);
    assert!(live.timeline().is_empty());

    // While nothing moves it, and while something is about to.
    world.subjects.get_mut(&CUBE).unwrap().scale = 5.0;
    live.cue_at(live.now() + s(1), up());
    go(&mut live, &mut world, ms(500));
    world.subjects.get_mut(&CUBE).unwrap().scale = 7.0;
    go(&mut live, &mut world, ms(500));
    go(&mut live, &mut world, ms(500));
    assert_eq!(world.subjects[&CUBE].scale, 7.5);

    // It is gone before it is done.
    world.subjects.remove(&CUBE);
    go(&mut live, &mut world, ms(100));
    assert!(live.timeline().is_empty());
}

/// What moves one field of a subject does not keep the world from
/// moving another one.
#[test]
fn a_cue_goes_from_where_the_world_moved_that_field() {
    let mut world = world_starting_at(Vec3::default());
    let mut live = LiveTimeline::<World>::new();
    let mut playhead = Playhead::new();
    let mut frame = |live: &mut LiveTimeline<World>,
                     world: &mut World,
                     by: Duration| {
        live.advance(by);
        live.apply(&mut playhead, world);
        live.release(world);
    };
    let pulse = act(CUBE, path!(Transform.scale), to(2.0))
        .with_repeat(Repeat::forever().alternating());
    live.cue(pulse.play(s(1)));
    frame(&mut live, &mut world, ms(500));

    // One field, then all that it is a part of, with another part of
    // it still on its way.
    let hop = |live: &mut LiveTimeline<World>, x| {
        let to_there =
            act(CUBE, path!(Transform.translation.x), by(x));
        live.cue(to_there.play(s(1)));
    };
    for from in [100.0, 300.0] {
        let cube = world.subjects.get_mut(&CUBE).unwrap();
        cube.translation.x = from;
        hop(&mut live, 5.0);
        frame(&mut live, &mut world, ms(500));
        let x = world.subjects[&CUBE].translation.x;
        assert_near(x, from + 2.5);
        frame(&mut live, &mut world, ms(500));
        assert_near(world.subjects[&CUBE].translation.x, from + 5.0);
    }
    hop(&mut live, 10.0);
    frame(&mut live, &mut world, ms(500));
    let cube = world.subjects.get_mut(&CUBE).unwrap();
    (cube.translation.y, cube.translation.z) = (7.0, 8.0);
    let whole = act(
        CUBE,
        path!(Transform.translation),
        to(vec3(0.0, 0.0, 0.0)),
    );
    live.cue(whole.play(s(1)));
    frame(&mut live, &mut world, Duration::ZERO);
    assert_eq!(
        world.subjects[&CUBE].translation,
        vec3(310.0, 7.0, 8.0)
    );
    frame(&mut live, &mut world, ms(500));
    assert_eq!(
        world.subjects[&CUBE].translation,
        vec3(155.0, 3.5, 4.0)
    );

    // One that is planned starts from where the field is by then.
    frame(&mut live, &mut world, ms(500));
    let up = act(CUBE, path!(Transform.translation.y), by(1.0));
    live.cue_at(live.now() + s(1), up.play(s(1)));
    for y in [20.0, 30.0] {
        world.subjects.get_mut(&CUBE).unwrap().translation.y = y;
        frame(&mut live, &mut world, ms(500));
        assert_eq!(world.subjects[&CUBE].translation.y, y);
    }
    frame(&mut live, &mut world, ms(500));
    assert_near(world.subjects[&CUBE].translation.y, 30.5);
}

/// Whether it is not there anymore or has never been.
#[test]
fn what_is_cued_for_nobody_is_released() {
    let mut world = world_starting_at(Vec3::default());
    let mut live = LiveTimeline::<World>::new();
    let mut playhead = Playhead::new();
    let mut frame = |live: &mut LiveTimeline<World>| {
        live.advance(s(2));
        live.apply(&mut playhead, &mut world);
        live.release(&world);
        live.timeline().clips().len()
    };
    let grow = |id| act(id, path!(Transform.scale), by(1.0));
    for id in 1000..1100 {
        live.cue(grow(id).play(s(1)));
        assert_eq!(frame(&mut live), 0);
    }
    // It can still come, for what goes on by then.
    let pulse = grow(7).with_repeat(Repeat::forever());
    live.cue(pulse.play(s(1)));
    for _ in 0..100 {
        let x = path!(Transform.translation.x);
        live.cue(act(7, x, to(5.0)).play(s(1)));
        assert_eq!(frame(&mut live), 1);
    }
}

/// It has no clip that says when there is something to forget.
#[test]
fn a_subject_whose_clip_was_taken_back_is_released() {
    let mut world = world_starting_at(Vec3::default());
    let mut live = LiveTimeline::<World>::new();
    let grow = act(CUBE, path!(Transform.scale), by(1.0));
    let ids = live.cue_at(s(5), grow.play(s(1)));
    live.apply(&mut Playhead::new(), &mut world);
    assert!(live.take_back(ids[0]));
    live.release(&world);
    let mut timeline = live.into_timeline();
    assert!(!timeline.set_baseline(&CUBE, Transform::default()));
}

/// A part of a field that repeats forever, until something takes over
/// the whole field.
#[test]
fn what_is_covered_does_not_move() {
    let mut world = world_starting_at(Vec3::default());
    let mut live = LiveTimeline::<World>::new();
    let mut playhead = Playhead::new();
    let pulse = act(CUBE, path!(Transform.translation.x), to(5.0))
        .with_repeat(Repeat::forever());
    live.cue(pulse.play(s(1)));
    let y = act(CUBE, path!(Transform.translation.y), to(1.0))
        .with_repeat(Repeat::forever());
    live.cue_at(s(5), y.play(s(1)));
    let whole = vec3(9.0, 9.0, 9.0);
    let whole = act(CUBE, path!(Transform.translation), to(whole));
    live.cue_at(s(3), whole.play(s(1)));

    live.advance(s(4));
    live.apply(&mut playhead, &mut world);
    assert!(live.is_moving(), "`y` is still to come");
    live.forget_all_but(s(0));
    let here = world.subjects[&CUBE].translation;
    assert_eq!(here, vec3(9.0, 9.0, 9.0));
    assert_eq!(live.timeline().clips().len(), 1);

    live.interrupt();
    assert!(!live.is_moving());
    live.release(&world);
    assert!(live.timeline().is_empty());
}

/// Also after something before it was forgotten twice.
#[test]
fn a_planned_clip_goes_from_what_is_there_by_then() {
    let whole = |to_: f32, secs| {
        let place = path!(Transform.translation);
        act(CUBE, place, to(vec3(to_, to_, to_))).play(s(secs))
    };
    let mut world = world_starting_at(Vec3::default());
    let mut timeline = Timeline::new();
    let mut playhead = Playhead::new();
    timeline.insert(s(0), whole(1.0, 4));
    timeline.insert(s(1), whole(2.0, 1));
    timeline.insert(s(9), whole(8.0, 2));
    let mut at = |timeline: &mut Timeline<World>, at| {
        cube_at(timeline, &mut playhead, &mut world, at)
    };
    for time in [ms(1500), s(3)] {
        at(&mut timeline, time);
        timeline.forget_before(time);
    }
    timeline.insert(s(4), x_to(6.0)(eased(1000, ease::linear)));
    assert_eq!(at(&mut timeline, s(8)), vec3(6.0, 2.0, 2.0));
    assert_eq!(at(&mut timeline, s(9)), vec3(6.0, 2.0, 2.0));
    assert_eq!(at(&mut timeline, s(10)), vec3(7.0, 5.0, 5.0));
}

/// The same live, where something else moves it meanwhile.
#[test]
fn a_planned_cue_goes_from_where_the_world_moved_that_field() {
    let linear = |secs: u64| eased(secs * 1000, ease::linear);
    let mut world = world_starting_at(Vec3::default());
    let mut live = LiveTimeline::new();
    let mut playhead = Playhead::new();
    live.cue(x_to(1.0)(linear(4)));
    live.advance_to(s(1));
    live.cue(x_to(2.0)(linear(1)));
    live.cue_at(s(9), x_to(8.0)(linear(2)));
    let mut at = |world: &mut World, time| {
        live.advance_to(time);
        live.apply(&mut playhead, world);
        live.release(world);
        world.subjects[&CUBE].translation.x
    };
    at(&mut world, ms(1500));
    assert_eq!(at(&mut world, s(3)), 2.0);
    let cube = world.subjects.get_mut(&CUBE).unwrap();
    cube.translation.x = 6.0;
    let shown = [s(8), s(9), s(10)].map(|time| at(&mut world, time));
    assert_eq!(shown, [6.0, 6.0, 7.0]);
}

/// Also for who was there when it had no clip yet.
#[test]
fn a_field_is_the_same_for_all_before_its_first_clip() {
    let mut worlds =
        [(); 2].map(|()| world_starting_at(vec3(0.0, 0.0, 0.0)));
    let mut timeline = Timeline::new();
    let mut playhead = Playhead::new();
    timeline.insert(s(0), x_to(1.0)(eased(1000, ease::linear)));
    timeline.apply(&mut playhead, &mut worlds[0]);
    let baseline = Transform {
        scale: 5.0,
        ..Transform::default()
    };
    assert!(timeline.set_baseline(&CUBE, baseline));
    let grow = act(CUBE, path!(Transform.scale), by(1.0));
    timeline.insert(s(4), grow.play(s(1)));
    timeline.apply(playhead.seek(s(2)), &mut worlds[0]);
    timeline.apply(Playhead::new().seek(s(2)), &mut worlds[1]);
    assert_eq!(worlds[0].subjects[&CUBE].scale, 5.0);
    assert_eq!(worlds[0].subjects, worlds[1].subjects);
}

#[test]
fn a_timeline_lasts_as_long_as_what_is_on_it() {
    let linear = |secs: u64| eased(secs * 1000, ease::linear);
    let mut timeline = Timeline::<World>::new();
    timeline.insert(s(0), x_to(1.0)(linear(1)));
    let long = timeline.insert(s(1), x_to(2.0)(linear(8)))[0];
    // It takes the field over, but is not the last to end.
    let short = timeline.insert(s(2), x_to(3.0)(linear(1)))[0];
    assert_eq!(timeline.duration(), s(9));
    assert!(timeline.stop(long, s(4)));
    assert_eq!(timeline.duration(), s(4));
    assert!(timeline.remove(long));
    assert_eq!(timeline.duration(), s(3));
    // What is forgotten has been there.
    timeline.capture(&world_starting_at(Vec3::default()));
    timeline.forget_before(s(5));
    assert_eq!(timeline.duration(), s(3));
    assert!(!timeline.remove(short));

    let pause = [x_to(1.0)(linear(1)), Fragment::silent(s(1))];
    timeline.insert(s(6), pause.ord_chain());
    assert_eq!(timeline.duration(), s(8));
}
