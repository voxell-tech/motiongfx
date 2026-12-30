//! A timeline that has followed every change of a scene, with a
//! viewer who was there all the time, against a new one.

use std::collections::BTreeMap;
use std::time::Duration;

use motiongfx::prelude::*;
use motiongfx_scene::prelude::*;
use serde_json::{Value, json};

mod common;
use common::random::{Random, check_seeds};

impl Random {
    fn act(&mut self) -> Value {
        let field = self.pick(&["place", "place", "x", "y", "size"]);
        let nr = self.below(30) as f32 - 10.0;
        let value = match field {
            "place" => json!([nr, nr * 2.0]),
            _ => json!(nr),
        };
        let mut act = json!({ "kind": "act", "field": field,
            "subject": self.pick(&["one", "two"]),
            "delay": self.below(7) as f32 * 0.25 - 0.5,
            "order": self.pick(&["a", "b", "c", "d"]) });
        act[self.pick(&["to", "by"])] = value;
        match self.below(6) {
            0 => act["motion"] = json!("bouncy"),
            1 => act["motion"] = json!({ "secs": 0 }),
            2 => {
                act["motion"] =
                    json!({ "secs": 1.5, "ease": "linear" })
            }
            3 => act["motion"] = json!({ "secs": 1 }),
            4 => act["repeat"] = json!("forever"),
            _ => {}
        }
        act
    }

    fn edit(&mut self, scene: &Scene) -> Value {
        let ids = scene.nodes.keys().map(|id| id.to_string());
        let mut ids = ids.collect::<Vec<_>>();
        ids.push("none".into());
        let id = self.pick(&ids);
        let parent = self.pick(&ids);
        let parent = self.pick(&[json!(parent), Value::Null]);
        let act = self.act();
        match self.below(9) {
            0 => json!({ "edit": "remove", "id": id }),
            1 => json!({ "edit": "move", "id": id, "in": parent,
                "at": self.pick(&["start", "end"]) }),
            2 => json!({ "edit": "stage",
                "subject": self.pick(&["one", "two"]), "field": "x",
                "value": self.pick(&[json!(3), json!(7), Value::Null]) }),
            3 | 4 => {
                let names = ["motion", "delay", "order", "repeat"];
                let name = self.pick(&names);
                json!({ "edit": "set", "id": id, "properties": {
                    name: act[name] } })
            }
            5 => json!({ "edit": "insert", "in": parent, "node": {
                "kind": self.pick(&["chain", "all", "any", "flow"]),
                "children": [self.act(), act] } }),
            _ => {
                json!({ "edit": "insert", "in": parent, "node": act })
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Card {
    place: Place,
    size: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Place {
    x: f32,
    y: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct World(BTreeMap<String, Card>);

impl World {
    fn new() -> Self {
        let card = Card {
            place: Place { x: 1.0, y: 2.0 },
            size: 3.0,
        };
        let names = ["one", "two"].map(String::from);
        Self(names.map(|name| (name, card.clone())).into())
    }
}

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

fn registry() -> SceneRegistry<World> {
    let mut registry = SceneRegistry::new();
    let place =
        Field::with(path!(Card.place), |a: &Place, b, t| Place {
            x: f32::interp(&a.x, &b.x, t),
            y: f32::interp(&a.y, &b.y, t),
        });
    let place = place.with_by(|a, b| Place {
        x: a.x + b.x,
        y: a.y + b.y,
    });
    registry
        .add_field("x", Field::new(path!(Card.place.x)).additive())
        .add_field("y", Field::new(path!(Card.place.y)).additive())
        .add_field("size", Field::new(path!(Card.size)).additive())
        .add_field_as(
            "place",
            place,
            |[x, y]: [f32; 2]| Place { x, y },
            |place| [place.x, place.y],
        );
    registry
}

fn check(seed: u64) {
    let mut random = Random::new(seed);
    let registry = registry();
    let mut scene = Scene::default();
    let mut ids = Ids::new(seed);
    let mut followed = SceneTimeline::new(&scene, &registry);
    let mut playhead = Playhead::new();
    let mut world = World::new();
    let mut log = Vec::new();
    let mut back = Vec::new();
    for _ in 0..40 {
        for _ in 0..random.below(3) {
            let is_back = random.below(5) == 0 && !back.is_empty();
            let edit = if is_back {
                back.swap_remove(random.below(back.len()))
            } else {
                serde_json::from_value(random.edit(&scene)).unwrap()
            };
            let text = serde_json::to_string(&edit).unwrap();
            if let Ok(edit) = scene.apply(edit, &mut ids) {
                log.push(text);
                back.push(edit);
            }
        }
        if random.below(3) > 0 {
            followed.update(&scene, &registry);
        } else {
            continue;
        }
        let at = Duration::from_millis(random.below(80) as u64 * 125);
        followed.apply(playhead.seek(at), &mut world);
        log.push(format!("at {at:?}"));
        let mut new = SceneTimeline::new(&scene, &registry);
        let mut other = World::new();
        new.apply(Playhead::new().seek(at), &mut other);
        let log = log.join("\n");
        for (name, card) in &world.0 {
            let other = &other.0[name];
            let of = |c: &Card| [c.place.x, c.place.y, c.size];
            let pairs = of(card).into_iter().zip(of(other));
            for (a, b) in pairs {
                let is_same = (a - b).abs() <= 1e-3 * (1.0 + a.abs());
                assert!(
                    is_same,
                    "{name}: {card:?}, {other:?}\n{log}"
                );
            }
        }
        assert_eq!(followed.layout(), new.layout(), "{log}");
        let durations =
            [&followed, &new].map(|all| all.timeline().duration());
        assert_eq!(durations[0], durations[1], "{log}");
    }
}

#[test]
fn it_is_what_a_new_one_is() {
    check_seeds(500, check);
}
