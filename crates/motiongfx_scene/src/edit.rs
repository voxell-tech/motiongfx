//! Changing a scene, by people and by agents, with a way back.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use hashbrown::HashSet;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::branch::Branch;
use crate::names::{Ids, NodeId, SubjectName};
use crate::node::Node;
use crate::order::between;
use crate::scene::{DEEPEST, Scene};

/// Where to put a node among those that are there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Start,
    End,
    Before(NodeId),
    After(NodeId),
}

/// One change to a [`Scene`].
///
/// Unlike a scene that is loaded, an edit is refused if it makes no
/// sense, with what is wrong about it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    /// Adds a node with everything in it.
    Insert {
        /// The node to put it in.
        #[serde(
            rename = "in",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        parent: Option<NodeId>,
        /// The end, if it does not say. A node with an `order` has a
        /// place already.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Place>,
        node: Box<Branch>,
    },
    /// Takes away a node with everything in it.
    Remove { id: NodeId },
    /// Puts a node with everything in it somewhere else.
    Move {
        id: NodeId,
        #[serde(
            rename = "in",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        parent: Option<NodeId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Place>,
    },
    /// Sets properties of a node. `null` takes one away.
    Set {
        id: NodeId,
        properties: Map<String, Value>,
    },
    /// Sets what a field is before anything moves it, or with no value
    /// leaves it to the world.
    Stage {
        subject: SubjectName,
        field: String,
        #[serde(default)]
        value: Option<Value>,
    },
    /// All of them or none.
    Batch { edits: Vec<Edit> },
}

/// Why an [`Edit`] was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditError(pub String);

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::error::Error for EditError {}

fn refuse<T>(why: String) -> Result<T, EditError> {
    Err(EditError(why))
}

impl Scene {
    /// Makes a change, and returns the one that takes it back. Nodes
    /// without an id get one from `ids`.
    ///
    /// Taking an edit back leaves what others did since then: it only
    /// sets what the edit has set.
    pub fn apply(
        &mut self,
        edit: Edit,
        ids: &mut Ids,
    ) -> Result<Edit, EditError> {
        match edit {
            Edit::Insert { parent, at, node } => {
                let id = self.insert(parent, at, *node, ids)?;
                Ok(Edit::Remove { id })
            }
            Edit::Remove { id } => {
                let branch = self.remove(&id)?;
                Ok(Edit::Insert {
                    parent: branch.node.parent.clone(),
                    at: None,
                    node: Box::new(branch),
                })
            }
            Edit::Move { id, parent, at } => {
                let node = self.node(&id)?;
                let old = [
                    ("in", node.parent.clone().map(String::from)),
                    ("order", Some(node.order.clone())),
                ];
                self.check_parent(parent.as_ref())?;
                if let Some(parent) = &parent
                    && self.is_within(parent, &id)
                {
                    return refuse(alloc::format!(
                        "`{parent}` is in `{id}`, which cannot be in \
                         it too"
                    ));
                }
                let at = at.unwrap_or(Place::End);
                let order =
                    self.order(parent.as_ref(), &at, Some(&id))?;
                if let Some(node) = self.nodes.get_mut(&id) {
                    node.parent = parent;
                    node.order = order;
                }
                let old = old.map(|(name, value)| {
                    let value =
                        value.map_or(Value::Null, Value::from);
                    (name.to_string(), value)
                });
                Ok(Edit::Set {
                    id,
                    properties: old.into_iter().collect(),
                })
            }
            Edit::Set { id, properties } => {
                let old = self.set(&id, properties)?;
                Ok(Edit::Set {
                    id,
                    properties: old,
                })
            }
            Edit::Stage {
                subject,
                field,
                value,
            } => {
                let old = match value {
                    Some(value) => self
                        .stage
                        .entry(subject.clone())
                        .or_default()
                        .insert(field.clone(), value),
                    None => {
                        let fields = self.stage.get_mut(&*subject);
                        let old =
                            fields.and_then(|f| f.remove(&field));
                        self.stage.retain(|_, f| !f.is_empty());
                        old
                    }
                };
                Ok(Edit::Stage {
                    subject,
                    field,
                    value: old,
                })
            }
            Edit::Batch { edits } => {
                let mut back = Vec::new();
                for edit in edits {
                    match self.apply(edit, ids) {
                        Ok(edit) => back.push(edit),
                        Err(error) => {
                            for edit in back.into_iter().rev() {
                                self.apply(edit, ids).ok();
                            }
                            return Err(error);
                        }
                    }
                }
                back.reverse();
                Ok(Edit::Batch { edits: back })
            }
        }
    }

    /// Adds a node with everything in it, by default at the end of
    /// `parent`. Returns its id.
    pub fn insert(
        &mut self,
        parent: Option<NodeId>,
        at: Option<Place>,
        branch: Branch,
        ids: &mut Ids,
    ) -> Result<NodeId, EditError> {
        self.check_parent(parent.as_ref())?;
        let mut branch = branch;
        if at.is_some() || branch.node.order.is_empty() {
            let at = at.unwrap_or(Place::End);
            branch.node.order =
                self.order(parent.as_ref(), &at, None)?;
        }
        let mut nodes = Vec::new();
        let mut taken = HashSet::new();
        let id = self
            .unfold(parent, branch, ids, 0, &mut taken, &mut nodes)?;
        self.nodes.extend(nodes);
        Ok(id)
    }

