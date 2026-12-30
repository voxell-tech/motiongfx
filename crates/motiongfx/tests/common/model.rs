//! What the two models of a timeline have in common: a world, clips as
//! whoever put them there knows them, and random runs.

use std::collections::BTreeMap;
use std::time::Duration;

use motiongfx::prelude::*;

pub const PARTS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Thing {
    pub place: Place,
    pub size: f32,
}

impl Thing {
    pub fn parts(self) -> [f32; PARTS] {
        [self.place.x, self.place.y, self.place.z, self.size]
    }

    pub fn from_parts([x, y, z, size]: [f32; PARTS]) -> Self {
        Self {
            place: Place { x, y, z },
            size,
        }
    }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Interpolation<()> for Place {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        Self {
            x: lerp(a.x, b.x, t),
            y: lerp(a.y, b.y, t),
            z: lerp(a.z, b.z, t),
        }
    }
}

impl Interpolation<()> for Thing {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        Self {
            place: Place::interp(&a.place, &b.place, t),
            size: lerp(a.size, b.size, t),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct World {
    pub things: BTreeMap<u32, Thing>,
}

impl SubjectSource<u32, Thing> for World {
    fn get_source(&self, id: u32) -> Option<&Thing> {
        self.things.get(&id)
    }

    fn apply_source<R>(
        &mut self,
        id: u32,
        f: impl FnOnce(&mut Thing) -> R,
    ) -> Option<R> {
        self.things.get_mut(&id).map(f)
    }
}

/// Which parts a field has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldOf {
    All,
    Place,
    X,
    Y,
    Size,
}

impl FieldOf {
    pub fn parts(self) -> &'static [usize] {
        match self {
            Self::All => &[0, 1, 2, 3],
            Self::Place => &[0, 1, 2],
            Self::X => &[0],
            Self::Y => &[1],
            Self::Size => &[3],
        }
    }
}

/// A clip, as whoever put it there knows it.
#[derive(Clone, Debug)]
pub struct Known {
    pub id: ClipId,
    pub subject: u32,
    pub field: FieldOf,
    /// Added to what it starts from, or what it becomes.
    pub is_by: bool,
    pub goal: f32,
    pub order: u64,
    pub clip: Clip,
}

impl Known {
    pub fn goal_of(&self, from: [f32; PARTS]) -> [f32; PARTS] {
        let mut to = from;
        for &part in self.field.parts() {
            let goal = self.goal * (1.0 + part as f32);
            to[part] = match self.is_by {
                true => from[part] + goal,
                false => goal,
            };
        }
        to
    }

    pub fn fragment(&self) -> Fragment<World> {
        let Self { is_by, goal, .. } = *self;
        let go = move |from: f32, part: usize| {
            let goal = goal * (1.0 + part as f32);
            if is_by { from + goal } else { goal }
        };
        let place = move |from: &Place| Place {
            x: go(from.x, 0),
            y: go(from.y, 1),
            z: go(from.z, 2),
        };
        let (repeat, motion) = (self.clip.repeat, self.clip.motion);
        macro_rules! play {
            ($path:expr, $action:expr) => {
                act(self.subject, $path, $action)
                    .with_repeat(repeat)
                    .with_motion(motion)
            };
        }
        match self.field {
            FieldOf::All => {
                play!(path!(Thing), move |all: &Thing| {
                    Thing {
                        place: place(&all.place),
                        size: go(all.size, 3),
                    }
                })
            }
            FieldOf::Place => play!(path!(Thing.place), place),
            FieldOf::X => {
                play!(path!(Thing.place.x), move |x: &f32| go(*x, 0))
            }
            FieldOf::Y => {
                play!(path!(Thing.place.y), move |y: &f32| go(*y, 1))
            }
            FieldOf::Size => {
                play!(path!(Thing.size), move |size: &f32| go(
                    *size, 3
                ))
            }
        }
    }
}

pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        let mut random =
            Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        random.below(1);
        random
    }

    pub fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % end
    }

    pub fn is_one_in(&mut self, count: u64) -> bool {
        self.below(count) == 0
    }

    pub fn time(&mut self) -> Duration {
        // Whole steps, so that much starts and ends together.
        ms(self.below(28) * 250)
    }

    pub fn motion(&mut self) -> Motion {
        let duration = ms(250 * self.below(9));
        match self.below(6) {
            0 => Motion::Ease {
                duration: ms(0),
                ease: ease::linear,
            },
            1 => Motion::Ease {
                duration,
                ease: ease::linear,
            },
            2 | 3 => Motion::Ease {
                duration,
                ease: ease::cubic::ease_in_out,
            },
            4 => Motion::Spring(Spring::BOUNCY),
            _ => Motion::Spring(Spring::new(0.25, 1.0)),
        }
    }

    pub fn known(&mut self, subjects: u64, id: ClipId) -> Known {
        let repeat = match self.below(9) {
            0 => Repeat::times(3).alternating(),
            1 => Repeat::times(2),
            2 => Repeat::forever(),
            3 => Repeat::forever().alternating(),
            _ => Repeat::ONCE,
        };
        let motion = self.motion();
        let field = [
            FieldOf::All,
            FieldOf::Place,
            FieldOf::Place,
            FieldOf::X,
            FieldOf::X,
            FieldOf::Y,
            FieldOf::Size,
        ][self.below(7) as usize];
        Known {
            id,
            subject: self.below(subjects) as u32,
            field,
            is_by: self.is_one_in(2),
            goal: self.below(40) as f32 - 20.0,
            order: 0,
            clip: Clip {
                repeat,
                ..Clip::new(motion)
            },
        }
    }
}

pub fn an_id() -> ClipId {
    let thing = act(0, path!(Thing.size), to(1.0));
    let timeline = Timeline::<World>::from(thing.play(s(1)));
    timeline.clips()[0].id
}

pub fn is_near(a: f32, b: f32) -> bool {
    a == b || (a - b).abs() <= 2e-4 * (1.0 + a.abs().max(b.abs()))
}

/// One thing that is done, with random numbers of its own, so that
/// the others stay what they are without it.
#[derive(Clone, Copy)]
struct Step {
    is_change: bool,
    seed: u64,
}

fn steps(seed: u64) -> Vec<Step> {
    let mut random = Random::new(seed);
    let mut steps = Vec::new();
    for _ in 0..60 {
        for (count, is_change) in
            [(random.below(3), true), (random.below(3), false)]
        {
            for _ in 0..count {
                let seed = random.below(u64::MAX >> 11) | 1;
                steps.push(Step { is_change, seed });
            }
        }
    }
    steps
}

/// Something that is changed and looked at beside a model of it. What
/// it finds wrong it panics with.
pub trait Run {
    fn new(seed: u64) -> Self;
    fn random(&mut self) -> &mut Random;
    fn change(&mut self);
    fn look(&mut self);
}

fn message<R: Run>(seed: u64, steps: &[Step]) -> Option<String> {
    let run = std::panic::AssertUnwindSafe(|| {
        let mut run = R::new(seed);
        for step in steps {
            *run.random() = Random::new(step.seed);
            match step.is_change {
                true => run.change(),
                false => run.look(),
            }
        }
    });
    let error = std::panic::catch_unwind(run).err()?;
    Some(match error.downcast::<String>() {
        Ok(message) => *message,
        Err(_) => "something else".into(),
    })
}

/// Leaves out whatever it goes wrong without.
fn shrink<R: Run>(seed: u64, mut steps: Vec<Step>) -> String {
    let mut size = steps.len() / 2;
    loop {
        let before = steps.len();
        let mut at = 0;
        while at < steps.len() {
            let mut fewer = steps.clone();
            fewer.drain(at..(at + size).min(steps.len()));
            if message::<R>(seed, &fewer).is_some() {
                steps = fewer;
            } else {
                at += size;
            }
        }
        if size > 1 {
            size /= 2;
        } else if steps.len() == before {
            break;
        }
    }
    message::<R>(seed, &steps).unwrap()
}

/// Goes through `count` random runs, or through `SEEDS` of them from
/// `FIRST_SEED` on, and shows the first that go wrong as short as they
/// can be.
pub fn check<R: Run>(count: u64) {
    let read = |name: &str| std::env::var(name).ok()?.parse().ok();
    let first = read("FIRST_SEED").unwrap_or(1);
    let count = read("SEEDS").unwrap_or(count);
    std::panic::set_hook(Box::new(|_| {}));
    let mut wrong = 0;
    let mut told = String::new();
    for seed in first..first + count {
        let steps = steps(seed);
        if message::<R>(seed, &steps).is_some() {
            wrong += 1;
            if wrong <= 3 {
                told += &shrink::<R>(seed, steps);
                told += "\n\n";
            }
        }
    }
    let _ = std::panic::take_hook();
    assert_eq!(wrong, 0, "\n{told}");
}
