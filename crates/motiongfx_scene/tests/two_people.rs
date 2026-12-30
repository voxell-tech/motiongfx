//! Several people change one scene and take their changes back in
//! another order than they made them: what others have set stays.

use std::collections::BTreeSet;

use motiongfx_scene::prelude::*;
use serde_json::{Map, Value, json};

mod common;
use common::random::{Random, check_seeds};

impl Random {
    fn edit(&mut self, scene: &Scene) -> Value {
        let mut ids = scene
            .nodes
            .keys()
            .map(|id| id.to_string())
            .collect::<Vec<_>>();
        ids.push("number".into());
        let id = self.pick(&ids);
        let parent = self.pick(&ids);
        let parent = self.pick(&[Some(parent), None]);
        let nr = self.below(1000);
        match self.below(8) {
            0 => json!({ "edit": "remove", "id": id }),
            1 | 2 => json!({ "edit": "move", "id": id, "in": parent,
                "at": self.pick(&["start", "end"]) }),
            3 | 4 => {
                let name =
                    self.pick(&["to", "delay", "name", "motion"]);
                let value = match name {
                    "motion" => json!("snappy"),
                    "name" => json!(nr.to_string()),
                    _ => json!(nr),
                };
                json!({ "edit": "set", "id": id,
                    "properties": { name: value } })
            }
            5 => json!({ "edit": "stage",
                "subject": self.pick(&["title", "logo"]),
                "field": self.pick(&["a", "b"]), "value": nr }),
            _ => {
                let kind = self.pick(&["chain", "all", "pause"]);
                json!({ "edit": "insert", "in": parent, "at": "start",
                    "node": { "kind": kind } })
            }
        }
    }
}

fn start() -> Value {
    json!({
        "nodes": {
            "chain": { "kind": "chain", "order": "a" },
            "a": { "kind": "act", "in": "chain", "to": 1 },
            "b": { "kind": "pause", "in": "chain" },
            "c": { "kind": "chain", "in": "chain", "order": "c" },
            "d": { "kind": "pause", "in": "c", "note": "ask" },
            "e": { "kind": "all", "order": "b", "delay": "late" },
            "lost": { "kind": "pause", "in": "gone" },
            "number": 5,
        },
        "stage": { "title": { "a": 1 }, "number": 7 },
        "note": "mine",
    })
}

/// Every single value, by where it is.
fn values(scene: &Scene) -> Map<String, Value> {
    let mut all = Map::new();
    let scene = serde_json::to_value(scene).unwrap();
    for (part, names) in scene.as_object().unwrap() {
        let Value::Object(names) = names else {
            all.insert(part.clone(), names.clone());
            continue;
        };
        for (name, properties) in names {
            let at = format!("{part}/{name}");
            let Value::Object(properties) = properties else {
                all.insert(at, properties.clone());
                continue;
            };
            for (property, value) in properties {
                all.insert(format!("{at}/{property}"), value.clone());
            }
        }
    }
    all
}

/// Where two are not the same.
fn changed(
    a: &Map<String, Value>,
    b: &Map<String, Value>,
) -> BTreeSet<String> {
    let all = a.keys().chain(b.keys());
    all.filter(|at| a.get(*at) != b.get(*at)).cloned().collect()
}

fn check(seed: u64) {
    let mut random = Random::new(seed);
    let mut scene = serde_json::from_value::<Scene>(start()).unwrap();
    let mut ids = Ids::new(seed);
    // What takes each back, and where it has set something.
    let mut done = Vec::<(Edit, BTreeSet<String>, String)>::new();
    let mut log = Vec::new();
    for _ in 0..20 {
        let before = values(&scene);
        if random.below(3) > 0 || done.is_empty() {
            let json = random.edit(&scene);
            let edit = serde_json::from_value(json.clone()).unwrap();
            if let Ok(back) = scene.apply(edit, &mut ids) {
                let mut own = changed(&before, &values(&scene));
                // Also what it has set to what it was.
                if let Edit::Restore(back) = &back {
                    for (id, all) in &back.properties {
                        let names = all.keys();
                        own.extend(names.map(|name| {
                            format!("nodes/{id}/{name}")
                        }));
                    }
                    for (subject, fields) in &back.stage {
                        let fields = fields.as_object();
                        let names =
                            fields.into_iter().flat_map(Map::keys);
                        own.extend(names.map(|name| {
                            format!("stage/{subject}/{name}")
                        }));
                    }
                }
                log.push(format!("{}: {json}", done.len()));
                done.push((back, own, json.to_string()));
            }
            continue;
        }
        let nr = random.below(done.len());
        let (back, own, json) = done.swap_remove(nr);
        let text = serde_json::to_string(&back).unwrap();
        log.push(format!("takes back {json} with {text}"));
        scene.apply(back, &mut ids).unwrap();
        let after = values(&scene);
        let others = changed(&before, &after);
        let mut others = others.difference(&own).collect::<Vec<_>>();
        if json.contains("\"insert\"") {
            // The new node goes with what is set on it, and what is
            // in it is somewhere else then.
            others.retain(|at| {
                let (node, property) = at.rsplit_once('/').unwrap();
                !own.contains(&format!("{node}/kind"))
                    && !["in", "order"].contains(&property)
            });
        }
        assert!(others.is_empty(), "{others:?}\n{}", log.join("\n"));
    }
}

#[test]
fn only_what_an_edit_has_set_is_set_back() {
    check_seeds(1000, check);
}
