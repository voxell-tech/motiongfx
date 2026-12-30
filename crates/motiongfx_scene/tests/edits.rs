//! Changing a scene: by one, by several at once, and back.

use motiongfx::prelude::*;
use motiongfx_scene::prelude::*;
use serde_json::{Map, Value, json};

mod common;
use common::{World, registry};

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    fn pick<T: Clone>(&mut self, from: &[T]) -> Option<T> {
        (!from.is_empty())
            .then(|| from[self.below(from.len())].clone())
    }

    fn act(&mut self) -> Branch {
        let subject = self.pick(&["title", "point", "logo"]).unwrap();
        let nr = self.below(9) as f32;
        let act = match self.below(4) {
            0 => Branch::act(subject, "opacity").to(nr),
            1 => Branch::act(subject, "opacity").by(nr),
            2 => Branch::act(subject, "at").by([nr, -nr]),
            _ => Branch::act(subject, "text").to(format!("{nr}")),
        };
        match self.below(4) {
            0 => act.motion("bouncy"),
            1 => act.ease(nr.into(), "linear"),
            2 => act.ease(0.0, "linear"),
            _ => act,
        }
    }

    fn branch(&mut self) -> Branch {
        let acts = [self.act(), self.act()];
        let branch = match self.below(7) {
            0 => Branch::chain(acts),
            1 => Branch::all(acts),
            2 => Branch::any(acts),
            3 => Branch::flow(0.5, acts),
            4 => Branch::pause(0.5),
            _ => self.act(),
        };
        branch.delay(self.below(5) as f64 / 4.0 - 0.5)
    }

    fn edit(&mut self, scene: &Scene) -> Edit {
        let mut ids = scene.nodes.keys().cloned().collect::<Vec<_>>();
        if let Some(Value::Object(others)) = scene.rest.get("nodes") {
            ids.extend(others.keys().map(|id| id.as_str().into()));
        }
        let parent = match self.below(4) {
            0 => None,
            _ => self.pick(&ids),
        };
        let siblings = scene.children(parent.as_ref());
        let sibling = self.pick(&siblings).cloned();
        let at = match (self.below(4), sibling) {
            (0, Some(sibling)) => Some(Place::Before(sibling)),
            (1, Some(sibling)) => Some(Place::After(sibling)),
            (2, _) => Some(Place::Start),
            _ => None,
        };
        let id = self.pick(&ids).unwrap_or_else(|| "none".into());
        match self.below(9) {
            0 => Edit::Remove { id },
            1 | 2 => Edit::Move { id, parent, at },
            3 | 4 => {
                let properties = [
                    ("to", json!(self.below(9))),
                    ("by", Value::Null),
                    ("delay", json!(self.below(9))),
                    ("motion", json!("snappy")),
                    ("kind", json!("all")),
                    ("kind", json!("pause")),
                    ("secs", json!(self.below(9))),
                    ("in", json!(self.pick(&ids))),
                    ("note", Value::Null),
                    ("order", Value::Null),
                ];
                let property = self.pick(&properties).unwrap();
                Edit::Set {
                    id,
                    properties: Map::from_iter([(
                        property.0.into(),
                        property.1,
                    )]),
                }
            }
            5 => Edit::Stage {
                subject: self
                    .pick(&["title", "logo"])
                    .unwrap()
                    .into(),
                field: "opacity".into(),
                value: self.pick(&[None, Some(json!(0.25))]).unwrap(),
            },
            _ => Edit::Insert {
                parent,
                at,
                node: Box::new(self.branch()),
            },
        }
    }
}

