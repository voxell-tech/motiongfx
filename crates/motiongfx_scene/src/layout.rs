//! When everything in a scene happens.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::{self, Write as _};
use core::time::Duration;

use hashbrown::HashSet;

use crate::motions::Motions;
use crate::names::NodeId;
use crate::node::{Kind, Node, RepeatSpec};
use crate::scene::{DEEPEST, Named, Scene, Tree};

/// Something in a scene that cannot be played as it is. The rest of
/// the scene plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Where it is, if it is in a node.
    pub node: Option<NodeId>,
    pub what: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.node {
            Some(node) => write!(f, "`{node}`: {}", self.what),
            None => f.write_str(&self.what),
        }
    }
}

/// When a node happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub id: NodeId,
    /// How many nodes it is in.
    pub depth: usize,
    pub start: Duration,
    /// Something in it can go on for longer: in a [`Kind::Any`], and
    /// in a [`Kind::Chain`], which ends with its last node, if that
    /// one has a negative [`Node::delay`].
    pub duration: Duration,
}

impl Placed {
    pub fn end(&self) -> Duration {
        self.start.saturating_add(self.duration)
    }
}

/// When every node of a [`Scene`] happens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// In the order they are in the scene, each before what is in it.
    pub nodes: Vec<Placed>,
    pub duration: Duration,
    pub problems: Vec<Problem>,
}

struct Placing<'a> {
    scene: &'a Scene,
    tree: Tree<'a>,
    motions: &'a Motions,
    placed: HashSet<&'a NodeId>,
    layout: Layout,
    /// Those of the layout.
    nodes: Vec<&'a Node>,
}

impl Layout {
    pub fn new(scene: &Scene, motions: &Motions) -> Self {
        Self::with_nodes(scene, motions).0
    }

    /// Also returns the node of each of [`Self::nodes`].
    pub(crate) fn with_nodes<'a>(
        scene: &'a Scene,
        motions: &'a Motions,
    ) -> (Self, Vec<&'a Node>) {
        let count = scene.nodes.len();
        let mut placing = Placing {
            scene,
            tree: scene.tree(),
            motions,
            placed: HashSet::with_capacity(count),
            layout: Self {
                nodes: Vec::with_capacity(count),
                duration: Duration::ZERO,
                problems: scene.problems(),
            },
            nodes: Vec::with_capacity(count),
        };
        let (start, mut duration) = (Duration::ZERO, Duration::ZERO);
        for node in placing.children(None) {
            let end = placing.place(node, start, start, 0);
            duration = duration.max(end);
        }
        placing.layout.duration = duration;
        placing.report_lost();
        (placing.layout, placing.nodes)
    }

    /// The nodes that are on at `time`, the outer ones first.
    pub fn at(
        &self,
        time: Duration,
    ) -> impl Iterator<Item = &Placed> {
        self.nodes.iter().filter(move |node| {
            node.start <= time && time < node.end()
        })
    }

    /// The scene as a text to read: what happens when, one node in a
    /// line, and what is wrong.
    pub fn outline(&self, scene: &Scene) -> String {
        let mut text = String::new();
        for (subject, fields) in &scene.stage {
            for (field, value) in fields {
                writeln!(text, "stage {subject} {field} = {value}")
                    .ok();
            }
        }
        for placed in &self.nodes {
            let Some(node) = scene.nodes.get(&placed.id) else {
                continue;
            };
            let secs = |time: Duration| time.as_secs_f64();
            write!(
                text,
                "{:7.2} -{:7.2}  {:indent$}{} `{}`",
                secs(placed.start),
                secs(placed.end()),
                "",
                node.kind.map_or("?".into(), |kind| kind.to_string()),
                placed.id,
                indent = placed.depth * 2,
            )
            .ok();
            write_details(&mut text, node).ok();
            text.push('\n');
        }
        for problem in &self.problems {
            writeln!(text, "! {problem}").ok();
        }
        text
    }
}

fn write_details(text: &mut String, node: &Node) -> fmt::Result {
    if let Some(name) = &node.name {
        write!(text, " \"{name}\"")?;
    }
    if node.delay != 0.0 {
        write!(text, ", {:+} s", node.delay)?;
    }
    if node.kind == Some(Kind::Flow) {
        write!(text, ", every {} s", node.every)?;
    }
    if let Some(event) = &node.event {
        write!(text, ", event {event}")?;
        if let Some(data) = &node.data {
            write!(text, " {data}")?;
        }
    }
    if node.stop {
        write!(text, ", stops")?;
    }
    if node.kind == Some(Kind::Scene) {
        let scene = node.scene.as_deref().unwrap_or("?");
        write!(text, ": {scene}")?;
        if let Some(subject) = &node.subject {
            write!(text, " in {subject}")?;
        }
    }
    if node.kind != Some(Kind::Act) {
        return Ok(());
    }
    let subject = node.subject.as_deref().unwrap_or("?");
    let field = node.field.as_deref().unwrap_or("?");
    write!(text, ": {subject} {field}")?;
    match (&node.to, &node.by) {
        (Some(to), _) => write!(text, " to {to}")?,
        (_, Some(by)) => write!(text, " by {by}")?,
        _ => {}
    }
    if let Some(motion) = &node.motion
        && let Ok(motion) = serde_json::to_string(motion)
    {
        write!(text, ", {}", motion.trim_matches('"'))?;
    }
    match node.repeat {
        Some(RepeatSpec::Times(times)) => write!(text, ", {times}x")?,
        Some(RepeatSpec::Word(_)) => write!(text, ", forever")?,
        None => {}
    }
    if node.alternate {
        write!(text, ", there and back")?;
    }
    Ok(())
}

