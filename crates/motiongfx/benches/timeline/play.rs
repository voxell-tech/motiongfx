//! Playing a timeline. These are also compared with version 0.5, so
//! what they need of a version is in `version.rs`.

use std::array;
use std::hint::black_box;
use std::time::Duration;

use benchmark::Case;
use motiongfx::prelude::*;

use crate::version::{self, Context, Play};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct Id(pub u32);

/// Something with a field to move.
pub trait Subject: Clone + Default + Send + Sync + 'static {
    fn x() -> Path<Self, f32>;
}

#[derive(Clone, Default)]
#[allow(dead_code)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Subject for Point {
    fn x() -> Path<Self, f32> {
        path!(Point.x)
    }
}

/// 1 KB, of which little moves.
#[derive(Clone)]
#[allow(dead_code)]
pub struct Large {
    pub x: f32,
    pub rest: [f32; 255],
}

impl Default for Large {
    fn default() -> Self {
        let rest = [0.0; 255];
        Self { x: 0.0, rest }
    }
}

impl Subject for Large {
    fn x() -> Path<Self, f32> {
        path!(Large.x)
    }
}

/// Fields of four types.
#[derive(Clone, Default)]
pub struct Card {
    pub opacity: f32,
    pub place: [f32; 2],
    pub size: [f32; 3],
    pub color: [f32; 4],
}

pub fn mix<const N: usize>(
    a: &[f32; N],
    b: &[f32; N],
    t: f32,
) -> [f32; N] {
    array::from_fn(|nr| a[nr] + (b[nr] - a[nr]) * t)
}

pub struct World<S>(pub Vec<S>);

impl<S: Subject> World<S> {
    fn new(count: usize) -> Self {
        Self(vec![S::default(); count])
    }
}

impl<S: 'static> SubjectSource<Id, S> for World<S> {
    fn get_source(&self, id: Id) -> Option<&S> {
        self.0.get(id.0 as usize)
    }

    fn apply_source<R>(
        &mut self,
        id: Id,
        f: impl FnOnce(&mut S) -> R,
    ) -> Option<R> {
        self.0.get_mut(id.0 as usize).map(f)
    }
}

/// A clip that moves the `x` of a subject further.
#[derive(Clone, Copy)]
pub struct Step {
    /// After the clip before it, or the start.
    pub pause: Duration,
    pub duration: Duration,
    pub ease: EaseFn,
}

impl Step {
    pub fn new(duration: Duration) -> Self {
        let (pause, ease) = (Duration::ZERO, ease::linear);
        Self {
            pause,
            duration,
            ease,
        }
    }

    pub fn eased(ease: EaseFn) -> Self {
        Self {
            ease,
            ..Self::new(s(1))
        }
    }
}

/// The same clips on each of `count` subjects.
fn each(count: usize, steps: &[Step]) -> Vec<Vec<Step>> {
    vec![steps.to_vec(); count]
}

pub const SIZES: [usize; 5] = [1, 10, 100, 1_000, 10_000];

/// Goes through a second, and again.
pub fn sweep(frame: u64) -> Duration {
    ms(frame % 60 * 16 + 1)
}

/// Anywhere in `length`, each time somewhere else.
pub fn somewhere(frame: u64, length: Duration) -> Duration {
    let random = frame
        .wrapping_add(1)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .rotate_left(31)
        .wrapping_mul(0xbf58_476d_1ce4_e5b9);
    ms((random >> 20) % length.as_millis() as u64)
}