/// Written by hand, with everything wrong in it that can be.
fn mistakes() -> Scene {
    let act = |value: Value| {
        json!({ "kind": "act", "subject": "title",
            "field": "opacity", "in": "chain", "to": value })
    };
    common::scene(json!({
        "name": "intro",
        "nodes": {
            "chain": { "kind": "chain" },
            // Without an order.
            "a": act(json!(1)),
            "b": act(json!(2)),
            "c": act(json!("three")),
            "note": { "kind": "pause", "order": "a", "note": "ask" },
            "late": { "kind": "pause", "order": "a", "secs": "long" },
            "none": {},
            "number": 5,
            "list": ["chain"],
            // In what is not there, in each other and in themselves.
            "lost": { "kind": "chain", "in": "gone", "order": "z" },
            "child": { "kind": "mark", "in": "lost", "order": 1 },
            "x": { "kind": "chain", "in": "y", "delay": -1 },
            "y": { "kind": "all", "in": "x" },
            "in y": { "kind": "pause", "in": "y" },
            "self": { "kind": "any", "in": "self" },
            "in a pause": { "kind": "pause", "in": "late" },
        },
        "stage": { "title": "big", "point": { "opacity": 1 } },
    }))
}

#[test]
fn every_edit_can_be_taken_back() {
    let mut count = 0;
    for seed in 1..=120 {
        let mut random = Random(seed * 0x9e37_79b9);
        let mut ids = Ids::new(seed);
        let mut scene = match seed % 2 {
            0 => Scene::default(),
            _ => mistakes(),
        };
        let mut undo = Vec::new();
        for _ in 0..60 {
            let edit = random.edit(&scene);
            // As it comes from an agent.
            let json = serde_json::to_string(&edit).unwrap();
            assert_eq!(edit, serde_json::from_str(&json).unwrap());
            let before = scene.clone();
            match scene.apply(edit, &mut ids) {
                Ok(back) => undo.push((before, back)),
                Err(_) => assert_eq!(scene, before),
            }
        }
        count += undo.len();
        while let Some((before, back)) = undo.pop() {
            let after = scene.clone();
            let json = serde_json::to_string(&back).unwrap();
            let back = serde_json::from_str::<Edit>(&json).unwrap();
            let again = scene.apply(back, &mut ids).unwrap();
            assert_eq!(scene, before, "{json}");
            let back = scene.apply(again, &mut ids).unwrap();
            assert_eq!(scene, after, "{json}");
            scene.apply(back, &mut ids).unwrap();
            assert_eq!(scene, before, "{json}");
        }
    }
    assert!(count > 2000, "{count}");
}

/// Also what was wrong before the edits is still there.
#[test]
fn a_refused_batch_changes_nothing() {
    let refused = json!({ "edit": "remove", "id": "not there" });
    let scene = mistakes();
    let ids = scene.nodes.keys().map(|id| &**id);
    let others = ["number", "list", "new"];
    for id in ids.chain(others) {
        let first = match id {
            "new" => json!({ "edit": "insert", "node": {
                "kind": "chain", "id": "gone" } }),
            _ => json!({ "edit": "remove", "id": id }),
        };
        let edits = json!({ "edit": "batch", "edits": [
            { "edit": "stage", "subject": "title",
              "field": "opacity", "value": 1 },
            first,
            { "edit": "batch", "edits": [
                { "edit": "stage", "subject": "point",
                  "field": "opacity" },
                { "edit": "move", "id": "x" },
            ] },
            refused,
        ] });
        let edits = serde_json::from_value(edits).unwrap();
        let mut now = scene.clone();
        now.apply(edits, &mut Ids::new(1)).unwrap_err();
        assert_eq!(now, scene, "{id}");
    }
}

/// Also if they have no order, the same one, or whatever somebody has
/// typed in.
#[test]
fn a_node_comes_to_be_where_it_is_put() {
    let orders = [
        "", "", "", "-1", "0", "00", "01", "1", "10", "a", "a", "a0",
        "a0", "a00", "z", "é", "é",
    ];
    let mut random = Random(5);
    for _ in 0..300 {
        let mut nodes = json!({ "all": { "kind": "chain" } });
        for nr in 0..5 {
            nodes[format!("n{nr}")] = json!({ "kind": "pause",
                "in": "all", "order": random.pick(&orders) });
        }
        let scene = common::scene(json!({ "nodes": nodes }));
        let all = Some("all".into());
        let names = |scene: &Scene| {
            let children = scene.children(all.as_ref());
            children.into_iter().cloned().collect::<Vec<_>>()
        };
        let before = names(&scene);
        for (nr, sibling) in before.iter().enumerate() {
            for (at, place) in [
                (Place::Start, 0),
                (Place::Before(sibling.clone()), nr),
                (Place::After(sibling.clone()), nr + 1),
                (Place::End, before.len()),
            ] {
                let mut now = scene.clone();
                let new = Branch::pause(1.0).id("new");
                let (parent, ids) = (all.clone(), &mut Ids::new(1));
                now.insert(parent, Some(at.clone()), new, ids)
                    .unwrap();
                let mut after = before.clone();
                after.insert(place, "new".into());
                assert_eq!(names(&now), after, "{at:?} {scene:#?}");

                // The same for one of them.
                let id = random.pick(&before).unwrap();
                if id == *sibling {
                    continue;
                }
                let edit = Edit::Move {
                    id: id.clone(),
                    parent: all.clone(),
                    at: Some(at.clone()),
                };
                let mut now = scene.clone();
                now.apply(edit, ids).unwrap();
                after.retain(|other| *other != id);
                for other in &mut after {
                    if &**other == "new" {
                        *other = id.clone();
                    }
                }
                assert_eq!(names(&now), after, "{at:?} {scene:#?}");
            }
        }
    }
}