impl<'a> Placing<'a> {
    fn children(&self, parent: Option<&'a NodeId>) -> Vec<Named<'a>> {
        self.tree.children(parent).to_vec()
    }

    fn report(&mut self, node: &NodeId, what: String) {
        self.layout.problems.push(Problem {
            node: Some(node.clone()),
            what,
        });
    }

    /// Places a node that would start at `at`, and not before
    /// `earliest` whatever its delay. Returns its end.
    fn place(
        &mut self,
        (id, node): Named<'a>,
        at: Duration,
        earliest: Duration,
        depth: usize,
    ) -> Duration {
        self.placed.insert(id);
        for what in node.problems() {
            self.report(id, what);
        }
        let start = self.shift(id, at, node.delay).max(earliest);
        let nr = self.layout.nodes.len();
        self.layout.nodes.push(Placed {
            id: id.clone(),
            depth,
            start,
            duration: Duration::ZERO,
        });
        self.nodes.push(node);
        let is_group = node.kind.is_some_and(Kind::is_group);
        let mut children = self.children(Some(id));
        if !children.is_empty() && (!is_group || depth >= DEEPEST) {
            let what = match is_group {
                true => "it is too deep: what is in it is not played",
                false => {
                    "only a chain, all, any or flow can have something \
                     in it: what is in this one is not played"
                }
            };
            self.report(id, what.to_string());
            for (id, _) in children.drain(..) {
                self.leave_out(id);
            }
        }
        let children = children.into_iter();
        let end = match node.kind {
            Some(Kind::Chain) => children.fold(start, |at, child| {
                self.place(child, at, start, depth + 1)
            }),
            Some(Kind::All) => children
                .map(|child| {
                    self.place(child, start, start, depth + 1)
                })
                .fold(start, Ord::max),
            Some(Kind::Any) => children
                .map(|child| {
                    self.place(child, start, start, depth + 1)
                })
                .min()
                .unwrap_or(start),
            Some(Kind::Flow) => {
                let mut at = start;
                let mut last = start;
                let every =
                    self.shift(id, Duration::ZERO, node.every);
                for child in children {
                    let end = self.place(child, at, start, depth + 1);
                    last = last.max(end);
                    at = at.saturating_add(every);
                }
                last
            }
            Some(Kind::Act) => {
                start.saturating_add(self.length(id, node))
            }
            Some(Kind::Pause) if node.secs < 0.0 => start,
            Some(Kind::Pause) => self.shift(id, start, node.secs),
            Some(Kind::Scene) => {
                if let Some(scene) = &node.scene {
                    let what = alloc::format!(
                        "`{scene}` is no scene there is, plays \
                         itself or is too big: nothing is played here"
                    );
                    self.report(id, what);
                }
                start
            }
            Some(Kind::Mark) | None => start,
        };
        self.layout.nodes[nr].duration = end.saturating_sub(start);
        end
    }

    /// `at`, that many seconds later or earlier.
    fn shift(
        &mut self,
        id: &NodeId,
        at: Duration,
        by: f64,
    ) -> Duration {
        let Ok(length) = Duration::try_from_secs_f64(by.abs()) else {
            let what = alloc::format!("{by} seconds is no time");
            self.report(id, what);
            return at;
        };
        if by < 0.0 {
            at.saturating_sub(length)
        } else {
            at.saturating_add(length)
        }
    }

    fn length(&mut self, id: &NodeId, node: &Node) -> Duration {
        let motion = match self.motions.find(node.motion.as_ref()) {
            Ok(motion) => motion,
            Err(what) => {
                self.report(id, what);
                return Duration::ZERO;
            }
        };
        let times = match node.repeat {
            Some(RepeatSpec::Times(times)) => times.max(1),
            // What comes next is what takes over.
            Some(RepeatSpec::Word(_)) | None => 1,
        };
        motion.duration().saturating_mul(times)
    }

    /// Takes everything in a node for seen.
    fn leave_out(&mut self, id: &'a NodeId) {
        let mut ids = Vec::from([id]);
        while let Some(id) = ids.pop() {
            if self.placed.insert(id) {
                let children = self.tree.children(Some(id)).iter();
                ids.extend(children.map(|(id, _)| *id));
            }
        }
    }

    /// Says which nodes are nowhere: two people can put two nodes into
    /// each other, or something into what another one takes away.
    fn report_lost(&mut self) {
        if self.placed.len() == self.scene.nodes.len() {
            return;
        }
        for (id, node) in &self.scene.nodes {
            if let Some(parent) = &node.parent
                && !self.placed.contains(id)
                && !self.scene.nodes.contains_key(parent)
            {
                self.report(
                    id,
                    alloc::format!(
                        "it is in `{parent}`, which does not exist: it \
                         is not played"
                    ),
                );
                self.leave_out(id);
            }
        }
        for id in self.scene.nodes.keys() {
            if self.placed.contains(id) {
                continue;
            }
            // Up from anywhere in it, to a node that is in the loop.
            let up = |id: &'a NodeId| {
                let parent = self.scene.nodes[id].parent.as_ref();
                parent.unwrap_or(id)
            };
            let mut seen = HashSet::new();
            let mut first = id;
            while seen.insert(first) {
                first = up(first);
            }
            let mut all = alloc::format!("`{first}`");
            let mut next = up(first);
            while next != first {
                write!(all, " is in `{next}`").ok();
                next = up(next);
            }
            self.report(
                first,
                alloc::format!(
                    "{all} is in `{first}`: they are in each other and \
                     are not played"
                ),
            );
            self.leave_out(first);
        }
    }
}
