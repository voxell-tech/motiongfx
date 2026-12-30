//! Scenes that play other scenes.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Bound;

use hashbrown::HashMap;
use serde_json::{Map, Value};

use crate::names::{NodeId, SubjectName};
use crate::node::{Kind, MotionSpec, Node};
use crate::scene::{DEEPEST, Scene};

/// Where a scene finds the others it plays, and what their subjects
/// are called there.
pub trait Library {
    /// The scene of this name.
    fn scene(&self, name: &str) -> Option<&Scene>;

    /// What `subject` of a scene is called that is played in `outer`.
    /// By itself the path from the one to the other, and `outer` for
    /// a subject without a name.
    fn within(
        &self,
        outer: &SubjectName,
        subject: &SubjectName,
    ) -> SubjectName {
        match (outer.is_empty(), subject.is_empty()) {
            (true, _) => subject.clone(),
            (_, true) => outer.clone(),
            _ => alloc::format!("{outer}/{subject}").into(),
        }
    }
}

/// How many bytes the scenes in a scene can take, about. It is enough
/// for a hundred thousand nodes. Without a limit, a small file is
/// enough to fill the memory: seventeen scenes that each play the next
/// one twice are a hundred thousand of the last.
const MOST: usize = 1 << 26;

/// How many nodes a scene is in another one.
fn count(scene: &Scene) -> usize {
    let fields = scene.stage.values().map(|fields| fields.len());
    scene.nodes.len() + fields.sum::<usize>()
}

struct Expanding<'a> {
    library: &'a dyn Library,
    /// The scenes that the one being expanded is in.
    within: Vec<String>,
    /// How many bytes a scene takes.
    sizes: HashMap<String, usize>,
    /// How many it takes at least with those in it.
    least: HashMap<String, usize>,
    /// How many more there can be.
    room: usize,
    /// The same, with those that there was no room for in the end.
    tries: usize,
    added: Vec<NodeId>,
    scene: Scene,
}

impl Scene {
    /// This, with what the other scenes in it do in the place of every
    /// [`Kind::Scene`]: that is then a group, and what is in it has
    /// ids like `outer/inner`. What the other scene has on its stage
    /// is set as it starts. What is wrong in it has such a path too.
    ///
    /// A node whose scene is not there, which would play itself or
    /// which is too big stays as it is. [`Layout::problems`] says so.
    ///
    /// [`Layout::problems`]: crate::layout::Layout::problems
    pub fn expanded(&self, library: &dyn Library) -> Self {
        let mut expanding = Expanding {
            library,
            within: Vec::new(),
            sizes: HashMap::default(),
            least: HashMap::default(),
            room: MOST,
            tries: 2 * MOST,
            added: Vec::new(),
            scene: self.clone(),
        };
        for (id, node) in &self.nodes {
            let Some(name) = &node.scene else {
                continue;
            };
            let room = expanding.room;
            if expanding.least(name, 0) > room {
                continue;
            }
            let rest = expanding.scene.rest.clone();
            if !expanding.expand(id) {
                expanding.room = room;
                expanding.least.insert(name.clone(), usize::MAX);
                for id in &expanding.added {
                    expanding.scene.nodes.remove(id);
                }
                let nodes = &mut expanding.scene.nodes;
                nodes.insert(id.clone(), node.clone());
                expanding.scene.rest = rest;
            }
            expanding.added.clear();
        }
        expanding.scene
    }
}