/// Taking an edit back is not refused because of what somebody else
/// did since then, and does not undo that.
#[test]
fn what_others_did_since_then_stays() {
    let start = json!({ "nodes": {
        "one": { "kind": "chain", "order": "a" },
        "two": { "kind": "chain", "order": "b" },
        "fade": { "kind": "act", "subject": "title", "to": 1,
            "field": "opacity", "in": "one", "order": "a" },
    } });
    let nodes = |change: Value| {
        let mut all = start["nodes"].as_object().unwrap().clone();
        for (id, properties) in change.as_object().unwrap() {
            let node = all.entry(id).or_insert_with(|| json!({}));
            match properties.as_object() {
                None => drop(all.remove(id)),
                Some(new) => {
                    node.as_object_mut().unwrap().extend(new.clone());
                }
            }
        }
        json!({ "nodes": all })
    };
    let set = |id: &str, properties: Value| json!({ "edit": "set", "id": id, "properties": properties });
    let insert = |id: &str, parent: &str| {
        json!({ "edit": "insert", "in": parent, "node": {
            "kind": "chain", "id": id } })
    };
    let remove = |id: &str| json!({ "edit": "remove", "id": id });
    for (mine, theirs, then) in [
        (
            set("fade", json!({ "to": 2, "delay": 1 })),
            set("fade", json!({ "motion": "bouncy" })),
            nodes(json!({ "fade": { "motion": "bouncy" } })),
        ),
        // Half of a node does not come back.
        (
            set("fade", json!({ "to": 2 })),
            remove("fade"),
            nodes(json!({ "fade": null })),
        ),
        // It is in nothing then, and the layout says so.
        (
            json!({ "edit": "move", "id": "fade", "in": "two" }),
            remove("one"),
            nodes(json!({ "one": null })),
        ),
        (insert("new", "one"), remove("new"), nodes(json!({}))),
        (
            json!({ "edit": "batch", "edits": [
                insert("new", "one"),
                set("two", json!({ "delay": 1 })),
            ] }),
            remove("new"),
            nodes(json!({})),
        ),
        (
            remove("one"),
            set("two", json!({ "delay": 1 })),
            nodes(json!({ "two": { "delay": 1 } })),
        ),
        (
            json!({ "edit": "stage", "subject": "title",
                "field": "opacity", "value": 0 }),
            json!({ "edit": "stage", "subject": "title",
                "field": "text", "value": "Hi" }),
            {
                let mut then = nodes(json!({}));
                then["stage"] = json!({ "title": { "text": "Hi" } });
                then
            },
        ),
    ] {
        let mut scene = common::scene(start.clone());
        let ids = &mut Ids::new(1);
        let mut apply = |edit: &Value| {
            let edit = serde_json::from_value(edit.clone()).unwrap();
            scene.apply(edit, ids).unwrap()
        };
        let back = apply(&mine);
        apply(&theirs);
        scene.apply(back, ids).unwrap();
        assert_eq!(scene, common::scene(then), "{mine}, {theirs}");
    }
}

