//! A timeline that plays a scene, and goes on playing it while the
//! scene changes.

use alloc::string::String;
use alloc::vec::Vec;
use core::iter;
use core::time::Duration;

use hashbrown::HashMap;
use motiongfx::prelude::*;
use serde_json::Value;

use crate::layout::{Layout, Problem};
use crate::names::{NodeId, SubjectName};
use crate::node::{Kind, MotionSpec, Node, RepeatSpec};
use crate::registry::SceneRegistry;
use crate::scene::Scene;

/// What a clip was made from.
struct Made {
    subject: Option<SubjectName>,
    field: Option<String>,
    to: Option<Value>,
    by: Option<Value>,
    repeat: Option<RepeatSpec>,
    alternate: bool,
}

impl Made {
    fn from_node(node: &Node) -> Self {
        Self {
            subject: node.subject.clone(),
            field: node.field.clone(),
            to: node.to.clone(),
            by: node.by.clone(),
            repeat: node.repeat,
            alternate: node.alternate,
        }
    }

    fn is_from(&self, node: &Node) -> bool {
        self.subject == node.subject
            && self.field == node.field
            && self.to == node.to
            && self.by == node.by
            && self.repeat == node.repeat
            && self.alternate == node.alternate
    }
}

struct Bound {
    clip: ClipId,
    made: Made,
    motion: Option<MotionSpec>,
    start: Duration,
    order: u64,
    /// The last update that had it.
    update: u64,
}

/// What makes a clip.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Origin {
    /// The value a field has before anything moves it is a clip too:
    /// one at the very start that takes no time.
    Stage(SubjectName, String),
    Node(NodeId),
}

/// A [`Kind::Mark`] with an [event](Node::event), and when it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub node: NodeId,
    pub at: Duration,
    pub event: String,
    pub data: Option<Value>,
}

/// A [`Timeline`] that plays a [`Scene`].
///
/// [`Self::update`] brings it up to date with a scene that has
/// changed. Only the clips of nodes that are different are touched, so
/// it goes on playing where it is.
pub struct SceneTimeline<W> {
    timeline: Timeline<W>,
    bound: HashMap<Origin, Bound>,
    layout: Layout,
    /// By time.
    marks: Vec<Mark>,
    updates: u64,
}

impl<W: 'static> Default for SceneTimeline<W> {
    fn default() -> Self {
        Self {
            timeline: Timeline::new(),
            bound: HashMap::default(),
            layout: Layout::default(),
            marks: Vec::new(),
            updates: 0,
        }
    }
}

