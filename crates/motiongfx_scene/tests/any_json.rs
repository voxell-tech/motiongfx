//! Any JSON as a scene and as an edit: no panic, nothing lost, and
//! every edit is refused or can be taken back.

use std::collections::BTreeMap;
use std::time::Duration;

use motiongfx::prelude::*;
use motiongfx_scene::prelude::*;
use serde_json::{Map, Value, json};

mod common;
use common::random::{Random, check_seeds};

impl Random {
    fn id(&mut self) -> String {
        self.pick(&["a", "b", "c", "d", "e", "a/b", "", "nodes", "ä"])
            .into()
    }

    fn number(&mut self) -> Value {
        self.pick(&[
            json!(0),
            json!(1),
            json!(-1),
            json!(0.5),
            json!(-0.0),
            json!(1e308),
            json!(-1e308),
            json!(1e19),
            json!(5e-324),
            json!(1e39),
            json!(u64::MAX),
            json!(i64::MIN),
            json!(4294967295u32),
            json!(4294967296u64),
        ])
    }

    /// None that is infinite as an `f32`, or gets there.
    fn size(&mut self) -> Value {
        self.pick(&[json!(0), json!(-1), json!(0.5), json!(1e19)])
    }

    fn any(&mut self, depth: usize) -> Value {
        match self.below(if depth > 3 { 5 } else { 8 }) {
            0 => Value::Null,
            1 => json!(self.below(2) == 0),
            2 | 3 => self.number(),
            4 => json!(self.id()),
            5 => (0..self.below(4))
                .map(|_| self.any(depth + 1))
                .collect(),
            _ => {
                let mut map = Map::new();
                for _ in 0..self.below(4) {
                    let name = match self.below(3) {
                        0 => self.id(),
                        1 => self
                            .pick(&["stage", "nodes", "in", "kind"])
                            .into(),
                        _ => self.pick(&PROPERTIES).into(),
                    };
                    map.insert(name, self.any(depth + 1));
                }
                map.into()
            }
        }
    }

    fn property(&mut self, name: &str) -> Value {
        if self.below(12) == 0 {
            return self.any(1);
        }
        match name {
            "kind" => json!(self.pick(&[
                "chain", "all", "any", "flow", "act", "act", "act",
                "pause", "mark", "scene",
            ])),
            "in" | "scene" => json!(self.id()),
            "order" => {
                json!(self.pick(&["a", "b", "aa", "0", "", "~"]))
            }
            "delay" | "every" | "secs" => self.number(),
            "subject" => json!(self.pick(&["one", "two", ""])),
            "field" => json!(self.pick(&["size", "none"])),
            "to" | "by" => self.size(),
            "motion" => match self.below(4) {
                0 => json!("snappy"),
                1 => json!("nothing"),
                2 => json!({ "secs": self.number(),
                    "ease": self.pick(&["linear", "elastic.ease_in"]) }),
                _ => json!({ "response": self.number(),
                    "damping": self.number() }),
            },
            "repeat" => match self.below(3) {
                0 => json!("forever"),
                _ => self.number(),
            },
            "alternate" | "stop" => json!(true),
            _ => self.any(1),
        }
    }

    fn node(&mut self) -> Value {
        if self.below(15) == 0 {
            return self.any(1);
        }
        let mut map = Map::new();
        for name in PROPERTIES {
            if self.below(match name {
                "kind" => 1,
                "in" | "order" | "to" | "subject" | "field" => 2,
                _ => 5,
            }) == 0
            {
                map.insert(name.into(), self.property(name));
            }
        }
        map.into()
    }

    fn scene(&mut self) -> Value {
        if self.below(30) == 0 {
            let mut map = Map::new();
            map.insert("nodes".into(), self.any(0));
            map.insert("stage".into(), self.any(0));
            return map.into();
        }
        let nodes = (0..self.below(9))
            .map(|_| (self.id(), self.node()))
            .collect::<Map<_, _>>();
        let stage = (0..self.below(4))
            .map(|_| {
                let fields = match self.below(5) {
                    0 => self.any(1),
                    _ => json!({ "size": self.size() }),
                };
                (self.pick(&["one", "two", ""]).into(), fields)
            })
            .collect::<Map<_, _>>();
        let mut all = json!({ "nodes": nodes, "stage": stage });
        if self.below(5) == 0 {
            all[self.id()] = self.any(1);
        }
        all
    }

