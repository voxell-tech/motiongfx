//! The document: what is on stage, and what happens.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use hashbrown::HashMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::branch::Branch;
use crate::names::{NodeId, SubjectName};
use crate::node::Node;

/// An animation as data: every part of it has a place of its own, so
/// that people and agents can work on it at the same time.
///
/// Both halves are maps from names to values, with no list anywhere.
/// Two copies that were changed apart are merged by taking, for every
/// single value, the one that was set last.
#[derive(
    Clone, Debug, Default, PartialEq, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct Scene {
    /// What fields are before anything moves them. Those that are not
    /// here are what the world has.
    pub stage: BTreeMap<SubjectName, BTreeMap<String, Value>>,
    pub nodes: BTreeMap<NodeId, Node>,
}

impl Scene {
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
            siblings.push((&*node.order, id));
        }
        for siblings in children.values_mut() {
            siblings.sort_unstable();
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

    /// A node with everything in it.
    pub fn branch(&self, id: &NodeId) -> Option<Branch> {
        self.nodes
            .get(id)
            .map(|node| self.tree().branch(self, id, node, 0))
    }
}

/// How deep nodes can be in each other. Nobody has ever needed as
/// much, and a file can ask for any.
pub(crate) const DEEPEST: usize = 128;

pub(crate) struct Tree<'a> {
    children: HashMap<Option<&'a NodeId>, Vec<(&'a str, &'a NodeId)>>,
}

impl<'a> Tree<'a> {
    pub fn children(
        &self,
        parent: Option<&'a NodeId>,
    ) -> impl ExactSizeIterator<Item = &'a NodeId> + '_ {
        let children = self.children.get(&parent);
        children
            .map(|children| &children[..])
            .unwrap_or_default()
            .iter()
            .map(|(_, id)| *id)
    }

    fn branch(
        &self,
        scene: &'a Scene,
        id: &'a NodeId,
        node: &Node,
        depth: usize,
    ) -> Branch {
        let children = self.children(Some(id));
        Branch {
            id: Some(id.clone()),
            node: node.clone(),
            children: children
                .filter(|_| depth < DEEPEST)
                .map(|id| {
                    self.branch(
                        scene,
                        id,
                        &scene.nodes[id],
                        depth + 1,
                    )
                })
                .collect(),
        }
    }
}
