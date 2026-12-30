//! A node with what is in it: how one writes an animation down.

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::names::{NodeId, SubjectName};
use crate::node::{Kind, MotionSpec, Node, RepeatSpec};

/// A node with everything in it, to be put into a
/// [`Scene`](crate::scene::Scene).
///
/// As data it is the node with two more properties: an `id`, which is
/// made up if there is none, and its `children`.
#[derive(
    Clone, Debug, Default, PartialEq, Serialize, Deserialize,
)]
#[serde(from = "Map<String, Value>", into = "Map<String, Value>")]
pub struct Branch {
    pub id: Option<NodeId>,
    pub node: Node,
    pub children: Vec<Branch>,
}

impl From<Map<String, Value>> for Branch {
    fn from(mut map: Map<String, Value>) -> Self {
        let mut branch = Self::default();
        if let Some(value) = map.remove("id") {
            match serde_json::from_value(value.clone()) {
                Ok(id) => branch.id = id,
                Err(_) => {
                    map.insert("id".into(), value);
                }
            }
        }
        if let Some(value) = map.remove("children") {
            match serde_json::from_value(value.clone()) {
                Ok(children) => branch.children = children,
                Err(_) => {
                    map.insert("children".into(), value);
                }
            }
        }
        branch.node = map.into();
        branch
    }
}

impl From<Branch> for Map<String, Value> {
    fn from(branch: Branch) -> Self {
        let mut map = Self::from(branch.node);
        if let Some(id) = branch.id {
            map.insert("id".into(), String::from(id).into());
        }
        if !branch.children.is_empty() {
            let children = branch.children.into_iter();
            let children =
                children.map(|branch| Value::Object(branch.into()));
            map.insert("children".into(), children.collect());
        }
        map
    }
}

impl Branch {
    fn group(
        kind: Kind,
        children: impl IntoIterator<Item = Self>,
    ) -> Self {
        Self {
            id: None,
            node: Node::new(kind),
            children: children.into_iter().collect(),
        }
    }

    /// See [`Kind::Chain`].
    pub fn chain(children: impl IntoIterator<Item = Self>) -> Self {
        Self::group(Kind::Chain, children)
    }

    /// See [`Kind::All`].
    pub fn all(children: impl IntoIterator<Item = Self>) -> Self {
        Self::group(Kind::All, children)
    }

    /// See [`Kind::Any`].
    pub fn any(children: impl IntoIterator<Item = Self>) -> Self {
        Self::group(Kind::Any, children)
    }

    /// See [`Kind::Flow`].
    pub fn flow(
        every: f64,
        children: impl IntoIterator<Item = Self>,
    ) -> Self {
        let mut flow = Self::group(Kind::Flow, children);
        flow.node.every = every;
        flow
    }

    /// See [`Kind::Act`]. It needs a [`Self::to`] or a [`Self::by`].
    pub fn act(
        subject: impl Into<SubjectName>,
        field: impl Into<String>,
    ) -> Self {
        let mut act = Self::group(Kind::Act, []);
        act.node.subject = Some(subject.into());
        act.node.field = Some(field.into());
        act
    }

    /// See [`Kind::Pause`].
    pub fn pause(secs: f64) -> Self {
        let mut pause = Self::group(Kind::Pause, []);
        pause.node.secs = secs;
        pause
    }

    /// See [`Kind::Mark`].
    pub fn mark(name: impl Into<String>) -> Self {
        Self::group(Kind::Mark, []).name(name)
    }

    /// See [`Kind::Scene`].
    pub fn scene(name: impl Into<String>) -> Self {
        let mut scene = Self::group(Kind::Scene, []);
        scene.node.scene = Some(name.into());
        scene
    }

    /// What a [`Kind::Scene`] moves is in this.
    pub fn within(mut self, subject: impl Into<SubjectName>) -> Self {
        self.node.subject = Some(subject.into());
        self
    }

    /// What the app is told when a mark is reached.
    pub fn event(mut self, event: impl Into<String>) -> Self {
        self.node.event = Some(event.into());
        self
    }

    /// What it is told beside that.
    pub fn data(mut self, data: impl Serialize) -> Self {
        self.node.data = serde_json::to_value(data).ok();
        self
    }

    /// A mark where playing rests until someone goes on.
    pub fn stop() -> Self {
        let mut stop = Self::group(Kind::Mark, []);
        stop.node.stop = true;
        stop
    }

    pub fn to(mut self, value: impl Serialize) -> Self {
        self.node.to = serde_json::to_value(value).ok();
        self
    }

    pub fn by(mut self, value: impl Serialize) -> Self {
        self.node.by = serde_json::to_value(value).ok();
        self
    }

    pub fn motion(mut self, motion: impl Into<MotionSpec>) -> Self {
        self.node.motion = Some(motion.into());
        self
    }

    /// Along a curve such as `"cubic.ease_out"`, in `secs`.
    pub fn ease(self, secs: f64, ease: impl Into<String>) -> Self {
        self.motion(MotionSpec::Ease {
            secs,
            ease: Some(ease.into()),
        })
    }

    pub fn repeat(mut self, repeat: RepeatSpec) -> Self {
        self.node.repeat = Some(repeat);
        self
    }

    pub fn alternate(mut self) -> Self {
        self.node.alternate = true;
        self
    }

    pub fn delay(mut self, secs: f64) -> Self {
        self.node.delay = secs;
        self
    }

    pub fn id(mut self, id: impl Into<NodeId>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.node.name = Some(name.into());
        self
    }
}
