//! One part of an animation, as it is in a file.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::names::{NodeId, SubjectName};

/// What a node is.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Plays what is in it one after another.
    Chain,
    /// Plays what is in it together, until all of it is done.
    All,
    /// Plays what is in it together, until one of it is done.
    Any,
    /// Starts what is in it [`Node::every`] seconds after another.
    Flow,
    /// Moves a field of a subject.
    Act,
    /// Nothing for [`Node::secs`]: a rest, or the place of something
    /// still to be made.
    Pause,
    /// A named moment.
    Mark,
    /// Plays another scene: see [`Scene::expanded`].
    ///
    /// [`Scene::expanded`]: crate::scene::Scene::expanded
    Scene,
}

impl Kind {
    /// Whether other nodes can be in it.
    pub fn is_group(self) -> bool {
        matches!(
            self,
            Self::Chain | Self::All | Self::Any | Self::Flow
        )
    }

    /// The properties only some kinds have.
    fn properties(self) -> &'static [&'static str] {
        match self {
            Self::Chain | Self::All | Self::Any => &[],
            Self::Flow => &["every"],
            Self::Act => &[
                "subject",
                "field",
                "to",
                "by",
                "motion",
                "repeat",
                "alternate",
            ],
            Self::Pause => &["secs"],
            Self::Mark => &["event", "data", "stop"],
            Self::Scene => &["scene", "subject"],
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Chain => "chain",
            Self::All => "all",
            Self::Any => "any",
            Self::Flow => "flow",
            Self::Act => "act",
            Self::Pause => "pause",
            Self::Mark => "mark",
            Self::Scene => "scene",
        })
    }
}

/// How an act gets to its value. Without one it is a spring that does
/// not overshoot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(untagged, deny_unknown_fields)]
pub enum MotionSpec {
    /// A spring by its name: `"smooth"`, `"snappy"`, `"bouncy"`, or
    /// one the app has.
    Named(String),
    /// See [`Spring`](motiongfx::prelude::Spring).
    Spring {
        #[cfg_attr(
            feature = "schemars",
            schemars(extend("exclusiveMinimum" = 0))
        )]
        response: f64,
        #[cfg_attr(feature = "schemars", schemars(range(min = 0.0)))]
        damping: f64,
    },
    /// Along a curve, in a time of its own.
    Ease {
        secs: f64,
        /// Such as `"cubic.ease_in_out"`, which is what it is
        /// without.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ease: Option<String>,
    },
}

impl From<&str> for MotionSpec {
    fn from(name: &str) -> Self {
        Self::Named(name.into())
    }
}

/// How often an act plays.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum RepeatSpec {
    Times(
        #[cfg_attr(feature = "schemars", schemars(range(min = 1)))]
        u32,
    ),
    Word(Forever),
}

impl RepeatSpec {
    /// Until another act on the same field takes over.
    pub const FOREVER: Self = Self::Word(Forever::Forever);
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Forever {
    Forever,
}

/// One part of an animation.
///
/// Every property is a value of its own, so that people and agents can
/// change different ones at the same time. What comes out of that can
/// be anything: an act that both goes `to` and `by`, or a chain with a
/// `field`. So reading a node never fails. What it has that makes no
/// sense is kept in [`Self::rest`] and written back, and
/// [`Layout::problems`](crate::layout::Layout::problems) says so.
#[derive(
    Clone, Debug, Default, PartialEq, Serialize, Deserialize,
)]
#[serde(from = "Map<String, Value>", into = "Map<String, Value>")]
pub struct Node {
    pub kind: Option<Kind>,
    /// The node it is in. Without one it starts with the scene.
    pub parent: Option<NodeId>,
    /// Where it is among its siblings: they are sorted by this text.
    pub order: String,
    /// Seconds it starts later than it would, or earlier if it is
    /// negative.
    pub delay: f64,
    /// What people call it.
    pub name: Option<String>,

    pub subject: Option<SubjectName>,
    /// The field that moves, by its name in the
    /// [`SceneRegistry`](crate::registry::SceneRegistry).
    pub field: Option<String>,
    /// What the field becomes.
    pub to: Option<Value>,
    /// How much it changes, instead of `to`.
    pub by: Option<Value>,
    pub motion: Option<MotionSpec>,
    pub repeat: Option<RepeatSpec>,
    /// Whether every second time goes backward.
    pub alternate: bool,

    /// Seconds from one start to the next in a flow.
    pub every: f64,
    /// How long a pause is.
    pub secs: f64,
    /// What the app is told when a mark is reached. What it does then
    /// is up to the app: it plays a sound, or changes a slide.
    pub event: Option<String>,
    /// What it is told beside that.
    pub data: Option<Value>,
    /// Whether playing rests at a mark until someone goes on.
    pub stop: bool,

    /// The scene that is played, by its name in the app. What it moves
    /// is in [`Self::subject`], if there is one.
    pub scene: Option<String>,

    /// What is in the file and is none of the above.
    pub rest: Map<String, Value>,
}

