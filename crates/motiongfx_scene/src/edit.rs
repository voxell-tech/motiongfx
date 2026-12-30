//! Changing a scene, by people and by agents, with a way back.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::{fmt, iter, mem};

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
        /// The node to put it in, unless `node` says that itself.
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
    /// Puts back what was there. It is what takes the others back, and
    /// is never refused: what was wrong before is wrong again.
    Restore(Restore),
}

/// Properties of nodes, by their ids.
type Properties = BTreeMap<NodeId, Map<String, Value>>;

/// Values of a scene, whether they make sense or not.
#[derive(
    Clone, Debug, Default, PartialEq, Serialize, Deserialize,
)]
#[serde(default, deny_unknown_fields)]
pub struct Restore {
    /// Nodes that go. What else is in them then is where they were.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub removed: BTreeSet<NodeId>,
    /// Whole nodes. One that is `null` goes, and what is in it stays
    /// in it, as in a file where it is missing.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub nodes: BTreeMap<NodeId, Value>,
    /// Properties of nodes that are there. `null` takes one away.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: Properties,
    /// Fields of subjects on the stage. `null` takes one away, or all
    /// of a subject.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub stage: BTreeMap<SubjectName, Value>,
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

/// Sets what is in `new`, and returns what was there. Both ways `null`
/// is nothing.
fn replace(
    all: &mut Map<String, Value>,
    new: Map<String, Value>,
) -> Map<String, Value> {
    let new = new.into_iter().map(|(name, value)| {
        let old = match value {
            Value::Null => all.remove(&name),
            value => all.insert(name.clone(), value),
        };
        (name, old.unwrap_or_default())
    });
    new.collect()
}

/// The properties that say where a node is.
fn place_in(
    parent: Option<NodeId>,
    order: String,
) -> Map<String, Value> {
    Map::from_iter([
        ("in".into(), parent.map(String::from).into()),
        ("order".into(), order.into()),
    ])
}

impl Restore {
    /// Whether it says what a node is in.
    fn places(&self, id: &NodeId) -> bool {
        self.removed.contains(id)
            || self.nodes.contains_key(id)
            || self
                .properties
                .get(id)
                .is_some_and(|all| all.contains_key("in"))
    }
}

fn refuse<T>(why: String) -> Result<T, EditError> {
    Err(EditError(why))
}

impl Scene {
    /// Makes a change, and returns the one that takes it back. Nodes
    /// without an id get one from `ids`. If it is refused, the scene
    /// stays as it is.
    ///
    /// Taken back at once, the scene is exactly what it was, with what
    /// was wrong in it. Taken back later, what others did since then
    /// stays: only what the edit has set is set, and only the nodes it
    /// has added go. What others have put into those is then where
    /// they were.
    pub fn apply(
        &mut self,
        edit: Edit,
        ids: &mut Ids,
    ) -> Result<Edit, EditError> {
        let change = match edit {
            Edit::Insert { parent, at, node } => {
                self.insertion(parent, at, *node, ids)?.1
            }
            Edit::Remove { id } => {
                if !self.is_taken(&id) {
                    self.node(&id)?;
                }
                Restore {
                    removed: self.with_children([id].into()),
                    ..Restore::default()
                }
            }
            Edit::Move { id, parent, at } => {
                self.node(&id)?;
                self.check_parent(parent.as_ref(), Some(&id))?;
                let at = at.unwrap_or(Place::End);
                let (order, mut properties) =
                    self.order(parent.as_ref(), &at, Some(&id))?;
                properties.insert(id, place_in(parent, order));
                Restore {
                    properties,
                    ..Restore::default()
                }
            }
            Edit::Set { id, properties } => {
                self.check_set(&id, &properties)?;
                Restore {
                    properties: [(id, properties)].into(),
                    ..Restore::default()
                }
            }
            Edit::Stage {
                subject,
                field,
                value,
            } => {
                let fields = Map::from_iter([(field, value.into())]);
                Restore {
                    stage: [(subject, fields.into())].into(),
                    ..Restore::default()
                }
            }
            Edit::Batch { edits } => {
                let mut back = Vec::new();
                for edit in edits {
                    match self.apply(edit, ids) {
                        Ok(edit) => back.push(edit),
                        Err(error) => {
                            for edit in back.into_iter().rev() {
                                // None of them is ever refused.
                                self.apply(edit, ids).ok();
                            }
                            return Err(error);
                        }
                    }
                }
                back.reverse();
                return Ok(Edit::Batch { edits: back });
            }
            Edit::Restore(change) => change,
        };
        Ok(Edit::Restore(self.restore(change)))
    }