/// Whoever takes a group back that they have put in does not take what
/// others have put into it.
#[test]
fn what_others_put_into_a_node_stays_when_it_goes() {
    let mut scene = common::scene(json!({ "nodes": {
        "intro": { "kind": "chain" },
        "a": { "kind": "pause", "in": "intro", "order": "a" },
        "b": { "kind": "pause", "in": "intro", "order": "b" },
        "c": { "kind": "pause" },
    } }));
    let ids = &mut Ids::new(1);
    let mut apply = |scene: &mut Scene, edit: Value| {
        let edit = serde_json::from_value(edit).unwrap();
        scene.apply(edit, ids).unwrap()
    };
    let group = json!({ "edit": "insert", "in": "intro",
        "at": { "before": "b" }, "node": { "kind": "chain",
            "id": "group", "children": [
                { "kind": "all", "id": "first" },
                { "kind": "pause", "id": "mine" },
                { "kind": "all", "id": "last" },
            ] } });
    let back = apply(&mut scene, group);
    let new = |id: &str, parent: &str| {
        json!({ "edit": "insert", "in": parent, "node": {
            "kind": "chain", "id": id } })
    };
    for edit in [
        json!({ "edit": "move", "id": "c", "in": "last" }),
        new("theirs", "group"),
        new("deep", "theirs"),
        new("start", "first"),
    ] {
        apply(&mut scene, edit);
    }
    let before = scene.clone();
    let again = scene.apply(back, ids).unwrap();
    let children = |scene: &Scene, id: &str| {
        let children = scene.children(Some(&id.into())).into_iter();
        children.map(ToString::to_string).collect::<Vec<_>>()
    };
    assert_eq!(
        children(&scene, "intro"),
        ["a", "start", "c", "theirs", "b"]
    );
    assert_eq!(children(&scene, "theirs"), ["deep"]);
    assert_eq!(scene.nodes.len(), 7);
    let back = scene.apply(again, ids).unwrap();
    assert_eq!(scene, before);
    scene.apply(back, ids).unwrap();
    assert_eq!(children(&scene, "intro").len(), 5);
}

/// As it is written in a file.
#[test]
fn a_new_node_can_say_itself_what_it_is_in() {
    let mut scene = common::scene(json!({ "nodes": {
        "intro": { "kind": "chain" },
        "outro": { "kind": "chain" },
    } }));
    let mut insert = |parent: Value, node: Value| {
        let edit = json!({ "edit": "insert", "in": parent,
            "node": node });
        let edit = serde_json::from_value(edit).unwrap();
        let back = scene.apply(edit, &mut Ids::new(1));
        let children = scene.children(Some(&"intro".into()));
        let count = children.len();
        match back {
            Ok(back) => scene.apply(back, &mut Ids::new(1)),
            Err(error) => return Err(error.0),
        }
        .unwrap();
        Ok(count)
    };
    let node = json!({ "kind": "pause", "id": "new", "in": "intro" });
    assert_eq!(insert(Value::Null, node.clone()), Ok(1));
    assert_eq!(insert(json!("intro"), node.clone()), Ok(1));
    assert_eq!(
        insert(json!("outro"), node.clone()),
        Err("it is put in `outro`, and its `in` is `intro`".into())
    );
    let children = |id: &str| json!({ "kind": "chain", "id": id, "children": [node] });
    assert!(insert(Value::Null, children("other")).is_err());
}

/// A file with a node that is missing is put right by adding it.
#[test]
fn a_new_node_has_what_was_in_it_before() {
    let mut scene = mistakes();
    let before = scene.clone();
    let node = Branch::chain([Branch::pause(1.0)]).id("gone");
    let edit = Edit::Insert {
        parent: None,
        at: None,
        node: Box::new(node),
    };
    let ids = &mut Ids::new(1);
    let back = scene.apply(edit, ids).unwrap();
    assert_eq!(scene.children(Some(&"gone".into())).len(), 2);
    scene.apply(back, ids).unwrap();
    assert_eq!(scene, before);
}

