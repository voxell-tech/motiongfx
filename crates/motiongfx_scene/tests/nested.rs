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
            "`gone`: `fad` is no scene there is, or it plays itself: \
         nothing is played here",
            "`none`: it has no `scene`",
            "`round/again`: `round` is no scene there is, or it plays \
         itself: nothing is played here",
        ]
    );
    assert_eq!(world_at(&whole, ms(500)).0["title"].opacity, 0.5);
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