    /// Returns what was there.
    fn restore(&mut self, change: Restore) -> Restore {
        let mut old = Restore::default();
        self.move_out(&change, &mut old.properties);
        let removed = change.removed.into_iter();
        let removed = removed.map(|id| (id, Value::Null));
        for (id, value) in removed.chain(change.nodes) {
            let is_removed = value.is_null();
            let before = self.replace_node(&id, value);
            if !(is_removed && before.is_null()) {
                old.nodes.entry(id).or_insert(before);
            }
        }
        for (id, properties) in change.properties {
            let mut known = Properties::new();
            let old = match old.nodes.contains_key(&id) {
                true => &mut known,
                false => &mut old.properties,
            };
            self.set(&id, properties, old);
        }
        for (subject, value) in change.stage {
            let before = self.replace_subject(&subject, value);
            old.stage.insert(subject, before);
        }

        // What others will have put into a node that is new is moved
        // out of it, but not what was in it while it was missing.
        let new = old.nodes.iter().filter(|(_, old)| old.is_null());
        let new = new.map(|(id, _)| id.clone());
        let mut new = new.collect::<BTreeSet<_>>();
        if !new.is_empty() {
            for (id, node) in &self.nodes {
                if let Some(parent) = &node.parent
                    && !old.places(id)
                {
                    new.remove(parent);
                }
            }
        }
        old.nodes.retain(|id, _| !new.contains(id));
        old.removed = new;
        old
    }

    /// The nodes that stay and are in one that goes, in order, each
    /// with the outermost one that goes and that it is in.
    fn left_in(&self, change: &Restore) -> Vec<(NodeId, NodeId)> {
        let removed = &change.removed;
        let stays =
            |id: &NodeId| !removed.contains(id) && !change.places(id);
        let is_inside = |node: &Node| {
            node.parent
                .as_ref()
                .is_some_and(|id| removed.contains(id))
        };
        let mut nodes = self.nodes.iter();
        if !nodes.any(|(id, node)| stays(id) && is_inside(node)) {
            return Vec::new();
        }
        let tree = self.tree();
        let mut left = Vec::new();
        for top in removed {
            if self.nodes.get(top).is_none_or(is_inside) {
                continue;
            }
            let mut open = Vec::from([top]);
            while let Some(id) = open.pop() {
                if removed.contains(id) {
                    let children = tree.children(Some(id)).iter();
                    open.extend(children.rev().map(|(id, _)| *id));
                } else if stays(id) {
                    left.push((id.clone(), top.clone()));
                }
            }
        }
        left
    }

    /// Moves what stays out of the nodes that go, to where they are.
    fn move_out(&mut self, change: &Restore, old: &mut Properties) {
        for (id, top) in self.left_in(change) {
            let parent = self.nodes[&top].parent.clone();
            let at = Place::Before(top);
            let Ok((order, mut properties)) =
                self.order(parent.as_ref(), &at, Some(&id))
            else {
                continue;
            };
            properties.insert(id, place_in(parent, order));
            for (id, properties) in properties {
                self.set(&id, properties, old);
            }
        }
    }

    /// Sets properties of a node, if it is there. What they were goes
    /// into `old`, where that is not known yet.
    fn set(
        &mut self,
        id: &NodeId,
        properties: Map<String, Value>,
        old: &mut Properties,
    ) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let mut all = Map::from(mem::take(node));
        let before = replace(&mut all, properties);
        *node = all.into();
        let old = old.entry(id.clone()).or_default();
        for (name, value) in before {
            old.entry(name).or_insert(value);
        }
    }

    /// Returns what the node was, `null` being none.
    fn replace_node(&mut self, id: &NodeId, value: Value) -> Value {
        let no_object = self.replace_rest("nodes", id, Value::Null);
        let old = self.nodes.remove(id);
        match value {
            Value::Object(node) => {
                self.nodes.insert(id.clone(), node.into());
            }
            value => drop(self.replace_rest("nodes", id, value)),
        }
        old.map_or(no_object, |node| Map::from(node).into())
    }

