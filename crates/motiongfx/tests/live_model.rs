//! A live timeline whose world other things move too, against the
//! simplest that does the same: it goes from frame to frame, and every
//! part of a subject has the clip that moves it, or it is the world's.

use std::collections::BTreeMap;
use std::time::Duration;

use motiongfx::prelude::*;

mod common;
use common::model::*;

type Played = (Known, Transition<Thing>);

/// The clips of one subject.
#[derive(Default)]
struct Moved {
    /// Not started, or started while there was nothing to move.
    waiting: Vec<Known>,
    /// In the order in which they started.
    played: Vec<Played>,
    /// Whether there was one, since everything was let go.
    has_clips: bool,
    /// Whether the subject was there since.
    is_known: bool,
}

fn key(known: &Known) -> (Duration, u64, ClipId) {
    (known.clip.start, known.order, known.id)
}

fn is_over(a: FieldOf, b: FieldOf) -> bool {
    a.parts().iter().any(|part| b.parts().contains(part))
}

fn is_all_over(a: FieldOf, b: FieldOf) -> bool {
    b.parts().iter().all(|part| a.parts().contains(part))
}

impl Moved {
    fn owner(&self, part: usize) -> Option<&Played> {
        let mut played = self.played.iter();
        played.rfind(|(known, _)| known.field.parts().contains(&part))
    }

