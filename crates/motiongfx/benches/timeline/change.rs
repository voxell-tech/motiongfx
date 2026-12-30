//! Changing a timeline while it plays.

use benchmark::Case;
use motiongfx::prelude::*;

use crate::play::{Id, Point, World};

type Points = World<Point>;

fn to_x(id: u32, to_: f32) -> Act<Id, Point, f32, impl Action<f32>> {
    act(Id(id), path!(Point.x), to(to_))
}

/// `clips` on each of `count` subjects, each a second long, as it is
/// shown at `at`.
struct Playing {
    timeline: Timeline<Points>,
    playhead: Playhead,
    world: Points,
}

impl Playing {
    fn new(count: usize, clips: usize) -> Self {
        let clips = (0..count as u32).map(|id| {
            let one = |nr| to_x(id, nr as f32).play(s(1));
            (0..clips).map(one).ord_chain()
        });
        let mut playing = Self {
            timeline: clips.ord_all().into(),
            playhead: Playhead::new(),
            world: World(vec![Point::default(); count]),
        };
        playing.show(ms(0));
        playing
    }

    fn show(&mut self, at: std::time::Duration) {
        self.timeline.apply(self.playhead.seek(at), &mut self.world);
    }
}

pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let sizes =
        [(1, 10), (1, 1_000), (8, 8_000), (1_000, 1), (10_000, 1)];
    for (fields, clips) in sizes {
        let end = s(clips as u64);
        // With a frame after each of both.
        cases.push(Case::new(
            format!(
                "add and remove a clip, {clips} clips each/{fields}"
            ),
            (1, "time"),
            move || {
                let mut playing = Playing::new(fields, clips);
                playing.show(end);
                let mut nr = 0;
                move || {
                    // Ten of them, each with room for one more after
                    // its first time.
                    nr = (nr + 1) % 10;
                    let field = nr * fields / 10;
                    let clip = to_x(field as u32, 5.0).play(s(1));
                    let ids = playing.timeline.insert(end, clip);
                    playing.show(end + ms(100));
                    playing.timeline.remove(ids[0]);
                    playing.show(end);
                }
            },
        ));
    }

    for clips in [10, 1_000] {
        cases.push(Case::new(
            format!("drag the clip that is shown/{clips}"),
            (1, "time"),
            move || {
                let mut playing = Playing::new(10, clips);
                let start = s(clips as u64 / 2);
                playing.show(start + ms(500));
                let clips = playing.timeline.clips();
                let dragged = clips
                    .iter()
                    .find(|placed| placed.clip.start == start);
                let dragged = dragged.unwrap().id;
                let mut nr = 0;
                move || {
                    nr = (nr + 1) % 50;
                    let to = start + ms(nr);
                    playing.timeline.move_to(dragged, to);
                    playing.show(start + ms(500));
                }
            },
        ));
    }

    for fields in [10, 1_000] {
        cases.push(Case::new(
            format!("all move, springs/{fields}"),
            (fields, "field"),
            move || {
                let clips = (0..fields as u32)
                    .map(|id| to_x(id, 9.0).spring(Spring::BOUNCY));
                let mut world: Points =
                    World(vec![Point::default(); fields]);
                let mut timeline = Timeline::from(clips.ord_all());
                let mut playhead = Playhead::new();
                let mut frame = 0;
                move || {
                    frame = (frame + 1) % 60;
                    let at = playhead.seek(ms(frame * 14));
                    timeline.apply(at, &mut world);
                }
            },
        ));
    }

    // Everything has had its goal changed a few times when it comes
    // to rest, as buttons, doors and enemies have.
    for (fields, cues) in [(100, 10), (1_000, 10), (1_000, 100)] {
        let of = format!("{cues} of {fields}");
        for (name, is_going_back) in [
            ("a live frame, a second kept", true),
            ("a live frame, nothing kept", false),
        ] {
            cases.push(Case::new(
                format!("{name}/{of}"),
                (1, "frame"),
                move || live(fields, fields, cues, is_going_back),
            ));
        }
    }
    // A crowd that has moved once, and few of them since.
    for crowd in [10_000, 100_000] {
        cases.push(Case::new(
            format!("a live frame, after a crowd/10 of {crowd}"),
            (1, "frame"),
            move || live(crowd, 100, 10, false),
        ));
    }

    // Each swings until something moves all of it to where it stays.
    let fields = 1_000;
    cases.push(Case::new(
        format!("at rest, once it repeated/{fields}"),
        (1, "frame"),
        move || {
            let clips = (0..fields as u32).map(|id| {
                let swing =
                    to_x(id, 9.0).with_repeat(Repeat::forever());
                let to = |_: &Point| Point { x: 5.0, y: 5.0 };
                let all = act_with(Id(id), path!(Point), to, mix);
                let clips = [swing.play(s(1)), all.play(s(1))];
                clips.ord_flow(s(1))
            });
            let mut world: Points =
                World(vec![Point::default(); fields]);
            let mut timeline = Timeline::from(clips.ord_all());
            let mut playhead = Playhead::new();
            let mut frame = 0;
            move || {
                frame = (frame + 1) % 100_000;
                let at = playhead.seek(s(3) + ms(16) * frame);
                timeline.apply(at, &mut world);
            }
        },
    ));
    cases
}

fn mix(a: &Point, b: &Point, t: f32) -> Point {
    let number = |a: f32, b: f32| a + (b - a) * t;
    Point {
        x: number(a.x, b.x),
        y: number(a.y, b.y),
    }
}

/// All of `crowd` move once, and then `fields` of them again and again.
fn live(
    crowd: usize,
    fields: usize,
    cues: usize,
    is_going_back: bool,
) -> impl FnMut() {
    let mut world: Points = World(vec![Point::default(); crowd]);
    let mut live = LiveTimeline::<Points>::new();
    let mut playhead = Playhead::new();
    if crowd > fields {
        for id in 0..crowd as u32 {
            live.cue(to_x(id, 1.0).play(s(1)));
        }
        live.apply(&mut playhead, &mut world);
    }
    let mut nr = 0;
    let mut frame = move || {
        for _ in 0..cues {
            nr = (nr + 1) % (fields as u32 * 7);
            let (id, goal) = (nr % fields as u32, (nr % 13) as f32);
            live.cue(to_x(id, goal).spring(Spring::SMOOTH));
        }
        live.apply(&mut playhead, &mut world);
        if is_going_back {
            live.forget_all_but(s(1));
        } else {
            live.release(&world);
        }
        live.advance(ms(16));
    };
    // Until as much is forgotten as comes.
    (0..200).for_each(|_| frame());
    frame
}