    /// Replaces the fields that are in `value`, or everything if it is
    /// no object. Returns what was there.
    fn replace_subject(
        &mut self,
        subject: &SubjectName,
        value: Value,
    ) -> Value {
        let no_object =
            self.replace_rest("stage", subject, Value::Null);
        let fields = self.stage.remove(subject).unwrap_or_default();
        let mut fields = Map::from_iter(fields);
        match value {
            Value::Object(new) => {
                let old = replace(&mut fields, new);
                if !fields.is_empty() {
                    let fields = fields.into_iter().collect();
                    self.stage.insert(subject.clone(), fields);
                }
                match no_object {
                    Value::Null => old.into(),
                    no_object => no_object,
                }
            }
            value => {
                self.replace_rest("stage", subject, value);
                match fields.is_empty() {
                    true => no_object,
                    false => fields.into(),
                }
            }
        }
    }

    /// Replaces what is no object in a part of the scene.
    fn replace_rest(
        &mut self,
        part: &str,
        name: &str,
        value: Value,
    ) -> Value {
        let new = Map::from_iter([(name.into(), value)]);
        let mut rest = match self.rest.remove(part) {
            Some(Value::Object(rest)) => rest,
            // All of the part is something else.
            Some(other) if new.values().all(Value::is_null) => {
                self.rest.insert(part.into(), other);
                return Value::Null;
            }
            _ => Map::new(),
        };
        let mut old = replace(&mut rest, new);
        if !rest.is_empty() {
            self.rest.insert(part.into(), rest.into());
        }
        old.remove(name).unwrap_or_default()
    }

    /// Adds a node with everything in it, by default at the end of
    /// `parent`, or of the [`Node::parent`] that it has itself. If
    /// there are both, they have to be the same. Returns its id.
    pub fn insert(
        &mut self,
        parent: Option<NodeId>,
        at: Option<Place>,
        branch: Branch,
        ids: &mut Ids,
    ) -> Result<NodeId, EditError> {
        let (id, change) = self.insertion(parent, at, branch, ids)?;
        self.restore(change);
        Ok(id)
    }

    /// Takes away a node with everything in it.
    pub fn remove(&mut self, id: &NodeId) -> Result<(), EditError> {
        let edit = Edit::Remove { id: id.clone() };
        self.apply(edit, &mut Ids::new(0)).map(drop)
    }

    /// The id of a new node, and what adds it with everything in it.
    fn insertion(
        &self,
        parent: Option<NodeId>,
        at: Option<Place>,
        mut branch: Branch,
        ids: &mut Ids,
    ) -> Result<(NodeId, Restore), EditError> {
        // It can say so itself, as in a file.
        let own = branch.node.parent.take();
        if let (Some(parent), Some(own)) = (&parent, &own)
            && parent != own
        {
            return refuse(alloc::format!(
                "it is put in `{parent}`, and its `in` is `{own}`"
            ));
        }
        let parent = parent.or(own);
        self.check_parent(parent.as_ref(), None)?;
        let mut properties = Properties::new();
        if at.is_some() || branch.node.order.is_empty() {
            let at = at.unwrap_or(Place::End);
            (branch.node.order, properties) =
                self.order(parent.as_ref(), &at, None)?;
        }
        let mut nodes = BTreeMap::new();
        let id = self.unfold(parent, branch, ids, 0, &mut nodes)?;
        let change = Restore {
            nodes,
            properties,
            ..Restore::default()
        };
        Ok((id, change))
    }

    /// The nodes of a branch, once all of it is known to be right.
    fn unfold(
        &self,
        parent: Option<NodeId>,
        branch: Branch,
        ids: &mut Ids,
        depth: usize,
        nodes: &mut BTreeMap<NodeId, Value>,
    ) -> Result<NodeId, EditError> {
        let Branch {
            id,
            mut node,
            children,
        } = branch;
        let is_taken =
            |id: &NodeId| self.is_taken(id) || nodes.contains_key(id);
        let id = match id {
            Some(id) if is_taken(&id) => {
                return refuse(alloc::format!(
                    "there is a node `{id}` already"
                ));
            }
            Some(id) => id,
            None => ids.make(is_taken),
        };
        if let Some(other) = &node.parent
            && Some(other) != parent.as_ref()
        {
            return refuse(alloc::format!(
                "`{id}` is one of the `children` of another node, and \
                 its `in` is `{other}`"
            ));
        }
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
        nodes.insert(id.clone(), Map::from(node).into());
        let mut last = None::<String>;
        for mut child in children {
            let order = &mut child.node.order;
            if order.is_empty() {
                let end = between(last.as_deref(), None);
                *order = end.unwrap_or_default();
            }
            last = last.max(Some(order.clone()));
            self.unfold(
                Some(id.clone()),
                child,
                ids,
                depth + 1,
                nodes,
            )?;
        }
        Ok(id)
    }

