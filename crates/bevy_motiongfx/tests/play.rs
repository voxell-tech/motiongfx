//! Timelines, live motion and scenes in an app.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_motiongfx::prelude::*;

/// An app where every frame takes `frame`.
fn app(frame: Duration) -> App {
    let assets = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/assets");
    app_in(assets, frame)
}

/// The same with the assets in `folder`.
fn app_in(folder: &str, frame: Duration) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: folder.into(),
            ..default()
        },
        BevyMotionGfxPlugin,
    ))
    .init_resource::<Ends>()
    .add_observer(
        |ended: On<SectionEnded>, mut ends: ResMut<Ends>| {
            ends.0.push((ended.section, ended.is_last));
        },
    );
    // The first frame takes no time.
    app.update();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
    app
}

#[derive(Resource, Default)]
struct Ends(Vec<(usize, bool)>);

fn x(app: &App, entity: Entity) -> f32 {
    app.world().get::<Transform>(entity).unwrap().translation.x
}

fn updates(app: &mut App, count: usize) {
    for _ in 0..count {
        app.update();
    }
}

fn slide(entity: Entity, to_: f32) -> Fragment<BevyWorld> {
    act(entity, path!(Transform.translation.x), to(to_)).play(s(1))
}

#[test]
fn a_timeline_plays_section_by_section() {
    let mut app = app(ms(250));
    let cube = app.world_mut().spawn(Transform::default()).id();
    let sections = [slide(cube, 4.0), slide(cube, 0.0)];
    let timeline = Timeline::from_sections(sections);
    let player =
        app.world_mut().spawn(BevyTimeline::new(timeline)).id();
    updates(&mut app, 2);
    assert_eq!(x(&app, cube), 2.0);
    updates(&mut app, 5);
    assert_eq!(x(&app, cube), 4.0);
    assert_eq!(app.world().resource::<Ends>().0, [(0, false)]);

    // Once it is done, something else can move it.
    let mut transform = app.world_mut().get_mut::<Transform>(cube);
    transform.as_mut().unwrap().translation.x = 9.0;
    updates(&mut app, 1);
    assert_eq!(x(&app, cube), 9.0);

    let world = app.world_mut();
    let mut players =
        world.query::<(&BevyTimeline, &mut BevyPlayhead)>();
    let (timeline, mut playhead) = players.single_mut(world).unwrap();
    playhead.enter_section(timeline, 1, SectionEnd::Start);
    updates(&mut app, 1);
    assert_eq!(x(&app, cube), 3.0);
    updates(&mut app, 5);
    assert_eq!(app.world().resource::<Ends>().0[1..], [(1, true)]);

    // Back to where the section starts.
    app.world_mut().get_mut::<Player>(player).unwrap().speed = -2.0;
    updates(&mut app, 1);
    assert_eq!(x(&app, cube), 2.0);
    updates(&mut app, 5);
    assert_eq!(x(&app, cube), 4.0);
    assert_eq!(app.world().resource::<Ends>().0[2..], [(1, false)]);
}

#[test]
fn what_is_cued_moves_and_is_let_go_of() {
    let mut app = app(ms(250));
    let cube = app.world_mut().spawn(Transform::default()).id();
    let cue = |app: &mut App, to| {
        app.world_mut()
            .resource_mut::<LiveMotion>()
            .cue(slide(cube, to));
    };
    cue(&mut app, 4.0);
    updates(&mut app, 2);
    assert_eq!(x(&app, cube), 2.0);
    // Somewhere else, on the way.
    cue(&mut app, -2.0);
    updates(&mut app, 2);
    assert_eq!(x(&app, cube), 0.0);
    updates(&mut app, 3);
    assert_eq!(x(&app, cube), -2.0);
    let motion = app.world().resource::<LiveMotion>();
    assert!(motion.timeline().is_empty());

    let mut transform = app.world_mut().get_mut::<Transform>(cube);
    transform.as_mut().unwrap().translation.x = 10.0;
    cue(&mut app, 20.0);
    updates(&mut app, 1);
    assert_eq!(x(&app, cube), 12.5);
    app.world_mut().despawn(cube);
    updates(&mut app, 1);
    let motion = app.world().resource::<LiveMotion>();
    assert!(motion.timeline().is_empty());
}

#[test]
fn a_recording_goes_frame_by_frame() {
    // However long a frame takes to make.
    let mut app = app(s(7));
    let cube = app.world_mut().spawn(Transform::default()).id();
    let timeline = BevyTimeline::new(slide(cube, 60.0));
    app.world_mut().spawn((timeline, Player::recording(60)));
    for frame in 1..=60 {
        updates(&mut app, 1);
        assert!((x(&app, cube) - frame as f32).abs() < 1e-4);
    }
}

