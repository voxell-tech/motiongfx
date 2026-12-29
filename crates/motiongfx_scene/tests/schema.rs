//! The JSON Schema says what can be written.
#![cfg(feature = "schemars")]

use motiongfx_scene::prelude::*;
use serde_json::{Map, Value, json};

/// Every property a node has, each with a value it can be.
fn node() -> Value {
    json!({
        "kind": "act", "in": "a", "order": "b", "delay": 1.0,
        "name": "c", "subject": "d", "field": "e", "to": 1, "by": 2,
        "motion": "smooth", "repeat": "forever", "alternate": true,
        "every": 1.0, "secs": 1.0, "event": "f", "data": {},
        "stop": true, "scene": "g"
    })
}

#[test]
fn it_has_every_property_with_a_description() {
    let schema = schemars::schema_for!(Scene).to_value();
    let node_schema = &schema["$defs"]["Node"];
    let said = node_schema["properties"].as_object().unwrap();
    // All of them are known to a node, so none is left over.
    let node: Node = serde_json::from_value(node()).unwrap();
    assert_eq!(node.rest, Map::new());
    let mut known = Map::from(node).into_iter().map(|(name, _)| name);
    let known = known.by_ref().collect::<Vec<_>>();
    assert_eq!(said.len(), known.len());
    for name in known {
        let description = &said[&name]["description"];
        assert!(description.is_string(), "{name}");
    }
    assert_eq!(node_schema["additionalProperties"], false);
}