/// Every single value in a scene, by where it is.
fn values(scene: &Scene) -> Map<String, Value> {
    fn collect(at: &str, value: Value, all: &mut Map<String, Value>) {
        // Two deep in the nodes, two deep on the stage.
        let is_whole = at.matches('/').count() == 3;
        match value {
            Value::Object(map) if !is_whole => {
                for (name, value) in map {
                    collect(&format!("{at}/{name}"), value, all);
                }
            }
            value => {
                all.insert(at.into(), value);
            }
        }
    }
    let mut all = Map::new();
    collect("", serde_json::to_value(scene).unwrap(), &mut all);
    all
}

fn from_values(all: Map<String, Value>) -> Scene {
    let mut scene = json!({});
    for (at, value) in all {
        let mut names = at[1..].split('/').peekable();
        let mut into = &mut scene;
        while let Some(name) = names.next() {
            into = &mut into[name];
            if names.peek().is_some() && into.is_null() {
                *into = json!({});
            }
        }
        *into = value;
    }
    serde_json::from_value(scene).unwrap()
}

/// `theirs` with everything set on it that is another in `ours` than
/// it was in `base`.
fn merged(base: &Scene, ours: &Scene, theirs: &Scene) -> Scene {
    let [base, ours, mut all] = [base, ours, theirs].map(values);
    for (at, value) in &ours {
        if base.get(at) != Some(value) {
            all.insert(at.clone(), value.clone());
        }
    }
    for at in base.keys().filter(|at| !ours.contains_key(*at)) {
        all.remove(at);
    }
    from_values(all)
}

/// Two change a scene apart from each other, however they like. What
/// comes of it always plays, and a timeline that has followed all of
/// it is what one made of the end is.
#[test]
fn what_two_make_of_it_always_plays() {
    let registry = registry();
    let mut problems = 0;
    for seed in 1..=60 {
        let mut random = Random(seed * 0x9e37_79b9);
        let mut ids = [Ids::new(seed), Ids::new(seed + 1000)];
        let mut scene = Scene::default();
        let mut timeline = SceneTimeline::<World>::default();
        let mut world = World::new();
        let mut playhead = Playhead::new();
        for _ in 0..12 {
            let mut copies = [scene.clone(), scene.clone()];
            for (copy, ids) in copies.iter_mut().zip(&mut ids) {
                for _ in 0..4 {
                    let edit = random.edit(copy);
                    copy.apply(edit, ids).ok();
                }
            }
            scene = merged(&scene, &copies[0], &copies[1]);
            timeline.update(&scene, &registry);
            problems += timeline.problems().len();
            for _ in 0..3 {
                let at = ms(random.below(6000) as u64);
                timeline.apply(playhead.seek(at), &mut world);
                assert_eq!(
                    world,
                    common::world_at(&scene, at),
                    "seed {seed}, {at:?}\n{}",
                    timeline.layout().outline(&scene),
                );
            }
        }
    }
    // They do get in each other's way.
    assert!(problems > 100, "{problems}");
}

