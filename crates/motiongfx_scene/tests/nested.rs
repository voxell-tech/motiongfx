//! Scenes that play other scenes.

use std::collections::BTreeMap;

use motiongfx::prelude::*;
use motiongfx_scene::motions::Motions;
use motiongfx_scene::prelude::*;
use serde_json::json;

mod common;
use common::{World, registry, scene, world_at};

struct Scenes(BTreeMap<&'static str, Scene>);

impl Library for Scenes {
    fn scene(&self, name: &str) -> Option<&Scene> {
        self.0.get(name)
    }
}

fn scenes() -> Scenes {
    let fade = scene(json!({
        "stage": { "": { "opacity": 0 } },
        "nodes": { "up": {
            "kind": "act", "subject": "", "field": "opacity", "to": 1,
            "motion": { "secs": 1, "ease": "linear" }
        } }
    }));
    let both = scene(json!({ "nodes": {
        "all": { "kind": "flow", "every": 0.5 },
        "a": { "in": "all", "order": "a", "kind": "scene",
               "scene": "fade", "subject": "title" },
        "b": { "in": "all", "order": "b", "kind": "scene",
               "scene": "fade", "subject": "logo" }
    } }));
    let round = scene(json!({ "nodes": {
        "again": { "kind": "scene", "scene": "round" }
    } }));
    let all = [("fade", fade), ("both", both), ("round", round)];
    Scenes(all.into())
}

#[test]
fn what_another_scene_does_happens_in_its_place() {
    let whole = scene(json!({ "nodes": {
        "all": { "kind": "chain" },
        "wait": { "in": "all", "order": "a", "kind": "pause",
                  "secs": 1 },
        "both": { "in": "all", "order": "b", "kind": "scene",
                  "scene": "both", "delay": 0.5 },
        "end": { "in": "all", "order": "c", "kind": "mark",
                 "event": "done", "data": { "by": 1 } }
    } }));
    let whole = whole.expanded(&scenes());
    let layout = Layout::new(&whole, &Motions::default());
    assert_eq!(layout.problems, []);
    let start = |id: &str| {
        let placed = layout.nodes.iter().find(|n| &*n.id == id);
        placed.map(|placed| placed.start)
    };
    assert_eq!(start("both"), Some(ms(1500)));
    assert_eq!(start("both/a/up"), Some(ms(1500)));
    assert_eq!(start("both/b/up"), Some(ms(2000)));
    assert_eq!(start("end"), Some(ms(3000)));

    let opacity =
        |name: &str, time| world_at(&whole, time).0[name].opacity;
    // Its stage is set when it starts, and not before.
    assert_eq!(opacity("logo", ms(1999)), 1.0);
    assert_eq!(opacity("logo", ms(2000)), 0.0);
    assert_eq!(opacity("logo", ms(2500)), 0.5);
    assert_eq!(opacity("title", ms(2500)), 1.0);
}

#[test]
fn a_scene_that_is_not_there_or_plays_itself_is_named() {
    let whole = scene(json!({ "nodes": {
        "gone": { "kind": "scene", "scene": "fad" },
        "none": { "kind": "scene" },
        "round": { "kind": "scene", "scene": "round" },
        "good": { "kind": "scene", "scene": "fade",
                  "subject": "title" }
    } }));
    let whole = whole.expanded(&scenes());
    let timeline = SceneTimeline::<World>::new(&whole, &registry());
    let problems =
        timeline.problems().iter().map(ToString::to_string);
    let problems = problems.collect::<Vec<_>>();
    assert_eq!(
        problems,
        [
            "`gone`: `fad` is no scene there is, plays itself or is \
             too big: nothing is played here",
            "`none`: it has no `scene`",
            "`round/again`: `round` is no scene there is, plays \
             itself or is too big: nothing is played here",
        ]
    );
    assert_eq!(world_at(&whole, ms(500)).0["title"].opacity, 0.5);
}

/// Each plays the next one twice, so there are half a million nodes, or
/// with some more of them any number.
#[test]
fn a_scene_that_is_too_big_is_named_and_the_rest_plays() {
    let names = (0..18).map(|nr| &*format!("{nr}").leak());
    let names = names.collect::<Vec<_>>();
    let twice = |(nr, _): (usize, _)| {
        let next =
            json!({ "kind": "scene", "scene": names.get(nr + 1) });
        let nodes = json!({ "nodes": { "a": next, "b": next } });
        (names[nr], scene(nodes))
    };
    let mut library = scenes();
    library
        .0
        .extend(names.iter().copied().enumerate().map(twice));
    let whole = scene(json!({ "nodes": {
        "big": { "kind": "scene", "scene": "0", "subject": "logo" },
        "big too": { "kind": "scene", "scene": "0" },
        "good": { "kind": "scene", "scene": "fade",
                  "subject": "title" },
        "less": { "kind": "scene", "scene": "10" }
    } }));
    let all = whole.expanded(&library);
    assert_eq!(all.nodes["big"], whole.nodes["big"]);
    assert_eq!(all.nodes["big too"], whole.nodes["big too"]);
    // 1 + 2 + 4 and so on, and three of the others.
    assert_eq!(all.nodes.len(), 511 + 2 + 3);
    let layout = Layout::new(&all, &Motions::default());
    let of = |id: &str| {
        let problems = layout.problems.iter();
        let mut problems =
            problems.filter(|p| p.node.as_deref() == Some(id));
        problems.next().map(|problem| problem.what.clone())
    };
    assert!(of("big").is_some() && of("big too").is_some());
    assert_eq!(of("good"), None);
    assert_eq!(world_at(&all, ms(500)).0["title"].opacity, 0.5);
}

#[test]
fn a_node_with_the_id_of_one_in_a_scene_plays_beside_it() {
    let whole = scene(json!({ "nodes": {
        "a": { "kind": "scene", "scene": "fade", "subject": "title" },
        "a/up": { "kind": "act", "subject": "point",
            "field": "opacity", "to": 0,
            "motion": { "secs": 1, "ease": "linear" } },
        "a/stage//opacity": { "kind": "pause", "secs": 3 }
    } }));
    let all = whole.expanded(&scenes());
    // The three, with what `fade` has on stage and what it does.
    assert_eq!(all.nodes.len(), 5);
    assert_eq!(all.nodes["a/up"], whole.nodes["a/up"]);
    let world = world_at(&all, ms(750));
    let opacity = |name: &str| world.0[name].opacity;
    assert_eq!((opacity("title"), opacity("point")), (0.75, 0.25));
}

#[test]
fn a_subject_in_a_subject_has_both_names() {
    let library = scenes();
    let within = |outer: &str, subject: &str| {
        library.within(&outer.into(), &subject.into()).to_string()
    };
    assert_eq!(within("door", "leaf"), "door/leaf");
    assert_eq!(within("door", ""), "door");
    assert_eq!(within("", "leaf"), "leaf");
}