#[cfg(feature = "scene")]
#[test]
fn a_scene_plays_on_when_its_file_changes() {
    use bevy_motiongfx::motiongfx_scene::prelude::*;

    let file = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/bevy_examples/assets/scenes/cube.mgx.json"
    ));
    let scene: Scene = serde_json::from_str(file).unwrap();
    let mut app = app(ms(250));
    let cube = SceneSubject::new("cube");
    let cube =
        app.world_mut().spawn((Transform::default(), cube)).id();
    let mut scenes =
        app.world_mut().resource_mut::<Assets<MotionScene>>();
    let handle = scenes.add(MotionScene(scene));
    let player =
        app.world_mut().spawn(BevyScene::new(handle.clone())).id();
    updates(&mut app, 2);
    let problems = |app: &App| {
        let scene = app.world().get::<BevyScene>(player).unwrap();
        scene.timeline().problems().to_vec()
    };
    assert_eq!(problems(&app), []);
    let before = x(&app, cube);
    assert!(before > 0.0, "{before}");

    let mut scenes =
        app.world_mut().resource_mut::<Assets<MotionScene>>();
    let mut scene = scenes.get_mut(&handle).unwrap();
    let turn = Branch::act("cube", "Transform.rotation")
        .to([0, 90, 0])
        .ease(0.0, "linear");
    let typo = Branch::act("cube", "Transform.scal").to([1, 1, 1]);
    let ids = &mut Ids::new(1);
    scene.insert(None, None, turn, ids).unwrap();
    scene.insert(None, None, typo.id("typo"), ids).unwrap();
    drop(scene);
    updates(&mut app, 2);
    assert!(x(&app, cube) > before);
    let rotation =
        app.world().get::<Transform>(cube).unwrap().rotation;
    let expected = Quat::from_rotation_y(90_f32.to_radians());
    assert!(rotation.angle_between(expected) < 1e-3);
    let problems = problems(&app).into_iter().map(|p| p.to_string());
    let expected = "`typo`: there is no field `Transform.scal`: did you \
                    mean `Transform.scale`?";
    assert_eq!(problems.collect::<Vec<_>>(), [expected]);
}

#[test]
fn any_speed_is_no_trouble() {
    for (speed, expected) in [
        (f64::NAN, 0.0),
        (f64::INFINITY, 4.0),
        (f64::MAX, 4.0),
        (f64::MIN_POSITIVE, 0.0),
        (f64::NEG_INFINITY, 0.0),
    ] {
        let mut app = app(ms(250));
        let cube = app.world_mut().spawn(Transform::default()).id();
        let player = Player::default().with_speed(speed);
        let timeline = BevyTimeline::new(slide(cube, 4.0));
        app.world_mut().spawn((timeline, player));
        updates(&mut app, 2);
        assert_eq!(x(&app, cube), expected, "{speed}");

        // It has no end that a playhead could come to.
        let turn = act(cube, path!(Transform.scale.x), to(4.0))
            .with_repeat(Repeat::forever().alternating())
            .play(s(1));
        let player = Player::default().with_speed(speed);
        let timeline = BevyTimeline::new(turn);
        app.world_mut().spawn((timeline, player));
        updates(&mut app, 2);
        let scale =
            app.world().get::<Transform>(cube).unwrap().scale.x;
        assert!((1.0..=4.0).contains(&scale), "{speed}: {scale}");
    }
}

#[cfg(feature = "scene")]
#[test]
fn a_name_goes_to_the_next_that_has_it() {
    use bevy_motiongfx::scene::SceneSubjects;

    let mut app = app(ms(250));
    let world = app.world_mut();
    let mut spawn = || world.spawn(SceneSubject::new("cube")).id();
    let [first, second, third] = [spawn(), spawn(), spawn()];
    let entity = |world: &World| {
        world.resource::<SceneSubjects>().entity("cube")
    };
    assert_eq!(entity(world), Some(first));
    world.despawn(second);
    assert_eq!(entity(world), Some(first));
    world.entity_mut(first).insert(SceneSubject::new("ball"));
    assert_eq!(entity(world), Some(third));
    world.entity_mut(third).remove::<SceneSubject>();
    assert_eq!(entity(world), None);
}