/// Shows one frame after another, each at the time `at` returns.
fn frames<S: Subject>(
    name: String,
    per: (usize, &'static str),
    count: usize,
    make: impl Fn(&mut Context) -> Play<S> + 'static,
    at: impl Fn(u64) -> Duration + Copy + 'static,
) -> Case {
    Case::new(name, per, move || {
        let mut context = version::context();
        let mut world = World::new(count);
        let mut play = make(&mut context);
        play.start(&context, &mut world);
        play.show(&context, at(0), &mut world);
        let mut frame = 0;
        move || {
            frame += 1;
            play.show(&context, at(frame), &mut world);
        }
    })
}

/// Makes a timeline and shows its first frame.
fn start<S: Subject>(
    name: String,
    count: usize,
    make: impl Fn(&mut Context) -> Play<S> + Clone + 'static,
) -> Case {
    Case::new(name, (count, "field"), move || {
        let mut world = World::new(count);
        let make = make.clone();
        move || {
            let mut context = version::context();
            let mut play = make(&mut context);
            play.start(&context, &mut world);
            play.show(&context, ms(1), &mut world);
            (context, play)
        }
    })
}

/// What one would write by hand for one motion: the least it takes.
struct Motion {
    from: f32,
    to: f32,
    start: f32,
    duration: f32,
    ease: EaseFn,
}

fn by_hand(count: usize) -> Case {
    let name = format!("by hand/{count}");
    Case::new(name, (count, "field"), move || {
        let mut world = World::<Point>::new(count);
        let motions = (0..count).map(|nr| Motion {
            from: nr as f32,
            to: nr as f32 + 72.0,
            start: 0.0,
            duration: 1.0,
            ease: black_box(ease::linear),
        });
        let motions = motions.collect::<Vec<_>>();
        let mut frame = 0;
        move || {
            frame += 1;
            let at = sweep(frame).as_secs_f32();
            for (motion, point) in motions.iter().zip(&mut world.0) {
                let done = (at - motion.start) / motion.duration;
                let share = (motion.ease)(done.clamp(0.0, 1.0));
                let way = motion.to - motion.from;
                point.x = motion.from + way * share;
            }
        }
    })
}

/// Things that each move now and then, ten at a time: a film.
fn film(count: usize) -> Vec<Vec<Step>> {
    const CLIPS: usize = 10;
    let pause = s(count as u64 / CLIPS as u64) - ms(200);
    let things = (0..count).map(|nr| {
        let first = pause.mul_f64(nr as f64 / count as f64);
        let step = |pause| Step {
            pause,
            ..Step::new(s(1))
        };
        let others = (1..CLIPS).map(|_| step(pause));
        [step(first)].into_iter().chain(others).collect()
    });
    things.collect()
}

pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let floor = |count: usize| format!("by hand/{count}");
    let points = |steps: Vec<Vec<Step>>| {
        move |context: &mut Context| {
            version::play_x::<Point>(context, &steps)
        }
    };
    let second = Step::new(s(1));

    cases.extend(SIZES.map(by_hand));
    for n in SIZES {
        let make = points(each(n, &[second]));
        cases.push(start(format!("start/{n}"), n, make));
    }
    let n = 1_000;
    let cards = move |c: &mut Context| version::play_cards(c, n);
    cases.push(start_cards(n, cards));
    let steps = each(n, &[second]);
    let large =
        move |c: &mut Context| version::play_x::<Large>(c, &steps);
    cases.push(start(format!("start, 1 KB each/{n}"), n, large));
    let make = points(film(n));
    cases.push(start(format!("start, a film/{n}"), n, make));

    for n in SIZES {
        let make = points(each(n, &[second]));
        let name = format!("all move/{n}");
        cases.push(
            frames(name, (n, "field"), n, make, sweep)
                .with_floor(floor(n)),
        );
    }
    let curves: [(&str, EaseFn); 2] = [
        ("sine", ease::sine::ease_in_out),
        ("expo", ease::expo::ease_in_out),
    ];
    for (curve, ease) in curves {
        let make = points(each(n, &[Step::eased(ease)]));
        let name = format!("all move, {curve}/{n}");
        cases.push(
            frames(name, (n, "field"), n, make, sweep)
                .with_floor(floor(n)),
        );
    }
    cases.push(card_frames(n).with_floor(floor(n)));
    let steps = each(n, &[second]);
    let make =
        move |c: &mut Context| version::play_x::<Large>(c, &steps);
    let name = format!("all move, 1 KB each/{n}");
    cases.push(
        frames(name, (n, "field"), n, make, sweep)
            .with_floor(floor(n)),
    );

    for n in SIZES {
        // All but one are done after a second.
        let mut steps = each(n, &[second]);
        steps[n / 2] = vec![Step::new(s(100_000))];
        cases.push(frames(
            format!("one moves/{n}"),
            (1, "frame"),
            n,
            points(steps),
            |frame| s(2) + ms(16) * (frame % 100_000) as u32,
        ));
    }
    cases.push(frames(
        "at rest/10000".into(),
        (1, "frame"),
        10_000,
        points(each(10_000, &[second])),
        |frame| s(2) + ms(16) * (frame % 100_000) as u32,
    ));
    for n in [1_000, 10_000] {
        cases.push(frames(
            format!("a film/{n}"),
            (1, "frame"),
            n,
            points(film(n)),
            |frame| ms(16) * (frame % 50_000) as u32,
        ));
    }

    let steps = each(n, &[second; 3]);
    cases.push(frames(
        format!("jump, 3 clips each/{n}"),
        (n, "field"),
        n,
        points(steps),
        |frame| somewhere(frame, s(3)),
    ));
    cases.push(frames(
        format!("jump, a film/{n}"),
        (1, "frame"),
        n,
        points(film(n)),
        |frame| somewhere(frame, s(1_000)),
    ));

    // Few fields for a long time.
    let long = [ms(100); 3_000].map(Step::new);
    let make = points(each(10, &long));
    cases.push(start("start, 3000 clips each/10".into(), 10, make));
    let make = points(each(10, &long));
    let per = (10, "field");
    let at = |frame| ms(16) * (frame % 18_000) as u32;
    let name = "all move, 3000 clips each/10".into();
    cases.push(frames(name, per, 10, make, at).with_floor(floor(10)));

    cases.push(own_timelines(1_000).with_floor(floor(1_000)));
    cases
}

/// As in a game, where each thing has a timeline of its own.
fn own_timelines(count: usize) -> Case {
    let name = format!("all move, a timeline each/{count}");
    Case::new(name, (count, "field"), move || {
        let mut context = version::context();
        let mut worlds = Vec::new();
        for _ in 0..count {
            let mut world = World::<Point>::new(1);
            let steps = each(1, &[Step::new(s(1)); 3]);
            let mut play = version::play_x(&mut context, &steps);
            play.start(&context, &mut world);
            worlds.push((play, world));
        }
        let mut frame = 0;
        move || {
            frame += 1;
            for (play, world) in &mut worlds {
                play.show(&context, sweep(frame), world);
            }
        }
    })
}

impl Subject for Card {
    fn x() -> Path<Self, f32> {
        path!(Card.opacity)
    }
}

fn start_cards(
    count: usize,
    make: impl Fn(&mut Context) -> Play<Card> + Clone + 'static,
) -> Case {
    let mut case =
        start(format!("start, 4 fields each/{count}"), count, make);
    case.units = count * 4;
    case
}

fn card_frames(count: usize) -> Case {
    frames(
        format!("all move, 4 fields each/{count}"),
        (count * 4, "field"),
        count,
        move |context| version::play_cards(context, count),
        sweep,
    )
}
