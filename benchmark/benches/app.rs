//! Frames of an app.

use std::time::Duration;

use benchmark::Case;
use bevy_app::prelude::*;
use bevy_asset::AssetPlugin;
use bevy_ecs::prelude::*;
use bevy_ecs::schedule::SingleThreadedExecutor;
use bevy_motiongfx::prelude::*;
use bevy_time::prelude::*;
use bevy_time::{TimePlugin, TimeUpdateStrategy};
use bevy_transform::prelude::*;

benchmark::main!(cases());

const FRAME: Duration = Duration::from_millis(16);
/// Longer than anything is measured.
const LONG: Duration = Duration::from_secs(1_000_000);

fn app(count: usize) -> (App, Vec<Entity>) {
    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        TimePlugin,
        AssetPlugin::default(),
    ));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
    // Threads would be measured by how busy the computer is.
    app.edit_schedule(PostUpdate, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    });
    let spawned =
        app.world_mut()
            .spawn_batch(vec![Transform::default(); count]);
    let entities = spawned.collect();
    (app, entities)
}

fn up(entity: Entity, duration: Duration) -> Fragment<BevyWorld> {
    let height = path!(Transform.translation.y);
    act(entity, height, by(1e6)).play(duration)
}

fn update(mut app: App) -> impl FnMut() {
    (0..10).for_each(|_| app.update());
    move || app.update()
}

#[derive(Component)]
struct ByHand {
    from: f32,
    to: f32,
    duration: f32,
    ease: EaseFn,
}

fn move_by_hand(
    mut moving: Query<(&ByHand, &mut Transform)>,
    time: Res<Time>,
) {
    for (motion, mut transform) in &mut moving {
        let done = time.elapsed_secs() / motion.duration;
        let share = (motion.ease)(done.clamp(0.0, 1.0));
        let way = motion.to - motion.from;
        transform.translation.y = motion.from + way * share;
    }
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for count in [1_000, 10_000] {
        let floor = format!("app, by hand/{count}");
        let per = (count, "entity");
        cases.push(Case::new(floor.clone(), per, move || {
            let (mut app, entities) = app(count);
            app.add_systems(PostUpdate, move_by_hand);
            for entity in entities {
                app.world_mut().entity_mut(entity).insert(ByHand {
                    from: 0.0,
                    to: 1e6,
                    duration: LONG.as_secs_f32(),
                    ease: ease::linear,
                });
            }
            update(app)
        }));
        let name = format!("app, all move/{count}");
        let one = Case::new(name, per, move || {
            let (mut app, entities) = app(count);
            app.add_plugins(BevyMotionGfxPlugin);
            let all = entities.into_iter().map(|e| up(e, LONG));
            let timeline = BevyTimeline::new(all.ord_all());
            app.world_mut().spawn(timeline);
            update(app)
        });
        cases.push(one.with_floor(floor.clone()));
        let name = format!("app, a timeline each/{count}");
        let many = Case::new(name, per, move || {
            let (mut app, entities) = app(count);
            app.add_plugins(BevyMotionGfxPlugin);
            for entity in entities {
                let timeline = BevyTimeline::new(up(entity, LONG));
                app.world_mut().entity_mut(entity).insert(timeline);
            }
            update(app)
        });
        cases.push(many.with_floor(floor));
        let name = format!("app, one moves/{count}");
        cases.push(Case::new(name, (1, "frame"), move || {
            let (mut app, entities) = app(count);
            app.add_plugins(BevyMotionGfxPlugin);
            let all = entities.into_iter().enumerate();
            let all = all.map(|(nr, entity)| match nr {
                0 => up(entity, LONG),
                _ => up(entity, FRAME),
            });
            let timeline = BevyTimeline::new(all.ord_all());
            app.world_mut().spawn(timeline);
            update(app)
        }));
    }
    let name = "app, 100 of 1000 cued each frame/1000";
    cases.push(Case::new(name, (1, "frame"), move || {
        let (mut app, entities) = app(1_000);
        app.add_plugins(BevyMotionGfxPlugin);
        let mut nr = 0;
        let cue = move |mut motion: ResMut<LiveMotion>| {
            for _ in 0..100 {
                nr = (nr + 1) % (entities.len() * 7);
                let entity = entities[nr % entities.len()];
                let goal = (nr % 13) as f32;
                let height = path!(Transform.translation.y);
                let act = act(entity, height, to(goal));
                motion.cue(act.spring(Spring::SMOOTH));
            }
        };
        app.add_systems(Update, cue);
        (0..100).for_each(|_| app.update());
        update(app)
    }));
    cases
}
