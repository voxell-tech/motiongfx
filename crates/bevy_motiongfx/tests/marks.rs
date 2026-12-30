//! Every mark is reached once each time it is passed, however a scene
//! is played: forward, backward, with jumps, from section to section
//! and while its file changes.

#![cfg(feature = "scene")]

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_motiongfx::motiongfx_scene::scene::Scene;
use bevy_motiongfx::prelude::*;
use serde_json::json;

struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % end
    }
}

#[derive(Resource, Default)]
struct Reached(Vec<String>);

/// Marks at these times, some of which are stops.
fn scene(random: &mut Random) -> (Scene, Vec<(Duration, String)>) {
    let mut nodes = json!({ "end": { "kind": "pause", "secs": 4 } });
    let mut marks = Vec::new();
    for nr in 0..random.below(9) {
        let at = random.below(17) as f64 * 0.25;
        let id = format!("m{nr}");
        nodes[&id] = json!({ "kind": "mark", "delay": at,
            "order": id, "event": id, "stop": random.below(4) == 0 });
        marks.push((Duration::from_secs_f64(at), id));
    }
    marks.sort();
    let scene = json!({ "nodes": nodes });
    (serde_json::from_value(scene).unwrap(), marks)
}

fn check(seed: u64) {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    random.below(1);
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        BevyMotionGfxPlugin,
    ))
    .init_resource::<Reached>()
    .add_observer(
        |mark: On<MarkReached>, mut reached: ResMut<Reached>| {
            reached.0.push(mark.mark.event.clone());
        },
    );
    app.update();
    let (now, mut marks) = scene(&mut random);
    let mut scenes =
        app.world_mut().resource_mut::<Assets<MotionScene>>();
    let handle = scenes.add(MotionScene(now));
    let scene_player = BevyScene::new(handle.clone());
    let id =
        app.world_mut().spawn((scene_player, Player::paused())).id();
    app.update();
    app.update();
    // Where it has played to.
    let mut last = None;
    let mut log = Vec::new();
    for _ in 0..60 {
        let frame = ms(random.below(5) * 125);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            frame,
        ));
        if random.below(12) == 0 {
            let (now, all) = scene(&mut random);
            let world = app.world_mut();
            let mut scenes =
                world.resource_mut::<Assets<MotionScene>>();
            *scenes.get_mut(&handle).unwrap() = MotionScene(now);
            marks = all;
            log.push("another scene".to_string());
            // It is taken up in the next frame or the one after it.
            let speed =
                world.get_mut::<Player>(id).unwrap().is_playing;
            world.get_mut::<Player>(id).unwrap().is_playing = false;
            app.update();
            app.update();
            app.world_mut()
                .get_mut::<Player>(id)
                .unwrap()
                .is_playing = speed;
        }
        let mut player =
            app.world_mut().get_mut::<Player>(id).unwrap();
        match random.below(8) {
            0 => player.speed = -player.speed,
            1 => player.is_playing = !player.is_playing,
            2 => player.is_playing = true,
            _ => {}
        }
        let (is_playing, speed) = (player.is_playing, player.speed);
        let world = app.world_mut();
        let mut players =
            world.query::<(&BevyScene, &mut BevyPlayhead)>();
        let (all, mut playhead) = players.single_mut(world).unwrap();
        let timeline = all.timeline().timeline();
        match random.below(8) {
            0 => {
                let to = ms(random.below(17) * 250);
                playhead.seek(to);
            }
            1 | 2 if playhead.is_at_section_end(timeline) => {
                let next = playhead.section(timeline) + 1;
                playhead.enter_section(
                    timeline,
                    next,
                    SectionEnd::Start,
                );
            }
            _ => {}
        }
        let from = playhead.time();
        app.update();
        let to = app.world().get::<BevyPlayhead>(id).unwrap().time();
        let mut reached = app.world_mut().resource_mut::<Reached>();
        let reached = std::mem::take(&mut reached.0);
        log.push(format!(
            "{from:?} to {to:?}, {frame:?}, {speed}, {is_playing}: \
             {reached:?}"
        ));
        let mut expected = Vec::new();
        if is_playing && !frame.is_zero() {
            if last != Some(from) {
                let here = marks.iter().filter(|(at, _)| *at == from);
                expected.extend(here.map(|(_, id)| id.clone()));
            }
            last = Some(to);
            let on_the_way = marks.iter().filter(|(at, _)| {
                (from < *at && *at <= to) || (to <= *at && *at < from)
            });
            let mut all = on_the_way
                .map(|(_, id)| id.clone())
                .collect::<Vec<_>>();
            if to < from {
                all.reverse();
            }
            expected.extend(all);
        }
        assert_eq!(
            reached,
            expected,
            "seed {seed}, {marks:?}\n{}",
            log.join("\n")
        );
    }
}

#[test]
fn every_mark_is_reached_once_each_time() {
    let count = std::env::var("SEEDS").ok();
    let count = count.map_or(60, |count| count.parse().unwrap());
    (1..=count).for_each(check);
}
