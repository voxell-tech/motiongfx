//! Reading a scene and playing it.

use std::time::Instant;

use motiongfx::prelude::*;
use motiongfx_scene::motions::Motions;
use motiongfx_scene::prelude::*;
use serde_json::{Value, json};

mod common;
use common::{World, registry, scene, world_at};

#[test]
fn a_scene_as_one_writes_it_plays() {
    let scene = scene(json!({
        "stage": { "title": { "opacity": 0, "at": [0, 100] } },
        "nodes": {
            "intro": { "kind": "chain" },
            "title-in": {
                "in": "intro", "order": "a", "kind": "act",
                "subject": "title", "field": "opacity", "to": 1
            },
            "title-up": {
                "in": "intro", "order": "b", "kind": "act",
                "subject": "title", "field": "at", "by": [0, -100],
                "motion": { "secs": 1, "ease": "linear" }
            },
            "say": {
                "in": "intro", "order": "c", "kind": "act",
                "subject": "title", "field": "text", "to": "Bye",
                "delay": 0.5, "motion": { "secs": 0 }
            }
        }
    }));
    let timeline = SceneTimeline::<World>::new(&scene, &registry());
    assert_eq!(timeline.problems(), []);
    let faded_in = Spring::SMOOTH.duration();

    let title = |time| world_at(&scene, time).0["title"].clone();
    assert_eq!(
        (title(s(0)).opacity, title(s(0)).at),
        (0.0, [0., 100.])
    );
    assert_eq!(title(faded_in).opacity, 1.0);
    assert_eq!(title(faded_in + ms(500)).at, [0.0, 50.0]);
    assert_eq!(title(faded_in + ms(1400)).text, "Hello");
    assert_eq!(title(faded_in + ms(1500)).text, "Bye");
}

#[test]
fn a_field_can_be_asked_for_without_showing_it() {
    let scene = scene(json!({ "nodes": { "in": {
        "kind": "act", "subject": "logo", "field": "opacity", "to": 0,
        "motion": { "secs": 2, "ease": "linear" }
    } } }));
    let registry = registry();
    let mut timeline = SceneTimeline::new(&scene, &registry);
    let world = World::new();
    let mut value = |subject: &str, field| {
        let subject = subject.into();
        timeline.value_at(&subject, field, s(1), &world, &registry)
    };
    assert_eq!(value("logo", "opacity"), Some(json!(0.5)));
    assert_eq!(value("logo", "text"), Some(json!("Hello")));
    assert_eq!(value("title", "opacity"), None);
}

#[test]
fn everything_has_its_time() {
    let mut scene = Scene::default();
    let act = |secs| {
        Branch::act("title", "opacity").to(1).ease(secs, "linear")
    };
    let all = Branch::chain([
        act(2.0).id("a"),
        // Starts before `a` is done.
        act(1.0).id("b").delay(-0.5),
        Branch::stop().id("stop"),
        Branch::flow(0.25, [act(1.0), act(1.0).id("c"), act(1.0)])
            .id("flow"),
        Branch::any([act(3.0).id("long"), act(0.5)]).id("any"),
        Branch::pause(1.0).id("rest").name("logo goes here"),
        Branch::all([
            act(1.0).repeat(RepeatSpec::Times(3)),
            act(1.0),
        ])
        .id("last")
        .delay(-99.0),
    ]);
    let ids = &mut Ids::new(1);
    scene.insert(None, None, all.id("root"), ids).unwrap();
    let layout = Layout::new(&scene, &Motions::default());
    assert_eq!(layout.problems, []);
    let times = |id: &str| {
        let node =
            layout.nodes.iter().find(|n| &*n.id == id).unwrap();
        (node.start.as_secs_f64(), node.end().as_secs_f64())
    };
    assert_eq!(times("a"), (0.0, 2.0));
    assert_eq!(times("b"), (1.5, 2.5));
    assert_eq!(times("stop"), (2.5, 2.5));
    assert_eq!(times("flow"), (2.5, 4.0));
    assert_eq!(times("c"), (2.75, 3.75));
    assert_eq!(times("any"), (4.0, 4.5));
    assert_eq!(times("long"), (4.0, 7.0));
    assert_eq!(times("rest"), (4.5, 5.5));
    // Never before what it is in.
    assert_eq!(times("last"), (0.0, 3.0));
    assert_eq!(times("root").1, 3.0);
    let on = layout.at(ms(3000)).map(|node| &*node.id);
    assert!(on.eq([
        "flow",
        &layout.nodes[5].id,
        "c",
        &layout.nodes[7].id
    ]));

    let timeline = SceneTimeline::new(&scene, &registry());
    let stops = timeline.timeline().stops().collect::<Vec<_>>();
    assert_eq!(stops, [ms(2500)]);
}

