//! The rules of a timeline, written down as simply as possible and as
//! slowly as that is, against the timeline itself.
//!
//! The model knows nothing of lanes, revisions or baking. It has a list
//! of clips and goes through it from the start for every single value:
//! each part of a subject belongs to the last clip that has started and
//! moves it, or something that it is a part of.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use motiongfx::prelude::*;

mod common;
use common::model::*;

struct Model {
    clips: Vec<Known>,
    starts: BTreeMap<u32, Thing>,
}

type Played<'a> = (&'a Known, Transition<Thing>);

impl Model {
    /// The value a part has at `at`, from the clip that has it.
    fn part(
        played: &[Played],
        start: [f32; PARTS],
        part: usize,
        at: Duration,
    ) -> f32 {
        let owner = played
            .iter()
            .rfind(|(known, _)| known.field.parts().contains(&part));
        owner.map_or(start[part], |(known, transition)| {
            transition.at(&known.clip, at, Thing::interp).parts()
                [part]
        })
    }

    fn at(&self, subject: u32, at: Moment) -> Thing {
        let start = self.starts[&subject].parts();
        let mut clips = self
            .clips
            .iter()
            .filter(|known| known.subject == subject)
            .filter(|known| Moment::after(known.clip.start) <= at)
            .collect::<Vec<_>>();
        clips.sort_by_key(|k| (k.clip.start, k.order, k.id));
        let mut played = Vec::<Played>::new();
        for known in clips {
            let now = known.clip.start;
            let from = [0, 1, 2, 3]
                .map(|part| Self::part(&played, start, part, now));
            // What has moved a part until now: a clip that starts now
            // has not, unless it is done at once.
            let ahead = |by: Duration| {
                let mut is_moving = false;
                let ahead = [0, 1, 2, 3].map(|part| {
                    if !known.field.parts().contains(&part) {
                        return from[part];
                    }
                    let mover = played.iter().rfind(|(other, _)| {
                        other.field.parts().contains(&part)
                            && (other.clip.start < now
                                || other.clip.end() == now)
                    });
                    let ahead =
                        mover.and_then(|(other, transition)| {
                            let interp = Thing::interp;
                            transition.ahead(
                                &other.clip,
                                now,
                                by,
                                interp,
                            )
                        });
                    is_moving |= ahead.is_some();
                    ahead.map_or(from[part], |all| all.parts()[part])
                });
                is_moving.then(|| Thing::from_parts(ahead))
            };
            let transition = Transition::new(
                &known.clip,
                Thing::from_parts(from),
                ahead,
                |_| Thing::from_parts(known.goal_of(from)),
            );
            played.push((known, transition));
        }
        let parts = [0, 1, 2, 3]
            .map(|part| Self::part(&played, start, part, at.time));
        Thing::from_parts(parts)
    }
}

/// A world with somebody who looks at it.
struct Viewer {
    world: World,
    playhead: Playhead,
    /// The things that are away.
    away: BTreeSet<u32>,
    /// What something had moved when it looked last.
    seen: BTreeSet<(u32, usize)>,
}

/// So many that they are more than the timeline keeps together.
fn subjects() -> u64 {
    static COUNT: std::sync::OnceLock<u64> =
        std::sync::OnceLock::new();
    *COUNT.get_or_init(|| {
        let count = std::env::var("SUBJECTS");
        count.map_or(3, |count| count.parse().unwrap())
    })
}

struct Watched {
    seed: u64,
    random: Random,
    timeline: Timeline<World>,
    model: Model,
    viewers: Vec<Viewer>,
    /// Everything before is forgotten.
    forgotten: Duration,
    /// The parts that something has moved, of each thing.
    moved: BTreeSet<(u32, usize)>,
    log: Vec<String>,
}

impl Run for Watched {
    fn new(seed: u64) -> Self {
        let things = (0..subjects() as u32).map(|id| {
            let nr = id as f32;
            (id, Thing::from_parts([nr, 1.0 + nr, 2.0, 3.0 - nr]))
        });
        let things = things.collect::<BTreeMap<_, _>>();
        let viewer = || Viewer {
            world: World {
                things: things.clone(),
            },
            playhead: Playhead::new(),
            away: BTreeSet::new(),
            seen: BTreeSet::new(),
        };
        let mut timeline = Timeline::new();
        // The same start for all, so that all viewers see the same.
        timeline.capture(&World {
            things: things.clone(),
        });
        Self {
            seed,
            random: Random::new(seed),
            timeline,
            viewers: vec![viewer(), viewer(), viewer()],
            model: Model {
                clips: Vec::new(),
                starts: things,
            },
            forgotten: Duration::ZERO,
            moved: BTreeSet::new(),
            log: Vec::new(),
        }
    }

    fn random(&mut self) -> &mut Random {
        &mut self.random
    }

