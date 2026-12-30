//! What the cases need of the version that is measured.

use std::time::Duration;

use motiongfx::prelude::*;

use crate::play::{Card, Id, Step, Subject, World, mix};

/// What several timelines share: nothing.
pub struct Context;

pub fn context() -> Context {
    Context
}

/// A timeline, and where in it one is.
pub struct Play<S>(Timeline<World<S>>, Playhead);

impl<S: Subject> Play<S> {
    /// Goes from what `world` is now.
    pub fn start(&mut self, _: &Context, world: &mut World<S>) {
        self.0.capture(world);
        self.0.bake();
    }

    pub fn show(
        &mut self,
        _: &Context,
        at: Duration,
        world: &mut World<S>,
    ) {
        self.0.apply(self.1.seek(at), world);
    }
}

/// Moves the `x` of every subject by its steps.
pub fn play_x<S: Subject>(
    _: &mut Context,
    steps: &[Vec<Step>],
) -> Play<S> {
    let fragments = (0..).zip(steps).map(|(id, steps)| {
        let clips = steps.iter().map(|step| {
            let clip = act(Id(id), S::x(), by(72.0))
                .with_ease(step.ease)
                .play(step.duration);
            motiongfx::fragment::delay(step.pause, clip)
        });
        clips.ord_chain()
    });
    Play(fragments.ord_all().into(), Playhead::new())
}

/// Moves every field of every card, for a second.
pub fn play_cards(_: &mut Context, count: usize) -> Play<Card> {
    fn further<const N: usize>(
        id: u32,
        path: Path<Card, [f32; N]>,
    ) -> Fragment<World<Card>> {
        let by = |first: &[f32; N]| first.map(|first| first + 1.0);
        act_with(Id(id), path, by, mix).play(s(1))
    }
    let fragments = (0..count as u32).flat_map(|id| {
        let opacity = path!(Card.opacity);
        [
            act(Id(id), opacity, by(1.0)).play(s(1)),
            further(id, path!(Card.place)),
            further(id, path!(Card.size)),
            further(id, path!(Card.color)),
        ]
    });
    Play(fragments.ord_all().into(), Playhead::new())
}
