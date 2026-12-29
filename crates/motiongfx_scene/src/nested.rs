//! Scenes that play other scenes.

use alloc::string::String;
use alloc::vec::Vec;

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

struct Expanding<'a> {
    library: &'a dyn Library,
    /// The scenes that the one being expanded is in.
    within: Vec<String>,
    scene: Scene,
}

impl Scene {
    /// This, with what the other scenes in it do in the place of every
    /// [`Kind::Scene`]: that is then a group, and what is in it has
    /// ids like `outer/inner`. What the other scene has on its stage
    /// is set as it starts.
    ///
    /// A node whose scene is not there, or which would play itself,
    /// stays as it is. [`Layout::problems`] says so.
    ///
    /// [`Layout::problems`]: crate::layout::Layout::problems
    pub fn expanded(&self, library: &dyn Library) -> Self {
        let mut expanding = Expanding {
            library,
            within: Vec::new(),
            scene: Self {
                stage: self.stage.clone(),
                ..Self::default()
            },
        };
        for (id, node) in &self.nodes {
            expanding.add(id.clone(), node.clone());
        }
        expanding.scene
    }
}

impl Expanding<'_> {
    fn add(&mut self, id: NodeId, mut node: Node) {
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
            self.scene.nodes.insert(id, node);
            return;
        };
        let outer = node.subject.take();
        node.kind = Some(Kind::All);
        let named = |subject: &SubjectName| match &outer {
            Some(outer) => library.within(outer, subject),
            None => subject.clone(),
        };
        let own = |inner: &str| {
            NodeId::from(alloc::format!("{id}/{inner}"))
        };
        let mut nodes = Vec::new();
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
                let stage = alloc::format!("stage/{subject}/{field}");
                nodes.push((own(&stage), set));
            }
        }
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
            nodes.push((own(inner_id), node));
        }
        self.scene.nodes.insert(id, node);
        self.within.push(name);
        for (id, node) in nodes {
            self.add(id, node);
        }
        self.within.pop();
    }
}
