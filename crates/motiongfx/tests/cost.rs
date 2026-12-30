//! What a timeline must never cost, however busy the computer is that
//! runs this. How long things take is measured in `benchmark`.

use std::cell::Cell;

use allocation_counter::measure;
use motiongfx::prelude::*;

const SUBJECTS: u32 = 1000;

thread_local! {
    /// How often a value was worked out.
    static VALUES: Cell<usize> = const { Cell::new(0) };
}

fn counted(progress: f32) -> f32 {
    VALUES.set(VALUES.get() + 1);
    progress
}

/// Counts how often it is asked for a subject.
struct World {
    subjects: Vec<f32>,
    asked: Cell<usize>,
}

impl World {
    fn new() -> Self {
        let subjects = vec![0.0; SUBJECTS as usize];
        let asked = Cell::new(0);
        Self { subjects, asked }
    }
}

impl SubjectSource<u32, f32> for World {
    fn get_source(&self, id: u32) -> Option<&f32> {
        self.asked.set(self.asked.get() + 1);
        self.subjects.get(id as usize)
    }

    fn apply_source<R>(
        &mut self,
        id: u32,
        f: impl FnOnce(&mut f32) -> R,
    ) -> Option<R> {
        self.asked.set(self.asked.get() + 1);
        self.subjects.get_mut(id as usize).map(f)
    }
}

fn clip(subject: u32) -> Fragment<World> {
    act(subject, path!(f32), by(1.0))
        .with_ease(counted)
        .play(s(1))
}

/// So many clips for every subject, one after another.
fn timeline(clips: usize) -> Timeline<World> {
    let subjects = (0..SUBJECTS)
        .map(|subject| (0..clips).map(|_| clip(subject)).ord_chain());
    subjects.ord_all().into()
}

#[test]
fn a_frame_allocates_nothing() {
    let mut timeline = timeline(3);
    let mut world = World::new();
    let mut playhead = Playhead::new();
    timeline.apply(&mut playhead, &mut world);

    // On and on, into the end and out of it, and back.
    for time in [1, 20, 990, 1010, 2500, 2999, 3500, 3600, 1500, 0] {
        let cost = measure(|| {
            timeline.apply(playhead.seek(ms(time)), &mut world);
        });
        assert_eq!(cost.count_total, 0, "at {time} ms");
    }
}

#[test]
fn a_clip_takes_a_few_hundred_bytes() {
    let mut world = World::new();
    for (clips, most) in [(1, 520), (10, 330)] {
        let mut kept = None;
        let cost = measure(|| {
            let mut timeline = timeline(clips);
            let mut playhead = Playhead::new();
            timeline.apply(&mut playhead, &mut world);
            kept = Some((timeline, playhead));
        });
        let bytes = cost.bytes_current;
        let bytes = bytes / (i64::from(SUBJECTS) * clips as i64);
        assert!(bytes <= most, "{bytes} for each of {clips}");
    }
}

/// So a frame costs what moves in it, and not what is in the
/// timeline.
#[test]
fn what_is_at_rest_is_left_alone() {
    let mut timeline = timeline(3);
    let mut world = World::new();
    let mut playhead = Playhead::new();
    timeline.insert(s(9), clip(7));
    timeline.apply(playhead.seek(s(4)), &mut world);

    for (time, moving) in [(5, 0), (8, 0), (9, 1), (10, 1), (12, 0)] {
        let before = (world.asked.get(), VALUES.get());
        timeline.apply(playhead.seek(s(time)), &mut world);
        let after = (world.asked.get(), VALUES.get());
        let counts = (after.0 - before.0, after.1 - before.1);
        assert_eq!(counts, (moving, moving), "at {time} s");
    }
}