#[test]
fn a_mistake_in_a_motion_is_named_and_kept() {
    for motion in [
        json!({ "secs": 0.5, "easing": "linear" }),
        json!({ "secs": 0.5, "ease": "linear", "response": 0.5,
            "damping": 1.0 }),
    ] {
        let json = json!({ "nodes": { "fade": {
            "kind": "act", "subject": "title", "field": "opacity",
            "to": 1, "motion": motion
        } } });
        let scene = scene(json.clone());
        let kept = serde_json::to_value(&scene).unwrap();
        assert_eq!(kept["nodes"], json["nodes"]);
        let timeline =
            SceneTimeline::<World>::new(&scene, &registry());
        let problems = timeline.problems();
        assert_eq!(problems.len(), 1, "{problems:?}");
        let said = problems[0].to_string();
        assert!(
            said.starts_with("`fade`: `motion` has to be"),
            "{said}"
        );
    }
}

/// One mistake is no reason to refuse the rest.
#[test]
fn any_object_is_a_scene() {
    let wait = json!({ "kind": "pause", "secs": 1.0 });
    for (json, expected) in [
        (json!({}), None),
        (
            json!({ "title": "Intro", "nodes": { "wait": wait } }),
            Some("a scene has no `title`: there are nodes, stage"),
        ),
        (
            json!({ "node": { "wait": wait } }),
            Some("a scene has no `node`: did you mean `nodes`?"),
        ),
        (
            json!({ "nodes": [wait] }),
            Some("`nodes` has to be an object, and is [{\"kind\""),
        ),
        (
            json!({ "nodes": { "wait": wait, "five": 5 } }),
            Some("`five`: it has to be an object, and is 5"),
        ),
        (
            json!({ "stage": 5, "nodes": { "wait": wait } }),
            Some("`stage` has to be an object, and is 5"),
        ),
        (
            json!({ "stage": { "logo": 5, "title": { "text": "" } } }),
            Some(
                "stage: logo has to be an object of fields, and is 5",
            ),
        ),
    ] {
        let scene = scene(json.clone());
        let timeline =
            SceneTimeline::<World>::new(&scene, &registry());
        let problems = timeline.problems();
        assert_eq!(problems.len(), usize::from(expected.is_some()));
        if let Some(expected) = expected {
            let said = problems[0].to_string();
            assert!(said.starts_with(expected), "{said}");
        }
        let layout = Layout::new(&scene, &Motions::default());
        assert_eq!(layout.problems, problems);
        let is_there = json["nodes"]["wait"].is_object();
        let secs = timeline.layout().duration.as_secs();
        assert_eq!(secs, u64::from(is_there));
        // All of it is written back, beside what is empty.
        let mut kept = serde_json::to_value(&scene).unwrap();
        let kept = kept.as_object_mut().unwrap();
        kept.retain(|_, value| *value != json!({}));
        assert_eq!(Value::from(kept.clone()), json);
    }
}

#[test]
fn null_is_the_same_as_nothing() {
    let with = scene(json!({
        "title": null,
        "stage": { "title": null, "logo": { "text": null } },
        "nodes": {
            "gone": null,
            "wait": { "kind": "pause", "secs": 1, "delay": null,
                "name": null, "note": null }
        }
    }));
    let without = scene(json!({
        "nodes": { "wait": { "kind": "pause", "secs": 1 } }
    }));
    assert_eq!(with, without);
    assert_eq!(
        scene(json!({ "stage": null, "nodes": null })),
        Scene::default()
    );
}