    fn branch(&mut self, depth: usize) -> Value {
        let mut node = self.node();
        if let Value::Object(node) = &mut node {
            if self.below(2) == 0 {
                node.insert("id".into(), json!(self.id()));
            }
            if self.below(4) > 0 {
                node.remove("in");
            }
            if depth < 3 && self.below(3) == 0 {
                let children = (0..self.below(3))
                    .map(|_| self.branch(depth + 1))
                    .collect();
                node.insert("children".into(), children);
            }
        }
        node
    }

    fn at(&mut self) -> Value {
        match self.below(6) {
            0 => json!("start"),
            1 => json!("end"),
            2 => json!({ "after": self.id() }),
            3 => json!({ "before": self.id() }),
            4 => self.any(2),
            _ => Value::Null,
        }
    }

    fn edit(&mut self, depth: usize) -> Value {
        match self.below(9) {
            0 | 1 => {
                let parent = self.pick(&[json!("a"), Value::Null]);
                json!({ "edit": "insert", "in": parent, "at": self.at(),
                    "node": self.branch(0) })
            }
            2 => json!({ "edit": "remove", "id": self.id() }),
            3 => {
                let parent = self.pick(&[json!("b"), Value::Null]);
                json!({ "edit": "move", "id": self.id(), "in": parent,
                    "at": self.at() })
            }
            4 => json!({ "edit": "set", "id": self.id(),
                "properties": self.node() }),
            5 => json!({ "edit": "stage",
                "subject": self.pick(&["one", "two"]),
                "field": self.id(), "value": self.any(2) }),
            6 if depth < 3 => {
                let edits = (0..self.below(4))
                    .map(|_| self.edit(depth + 1))
                    .collect::<Value>();
                json!({ "edit": "batch", "edits": edits })
            }
            7 | 8 => {
                let nodes = (0..self.below(3))
                    .map(|_| (self.id(), self.node()))
                    .collect::<Map<_, _>>();
                let properties = (0..self.below(3))
                    .map(|_| (self.id(), self.node()))
                    .collect::<Map<_, _>>();
                let stage = (0..self.below(3))
                    .map(|_| (self.id(), self.any(2)))
                    .collect::<Map<_, _>>();
                let mut all = json!({ "edit": "restore" });
                if self.below(2) == 0 {
                    all["removed"] = json!([self.id(), self.id()]);
                }
                all["nodes"] = nodes.into();
                all["properties"] = properties.into();
                all["stage"] = stage.into();
                all
            }
            _ => self.any(0),
        }
    }
}

const PROPERTIES: [&str; 18] = [
    "kind",
    "in",
    "order",
    "delay",
    "name",
    "subject",
    "field",
    "to",
    "by",
    "motion",
    "repeat",
    "alternate",
    "every",
    "secs",
    "event",
    "data",
    "stop",
    "scene",
];

#[derive(Clone, Debug, Default, PartialEq)]
struct Card {
    size: f32,
}

#[derive(Default)]
struct World(BTreeMap<String, Card>);

impl SubjectSource<SubjectName, Card> for World {
    fn get_source(&self, id: SubjectName) -> Option<&Card> {
        self.0.get(&*id)
    }

    fn apply_source<R>(
        &mut self,
        id: SubjectName,
        f: impl FnOnce(&mut Card) -> R,
    ) -> Option<R> {
        self.0.get_mut(&*id).map(f)
    }
}

struct Scenes(BTreeMap<String, Scene>);

impl Library for Scenes {
    fn scene(&self, name: &str) -> Option<&Scene> {
        self.0.get(name)
    }
}

