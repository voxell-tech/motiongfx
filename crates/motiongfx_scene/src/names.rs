//! What a scene calls things.

use alloc::string::String;
use alloc::sync::Arc;
use core::borrow::Borrow;
use core::fmt;
use core::ops::Deref;

use hashbrown::HashSet;
use serde::{Deserialize, Serialize};

macro_rules! name {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Clone,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            Serialize,
            Deserialize,
        )]
        #[serde(from = "String", into = "String")]
        pub struct $name(Arc<str>);

        impl From<&str> for $name {
            fn from(name: &str) -> Self {
                Self(name.into())
            }
        }

        impl From<String> for $name {
            fn from(name: String) -> Self {
                Self(name.into())
            }
        }

        impl From<$name> for String {
            fn from(name: $name) -> Self {
                (&*name.0).into()
            }
        }

        impl Deref for $name {
            type Target = str;

            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        #[cfg(feature = "schemars")]
        impl schemars::JsonSchema for $name {
            fn schema_name() -> alloc::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(
                generator: &mut schemars::SchemaGenerator,
            ) -> schemars::Schema {
                String::json_schema(generator)
            }

            fn inline_schema() -> bool {
                true
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Debug::fmt(&self.0, f)
            }
        }
    };
}

name! {
    /// Identifies a node of a scene, for as long as it is there.
    NodeId
}

name! {
    /// What a scene calls a thing it moves. A backend finds the thing
    /// by it, with a `SubjectSource<SubjectName, S>`.
    SubjectName
}

/// Makes ids for nodes that come without one.
///
/// Two peers that add a node at the same moment must not call it the
/// same, or the two become one. So each needs a number of its own.
#[derive(Clone, Debug)]
pub struct Ids {
    peer: u64,
    next: u64,
}

impl Ids {
    /// `peer` is a number no other session has: a random one will do.
    pub const fn new(peer: u64) -> Self {
        Self { peer, next: 0 }
    }

    /// The next id that is not in `taken`.
    pub(crate) fn make(
        &mut self,
        is_taken: impl Fn(&NodeId) -> bool,
        taken: &HashSet<NodeId>,
    ) -> NodeId {
        loop {
            self.next += 1;
            let id = NodeId::from(id_of(self.peer, self.next));
            if !is_taken(&id) && !taken.contains(&id) {
                return id;
            }
        }
    }
}

/// Eight letters and digits out of both numbers.
fn id_of(peer: u64, nr: u64) -> String {
    const DIGITS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mix = |mut x: u64| {
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    };
    let mut bits = mix(mix(peer ^ 0x9e37_79b9_7f4a_7c15) ^ nr);
    let mut id = String::new();
    for _ in 0..8 {
        id.push(char::from(DIGITS[(bits % 32) as usize]));
        bits /= 32;
    }
    id
}