/// Whatever is in the file, all of it is still there when it is
/// written again, and what is right plays.
#[test]
fn what_makes_no_sense_is_named_and_kept() {
    let json = json!({
        "stage": { "title": { "opacty": 0.5, "opacity": 0.5 } },
        "nodes": {
            "good": {
                "kind": "act", "subject": "title", "field": "opacity",
                "to": 0.0, "motion": { "secs": 1.0, "ease": "linear" }
            },
            "typo": { "kind": "act", "subject": "title",
                "field": "opacity", "to": 1, "durration": 3 },
            "time": { "kind": "pause", "secs": "long" },
            "kind": { "kind": "chian" },
            "none": {},
            "both": { "kind": "act", "subject": "logo", "field": "at",
                "to": [1.0, 1.0], "by": [2.0, 2.0] },
            "value": { "kind": "act", "subject": "logo",
                "field": "opacity", "to": "high" },
            "curve": { "kind": "act", "subject": "logo",
                "field": "opacity", "to": 1,
                "motion": { "secs": 1.0, "ease": "cubic.easeinout" } },
            "spring": { "kind": "act", "subject": "logo",
                "field": "opacity", "to": 1, "motion": "linear" },
            "by": { "kind": "act", "subject": "logo",
                "field": "text", "by": "!" },
            "field": { "kind": "chain", "to": 3 },
            "zero": { "kind": "act", "subject": "logo",
                "field": "opacity", "to": 1, "repeat": 0 },
            "stiff": { "kind": "act", "subject": "logo",
                "field": "opacity", "to": 1,
                "motion": { "response": 0.0, "damping": 0.8 } },
            "less": { "kind": "pause", "secs": -0.1 },
            "back": { "kind": "flow", "every": -0.1 },
            "lost": { "kind": "pause", "in": "gone" },
            "under-lost": { "kind": "pause", "in": "lost" },
            "x": { "kind": "chain", "in": "y" },
            "y": { "kind": "chain", "in": "x" },
            "under-x": { "kind": "pause", "in": "x" },
            "in-act": { "kind": "pause", "in": "good" }
        }
    });
    let scene = scene(json.clone());
    let mut kept = serde_json::to_value(&scene).unwrap();
    // Whole numbers are written as they came.
    assert_eq!(kept["nodes"].take(), json["nodes"]);

    let timeline = SceneTimeline::<World>::new(&scene, &registry());
    let mut problems = timeline
        .problems()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    problems.sort();
    let expected = [
        "`back`: `every` cannot be negative, and is -0.1",
        "`both`: it has a `to` and a `by`: only `to` is used",
        "`by`: text cannot change `by` something: say what it goes `to`",
        "`curve`: there is no curve `cubic.easeinout`: did you mean \
         `cubic.ease_in_out`?",
        "`field`: `to` has no effect in a node of kind chain",
        "`good`: only a chain, all, any or flow can have something in \
         it: what is in this one is not played",
        "`kind`: `kind` has to be one of chain, all, any, flow, act, \
         pause, mark and scene, and is \"chian\"",
        "`less`: `secs` cannot be negative, and is -0.1",
        "`lost`: it is in `gone`, which does not exist: it is not played",
        "`none`: it has no `kind`, which is one of chain, all, any, \
         flow, act, pause, mark and scene",
        "`spring`: the curve linear needs a time: \
         {\"secs\": 1, \"ease\": \"linear\"}",
        "`stiff`: the `response` of a spring has to be more than 0, \
         and its `damping` cannot be negative: they are 0 and 0.8",
        "`time`: `secs` has to be a number of seconds, and is \"long\"",
        "`typo`: there is no `durration`: there are ",
        "`value`: \"high\" is not a value of opacity: invalid type: \
         string \"high\", expected f32",
        "`x`: `x` is in `y` is in `x`: they are in each other and are \
         not played",
        "`zero`: `repeat` has to be 1 or more, and is 0: it plays once",
        "stage: title: there is no field `opacty`: did you mean \
         `opacity`?",
    ];
    assert_eq!(problems.len(), expected.len(), "{problems:#?}");
    for (problem, expected) in problems.iter().zip(expected) {
        assert!(problem.starts_with(expected), "{problem}");
    }
    let title = |time| world_at(&scene, time).0["title"].opacity;
    // `typo` plays too, and starts with the same `good`: it is later
    // in the scene and has the field.
    assert_eq!(title(s(0)), 0.5);
    assert_eq!(title(s(2)), 1.0);
}

/// To find one took as many steps as the scene has nodes.
#[test]
fn many_loops_take_no_longer_than_as_many_groups() {
    let layout = |is_loop: bool| {
        let group = |nr: usize| {
            let parent = is_loop.then(|| format!("{}", nr ^ 1));
            let group = json!({ "kind": "chain", "in": parent });
            (format!("{nr}"), group)
        };
        let nodes = (0..4000).map(group).collect::<Value>();
        let scene = scene(json!({ "nodes": nodes }));
        let start = Instant::now();
        let layout = Layout::new(&scene, &Motions::default());
        (layout.problems.len(), start.elapsed())
    };
    let (problems, groups) = layout(false);
    assert_eq!(problems, 0);
    let (problems, loops) = layout(true);
    assert_eq!(problems, 2000);
    assert!(loops < 50 * groups, "{loops:?}, not {groups:?}");
}