/// The scene has come to rest, and moves nothing by itself.
#[cfg(feature = "scene")]
#[test]
fn a_new_entity_with_a_name_is_where_the_scene_rests() {
    let mut app = app(ms(250));
    let named = || (Transform::default(), SceneSubject::new("cube"));
    let first = app.world_mut().spawn(named()).id();
    let scene = serde_json::json!({ "nodes": { "slide": {
        "kind": "act", "subject": "cube",
        "field": "Transform.translation.x", "to": 4,
        "motion": { "secs": 1, "ease": "linear" }
    } } });
    let scene = MotionScene(serde_json::from_value(scene).unwrap());
    let mut scenes = app.world_mut().resource_mut::<Assets<_>>();
    let scene = scenes.add(scene);
    app.world_mut().spawn(BevyScene::new(scene));
    updates(&mut app, 8);
    assert_eq!(x(&app, first), 4.0);

    let second = app.world_mut().spawn(named()).id();
    updates(&mut app, 2);
    assert_eq!(x(&app, second), 0.0, "the first one has the name");
    app.world_mut().despawn(first);
    updates(&mut app, 2);
    assert_eq!(x(&app, second), 4.0);

    app.world_mut().despawn(second);
    updates(&mut app, 2);
    let third = app.world_mut().spawn(named()).id();
    updates(&mut app, 2);
    assert_eq!(x(&app, third), 4.0);
}

/// The events of an app, with the time and the node.
#[cfg(feature = "scene")]
#[derive(Resource, Default)]
struct Marks(Vec<(u64, String, String)>);

#[cfg(feature = "scene")]
fn scene_app(frame: Duration) -> App {
    let mut app = app(frame);
    app.init_resource::<Marks>().add_observer(
        |reached: On<MarkReached>,
         playheads: Query<&BevyPlayhead>,
         mut marks: ResMut<Marks>| {
            let playhead = playheads.get(reached.entity).unwrap();
            marks.0.push((
                playhead.time().as_millis() as u64,
                reached.mark.node.to_string(),
                reached.mark.event.clone(),
            ));
        },
    );
    app
}

#[cfg(feature = "scene")]
#[test]
fn a_scene_plays_the_files_that_are_in_it() {
    let mut app = scene_app(Duration::ZERO);
    let leaf = |app: &mut App, name: &str| {
        let name = SceneSubject::new(format!("{name}/leaf"));
        app.world_mut().spawn((Transform::default(), name)).id()
    };
    let left = leaf(&mut app, "left");
    let right = leaf(&mut app, "right");
    let server = app.world().resource::<AssetServer>();
    let scene = BevyScene::new(server.load("doors.mgx.json"));
    let player = app.world_mut().spawn(scene).id();
    let layout = |app: &App| {
        let scene = app.world().get::<BevyScene>(player).unwrap();
        scene.timeline().layout().clone()
    };
    let start = Instant::now();
    while layout(&app).nodes.is_empty() {
        app.update();
        assert!(start.elapsed() < s(20), "it is not loaded");
    }
    // One scene that is not there does not keep the others.
    let layout = layout(&app);
    let problems = layout.problems.iter().map(ToString::to_string);
    let problems = problems.collect::<Vec<_>>();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("gone.mgx.json"), "{problems:?}");
    assert_eq!(layout.duration, s(2));

    app.insert_resource(TimeUpdateStrategy::ManualDuration(ms(250)));
    updates(&mut app, 3);
    let at = x(&app, left);
    assert_eq!((at, x(&app, right)), (3.0, 0.0));
    updates(&mut app, 8);
    assert_eq!((x(&app, left), x(&app, right)), (4.0, 4.0));
    let mark = |time: u64, node: &str| {
        (time, node.to_string(), "sound".to_string())
    };
    let marks = &app.world().resource::<Marks>().0;
    let expected =
        [mark(500, "left/creaks"), mark(1500, "right/creaks")];
    assert_eq!(marks[..], expected);
}

