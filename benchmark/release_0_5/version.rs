//! What the cases need of a version, in 0.5.

use std::time::Duration;

use motiongfx::prelude::*;

use crate::play::{Card, Id, Step, Subject, World, mix};

pub type Context = Registry;

pub fn context() -> Context {
    Registry::default()
}

pub struct Play<S: Subject>(Timeline<World<S>>);

impl<S: Subject> Play<S> {
    pub fn start(
        &mut self,
        registry: &Context,
        world: &mut World<S>,
    ) {
        self.0.bake_actions(registry, world);
    }

    pub fn show(
        &mut self,
        registry: &Context,
        at: Duration,
        world: &mut World<S>,
    ) {
        self.0.set_target_time(at);
        self.0.queue_actions();
        self.0.sample_queued_actions(registry, world);
    }
}

pub fn play_x<S: Subject>(
    registry: &mut Context,
    steps: &[Vec<Step>],
) -> Play<S> {
    let mut builder = registry.create_builder::<World<S>>();
    let fragments = (0..).zip(steps).map(|(id, steps)| {
        let clips = steps.iter().map(|step| {
            let further = |first: &f32| first + 72.0;
            let act = builder.act_builder(Id(id), S::x(), further);
            let clip = act
                .with_interp(f32::interp)
                .with_ease(step.ease)
                .play(step.duration);
            motiongfx::track::delay(step.pause, clip)
        });
        clips.collect::<Vec<_>>().ord_chain()
    });
    let all = fragments.collect::<Vec<_>>().ord_all();
    Play(builder.compile(all.compile()))
}

pub fn play_cards(
    registry: &mut Context,
    count: usize,
) -> Play<Card> {
    let mut builder = registry.create_builder::<World<Card>>();
    macro_rules! further {
        ($id:ident, $path:expr) => {
            builder
                .act_builder($id, $path, |first| {
                    first.map(|first| first + 1.0)
                })
                .with_interp(mix)
                .play(s(1))
        };
    }
    let fragments = (0..count as u32).flat_map(|id| {
        let id = Id(id);
        let opacity = |first: &f32| first + 1.0;
        let opacity =
            builder.act_builder(id, path!(Card.opacity), opacity);
        [
            opacity.with_interp(f32::interp).play(s(1)),
            further!(id, path!(Card.place)),
            further!(id, path!(Card.size)),
            further!(id, path!(Card.color)),
        ]
    });
    let all = fragments.collect::<Vec<_>>().ord_all();
    Play(builder.compile(all.compile()))
}