    /// Refuses properties that make a node wrong in a way it was not
    /// before.
    fn check_set(
        &self,
        id: &NodeId,
        properties: &Map<String, Value>,
    ) -> Result<(), EditError> {
        let old = self.node(id)?;
        let mut all = Map::from(old.clone());
        replace(&mut all, properties.clone());
        let new = Node::from(all);
        let before = old.problems();
        let mut problems = new.problems().into_iter();
        if let Some(problem) = problems.find(|p| !before.contains(p))
        {
            return refuse(alloc::format!("`{id}`: {problem}"));
        }
        let is_group = |node: &Node| {
            node.kind.is_some_and(|kind| kind.is_group())
        };
        if is_group(old)
            && !is_group(&new)
            && let [child, ..] = self.children(Some(id))[..]
        {
            return refuse(alloc::format!(
                "`{child}` is in `{id}`: only chain, all, any and \
                 flow can have something in them"
            ));
        }
        if new.parent != old.parent {
            self.check_parent(new.parent.as_ref(), Some(id))?;
        }
        Ok(())
    }

    fn is_taken(&self, id: &NodeId) -> bool {
        self.nodes.contains_key(id) || self.no_object(id).is_some()
    }

    /// What is in the place of a node and is no object.
    fn no_object(&self, id: &NodeId) -> Option<&Value> {
        self.rest.get("nodes")?.get(&**id)
    }

    fn node(&self, id: &NodeId) -> Result<&Node, EditError> {
        self.nodes.get(id).ok_or_else(|| {
            if let Some(value) = self.no_object(id) {
                return EditError(alloc::format!(
                    "`{id}` has to be an object, and is {value}: it \
                     can only be removed"
                ));
            }
            let ids = self.nodes.keys().map(|id| &**id);
            let hint = crate::node::closest(id, ids);
            EditError(alloc::format!("there is no node `{id}`{hint}"))
        })
    }

    /// Refuses a `parent` that nothing can be in, or `id` cannot.
    fn check_parent(
        &self,
        parent: Option<&NodeId>,
        id: Option<&NodeId>,
    ) -> Result<(), EditError> {
        let Some(parent) = parent else {
            return Ok(());
        };
        let kind = self.node(parent)?.kind;
        if !kind.is_some_and(|kind| kind.is_group()) {
            return refuse(alloc::format!(
                "nothing can be in `{parent}`: only in chain, all, \
                 any and flow"
            ));
        }
        if let Some(id) = id
            && self.is_within(parent, id)
        {
            return refuse(alloc::format!(
                "`{parent}` is in `{id}`, which cannot be in it too"
            ));
        }
        Ok(())
    }

    /// The order of a node that comes to be at `at`, next to all its
    /// siblings but `without`.
    ///
    /// There is no room between two that have the same order, or none.
    /// Then as many of those after it as have to get one too.
    fn order(
        &self,
        parent: Option<&NodeId>,
        at: &Place,
        without: Option<&NodeId>,
    ) -> Result<(String, Properties), EditError> {
        let siblings = self
            .children(parent)
            .into_iter()
            .filter(|id| Some(*id) != without)
            .map(|id| (id, &*self.nodes[id].order))
            .collect::<Vec<_>>();
        let place_of = |sibling: &NodeId| {
            let place =
                siblings.iter().position(|(id, _)| *id == sibling);
            place.ok_or_else(|| {
                let parent = parent.map_or_else(
                    || "at the top".into(),
                    |parent| alloc::format!("in `{parent}`"),
                );
                EditError(alloc::format!(
                    "there is no `{sibling}` {parent}"
                ))
            })
        };
        let place = match at {
            Place::Start => 0,
            Place::End => siblings.len(),
            Place::After(sibling) => place_of(sibling)? + 1,
            Place::Before(sibling) => place_of(sibling)?,
        };
        let (before, after) = siblings.split_at(place);
        let last = before.last().map(|(_, order)| *order);
        let orders = (0..=after.len()).find_map(|count| {
            let end = after.get(count).map(|(_, order)| *order);
            let orders =
                iter::successors(between(last, end), |last| {
                    between(Some(last), end)
                });
            let orders = orders.take(count + 1).collect::<Vec<_>>();
            (orders.len() > count).then_some(orders)
        });
        let mut orders = orders.into_iter().flatten();
        let order = orders.next().unwrap_or_default();
        let others =
            after.iter().zip(orders).map(|((id, _), order)| {
                let order = ("order".into(), order.into());
                ((*id).clone(), Map::from_iter([order]))
            });
        Ok((order, others.collect()))
    }
}