impl Expanding<'_> {
    /// How many bytes a scene takes, without the names of what it is
    /// in.
    fn size_of(&mut self, name: &str, scene: &Scene) -> usize {
        *self.sizes.entry_ref(name).or_insert_with(|| {
            let text = serde_json::to_string(scene);
            let text = text.map_or(0, |text| text.len());
            text + count(scene) * size_of::<Node>()
        })
    }

    /// How many bytes a scene takes at least with those in it, so most
    /// that are too big are never put in.
    fn least(&mut self, name: &str, depth: usize) -> usize {
        if let Some(size) = self.least.get(name) {
            return *size;
        }
        let library = self.library;
        let Some(scene) =
            library.scene(name).filter(|_| depth < DEEPEST)
        else {
            return 0;
        };
        // It is not played in itself.
        self.least.insert(name.into(), 0);
        let mut least = self.size_of(name, scene);
        for node in scene.nodes.values() {
            if let Some(name) = &node.scene
                && node.kind == Some(Kind::Scene)
            {
                let inner = self.least(name, depth + 1);
                least = least.saturating_add(inner);
            }
        }
        self.least.insert(name.into(), least);
        least
    }

    /// Puts what the scene of a node does into it. Returns whether
    /// there was room for all of it.
    fn expand(&mut self, id: &NodeId) -> bool {
        let Some(node) = self.scene.nodes.get_mut(id) else {
            return true;
        };
        let library = self.library;
        let is_scene = node.kind == Some(Kind::Scene)
            && self.within.len() < DEEPEST;
        let name = node.scene.take_if(|name| {
            is_scene
                && !self.within.contains(name)
                && library.scene(name).is_some()
        });
        let Some((name, inner)) = name.and_then(|name| {
            let inner = library.scene(&name)?;
            Some((name, inner))
        }) else {
            return true;
        };
        let outer = node.subject.take();
        node.kind = Some(Kind::All);

        let start = self.start_of(id);
        let size = self.size_of(&name, inner);
        let outer_len = outer.as_ref().map_or(0, |outer| outer.len());
        let names = count(inner) * (start.len() + outer_len);
        let size = size.saturating_add(names);
        let left = self.room.checked_sub(size);
        let Some((room, tries)) =
            left.zip(self.tries.checked_sub(size))
        else {
            return false;
        };
        (self.room, self.tries) = (room, tries);

        let named = |subject: &SubjectName| match &outer {
            Some(outer) => library.within(outer, subject),
            None => subject.clone(),
        };
        let own =
            |id: &str| NodeId::from(alloc::format!("{start}{id}"));
        let mut scenes = Vec::new();
        for (inner_id, node) in &inner.nodes {
            let mut node = node.clone();
            match &node.parent {
                Some(parent) => node.parent = Some(own(parent)),
                None => {
                    node.parent = Some(id.clone());
                    // After the stage.
                    node.order.insert(0, '0');
                }
            }
            if let Some(subject) = &node.subject {
                node.subject = Some(named(subject));
            } else if node.kind == Some(Kind::Scene) {
                node.subject = outer.clone();
            }
            let id = own(inner_id);
            if node.kind == Some(Kind::Scene) {
                scenes.push(id.clone());
            }
            self.added.push(id.clone());
            self.scene.nodes.insert(id, node);
        }
        for (subject, fields) in &inner.stage {
            for (field, value) in fields {
                let mut set = Node::new(Kind::Act);
                set.parent = Some(id.clone());
                set.subject = Some(named(subject));
                set.field = Some(field.clone());
                set.to = Some(value.clone());
                set.motion = Some(MotionSpec::Ease {
                    secs: 0.0,
                    ease: None,
                });
                let mut id =
                    alloc::format!("{start}stage/{subject}/{field}");
                while self.scene.nodes.contains_key(&*id) {
                    id.push('/');
                }
                self.added.push(id.as_str().into());
                self.scene.nodes.insert(id.into(), set);
            }
        }
        for (part, value) in &inner.rest {
            match (&**part, value) {
                ("nodes" | "stage", Value::Object(others)) => {
                    let all = self.scene.rest.entry(part);
                    let all =
                        all.or_insert_with(|| Map::new().into());
                    // Or all of the part is something else.
                    let Value::Object(all) = all else {
                        continue;
                    };
                    for (name, value) in others {
                        all.entry(alloc::format!("{start}{name}"))
                            .or_insert_with(|| value.clone());
                    }
                }
                _ => {
                    let name = alloc::format!("{start}{part}");
                    self.scene.rest.insert(name, value.clone());
                }
            }
        }
        self.within.push(name);
        let fits = scenes.iter().all(|id| self.expand(id));
        self.within.pop();
        fits
    }

    /// What the ids start with of all that is in `id`: nothing else
    /// starts with it.
    fn start_of(&self, id: &NodeId) -> String {
        let mut start = alloc::format!("{id}/");
        loop {
            let from = (Bound::Included(&*start), Bound::Unbounded);
            let mut next = self.scene.nodes.range::<str, _>(from);
            match next.next() {
                Some((id, _)) if id.starts_with(&start) => {
                    start.push('/');
                }
                _ => return start,
            }
        }
    }
}
