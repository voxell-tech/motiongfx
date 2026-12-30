use std::collections::HashMap;

use motiongfx::prelude::*;

// Ideally, the world should be able to erase the subject types more
// efficiently (like the Bevy's ECS world).
#[derive(Debug)]
struct SubjectWorld {
    world: HashMap<Id, Subject>,
}

#[derive(
    Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Clone, Copy,
)]
struct Id(u64);

#[derive(Debug, Clone, Copy)]
enum Subject {
    Point(Point),
    Line(Line),
}

#[derive(Debug, Default, Clone, Copy)]
struct Point {
    x: f32,
    y: f32,
}

#[derive(Debug, Default, Clone, Copy)]
struct Line {
    p0: Point,
    p1: Point,
}

fn main() {
    let mut world = SubjectWorld {
        world: HashMap::from([
            (Id(0), Subject::Point(Point::default())),
            (Id(1), Subject::Line(Line::default())),
        ]),
    };

    let mut timeline = Timeline::from(
        [
            act(Id(0), path!(Point.x), by(72.0)).play(s(1)),
            [
                act(Id(1), path!(Line.p0.y), by(42.0)).play(s(2)),
                // `Point` does not say how it is interpolated.
                act_with(
                    Id(1),
                    path!(Line.p1),
                    to(Point { x: 6.0, y: 6.0 }),
                    linear_point,
                )
                .play(s(2)),
            ]
            .ord_all(),
        ]
        .ord_chain(),
    );

    println!("Before:   {:?}", world.world);
    let mut playhead = Playhead::new();
    for time in [ms(1500), s(7), s(0)] {
        timeline.apply(playhead.seek(time), &mut world);
        println!("At {time:?}: {:?}", world.world);
    }
}

impl SubjectSource<Id, Point> for SubjectWorld {
    fn get_source(&self, id: Id) -> Option<&Point> {
        match self.world.get(&id)? {
            Subject::Point(point) => Some(point),
            Subject::Line(_) => None,
        }
    }

    fn apply_source<R>(
        &mut self,
        id: Id,
        f: impl FnOnce(&mut Point) -> R,
    ) -> Option<R> {
        match self.world.get_mut(&id)? {
            Subject::Point(point) => Some(f(point)),
            Subject::Line(_) => None,
        }
    }
}

impl SubjectSource<Id, Line> for SubjectWorld {
    fn get_source(&self, id: Id) -> Option<&Line> {
        match self.world.get(&id)? {
            Subject::Line(line) => Some(line),
            Subject::Point(_) => None,
        }
    }

    fn apply_source<R>(
        &mut self,
        id: Id,
        f: impl FnOnce(&mut Line) -> R,
    ) -> Option<R> {
        match self.world.get_mut(&id)? {
            Subject::Line(line) => Some(f(line)),
            Subject::Point(_) => None,
        }
    }
}

fn linear_point(a: &Point, b: &Point, t: f32) -> Point {
    Point {
        x: f32::interp(&a.x, &b.x, t),
        y: f32::interp(&a.y, &b.y, t),
    }
}
