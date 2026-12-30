//! The springs and curves a scene can name.

use alloc::collections::BTreeMap;
use alloc::string::String;
use core::time::Duration;

use motiongfx::prelude::*;

use crate::node::{MotionSpec, closest};

/// The springs and curves a scene can name. By default all there are:
/// `"smooth"`, `"snappy"` and `"bouncy"`, and the curves as they are
/// called in [`ease`], such as `"linear"` and `"cubic.ease_in_out"`.
#[derive(Clone, Debug)]
pub struct Motions {
    springs: BTreeMap<String, Spring>,
    eases: BTreeMap<String, EaseFn>,
}

impl Default for Motions {
    fn default() -> Self {
        let mut eases = BTreeMap::new();
        eases.insert("linear".into(), ease::linear as EaseFn);
        macro_rules! add {
            ($($family:ident)*) => {
                for (family, [slow, fast, both]) in [$((
                    stringify!($family),
                    [
                        ease::$family::ease_in as EaseFn,
                        ease::$family::ease_out,
                        ease::$family::ease_in_out,
                    ],
                )),*] {
                    let name = |curve| alloc::format!("{family}.{curve}");
                    eases.insert(name("ease_in"), slow);
                    eases.insert(name("ease_out"), fast);
                    eases.insert(name("ease_in_out"), both);
                }
            };
        }
        add!(sine quad cubic quart quint expo circ back elastic bounce);
        let springs = [
            ("smooth", Spring::SMOOTH),
            ("snappy", Spring::SNAPPY),
            ("bouncy", Spring::BOUNCY),
        ];
        Self {
            springs: springs.map(|(n, s)| (n.into(), s)).into(),
            eases,
        }
    }
}

impl Motions {
    pub fn add_spring(
        &mut self,
        name: impl Into<String>,
        spring: Spring,
    ) -> &mut Self {
        self.springs.insert(name.into(), spring);
        self
    }

    pub fn add_ease(
        &mut self,
        name: impl Into<String>,
        ease: EaseFn,
    ) -> &mut Self {
        self.eases.insert(name.into(), ease);
        self
    }

    pub fn springs(&self) -> &BTreeMap<String, Spring> {
        &self.springs
    }

    pub fn eases(&self) -> &BTreeMap<String, EaseFn> {
        &self.eases
    }

    /// What `spec` says, or why it says nothing.
    pub fn find(
        &self,
        spec: Option<&MotionSpec>,
    ) -> Result<Motion, String> {
        Ok(match spec {
            None => Motion::Spring(Spring::SMOOTH),
            Some(MotionSpec::Named(name)) => {
                match self.springs.get(name) {
                    Some(spring) => Motion::Spring(*spring),
                    None if self.eases.contains_key(name) => {
                        return Err(alloc::format!(
                            "the curve {name} needs a time: \
                             {{\"secs\": 1, \"ease\": \"{name}\"}}"
                        ));
                    }
                    None => {
                        let names = self.springs.keys();
                        let hint =
                            closest(name, names.map(|name| &**name));
                        return Err(alloc::format!(
                            "there is no spring `{name}`{hint}"
                        ));
                    }
                }
            }
            Some(MotionSpec::Spring { response, damping }) => {
                Motion::Spring(Spring::new(
                    *response as f32,
                    *damping as f32,
                ))
            }
            Some(MotionSpec::Ease { secs, ease }) => {
                let name =
                    ease.as_deref().unwrap_or("cubic.ease_in_out");
                let Some(ease) = self.eases.get(name) else {
                    let names = self.eases.keys();
                    let hint =
                        closest(name, names.map(|name| &**name));
                    return Err(alloc::format!(
                        "there is no curve `{name}`{hint}"
                    ));
                };
                let Ok(duration) = Duration::try_from_secs_f64(*secs)
                else {
                    return Err(alloc::format!(
                        "{secs} seconds is no time to move in"
                    ));
                };
                Motion::Ease {
                    duration,
                    ease: *ease,
                }
            }
        })
    }
}