    fn change(&mut self) {
        let what = self.random.below(17);
        match what {
            0 | 1 => {
                let Some(nr) = self.pick() else { return };
                let known = self.model.clips.remove(nr);
                self.log.push(format!("remove {:?}", known.id));
                assert!(self.timeline.remove(known.id));
            }
            2 | 3 => {
                let Some(nr) = self.pick() else { return };
                let to = self.time();
                let known = &mut self.model.clips[nr];
                known.clip.start = to;
                self.log.push(format!("move {:?} {to:?}", known.id));
                assert!(self.timeline.move_to(known.id, to));
            }
            4 => {
                let Some(nr) = self.pick() else { return };
                let motion = self.random.motion();
                let known = &mut self.model.clips[nr];
                known.clip.motion = motion;
                self.log.push(format!(
                    "motion {:?} {motion:?}",
                    known.id
                ));
                assert!(self.timeline.set_motion(known.id, motion));
            }
            5 => {
                // Also what runs already, from now on.
                let count = self.model.clips.len() as u64;
                if count == 0 {
                    return;
                }
                let nr = self.random.below(count) as usize;
                let at = self.time();
                let known = &mut self.model.clips[nr];
                if known
                    .clip
                    .stops_at
                    .is_some_and(|at| at <= self.forgotten)
                {
                    return;
                }
                known.clip.stops_at = Some(at);
                self.log.push(format!("stop {:?} {at:?}", known.id));
                // One that was forgotten is not there.
                let is_there = self.timeline.stop(known.id, at);
                assert!(is_there || !self.forgotten.is_zero());
            }
            6 | 7 => {
                let Some(nr) = self.pick() else { return };
                let order = self.random.below(6);
                let known = &mut self.model.clips[nr];
                known.order = order;
                self.log
                    .push(format!("order {:?} {order}", known.id));
                assert!(self.timeline.set_order(known.id, order));
            }
            8 if self.random.is_one_in(3) => {
                let at = self.time();
                self.log.push(format!("remove_after {at:?}"));
                let mut gone = self.timeline.remove_after(at);
                gone.sort_unstable();
                let clips = &mut self.model.clips;
                let after =
                    clips.extract_if(.., |k| k.clip.start > at);
                let mut after =
                    after.map(|k| k.id).collect::<Vec<_>>();
                after.sort_unstable();
                assert_eq!(gone, after);
            }
            9 if self.random.is_one_in(3) => {
                let at = self.time();
                self.log.push(format!("stop_running {at:?}"));
                self.timeline.stop_running(at);
                // Of each field the last that has started, if it runs.
                let clips = &mut self.model.clips;
                let mut last = Vec::<usize>::new();
                for nr in 0..clips.len() {
                    if clips[nr].clip.start > at {
                        continue;
                    }
                    let key = |nr: usize| {
                        let k = &clips[nr];
                        (k.clip.start, k.order, k.id)
                    };
                    let of = |nr: usize| {
                        (clips[nr].subject, clips[nr].field.parts())
                    };
                    match last.iter_mut().find(|o| of(**o) == of(nr))
                    {
                        Some(other) if key(*other) < key(nr) => {
                            *other = nr;
                        }
                        Some(_) => {}
                        None => last.push(nr),
                    }
                }
                for nr in last {
                    if at < clips[nr].clip.end() {
                        clips[nr].clip.stops_at = Some(at);
                    }
                }
            }
            10 if self.random.is_one_in(2) => {
                let by = ms(self.random.below(7) * 125);
                self.forgotten += by;
                let at = self.forgotten;
                self.log.push(format!("forget_before {at:?}"));
                // Who was not captured by now is not forgotten.
                let start = self.start();
                self.timeline.capture(&start);
                self.timeline.forget_before(at);
            }
            11 if self.random.is_one_in(3) => {
                if !self.forgotten.is_zero() {
                    return;
                }
                let id = self.random.below(subjects()) as u32;
                let mut new = self.model.starts[&id].parts();
                for (part, value) in new.iter_mut().enumerate() {
                    // What nothing moves is the world's.
                    if self.moved.contains(&(id, part)) {
                        *value = self.random.below(9) as f32;
                    }
                }
                let new = Thing::from_parts(new);
                self.log.push(format!("set_baseline {id} {new:?}"));
                if self.timeline.set_baseline(&id, new) {
                    self.model.starts.insert(id, new);
                }
            }
            _ => {
                let count = 1 + self.random.below(subjects());
                let mut all = Vec::new();
                for _ in 0..count {
                    all.push(self.random.known(subjects(), an_id()));
                }
                let at = self.time();
                let fragments = all.iter().map(Known::fragment);
                let every = ms(250 * self.random.below(3));
                let fragment = fragments.ord_flow(every);
                let ids = self.timeline.insert(at, fragment);
                for (nr, (mut known, id)) in
                    all.into_iter().zip(ids).enumerate()
                {
                    known.id = id;
                    let placed = self.timeline.clip(id).unwrap();
                    known.order = placed.order;
                    known.clip.start = at + every * nr as u32;
                    assert_eq!(placed.clip.start, known.clip.start);
                    self.log.push(format!("insert {known:?}"));
                    self.model.clips.push(known);
                }
            }
        }
        for known in &self.model.clips {
            for &part in known.field.parts() {
                self.moved.insert((known.subject, part));
            }
        }
    }

