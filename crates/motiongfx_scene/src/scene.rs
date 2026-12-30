//! The document: what is on stage, and what happens.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::borrow::Borrow;

use hashbrown::HashMap;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::branch::Branch;
use crate::layout::Problem;
use crate::names::{NodeId, SubjectName};
use crate::node::{Node, closest};

/// An animation as data: every part of it has a place of its own, so
/// that people and agents can work on it at the same time.
///
/// Both halves are maps from names to values, with no list anywhere.
/// Two copies that were changed apart are merged by taking, for every
/// single value, the one that was set last.
///
/// Reading any JSON object as a scene works: what is wrong in it is
/// in [`Self::rest`]. A `null` is the same as nothing.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schemars",
    schemars(default, deny_unknown_fields)
)]
pub struct Scene {
    /// What fields are before anything moves them. Those that are not
    /// here are what the world has.
    pub stage: BTreeMap<SubjectName, BTreeMap<String, Value>>,
    pub nodes: BTreeMap<NodeId, Node>,
    /// What is in the file and is none of the above, in the place it
    /// has there: a node that is no object is in the `nodes` of this.
    /// It is written back where the scene has nothing else.
    #[cfg_attr(feature = "schemars", schemars(skip))]
    pub rest: Map<String, Value>,
}

impl From<Map<String, Value>> for Scene {
    fn from(mut map: Map<String, Value>) -> Self {
        let mut rest = Map::new();
        let stage = objects("stage", &mut map, &mut rest)
            .map(|(subject, fields)| {
                let fields =
                    fields.into_iter().filter(|(_, v)| !v.is_null());
                (subject.into(), fields.collect::<BTreeMap<_, _>>())
            })
            .filter(|(_, fields)| !fields.is_empty())
            .collect();
        let nodes = objects("nodes", &mut map, &mut rest)
            .map(|(id, node)| (id.into(), node.into()))
            .collect();
        rest.extend(map.into_iter().filter(|(_, v)| !v.is_null()));
        Self { stage, nodes, rest }
    }
}

/// The objects in the object `name` of `map`. What is none goes to
/// `rest`.
fn objects(
    name: &str,
    map: &mut Map<String, Value>,
    rest: &mut Map<String, Value>,
) -> impl Iterator<Item = (String, Map<String, Value>)> {
    let mut objects = Vec::new();
    match map.remove(name) {
        None | Some(Value::Null) => {}
        Some(Value::Object(all)) => {
            objects.reserve(all.len());
            let mut others = Map::new();
            for (name, value) in all {
                match value {
                    Value::Null => {}
                    Value::Object(object) => {
                        objects.push((name, object));
                    }
                    other => {
                        others.insert(name, other);
                    }
                }
            }
            if !others.is_empty() {
                rest.insert(name.into(), others.into());
            }
        }
        Some(other) => {
            rest.insert(name.into(), other);
        }
    }
    objects.into_iter()
}

impl<'de> Deserialize<'de> for Scene {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        Map::deserialize(deserializer).map(Self::from)
    }
}

impl Serialize for Scene {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let rest = |name: &str| self.rest.get(name);
        let others = self
            .rest
            .iter()
            .filter(|(name, _)| !PARTS.contains(&&***name));
        let mut map = serializer.serialize_map(None)?;
        for (name, value) in others {
            map.serialize_entry(name, value)?;
        }
        let stage = WithRest(&self.stage, rest("stage"));
        map.serialize_entry("stage", &stage)?;
        let nodes = WithRest(&self.nodes, rest("nodes"));
        map.serialize_entry("nodes", &nodes)?;
        map.end()
    }
}

/// What a scene has.
const PARTS: [&str; 2] = ["nodes", "stage"];

/// A part of a scene with what is wrong in it.
struct WithRest<'a, K, V>(&'a BTreeMap<K, V>, Option<&'a Value>);

impl<K, V> Serialize for WithRest<'_, K, V>
where
    K: Serialize + Ord + Borrow<str>,
    V: Serialize,
{
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let Self(all, rest) = self;
        let others = match rest {
            Some(Value::Object(others)) => Some(others),
            Some(rest) if all.is_empty() => {
                return rest.serialize(serializer);
            }
            _ => None,
        };
        let others = others.into_iter().flatten();
        let mut map = serializer.serialize_map(None)?;
        for (name, value) in *all {
            map.serialize_entry(name, value)?;
        }
        for (name, value) in others {
            if !all.contains_key(&**name) {
                map.serialize_entry(name, value)?;
            }
        }
        map.end()
    }
}