#[cfg(feature = "scene")]
#[test]
fn every_mark_is_reached_once() {
    use bevy_motiongfx::motiongfx_scene::prelude::*;

    let mark = |event: &str| Branch::mark("").event(event).id(event);
    let stop = |event: &str| {
        let mut stop = Branch::stop().event(event).id(event);
        stop.node.delay = 0.5;
        stop
    };
    let all = Branch::chain([
        mark("start"),
        stop("stop"),
        mark("again"),
        Branch::pause(0.5),
        mark("end"),
    ]);
    let mut scene = Scene::default();
    scene.insert(None, None, all, &mut Ids::new(1)).unwrap();
    let mut app = scene_app(ms(250));
    let world = app.world_mut();
    let mut scenes = world.resource_mut::<Assets<MotionScene>>();
    let scene = BevyScene::new(scenes.add(MotionScene(scene)));
    let player = world.spawn(scene).id();
    let reached = |app: &mut App| {
        let marks = &mut app.world_mut().resource_mut::<Marks>().0;
        let marks = core::mem::take(marks).into_iter();
        marks.map(|(_, _, event)| event).collect::<Vec<_>>()
    };
    let seek = |app: &mut App, to: Moment| {
        let world = app.world_mut();
        world.get_mut::<BevyPlayhead>(player).unwrap().seek(to);
    };
    updates(&mut app, 1);
    assert_eq!(reached(&mut app), ["start"]);
    // It rests at the stop.
    updates(&mut app, 4);
    assert_eq!(reached(&mut app), ["stop", "again"]);
    seek(&mut app, Moment::after(ms(500)));
    updates(&mut app, 4);
    assert_eq!(reached(&mut app), ["end"]);
    // What is skipped is not reached, but what it plays on from is.
    seek(&mut app, Moment::after(ms(0)));
    updates(&mut app, 1);
    assert_eq!(reached(&mut app), ["start"]);
    seek(&mut app, Moment::after(ms(900)));
    updates(&mut app, 1);
    assert_eq!(reached(&mut app), ["end"]);
    // Backward.
    let mut play = app.world_mut().get_mut::<Player>(player).unwrap();
    play.speed = -1.0;
    updates(&mut app, 4);
    assert_eq!(reached(&mut app), ["again", "stop"]);
}

/// Whoever waits for its end does not wait for good.
#[test]
fn a_timeline_that_is_done_at_once_ends() {
    let mut app = app(ms(100));
    let cube = app.world_mut().spawn(Transform::default()).id();
    let set = act(cube, path!(Transform.translation.x), to(4.0));
    let timeline = BevyTimeline::new(set.play(s(0)));
    let player = app.world_mut().spawn(timeline).id();
    updates(&mut app, 3);
    assert_eq!(x(&app, cube), 4.0);
    assert_eq!(app.world().resource::<Ends>().0, [(0, true)]);

    // Another one in its place.
    let timeline = BevyTimeline::new(slide(cube, 5.0));
    app.world_mut().entity_mut(player).insert(timeline);
    updates(&mut app, 12);
    let ends = [(0, true), (0, true)];
    assert_eq!(app.world().resource::<Ends>().0, ends);
}

#[cfg(feature = "scene")]
fn slide_in(to: f32, secs: f32) -> serde_json::Value {
    serde_json::json!({ "kind": "act", "subject": "cube", "to": to,
        "field": "Transform.translation.x",
        "motion": { "secs": secs, "ease": "linear" } })
}

#[cfg(feature = "scene")]
fn scene_of(nodes: serde_json::Value) -> MotionScene {
    let scene = serde_json::json!({ "nodes": nodes });
    MotionScene(serde_json::from_value(scene).unwrap())
}

/// With a cube, and a player of a scene with these nodes.
#[cfg(feature = "scene")]
fn playing(
    frame: Duration,
    nodes: serde_json::Value,
) -> (App, Entity, Entity, Handle<MotionScene>) {
    let mut app = scene_app(frame);
    let world = app.world_mut();
    let cube = (Transform::default(), SceneSubject::new("cube"));
    let cube = world.spawn(cube).id();
    let mut scenes = world.resource_mut::<Assets<MotionScene>>();
    let scene = scenes.add(scene_of(nodes));
    let player = world.spawn(BevyScene::new(scene.clone())).id();
    (app, cube, player, scene)
}

#[cfg(feature = "scene")]
fn change(
    app: &mut App,
    scene: &Handle<MotionScene>,
    nodes: serde_json::Value,
) {
    let mut scenes =
        app.world_mut().resource_mut::<Assets<MotionScene>>();
    *scenes.get_mut(scene).unwrap() = scene_of(nodes);
}

#[cfg(feature = "scene")]
#[test]
fn a_scene_that_gets_shorter_than_where_it_is_ends() {
    let long = serde_json::json!({ "a": slide_in(1.0, 5.0) });
    let (mut app, cube, _, scene) = playing(ms(100), long);
    updates(&mut app, 20);
    assert_eq!(app.world().resource::<Ends>().0, []);
    let short = serde_json::json!({ "a": slide_in(1.0, 1.0) });
    change(&mut app, &scene, short);
    updates(&mut app, 5);
    assert_eq!(x(&app, cube), 1.0);
    assert_eq!(app.world().resource::<Ends>().0, [(0, true)]);
}