impl<W: 'static> SceneTimeline<W> {
    pub fn new(scene: &Scene, registry: &SceneRegistry<W>) -> Self {
        let mut timeline = Self::default();
        timeline.update(scene, registry);
        timeline
    }

    /// Plays what `scene` is now. What cannot be played is left out,
    /// and is in [`Self::problems`].
    pub fn update(
        &mut self,
        scene: &Scene,
        registry: &SceneRegistry<W>,
    ) {
        self.updates += 1;
        let nodes;
        (self.layout, nodes) =
            Layout::with_nodes(scene, &registry.motions);
        let mut problems = Vec::new();
        let mut order = 0;
        for (subject, fields) in &scene.stage {
            for (field, value) in fields {
                let mut node = Node::new(Kind::Act);
                node.subject = Some(subject.clone());
                node.field = Some(field.clone());
                node.to = Some(value.clone());
                node.motion = Some(MotionSpec::Ease {
                    secs: 0.0,
                    ease: None,
                });
                let origin =
                    Origin::Stage(subject.clone(), field.clone());
                let start = Duration::ZERO;
                let result =
                    self.bind(origin, &node, start, order, registry);
                order += 1;
                if let Err(what) = result {
                    problems.push(Problem {
                        node: None,
                        what: alloc::format!(
                            "stage: {subject}: {what}"
                        ),
                    });
                }
            }
        }
        self.timeline.clear_markers();
        self.marks.clear();
        let all = core::mem::take(&mut self.layout.nodes);
        for (placed, node) in all.iter().zip(nodes) {
            if node.kind == Some(Kind::Mark) {
                self.timeline.add_marker(Marker {
                    at: placed.start,
                    name: node.name.clone(),
                    is_stop: node.stop,
                });
                if let Some(event) = &node.event {
                    self.marks.push(Mark {
                        node: placed.id.clone(),
                        at: placed.start,
                        event: event.clone(),
                        data: node.data.clone(),
                    });
                }
            }
            let is_act = node.kind == Some(Kind::Act)
                && node.subject.is_some()
                && node.field.is_some()
                && (node.to.is_some() || node.by.is_some())
                && registry
                    .motions
                    .find(node.motion.as_ref())
                    .is_ok();
            if is_act {
                let origin = Origin::Node(placed.id.clone());
                let start = placed.start;
                let result =
                    self.bind(origin, node, start, order, registry);
                if let Err(what) = result {
                    problems.push(Problem {
                        node: Some(placed.id.clone()),
                        what,
                    });
                }
            }
            order += 1;
        }
        self.marks.sort_by_key(|mark| mark.at);
        self.layout.nodes = all;
        self.layout.problems.extend(problems);
        let gone =
            self.bound.extract_if(|_, b| b.update != self.updates);
        for (_, bound) in gone {
            self.timeline.remove(bound.clip);
        }
        self.timeline.set_least_duration(self.layout.duration);
    }

    /// Makes the clip of a node what the node says.
    fn bind(
        &mut self,
        origin: Origin,
        node: &Node,
        start: Duration,
        order: u64,
        registry: &SceneRegistry<W>,
    ) -> Result<(), String> {
        let timeline = &mut self.timeline;
        if let Some(bound) = self.bound.get_mut(&origin)
            && bound.made.is_from(node)
        {
            let clip = bound.clip;
            if bound.motion != node.motion {
                let motion =
                    registry.motions.find(node.motion.as_ref())?;
                timeline.set_motion(clip, motion);
                bound.motion = node.motion.clone();
            }
            if bound.start != start {
                timeline.move_to(clip, start);
                bound.start = start;
            }
            if bound.order != order {
                timeline.set_order(clip, order);
                bound.order = order;
            }
            bound.update = self.updates;
            return Ok(());
        }
        let clips = timeline.insert(start, registry.fragment(node)?);
        let Some(&clip) = clips.first() else {
            return Ok(());
        };
        timeline.set_order(clip, order);
        let old = self.bound.insert(
            origin,
            Bound {
                clip,
                made: Made::from_node(node),
                motion: node.motion.clone(),
                start,
                order,
                update: self.updates,
            },
        );
        if let Some(old) = old {
            timeline.remove(old.clip);
        }
        Ok(())
    }

    pub fn timeline(&self) -> &Timeline<W> {
        &self.timeline
    }

    /// When every node happens.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// What of the scene is not played, and why.
    pub fn problems(&self) -> &[Problem] {
        &self.layout.problems
    }

    /// The marks that have an event, by time.
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// The marks with an event that are reached on the way from `from`
    /// to `to`, one after another. Those at `from` are not: whoever
    /// goes on from there has reached them already.
    pub fn marks_between(
        &self,
        from: Duration,
        to: Duration,
    ) -> impl Iterator<Item = &Mark> {
        let before = |at: Duration| {
            self.marks.partition_point(|mark| mark.at < at)
        };
        let until = |at: Duration| {
            self.marks.partition_point(|mark| mark.at <= at)
        };
        let is_backward = to < from;
        let mut marks = match is_backward {
            true => self.marks[before(to)..before(from)].iter(),
            false => self.marks[until(from)..until(to)].iter(),
        };
        iter::from_fn(move || match is_backward {
            true => marks.next_back(),
            false => marks.next(),
        })
    }

    /// The clip of a [`Kind::Act`].
    pub fn clip(&self, node: &NodeId) -> Option<ClipId> {
        let bound = self.bound.get(&Origin::Node(node.clone()))?;
        Some(bound.clip)
    }

    /// See [`Timeline::apply`].
    pub fn apply(&mut self, playhead: &mut Playhead, world: &mut W) {
        self.timeline.apply(playhead, world);
    }

    /// What a field is at `at`, without showing it: `None` for a
    /// subject that nothing moves or that `world` does not have.
    pub fn value_at(
        &mut self,
        subject: &SubjectName,
        field: &str,
        at: impl Into<Moment>,
        world: &W,
        registry: &SceneRegistry<W>,
    ) -> Option<Value> {
        let timeline = &mut self.timeline;
        timeline.capture(world);
        registry.value_at(timeline, subject, field, at.into())
    }
}