impl Scene {
    /// What is wrong in the file, besides what is wrong in a node.
    pub(crate) fn problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let mut report = |node: Option<NodeId>, what| {
            problems.push(Problem { node, what });
        };
        for (name, value) in &self.rest {
            let is_nodes = name == "nodes";
            match value {
                Value::Object(others) if is_nodes => {
                    for (id, value) in others {
                        let what = alloc::format!(
                            "it has to be an object, and is {value}"
                        );
                        report(Some(id.as_str().into()), what);
                    }
                }
                Value::Object(others) if name == "stage" => {
                    for (subject, value) in others {
                        let what = alloc::format!(
                            "stage: {subject} has to be an object \
                             of fields, and is {value}"
                        );
                        report(None, what);
                    }
                }
                // Of a scene in it, it has a path.
                _ if name
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| PARTS.contains(&name)) =>
                {
                    let is_replaced = match &**name {
                        "nodes" => !self.nodes.is_empty(),
                        "stage" => !self.stage.is_empty(),
                        _ => false,
                    };
                    if !is_replaced {
                        let what = alloc::format!(
                            "`{name}` has to be an object, and is \
                             {value}"
                        );
                        report(None, what);
                    }
                }
                _ => {
                    let hint = closest(name, PARTS.into_iter());
                    let what = alloc::format!(
                        "a scene has no `{name}`{hint}"
                    );
                    report(None, what);
                }
            }
        }
        problems
    }

    /// What is in a node, in order; what is in none, for `None`.
    pub fn children(&self, parent: Option<&NodeId>) -> Vec<&NodeId> {
        let mut children = self
            .nodes
            .iter()
            .filter(|(_, node)| node.parent.as_ref() == parent)
            .map(|(id, node)| (&node.order, id))
            .collect::<Vec<_>>();
        children.sort_unstable();
        children.into_iter().map(|(_, id)| id).collect()
    }

    /// [`Self::children`] of every node.
    pub(crate) fn tree(&self) -> Tree<'_> {
        let mut children = HashMap::<_, Vec<_>>::default();
        for (id, node) in &self.nodes {
            let siblings =
                children.entry(node.parent.as_ref()).or_default();
            siblings.push((id, node));
        }
        for siblings in children.values_mut() {
            siblings.sort_unstable_by_key(|(id, node)| {
                (&*node.order, *id)
            });
        }
        Tree { children }
    }

    /// Whether `id` is `other` or somewhere in it.
    pub fn is_within(&self, id: &NodeId, other: &NodeId) -> bool {
        // As many steps as there are nodes: they can be in a loop.
        let parent = |id: &&NodeId| {
            self.nodes.get(*id).and_then(|node| node.parent.as_ref())
        };
        core::iter::successors(Some(id), parent)
            .take(self.nodes.len() + 1)
            .any(|id| id == other)
    }

    /// `ids` and what is in them.
    pub(crate) fn with_children(
        &self,
        ids: BTreeSet<NodeId>,
    ) -> BTreeSet<NodeId> {
        if ids.is_empty() {
            return ids;
        }
        let tree = self.tree();
        let mut open = ids.iter().collect::<Vec<_>>();
        let mut all = ids.clone();
        while let Some(id) = open.pop() {
            for (id, _) in tree.children(Some(id)) {
                if all.insert((*id).clone()) {
                    open.push(id);
                }
            }
        }
        all
    }

    /// A node with everything in it, to be put in anywhere: none of
    /// them has a [`Node::parent`].
    pub fn branch(&self, id: &NodeId) -> Option<Branch> {
        let node = self.nodes.get(id)?;
        Some(self.tree().branch((id, node), id, 0))
    }
}

/// How deep nodes can be in each other. Nobody has ever needed as
/// much, and a file can ask for any.
pub(crate) const DEEPEST: usize = 128;

/// A node with its id.
pub(crate) type Named<'a> = (&'a NodeId, &'a Node);

pub(crate) struct Tree<'a> {
    children: HashMap<Option<&'a NodeId>, Vec<Named<'a>>>,
}

impl<'a> Tree<'a> {
    pub fn children(
        &self,
        parent: Option<&'a NodeId>,
    ) -> &[Named<'a>] {
        let children = self.children.get(&parent);
        children.map(|children| &children[..]).unwrap_or_default()
    }

    fn branch(
        &self,
        (id, node): Named<'a>,
        root: &NodeId,
        depth: usize,
    ) -> Branch {
        // In a loop, the root is in itself.
        let children = self.children(Some(id)).iter();
        let children = children.filter(|(id, _)| *id != root);
        Branch {
            id: Some(id.clone()),
            node: Node {
                parent: None,
                ..node.clone()
            },
            children: children
                .filter(|_| depth < DEEPEST)
                .map(|child| self.branch(*child, root, depth + 1))
                .collect(),
        }
    }
}