    /// The nodes of a branch, once all of it is known to be right.
    fn unfold(
        &self,
        parent: Option<NodeId>,
        branch: Branch,
        ids: &mut Ids,
        depth: usize,
        taken: &mut HashSet<NodeId>,
        nodes: &mut Vec<(NodeId, Node)>,
    ) -> Result<NodeId, EditError> {
        let Branch {
            id,
            mut node,
            children,
        } = branch;
        let is_taken = |id: &NodeId| self.nodes.contains_key(id);
        let id = match id {
            Some(id) if is_taken(&id) || taken.contains(&id) => {
                return refuse(alloc::format!(
                    "there is a node `{id}` already"
                ));
            }
            Some(id) => id,
            None => ids.make(is_taken, taken),
        };
        taken.insert(id.clone());
        node.parent = parent;
        if let Some(problem) = node.problems().first() {
            return refuse(alloc::format!("`{id}`: {problem}"));
        }
        let is_group = node.kind.is_some_and(|kind| kind.is_group());
        if !children.is_empty() && !is_group {
            return refuse(alloc::format!(
                "`{id}` cannot have `children`: only chain, all, any \
                 and flow can"
            ));
        }
        if depth > DEEPEST {
            return refuse("it is too deep".into());
        }
        nodes.push((id.clone(), node));
        let mut last = None::<String>;
        for mut child in children {
            let order = &mut child.node.order;
            if order.is_empty() {
                *order = between(last.as_deref(), None);
            }
            last = last.max(Some(order.clone()));
            self.unfold(
                Some(id.clone()),
                child,
                ids,
                depth + 1,
                taken,
                nodes,
            )?;
        }
        Ok(id)
    }

    /// Takes away a node with everything in it, and returns that.
    pub fn remove(
        &mut self,
        id: &NodeId,
    ) -> Result<Branch, EditError> {
        self.node(id)?;
        let Some(branch) = self.branch(id) else {
            return refuse(alloc::format!("there is no node `{id}`"));
        };
        let mut branches = Vec::from([&branch]);
        while let Some(branch) = branches.pop() {
            if let Some(id) = &branch.id {
                self.nodes.remove(id);
            }
            branches.extend(&branch.children);
        }
        Ok(branch)
    }

    fn set(
        &mut self,
        id: &NodeId,
        properties: Map<String, Value>,
    ) -> Result<Map<String, Value>, EditError> {
        let mut map = Map::from(self.node(id)?.clone());
        let mut old = Map::new();
        for (name, value) in properties {
            let before = match value {
                Value::Null => map.remove(&name),
                value => map.insert(name.clone(), value),
            };
            old.insert(name, before.unwrap_or(Value::Null));
        }
        let node = Node::from(map);
        // What was wrong before is not the fault of this edit.
        let before = self.node(id)?.problems();
        let mut problems = node.problems().into_iter();
        if let Some(new) = problems.find(|p| !before.contains(p)) {
            return refuse(alloc::format!("`{id}`: {new}"));
        }
        if let Some(parent) = &node.parent
            && old.contains_key("in")
        {
            self.check_parent(Some(parent))?;
            if self.is_within(parent, id) {
                return refuse(alloc::format!(
                    "`{parent}` is in `{id}`, which cannot be in it \
                     too"
                ));
            }
        }
        self.nodes.insert(id.clone(), node);
        Ok(old)
    }

    fn node(&self, id: &NodeId) -> Result<&Node, EditError> {
        self.nodes.get(id).ok_or_else(|| {
            let ids = self.nodes.keys().map(|id| &**id);
            let hint = crate::node::closest(id, ids);
            EditError(alloc::format!("there is no node `{id}`{hint}"))
        })
    }

    fn check_parent(
        &self,
        parent: Option<&NodeId>,
    ) -> Result<(), EditError> {
        let Some(parent) = parent else {
            return Ok(());
        };
        match self.node(parent)?.kind {
            Some(kind) if kind.is_group() => Ok(()),
            _ => refuse(alloc::format!(
                "nothing can be in `{parent}`: only in chain, all, \
                 any and flow"
            )),
        }
    }

    /// The order of a node that comes to be at `at`, next to all its
    /// siblings but `without`.
    fn order(
        &self,
        parent: Option<&NodeId>,
        at: &Place,
        without: Option<&NodeId>,
    ) -> Result<String, EditError> {
        let siblings = self
            .children(parent)
            .into_iter()
            .filter(|id| Some(*id) != without)
            .map(|id| (id, &*self.nodes[id].order))
            .collect::<Vec<_>>();
        let orders = || siblings.iter().map(|(_, order)| *order);
        let of = |sibling: &NodeId| {
            let found =
                siblings.iter().find(|(id, _)| *id == sibling);
            found.map(|(_, order)| *order).ok_or_else(|| {
                let parent = parent.map_or_else(
                    || "at the top".into(),
                    |parent| alloc::format!("in `{parent}`"),
                );
                EditError(alloc::format!(
                    "there is no `{sibling}` {parent}"
                ))
            })
        };
        // Two that were put in one place at the same time have the
        // same order: what comes between them comes after both.
        Ok(match at {
            Place::Start => between(None, orders().next()),
            Place::End => between(orders().next_back(), None),
            Place::After(sibling) => {
                let after = of(sibling)?;
                let next = orders().find(|order| *order > after);
                between(Some(after), next)
            }
            Place::Before(sibling) => {
                let before = of(sibling)?;
                let last = orders().rfind(|order| *order < before);
                between(last, Some(before))
            }
        })
    }
}
