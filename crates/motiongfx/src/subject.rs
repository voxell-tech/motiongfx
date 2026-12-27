//! What tells one animated thing from another.

use core::fmt::Debug;
use core::hash::Hash;

use crate::ThreadSafe;

/// Identifies a subject, whatever a backend names its things by: an
/// entity, an index, a name.
pub trait SubjectId: ThreadSafe + Debug + Clone + Eq + Hash {}

impl<T> SubjectId for T where T: ThreadSafe + Debug + Clone + Eq + Hash
{}