macro_rules! properties {
    ($($name:literal $field:ident $expected:literal,)*) => {
        /// Every property and what it has to be.
        const EXPECTED: &[(&str, &str)] = &[$(($name, $expected)),*];

        impl From<Map<String, Value>> for Node {
            fn from(mut map: Map<String, Value>) -> Self {
                let mut node = Self::default();
                $(if let Some(value) = map.remove($name)
                    && !value.is_null()
                {
                    match Deserialize::deserialize(&value) {
                        Ok(value) => node.$field = value,
                        Err(_) => {
                            map.insert($name.into(), value);
                        }
                    }
                })*
                map.retain(|_, value| !value.is_null());
                node.rest = map;
                node
            }
        }

        impl Node {
            /// The names of the properties that say something.
            fn given(&self) -> impl Iterator<Item = &'static str> {
                fn is_given<T: Default + PartialEq>(value: &T) -> bool {
                    *value != T::default()
                }
                [$(($name, is_given(&self.$field))),*]
                .into_iter()
                .filter_map(|(name, is_given)| is_given.then_some(name))
            }
        }

        impl From<Node> for Map<String, Value> {
            fn from(node: Node) -> Self {
                let mut map = node.rest;
                let default = Node::default();
                $(if node.$field != default.$field
                    && let Ok(value) = serde_json::to_value(node.$field)
                {
                    map.insert($name.into(), value);
                })*
                map
            }
        }
    };
}

properties! {
    "kind" kind "one of chain, all, any, flow, act, pause, mark and \
        scene",
    "in" parent "the id of a node",
    "order" order "a text",
    "delay" delay "a number of seconds",
    "name" name "a text",
    "subject" subject "the name of a subject",
    "field" field "the name of a field",
    "to" to "a value",
    "by" by "a value",
    "motion" motion "the name of a spring, {\"response\", \"damping\"} \
        or {\"secs\", \"ease\"}",
    "repeat" repeat "a number of times or \"forever\"",
    "alternate" alternate "true or false",
    "every" every "a number of seconds",
    "secs" secs "a number of seconds",
    "event" event "the name of an event",
    "data" data "a value",
    "stop" stop "true or false",
    "scene" scene "the name of a scene",
}

impl Node {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind: Some(kind),
            ..Self::default()
        }
    }

    /// What is wrong with it by itself.
    pub(crate) fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for (name, value) in &self.rest {
            let expected =
                EXPECTED.iter().find(|(known, _)| known == name);
            problems.push(match expected {
                Some((_, expected)) => alloc::format!(
                    "`{name}` has to be {expected}, and is {value}"
                ),
                None => {
                    let known =
                        EXPECTED.iter().map(|(name, _)| *name);
                    let hint = closest(name, known);
                    alloc::format!("there is no `{name}`{hint}")
                }
            });
        }
        let Some(kind) = self.kind else {
            if !self.rest.contains_key("kind") {
                problems.push(alloc::format!(
                    "it has no `kind`, which is {}",
                    EXPECTED[0].1
                ));
            }
            return problems;
        };
        const COMMON: [&str; 5] =
            ["kind", "in", "order", "delay", "name"];
        for name in self.given() {
            let is_used = COMMON.contains(&name)
                || kind.properties().contains(&name);
            if !is_used {
                problems.push(alloc::format!(
                    "`{name}` has no effect in a node of kind {kind}"
                ));
            }
        }
        let is_pause = kind == Kind::Pause;
        let is_flow = kind == Kind::Flow;
        for (name, is_used, secs) in [
            ("secs", is_pause, self.secs),
            ("every", is_flow, self.every),
        ] {
            if is_used && secs < 0.0 {
                problems.push(alloc::format!(
                    "`{name}` cannot be negative, and is {secs}"
                ));
            }
        }
        if kind == Kind::Scene && self.scene.is_none() {
            problems.push("it has no `scene`".to_string());
        }
        if kind == Kind::Mark
            && self.data.is_some()
            && self.event.is_none()
        {
            problems.push(
                "`data` has no effect without an `event`".to_string(),
            );
        }
        if kind == Kind::Act {
            if self.repeat == Some(RepeatSpec::Times(0)) {
                problems.push(
                    "`repeat` has to be 1 or more, and is 0: it \
                     plays once"
                        .to_string(),
                );
            }
            if let Some(MotionSpec::Spring { response, damping }) =
                &self.motion
                && !(*response > 0.0 && *damping >= 0.0)
            {
                problems.push(alloc::format!(
                    "the `response` of a spring has to be more than \
                     0, and its `damping` cannot be negative: they \
                     are {response} and {damping}"
                ));
            }
            if self.subject.is_none() {
                problems.push("it has no `subject`".to_string());
            }
            if self.field.is_none() {
                problems.push("it has no `field`".to_string());
            }
            match (&self.to, &self.by) {
                (Some(_), Some(_)) => problems.push(
                    "it has a `to` and a `by`: only `to` is used"
                        .to_string(),
                ),
                (None, None) => problems
                    .push("it has neither `to` nor `by`".to_string()),
                _ => {}
            }
        }
        problems
    }
}

/// What to say after a name that is not there: the one that was meant,
/// or a few there are.
pub(crate) fn closest<'a>(
    name: &str,
    known: impl Iterator<Item = &'a str>,
) -> String {
    let mut known = known
        .map(|other| (distance(name, other), other))
        .collect::<Vec<_>>();
    known.sort_unstable();
    match &known[..] {
        [] => ": none are registered".to_string(),
        [(distance, other), ..]
            if *distance <= 1 + name.len() / 4 =>
        {
            alloc::format!(": did you mean `{other}`?")
        }
        _ => {
            let mut names = known
                .iter()
                .map(|(_, other)| *other)
                .take(12)
                .collect::<Vec<_>>();
            names.sort_unstable();
            let more = if known.len() > names.len() {
                ", …"
            } else {
                ""
            };
            alloc::format!(": there are {}{more}", names.join(", "))
        }
    }
}

/// How many letters are others.
fn distance(a: &str, b: &str) -> usize {
    let lower = |text: &str| {
        text.chars()
            .map(|letter| letter.to_ascii_lowercase())
            .collect::<Vec<_>>()
    };
    let (a, b) = (lower(a), lower(b));
    let mut row = (0..=b.len()).collect::<Vec<_>>();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let replaced = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = replaced.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}