/// What is the same as nothing is nothing.
fn plain(value: &Value) -> Value {
    fn without_nothing(
        map: &Map<String, Value>,
    ) -> Map<String, Value> {
        let all = map.iter().filter(|(_, value)| !value.is_null());
        all.map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    }
    let mut all = without_nothing(value.as_object().unwrap());
    for part in ["nodes", "stage"] {
        let Some(Value::Object(map)) = all.get(part) else {
            all.entry(part).or_insert_with(|| json!({}));
            continue;
        };
        let mut map = without_nothing(map);
        for value in map.values_mut() {
            let Value::Object(object) = value else {
                continue;
            };
            let mut object = without_nothing(object);
            if part == "nodes" {
                object.retain(|name, value| match &**name {
                    "delay" | "secs" | "every" => {
                        value.as_f64() != Some(0.0)
                    }
                    "alternate" | "stop" => *value != json!(false),
                    "order" => *value != json!(""),
                    _ => true,
                });
                // `{ "act": null }` is read as `"act"`.
                if let Some(Value::Object(kind)) = object.get("kind")
                    && let Some((name, Value::Null)) =
                        kind.iter().next()
                {
                    let name = json!(name);
                    object.insert("kind".into(), name);
                }
                for name in ["delay", "secs", "every"] {
                    let value = object.get_mut(name);
                    if let Some(value) = value
                        && let Some(number) = value.as_f64()
                    {
                        *value = json!(number);
                    }
                }
                if let Some(Value::Object(motion)) =
                    object.get_mut("motion")
                {
                    motion.retain(|_, value| !value.is_null());
                    for value in motion.values_mut() {
                        if let Some(number) = value.as_f64() {
                            *value = json!(number);
                        }
                    }
                }
            }
            *value = object.into();
        }
        if part == "stage" {
            map.retain(|_, value| *value != json!({}));
        }
        all.insert(part.into(), map.into());
    }
    all.into()
}

fn play(scene: &Scene) {
    let mut registry = SceneRegistry::<World>::new();
    registry
        .add_field("size", Field::new(path!(Card.size)).additive());
    let mut world = World::default();
    for name in ["one", "two", ""] {
        world.0.insert(name.into(), Card::default());
    }
    let mut timeline = SceneTimeline::new(scene, &registry);
    let mut playhead = Playhead::new();
    let end = timeline.timeline().duration();
    for time in
        [Duration::ZERO, ms(300), end / 2, end, Duration::MAX, ms(10)]
    {
        timeline.apply(playhead.seek(time), &mut world);
        for card in world.0.values() {
            let size = card.size;
            assert!(
                size.is_finite(),
                "{size} at {time:?}\n{}",
                serde_json::to_string(scene).unwrap()
            );
        }
    }
    timeline.layout().outline(scene);
    let marks = timeline.marks_between(Duration::ZERO, Duration::MAX);
    marks.count();
    for id in scene.nodes.keys() {
        scene.branch(id).unwrap();
    }
}

fn check(seed: u64) {
    let mut random = Random::new(seed);
    let mut scenes = Scenes(BTreeMap::new());
    for _ in 0..3 {
        let json = random.scene();
        let scene = serde_json::from_value::<Scene>(json.clone());
        let scene = scene.unwrap();
        let written = serde_json::to_value(&scene).unwrap();
        assert_eq!(plain(&written), plain(&json), "lost");
        let again = serde_json::from_value::<Scene>(written.clone());
        assert_eq!(again.unwrap(), scene, "another\n{json}");
        play(&scene);
        scenes.0.insert(random.id(), scene);
    }
    let mut scene =
        serde_json::from_value::<Scene>(random.scene()).unwrap();
    play(&scene.expanded(&scenes));
    let mut ids = Ids::new(seed);
    for _ in 0..12 {
        let json = random.edit(0);
        let Ok(edit) = serde_json::from_value::<Edit>(json.clone())
        else {
            continue;
        };
        // A part that is something else as a whole gets lost when
        // a value in it is restored.
        let is_whole = |part: &str| {
            let rest = scene.rest.get(part);
            rest.is_some_and(|rest| !rest.is_object())
        };
        if ["nodes", "stage"].into_iter().any(is_whole)
            && json.to_string().contains("restore")
        {
            continue;
        }
        let before = scene.clone();
        let is_restore = matches!(edit, Edit::Restore(_));
        match scene.apply(edit, &mut ids) {
            Ok(back) => {
                let after = scene.clone();
                // As it is sent.
                let text = serde_json::to_string(&back).unwrap();
                let back =
                    serde_json::from_str::<Edit>(&text).unwrap();
                let again = scene.apply(back, &mut ids).unwrap();
                assert_eq!(scene, before, "back\n{json}\n{text}");
                scene.apply(again, &mut ids).unwrap();
                assert_eq!(scene, after, "again\n{json}\n{text}");
                play(&scene);
            }
            Err(error) => {
                assert!(!is_restore, "{error}\n{json}");
                assert_eq!(scene, before, "refused\n{json}");
            }
        }
    }
}

#[test]
fn any_json_is_a_scene_and_any_edit_goes_back() {
    check_seeds(1000, check);
}
