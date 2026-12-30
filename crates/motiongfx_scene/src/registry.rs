//! The fields a scene can name, and what they are in the code.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;

use motiongfx::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::motions::Motions;
use crate::names::SubjectName;
use crate::node::{Node, RepeatSpec, closest};

/// How a field moves.
pub struct Field<S, T> {
    path: Path<S, T>,
    interp: InterpFn<T>,
    by: Option<fn(&T, &T) -> T>,
}

impl<S, T> Field<S, T> {
    /// One that goes through what is in between.
    pub fn new<M>(path: Path<S, T>) -> Self
    where
        T: Interpolation<M>,
    {
        Self::with(path, T::interp)
    }

    /// One that has nothing in between: it changes at the end of an
    /// act.
    pub fn step(path: Path<S, T>) -> Self
    where
        T: Clone,
    {
        Self::with(path, |first, last, t| {
            if t < 1.0 { first.clone() } else { last.clone() }
        })
    }

    pub fn with(path: Path<S, T>, interp: InterpFn<T>) -> Self {
        Self {
            path,
            interp,
            by: None,
        }
    }

    /// Lets acts change it `by` something: `by` is given what it is
    /// and what is in the scene.
    pub fn with_by(mut self, by: fn(&T, &T) -> T) -> Self {
        self.by = Some(by);
        self
    }

    /// Lets acts change it `by` something, which is added.
    pub fn additive(self) -> Self
    where
        T: Clone + core::ops::Add<Output = T>,
    {
        self.with_by(|first, by| first.clone() + by.clone())
    }
}

type MakeFn<W> = dyn Fn(&Node, Motion) -> Result<Fragment<W>, String>
    + Send
    + Sync;
type ReadFn<W> = dyn Fn(&mut Timeline<W>, &SubjectName, Moment) -> Option<Value>
    + Send
    + Sync;

/// A [`Field`], whatever its types.
struct Entry<W> {
    make: Box<MakeFn<W>>,
    read: Box<ReadFn<W>>,
}

/// What the names in a scene mean: the fields that can move and the
/// [`Motions`]. An app fills it once.
pub struct SceneRegistry<W> {
    fields: BTreeMap<String, Entry<W>>,
    pub motions: Motions,
}

impl<W> Default for SceneRegistry<W> {
    fn default() -> Self {
        Self {
            fields: BTreeMap::new(),
            motions: Motions::default(),
        }
    }
}

impl<W: 'static> SceneRegistry<W> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lets scenes move `field` by calling it `name`. Its values are
    /// in the scene as `T` is in a file.
    pub fn add_field<S, T>(
        &mut self,
        name: impl Into<String>,
        field: Field<S, T>,
    ) -> &mut Self
    where
        W: SubjectSource<SubjectName, S>,
        S: Clone + ThreadSafe,
        T: Clone + Serialize + DeserializeOwned + ThreadSafe,
    {
        self.add_field_as(name, field, |value: T| value, T::clone)
    }

    /// Like [`Self::add_field`], with values that are written as `V`:
    /// as what people and agents would write.
    pub fn add_field_as<S, T, V>(
        &mut self,
        name: impl Into<String>,
        field: Field<S, T>,
        read: fn(V) -> T,
        write: fn(&T) -> V,
    ) -> &mut Self
    where
        W: SubjectSource<SubjectName, S>,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
        V: Serialize + DeserializeOwned + 'static,
    {
        let path = field.path;
        let entry = Entry {
            make: Box::new(move |node, motion| {
                make(&field, read, node, motion)
            }),
            read: Box::new(move |timeline, subject, at| {
                let source: S = timeline.source_at(subject, at)?;
                let value = write(path.lens.get_ref(&source));
                serde_json::to_value(value).ok()
            }),
        };
        self.fields.insert(name.into(), entry);
        self
    }

    /// The names of the fields.
    pub fn fields(&self) -> impl Iterator<Item = &str> {
        self.fields.keys().map(|name| &**name)
    }

    fn entry(&self, name: &str) -> Result<&Entry<W>, String> {
        self.fields.get(name).ok_or_else(|| {
            let hint = closest(name, self.fields());
            alloc::format!("there is no field `{name}`{hint}")
        })
    }

    /// The fragment of a [`Kind::Act`](crate::node::Kind::Act), or why
    /// there is none.
    pub(crate) fn fragment(
        &self,
        node: &Node,
    ) -> Result<Fragment<W>, String> {
        let name = node.field.as_deref().unwrap_or_default();
        let motion = self.motions.find(node.motion.as_ref())?;
        (self.entry(name)?.make)(node, motion)
    }

    /// What `timeline` makes of a field at `at`, `None` for what it
    /// does not move.
    pub(crate) fn value_at(
        &self,
        timeline: &mut Timeline<W>,
        subject: &SubjectName,
        field: &str,
        at: Moment,
    ) -> Option<Value> {
        let entry = self.fields.get(field)?;
        (entry.read)(timeline, subject, at)
    }
}

fn has_lost_number(value: &Value, back: &Value) -> bool {
    match (value, back) {
        (Value::Number(_), Value::Null) => true,
        (Value::Array(all), Value::Array(back)) => {
            all.iter().zip(back).any(|(a, b)| has_lost_number(a, b))
        }
        (Value::Object(all), Value::Object(back)) => {
            all.iter().any(|(name, value)| {
                back.get(name)
                    .is_some_and(|back| has_lost_number(value, back))
            })
        }
        _ => false,
    }
}

fn make<W, S, T, V>(
    field: &Field<S, T>,
    read: fn(V) -> T,
    node: &Node,
    motion: Motion,
) -> Result<Fragment<W>, String>
where
    W: SubjectSource<SubjectName, S> + 'static,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
    V: Serialize + DeserializeOwned,
{
    let Field { path, interp, by } = *field;
    let field = node.field.as_deref().unwrap_or_default();
    let subject = node.subject.clone().unwrap_or_else(|| "".into());
    let parse = |value: &Value| {
        let read_value = V::deserialize(value).map_err(|error| {
            alloc::format!(
                "{value} is not a value of {field}: {error}"
            )
        })?;
        // A number that the field has no room for is infinite there,
        // which is written as `null`.
        let back = serde_json::to_value(&read_value);
        if back.is_ok_and(|back| has_lost_number(value, &back)) {
            return Err(alloc::format!(
                "{value} has a number that is too big for {field}"
            ));
        }
        Ok(read(read_value))
    };
    let mut repeat = match node.repeat {
        Some(RepeatSpec::Times(times)) => Repeat::times(times),
        Some(RepeatSpec::Word(_)) => Repeat::forever(),
        None => Repeat::ONCE,
    };
    repeat.is_alternating = node.alternate;
    match (&node.to, &node.by, by) {
        (Some(value), ..) => {
            Ok(act_with(subject, path, to(parse(value)?), interp)
                .with_repeat(repeat)
                .with_motion(motion))
        }
        (None, Some(value), Some(add)) => {
            let value = parse(value)?;
            let action = move |first: &T| add(first, &value);
            Ok(act_with(subject, path, action, interp)
                .with_repeat(repeat)
                .with_motion(motion))
        }
        (None, Some(_), None) => Err(alloc::format!(
            "{field} cannot change `by` something: say what it goes `to`"
        )),
        (None, None, _) => Err("it has neither `to` nor `by`".into()),
    }
}