    fn look(&mut self) {
        let nr =
            self.random.below(self.viewers.len() as u64) as usize;
        // Someone goes and comes back as something else.
        if self.random.is_one_in(4) {
            let id = self.random.below(subjects()) as u32;
            let viewer = &mut self.viewers[nr];
            if viewer.away.remove(&id) {
                self.log.push(format!("viewer {nr}: {id} is back"));
                // What nothing moves is the world's.
                let mut other = self.model.starts[&id].parts();
                for (part, value) in other.iter_mut().enumerate() {
                    if viewer.seen.contains(&(id, part)) {
                        *value = 77.5;
                    }
                }
                let other = Thing::from_parts(other);
                viewer.world.things.insert(id, other);
                viewer.playhead.forget_subject(&self.timeline, &id);
            } else {
                self.log.push(format!("viewer {nr}: {id} goes"));
                viewer.away.insert(id);
                viewer.world.things.remove(&id);
            }
        }
        let time = self.time() + ms(self.random.below(4) * 45);
        let at = match self.random.below(5) {
            0 if time > self.forgotten => Moment::before(time),
            1 => self.viewers[nr]
                .playhead
                .moment()
                .max(Moment::after(self.forgotten)),
            _ => Moment::after(time),
        };
        self.log.push(format!("viewer {nr} at {at:?}"));
        // The start is that of all of them, whoever looks first.
        let start = self.start();
        self.timeline.capture(&start);
        self.timeline.bake();
        let viewer = &mut self.viewers[nr];
        viewer.playhead.seek(at);
        viewer.seen = self.moved.clone();
        if self.random.is_one_in(2) {
            self.timeline
                .sample(&mut viewer.playhead, &mut viewer.world);
        } else {
            self.timeline
                .apply(&mut viewer.playhead, &mut viewer.world);
        }
        for (id, thing) in &self.viewers[nr].world.things {
            let expected = self.model.at(*id, at).parts();
            let source = self.timeline.source_at::<_, Thing>(id, at);
            for (part, now) in thing.parts().into_iter().enumerate() {
                if !self.moved.contains(&(*id, part)) {
                    continue;
                }
                let expected = expected[part];
                assert!(
                    is_near(now, expected),
                    "seed {}, viewer {nr}, thing {id}, part {part}, \
                     {at:?}: {now} is not {expected}\n{}",
                    self.seed,
                    self.log.join("\n"),
                );
                let source = source.unwrap().parts()[part];
                assert!(
                    is_near(source, expected),
                    "seed {}, source of thing {id}, part {part}, \
                     {at:?}: {source} is not {expected}\n{}",
                    self.seed,
                    self.log.join("\n"),
                );
            }
        }
        self.check_times(at.time);
    }
}

impl Watched {
    fn start(&self) -> World {
        World {
            things: self.model.starts.clone(),
        }
    }

    /// One that can be changed: what was there before it is known.
    fn pick(&mut self) -> Option<usize> {
        let forgotten = self.forgotten;
        let open = self.model.clips.iter().enumerate();
        let open = open
            .filter(|(_, known)| {
                forgotten.is_zero() || known.clip.start >= forgotten
            })
            .map(|(nr, _)| nr)
            .collect::<Vec<_>>();
        (!open.is_empty()).then(|| {
            open[self.random.below(open.len() as u64) as usize]
        })
    }

    fn time(&mut self) -> Duration {
        self.random.time().max(self.forgotten)
    }

    /// What is asked of all clips together.
    fn check_times(&mut self, at: Duration) {
        let mut clips = self.timeline.clips();
        for placed in &clips {
            let known = self
                .model
                .clips
                .iter()
                .find(|known| known.id == placed.id)
                .expect("a clip that nobody put there");
            assert_eq!(known.clip.start, placed.clip.start);
            assert_eq!(known.clip.stops_at, placed.clip.stops_at);
            assert_eq!(known.order, placed.order);
        }
        clips.retain(|placed| placed.clip.start >= self.forgotten);
        let open = self.model.clips.iter();
        let open =
            open.filter(|known| known.clip.start >= self.forgotten);
        if !self.forgotten.is_zero() {
            // One that is done at once is forgotten at that moment.
            return;
        }
        assert_eq!(clips.len(), open.count());
        // It rests when no part of anything moves any more.
        let is_at_rest = self.timeline.is_at_rest_from(at);
        let clips = &self.model.clips;
        let is_expected = clips.iter().all(|known| {
            let key = |k: &Known| (k.clip.start, k.order, k.id);
            // Until all of it is taken over by one other.
            let taken = clips
                .iter()
                .filter(|other| {
                    other.subject == known.subject
                        && key(other) > key(known)
                        && known.field.parts().iter().all(|part| {
                            other.field.parts().contains(part)
                        })
                })
                .map(|other| other.clip.start)
                .min()
                .unwrap_or(Duration::MAX);
            known.clip.start <= at
                && known.clip.end().min(taken) <= at
        });
        assert_eq!(
            is_at_rest,
            is_expected,
            "seed {}, at rest from {at:?}\n{}",
            self.seed,
            self.log.join("\n"),
        );
    }
}

#[test]
fn it_is_what_the_rules_say() {
    check::<Watched>(400);
}