#[test]
fn a_refused_edit_says_what_to_do() {
    let mut scene = common::scene(json!({ "nodes": {
        "intro": { "kind": "chain" },
        "inner": { "kind": "chain", "in": "intro", "order": "a" },
        "fade": { "kind": "act", "subject": "title",
            "field": "opacity", "to": 1, "in": "intro", "order": "b" },
        "five": 5
    } }));
    let before = scene.clone();
    let mut refused = |edit: Value| {
        let edit = serde_json::from_value(edit).unwrap();
        scene.apply(edit, &mut Ids::new(1)).unwrap_err().0
    };
    let good = json!({ "edit": "remove", "id": "fade" });
    for (edit, why) in [
        (
            json!({ "edit": "remove", "id": "fad" }),
            "there is no node `fad`: did you mean `fade`?",
        ),
        (
            json!({ "edit": "move", "id": "intro", "in": "inner" }),
            "`inner` is in `intro`, which cannot be in it too",
        ),
        (
            json!({ "edit": "move", "id": "inner", "in": "fade" }),
            "nothing can be in `fade`: only in chain, all, any and flow",
        ),
        (
            json!({ "edit": "move", "id": "inner", "in": "intro",
                "at": { "after": "intro" } }),
            "there is no `intro` in `intro`",
        ),
        (
            json!({ "edit": "set", "id": "fade",
                "properties": { "delay": "1s" } }),
            "`fade`: `delay` has to be a number of seconds, and is \"1s\"",
        ),
        (
            json!({ "edit": "set", "id": "fade",
                "properties": { "to": null } }),
            "`fade`: it has neither `to` nor `by`",
        ),
        (
            json!({ "edit": "set", "id": "intro",
                "properties": { "kind": "pause" } }),
            "`inner` is in `intro`: only chain, all, any and flow can",
        ),
        (
            json!({ "edit": "set", "id": "intro",
                "properties": { "in": "inner" } }),
            "`inner` is in `intro`, which cannot be in it too",
        ),
        (
            json!({ "edit": "set", "id": "five",
                "properties": { "kind": "chain" } }),
            "`five` has to be an object, and is 5: it can only be",
        ),
        (
            json!({ "edit": "insert", "node": {
                "kind": "chain", "id": "five" } }),
            "there is a node `five` already",
        ),
        (
            json!({ "edit": "insert", "in": "intro", "node": {
                "kind": "all", "id": "new", "children": [
                    { "kind": "pause", "id": "fade" }
                ] } }),
            "there is a node `fade` already",
        ),
        (
            json!({ "edit": "insert", "node": {
                "kind": "all", "id": "new", "children": [
                    { "kind": "act", "id": "a", "subject": "title",
                      "field": "opacity" }
                ] } }),
            "`a`: it has neither `to` nor `by`",
        ),
        (
            json!({ "edit": "batch", "edits": [
                good, { "edit": "remove", "id": "inner" }, good
            ] }),
            "there is no node `fade`",
        ),
    ] {
        let said = refused(edit);
        assert!(said.starts_with(why), "{said}");
    }
    assert_eq!(scene, before);
}

/// Otherwise it would do something else than what is meant: without
/// its `in` this moves the node to the top.
#[test]
fn a_mistake_in_an_edit_is_refused() {
    let edit = json!({ "edit": "move", "id": "a", "inn": "b" });
    let refused = serde_json::from_value::<Edit>(edit).unwrap_err();
    let said = refused.to_string();
    assert!(said.starts_with("unknown field `inn`"), "{said}");
}

/// Several act at once on what plays: only what they change is
/// touched.
#[test]
fn a_change_leaves_the_rest_playing() {
    let registry = registry();
    let mut ids = Ids::new(1);
    let mut scene = Scene::default();
    let fade = |to: f64, id| {
        Branch::act("title", "opacity")
            .to(to)
            .ease(1.0, "linear")
            .id(id)
    };
    let slide = Branch::act("logo", "at")
        .to([10, 0])
        .ease(1.0, "linear")
        .id("slide");
    let all = Branch::all([fade(0.0, "fade"), slide]).id("all");
    scene.insert(None, None, all, &mut ids).unwrap();
    let mut timeline = SceneTimeline::new(&scene, &registry);
    let clip = |timeline: &SceneTimeline<World>, id: &str| {
        timeline.clip(&id.into()).unwrap()
    };
    let before = ["fade", "slide"].map(|id| clip(&timeline, id));
    let mut world = World::new();
    let mut playhead = Playhead::new();
    timeline.apply(playhead.seek(ms(500)), &mut world);

    for (id, name, value) in [
        ("fade", "motion", json!({ "secs": 2, "ease": "linear" })),
        ("slide", "delay", json!(0.25)),
    ] {
        let properties = Map::from_iter([(name.into(), value)]);
        let id = id.into();
        scene.apply(Edit::Set { id, properties }, &mut ids).unwrap();
    }
    timeline.update(&scene, &registry);
    assert_eq!(
        ["fade", "slide"].map(|id| clip(&timeline, id)),
        before
    );
    timeline.apply(&mut playhead, &mut world);
    assert_eq!(world.0["title"].opacity, 0.75);
    assert_eq!(world.0["logo"].at, [2.5, 0.0]);

    // Gone, and with it what it did.
    scene.remove(&"fade".into()).unwrap();
    timeline.update(&scene, &registry);
    timeline.apply(&mut playhead, &mut world);
    assert_eq!(world.0["title"].opacity, 1.0);
    assert_eq!(timeline.timeline().duration(), ms(1250));
}
