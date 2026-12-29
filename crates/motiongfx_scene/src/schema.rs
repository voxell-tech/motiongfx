//! What a scene can be, as a JSON Schema: for editors, and for agents
//! that write one.
//!
//! It is stricter than reading a scene is. What it refuses should not
//! be written, but a scene that has it all the same still plays.

use alloc::borrow::Cow;
use alloc::string::String;

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde_json::Value;

use crate::names::{NodeId, SubjectName};
use crate::node::{Kind, MotionSpec, Node, RepeatSpec};

/// One part of an animation. Which properties have an effect depends
/// on its kind.
#[derive(JsonSchema)]
#[schemars(rename = "Node", deny_unknown_fields)]
#[expect(dead_code, reason = "only its schema is used")]
struct Properties {
    /// What it is.
    kind: Option<Kind>,
    /// The id of the group it is in: a chain, an all, an any or a
    /// flow. Without one it starts with the scene.
    r#in: Option<NodeId>,
    /// Where it is among the nodes of its group: they are sorted by
    /// this text.
    order: Option<String>,
    /// Starts this much later than it would. A negative one starts
    /// earlier, so it overlaps what comes before.
    #[schemars(extend("x-unit" = "s"))]
    delay: Option<f64>,
    /// What people call it.
    name: Option<String>,

    /// What an act moves, by its name in the app. In a node of kind
    /// scene: what has the subjects of that scene in it.
    subject: Option<SubjectName>,
    /// What of the subject moves, by its name in the app.
    field: Option<String>,
    /// What the field becomes.
    to: Option<Value>,
    /// How much the field changes, instead of `to`.
    by: Option<Value>,
    /// How an act gets there: the name of a spring (smooth, snappy or
    /// bouncy), a spring of its own, or a curve in a given time.
    /// Without one it is smooth.
    motion: Option<MotionSpec>,
    /// How many times an act plays, or `forever`: until another act
    /// takes over.
    repeat: Option<RepeatSpec>,
    /// Whether every second time goes backward.
    alternate: Option<bool>,

    /// How long after one another the nodes of a flow start.
    #[schemars(range(min = 0.0), extend("x-unit" = "s"))]
    every: Option<f64>,
    /// How long a pause is.
    #[schemars(range(min = 0.0), extend("x-unit" = "s"))]
    secs: Option<f64>,

    /// What the app is told when a mark is reached.
    event: Option<String>,
    /// What it is told beside that.
    data: Option<Value>,
    /// Whether playing rests at a mark until someone goes on.
    stop: Option<bool>,

    /// The scene that a node of kind scene plays, by its name.
    scene: Option<String>,
}

impl JsonSchema for Node {
    fn schema_name() -> Cow<'static, str> {
        Properties::schema_name()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        Properties::json_schema(generator)
    }
}