#[test]
fn the_outline_says_what_happens() {
    let mut scene = scene(json!({
        "stage": { "title": { "opacity": 0 } },
        "nodes": { "lost": { "kind": "pause", "in": "gone" } }
    }));
    let intro = Branch::chain([
        Branch::act("title", "opacity")
            .to(1)
            .ease(0.5, "quad.ease_out")
            .id("fade"),
        Branch::act("title", "at")
            .by([0, 9])
            .motion("bouncy")
            .repeat(RepeatSpec::FOREVER)
            .alternate()
            .delay(0.25)
            .id("bob"),
        Branch::mark("end").id("m"),
    ]);
    let ids = &mut Ids::new(1);
    let intro = intro.id("intro").name("Intro");
    scene.insert(None, None, intro, ids).unwrap();
    let layout = Layout::new(&scene, &Motions::default());
    let bob = 0.75 + Spring::BOUNCY.duration().as_secs_f64();
    let expected = format!(
        "stage title opacity = 0\n   \
         0.00 -{bob:7.2}  chain `intro` \"Intro\"\n   \
         0.00 -   0.50    act `fade`: title opacity to 1, \
         {{\"secs\":0.5,\"ease\":\"quad.ease_out\"}}\n   \
         0.75 -{bob:7.2}    act `bob`, +0.25 s: title at by [0,9], \
         bouncy, forever, there and back\n\
         {bob:7.2} -{bob:7.2}    mark `m` \"end\"\n\
         ! `lost`: it is in `gone`, which does not exist: it is not \
         played\n",
    );
    assert_eq!(layout.outline(&scene), expected);
}

#[test]
fn marks_with_an_event_are_reached_once() {
    let mark = |order: &str, delay: f64, event: Option<&str>| {
        json!({ "kind": "mark", "in": "all", "order": order,
            "delay": delay, "event": event, "data": 5 })
    };
    let scene = scene(json!({ "nodes": {
        "all": { "kind": "all" },
        "late": mark("a", 2.0, Some("late")),
        "start": mark("b", 0.0, Some("start")),
        "one": mark("d", 1.0, Some("one")),
        "none": mark("c", 1.0, None),
        "two": mark("c", 1.0, Some("two")),
    } }));
    let timeline = SceneTimeline::<World>::new(&scene, &registry());
    let between = |from: u64, to: u64| {
        let marks = timeline.marks_between(ms(from), ms(to));
        marks.map(|mark| &*mark.event).collect::<Vec<_>>()
    };
    assert_eq!(timeline.marks().len(), 4);
    assert_eq!(timeline.marks()[0].data, Some(json!(5)));
    assert_eq!(between(0, 999), [""; 0]);
    assert_eq!(between(999, 1000), ["two", "one"]);
    assert_eq!(between(1000, 1000), [""; 0]);
    assert_eq!(between(1000, 5000), ["late"]);
    // And the same on the way back.
    assert_eq!(between(5000, 1000), ["late", "one", "two"]);
    assert_eq!(between(1000, 0), ["start"]);
}

#[test]
fn a_mistake_in_a_time_is_named_once_and_has_no_effect() {
    let mut nodes = json!({
        "chain": { "kind": "chain" },
        "a": { "kind": "pause", "in": "chain", "order": "a",
               "secs": 5 },
        "b": { "kind": "pause", "in": "chain", "order": "b",
               "secs": -3 },
        "c": { "kind": "pause", "in": "chain", "order": "c",
               "secs": 1 },
        "flow": { "kind": "flow", "every": 1e20 },
    });
    for nr in 0..50 {
        nodes[format!("n{nr}")] =
            json!({ "kind": "pause", "in": "flow" });
    }
    let scene = scene(json!({ "nodes": nodes }));
    let layout = Layout::new(&scene, &Motions::default());
    let named = layout.problems.iter().map(ToString::to_string);
    assert_eq!(
        named.collect::<Vec<_>>(),
        [
            "`b`: `secs` cannot be negative, and is -3",
            "`flow`: 100000000000000000000 seconds is no time",
        ]
    );
    let c = layout.nodes.iter().find(|placed| &*placed.id == "c");
    assert_eq!(c.unwrap().start, s(5));
}

/// It would be infinite, and what is on the way to it no number.
#[test]
fn a_number_too_big_for_its_field_is_named() {
    let act = |field: &str, to: Value| {
        json!({ "kind": "act", "subject": "title", "field": field,
            "to": to })
    };
    let scene = scene(json!({ "nodes": {
        "a": act("opacity", json!(1e39)),
        "b": act("at", json!([1, -1e39])),
        "c": act("opacity", json!(1e38)),
    } }));
    let timeline = SceneTimeline::<World>::new(&scene, &registry());
    let named = timeline.problems().iter().map(ToString::to_string);
    assert_eq!(
        named.collect::<Vec<_>>(),
        [
            "`a`: 1e+39 has a number that is too big for opacity",
            "`b`: [1,-1e+39] has a number that is too big for at",
        ]
    );
}
