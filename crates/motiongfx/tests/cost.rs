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

fn counted(value: f32) -> f32 {
    VALUES.set(VALUES.get() + 1);
    value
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

/// Whether one can go back in it, or it lets go of what is at rest.
#[test]
fn a_live_frame_allocates_only_for_what_changes() {
    for is_going_back in [true, false] {
        let mut world = World::new();
        let mut live =
            LiveTimeline::from_timeline(timeline(3), ms(0));
        let mut playhead = Playhead::new();
        let mut frames_with_an_allocation = 0;
        for _ in 0..500 {
            let cost = measure(|| {
                live.advance(ms(10));
                live.apply(&mut playhead, &mut world);
                if is_going_back {
                    live.forget_all_but(ms(100));
                } else {
                    live.release(&world);
                }
            });
            let count = cost.count_total;
            frames_with_an_allocation += usize::from(count > 0);
            assert!(count < 40, "{count}");
        }
        assert!(live.timeline().is_empty());
        // The first, and those in which a clip of each is forgotten.
        assert_eq!(frames_with_an_allocation, 4);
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

/// As all that come later are, when one is put before them.
#[test]
fn a_clip_with_another_number_is_left_alone() {
    let mut world = World::new();
    let up = |_| act(7, path!(f32), |x| counted(*x) + 1.0).play(s(1));
    let mut timeline = Timeline::new();
    let ids = timeline.insert(s(0), (0..100).map(up).ord_chain());
    let mut playhead = Playhead::new();
    timeline.apply(playhead.seek(ms(50_500)), &mut world);

    let mut renumber = |by: u64| {
        world.asked.set(0);
        VALUES.set(0);
        for (nr, id) in ids.iter().enumerate() {
            timeline.set_order(*id, nr as u64 + by);
        }
        timeline.apply(&mut playhead, &mut world);
        (world.asked.get(), VALUES.get())
    };
    assert_eq!(renumber(1), (0, 0));
    assert_eq!(renumber(1000), (0, 0));

    // What it takes over from is another one now.
    timeline.move_to(ids[50], s(49));
    timeline.set_order(ids[50], 0);
    VALUES.set(0);
    timeline.apply(&mut playhead, &mut world);
    assert_eq!(VALUES.get(), 51);
    assert_eq!(world.subjects[7], 50.0);
}