    /// Lets everything start that does until `now`, from what is there.
    fn start(&mut self, now: Duration, thing: &Thing) {
        self.waiting.sort_by_key(key);
        while let Some(known) =
            self.waiting.first().filter(|k| k.clip.start <= now)
        {
            let known = known.clone();
            let at = known.clip.start;
            let from = [0, 1, 2, 3].map(|part| {
                let owner = self.owner(part);
                owner.map_or(thing.parts()[part], |(other, all)| {
                    all.at(&other.clip, at, Thing::interp).parts()
                        [part]
                })
            });
            let ahead = |by: Duration| {
                let mut is_moving = false;
                let ahead = [0, 1, 2, 3].map(|part| {
                    if !known.field.parts().contains(&part) {
                        return from[part];
                    }
                    let mover = self.played.iter().rfind(|(k, _)| {
                        k.field.parts().contains(&part)
                            && (k.clip.start < at
                                || k.clip.end() == at)
                    });
                    let ahead = mover.and_then(|(k, all)| {
                        all.ahead(&k.clip, at, by, Thing::interp)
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
            self.waiting.remove(0);
            self.played.push((known, transition));
        }
    }

    /// Which clips are still there once everything is let go that is
    /// at rest: what runs, and what is over a part of something that
    /// is still there. What starts now can still be taken over.
    fn kept(&self, now: Duration) -> Vec<ClipId> {
        let played = self.played.iter().map(|(known, _)| known);
        let mut all = played.chain(&self.waiting).collect::<Vec<_>>();
        all.retain(|known| known.clip.start < now);
        all.sort_by_key(|known| key(known));
        let mut kept = Vec::<&Known>::new();
        for (nr, known) in all.iter().enumerate() {
            let is_covered = all[nr + 1..]
                .iter()
                .any(|later| is_all_over(later.field, known.field));
            let is_under = kept
                .iter()
                .any(|other| is_over(other.field, known.field));
            if !is_covered && (known.clip.end() > now || is_under) {
                kept.push(known);
            }
        }
        kept.into_iter().map(|known| known.id).collect()
    }

    fn release(&mut self, now: Duration) {
        let kept = self.kept(now);
        let is_kept = |known: &Known| {
            known.clip.start >= now || kept.contains(&known.id)
        };
        self.played.retain(|(known, _)| is_kept(known));
        self.waiting.retain(is_kept);
        self.has_clips =
            !(self.played.is_empty() && self.waiting.is_empty());
        self.is_known &= self.has_clips;
    }
}

const SUBJECTS: u64 = 3;

struct Watched {
    seed: u64,
    random: Random,
    live: LiveTimeline<World>,
    playhead: Playhead,
    world: World,
    expected: World,
    moved: BTreeMap<u32, Moved>,
    /// Whether what is at rest is the world's now.
    is_released: bool,
    log: Vec<String>,
}

impl Run for Watched {
    fn new(seed: u64) -> Self {
        let things = (0..SUBJECTS as u32)
            .map(|id| (id, Thing::from_parts([id as f32; PARTS])));
        let world = World {
            things: things.collect(),
        };
        Self {
            seed,
            random: Random::new(seed),
            live: LiveTimeline::new(),
            playhead: Playhead::new(),
            expected: world.clone(),
            world,
            moved: (0..SUBJECTS as u32)
                .map(|id| (id, Moved::default()))
                .collect(),
            is_released: true,
            log: Vec::new(),
        }
    }

    fn random(&mut self) -> &mut Random {
        &mut self.random
    }

    fn change(&mut self) {
        let now = self.live.now();
        match self.random.below(12) {
            0 | 1 if self.is_released => {
                // Something else moves what is free.
                let id = self.random.below(SUBJECTS) as u32;
                let part = self.random.below(4) as usize;
                let to = self.random.below(50) as f32 + 100.0;
                if !self.world.things.contains_key(&id) {
                    return;
                }
                let mut moved = Moved::default();
                std::mem::swap(
                    &mut moved,
                    self.moved.get_mut(&id).unwrap(),
                );
                let is_free = moved.owner(part).is_none();
                self.moved.insert(id, moved);
                if is_free {
                    self.log
                        .push(format!("{id}.{part} is set to {to}"));
                    for world in [&mut self.world, &mut self.expected]
                    {
                        let thing =
                            world.things.get_mut(&id).unwrap();
                        let mut parts = thing.parts();
                        parts[part] = to;
                        *thing = Thing::from_parts(parts);
                    }
                }
            }
            2 => {
                let all =
                    self.moved.values().flat_map(|m| &m.waiting);
                let ids =
                    all.map(|known| known.id).collect::<Vec<_>>();
                if ids.is_empty() {
                    return;
                }
                let id =
                    ids[self.random.below(ids.len() as u64) as usize];
                let mut is_expected = false;
                for moved in self.moved.values_mut() {
                    moved.waiting.retain(|known| {
                        let goes =
                            known.id == id && known.clip.start > now;
                        is_expected |= goes;
                        !goes
                    });
                }
                self.log.push(format!("take back {id:?}"));
                assert_eq!(self.live.take_back(id), is_expected);
            }
            3 if self.random.is_one_in(4) => {
                self.log.push("interrupt".into());
                self.live.interrupt();
                for moved in self.moved.values_mut() {
                    moved.waiting.retain(|k| k.clip.start <= now);
                }
            }
            4 if self.random.is_one_in(4) => {
                self.log.push("freeze".into());
                self.live.freeze();
                for moved in self.moved.values_mut() {
                    moved.waiting.retain(|k| k.clip.start <= now);
                    let played =
                        moved.played.iter_mut().map(|(k, _)| k);
                    let mut all = played
                        .chain(&mut moved.waiting)
                        .collect::<Vec<_>>();
                    all.sort_by_key(|known| key(known));
                    let mut fields = Vec::new();
                    for known in all.into_iter().rev() {
                        if fields.contains(&known.field) {
                            continue;
                        }
                        fields.push(known.field);
                        if now < known.clip.end() {
                            known.clip.stops_at = Some(now);
                        }
                    }
                }
            }
            _ => {
                let mut known = self.random.known(SUBJECTS, an_id());
                let later = ms(self.random.below(5) * 250);
                let at = match self.random.below(3) {
                    0 => now + later,
                    _ => now,
                };
                known.clip.start = at;
                let ids = self.live.cue_at(at, known.fragment());
                known.id = ids[0];
                known.order =
                    self.live.timeline().clip(ids[0]).unwrap().order;
                self.log.push(format!("cue {known:?}"));
                let moved = self.moved.get_mut(&known.subject);
                let moved = moved.unwrap();
                moved.has_clips = true;
                moved.waiting.push(known);
            }
        }
    }

    fn look(&mut self) {
        let by = ms(self.random.below(6) * 125);
        self.live.advance(by);
        let now = self.live.now();
        if self.random.is_one_in(6) {
            let id = self.random.below(SUBJECTS) as u32;
            if self.world.things.remove(&id).is_some() {
                self.log.push(format!("{id} goes"));
                self.expected.things.remove(&id);
                self.live.release(&self.world);
                self.release(now);
            } else {
                self.log.push(format!("{id} is back"));
                let new = [0; 4].map(|_| self.random.below(9) as f32);
                let new = Thing::from_parts(new);
                self.world.things.insert(id, new);
                self.expected.things.insert(id, new);
                let timeline = self.live.timeline();
                self.playhead.forget_subject(timeline, &id);
            }
        }
        self.log.push(format!("apply at {now:?}"));
        self.live.apply(&mut self.playhead, &mut self.world);
        for (id, thing) in &mut self.expected.things {
            let moved = self.moved.get_mut(id).unwrap();
            moved.start(now, thing);
            moved.is_known = moved.has_clips;
            let mut parts = thing.parts();
            for (part, value) in parts.iter_mut().enumerate() {
                if let Some((known, all)) = moved.owner(part) {
                    let all = all.at(&known.clip, now, Thing::interp);
                    *value = all.parts()[part];
                }
            }
            *thing = Thing::from_parts(parts);
        }
        for (id, thing) in &self.world.things {
            let expected = self.expected.things[id].parts();
            for (part, now) in thing.parts().into_iter().enumerate() {
                let expected = expected[part];
                assert!(
                    is_near(now, expected),
                    "seed {}, thing {id}, part {part}: {now} is not \
                     {expected}\n{}",
                    self.seed,
                    self.log.join("\n"),
                );
            }
        }
        self.is_released = !self.random.is_one_in(5);
        if self.is_released {
            self.log.push("release".into());
            self.live.release(&self.world);
            self.release(now);
        }
    }
}

impl Watched {
    fn release(&mut self, now: Duration) {
        for (id, moved) in &mut self.moved {
            match self.expected.things.get(id) {
                Some(thing) => {
                    moved.start(now, thing);
                    moved.is_known = moved.has_clips;
                    moved.release(now);
                }
                // Known and gone, or not there yet.
                None if moved.is_known => {
                    *moved = Moved::default();
                }
                None => moved.release(now),
            }
        }
        let count = self.moved.values();
        let count = count.map(|m| m.played.len() + m.waiting.len());
        assert_eq!(
            self.live.timeline().clips().len(),
            count.sum::<usize>(),
            "seed {}: clips\n{}",
            self.seed,
            self.log.join("\n"),
        );
    }
}

#[test]
fn it_is_what_the_rules_say() {
    check::<Watched>(400);
}