/// It rests at a stop, which somebody moves to later.
#[cfg(feature = "scene")]
#[test]
fn a_scene_goes_on_to_where_its_stop_is_now() {
    let stop_at = |secs: u64| {
        serde_json::json!({ "a": slide_in(1.0, 9.0), "stop": {
            "kind": "mark", "stop": true, "delay": secs } })
    };
    let (mut app, _, player, scene) = playing(ms(100), stop_at(1));
    updates(&mut app, 20);
    assert_eq!(app.world().resource::<Ends>().0, [(0, false)]);
    change(&mut app, &scene, stop_at(3));
    updates(&mut app, 40);
    let playhead = app.world().get::<BevyPlayhead>(player);
    assert_eq!(playhead.unwrap().time(), s(3));
    assert_eq!(app.world().resource::<Ends>().0.len(), 2);
}

/// One that is loaded already.
#[cfg(feature = "scene")]
#[test]
fn a_player_plays_the_scene_it_is_given() {
    let nodes = |to| serde_json::json!({ "a": slide_in(to, 0.0) });
    let (mut app, cube, player, _) = playing(ms(100), nodes(1.0));
    updates(&mut app, 3);
    assert_eq!(x(&app, cube), 1.0);
    let world = app.world_mut();
    let mut scenes = world.resource_mut::<Assets<MotionScene>>();
    let other = scenes.add(scene_of(nodes(2.0)));
    app.world_mut().spawn(BevyScene::new(other.clone()));
    updates(&mut app, 3);
    let world = app.world_mut();
    *world.get_mut(player).unwrap() = BevyScene::new(other);
    updates(&mut app, 3);
    assert_eq!(x(&app, cube), 2.0);
    let scene = app.world().get::<BevyScene>(player).unwrap();
    assert_eq!(scene.timeline().layout().nodes.len(), 1);
}

/// As when somebody drags something in an editor, while a scene in it
/// is missing.
#[cfg(feature = "scene")]
#[test]
fn changes_are_seen_while_they_keep_coming() {
    let nodes = |to| {
        serde_json::json!({ "a": slide_in(to, 0.0), "gone": {
            "kind": "scene", "scene": "nowhere.mgx.json" } })
    };
    let (mut app, cube, player, scene) = playing(ms(10), nodes(1.0));
    let start = Instant::now();
    while x(&app, cube) != 1.0 {
        app.update();
        assert!(start.elapsed() < s(20), "it does not play");
    }
    for nr in 2..50 {
        change(&mut app, &scene, nodes(nr as f32));
        updates(&mut app, 2);
        assert_eq!(x(&app, cube), nr as f32);
    }
    assert!(app.world().get::<BevyScene>(player).is_some());
}

/// Whatever is wrong with the scenes in it, the rest plays.
#[cfg(feature = "scene")]
#[test]
fn a_scene_plays_whatever_is_wrong_with_those_in_it() {
    use serde_json::json;

    let folder =
        concat!(env!("CARGO_TARGET_TMPDIR"), "/wrong_scenes");
    std::fs::create_dir_all(folder).unwrap();
    let play = |name: &str| json!({ "kind": "scene", "scene": name });
    let scene = |nodes| json!({ "nodes": nodes }).to_string();
    for (name, text) in [
        ("good.mgx.json", scene(json!({ "a": slide_in(4.0, 1.0) }))),
        ("broken.mgx.json", "{ \"nodes\": ".into()),
        ("list.mgx.json", "[]".into()),
        ("nothing.mgx.json", String::new()),
        ("one.mgx.json", scene(json!({ "a": play("two.mgx.json") }))),
        ("two.mgx.json", scene(json!({ "a": play("one.mgx.json") }))),
        ("good.png", "no picture".into()),
    ] {
        std::fs::write(format!("{folder}/{name}"), text).unwrap();
    }
    for name in [
        "gone.mgx.json",
        "broken.mgx.json",
        "list.mgx.json",
        "nothing.mgx.json",
        "one.mgx.json",
        "good.mgx.json#leaf",
        "",
        "#",
        "..",
        "../good.mgx.json",
        "/good.mgx.json",
        "nowhere://good.mgx.json",
        "good.png",
        "good",
        "folder/",
    ] {
        // The bad one is loaded first.
        let nodes = json!({ "bad": play(name),
            "good": play("good.mgx.json") });
        let mut app = app_in(folder, ms(250));
        let world = app.world_mut();
        let cube = (Transform::default(), SceneSubject::new("cube"));
        let cube = world.spawn(cube).id();
        let mut scenes = world.resource_mut::<Assets<MotionScene>>();
        let scene = BevyScene::new(scenes.add(scene_of(nodes)));
        world.spawn(scene);
        let start = Instant::now();
        while x(&app, cube) != 4.0 {
            app.update();
            let is_waiting = start.elapsed() < s(20);
            assert!(is_waiting, "nothing plays with {name:?}");
        }
    }
}
