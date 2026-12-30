//! Damped springs, as a function of time: where one is after any time,
//! without stepping through the time before it.

use core::time::Duration;

use crate::ops::{cos, exp, sin, sqrt};

/// How much of the distance is left when a spring counts as settled.
const REST: f32 = 0.001;

/// A spring that pulls a value to its target.
///
/// It has no duration of its own to choose: it settles in the time its
/// two numbers say, and it can start at any speed, so one motion can
/// take over from another without a jolt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    /// How quickly it answers: the seconds one swing would take with
    /// no damping.
    pub response: f32,
    /// How much it is held back: at 1 and above it does not overshoot,
    /// below 1 it swings past its target and back.
    pub damping: f32,
}

/// Numbers can come from a file, and none may take forever or panic.
fn within(value: f32, least: f32, most: f32) -> f32 {
    if value.is_nan() {
        most
    } else {
        value.clamp(least, most)
    }
}

impl Spring {
    /// Goes to its target and stops there, without overshooting.
    pub const SMOOTH: Self = Self::new(0.5, 1.0);
    /// Quicker, with a barely visible overshoot.
    pub const SNAPPY: Self = Self::new(0.35, 0.85);
    /// Swings past its target.
    pub const BOUNCY: Self = Self::new(0.5, 0.6);

    pub const fn new(response: f32, damping: f32) -> Self {
        Self { response, damping }
    }

    /// Its undamped speed, in radians per second.
    fn frequency(&self) -> f32 {
        core::f32::consts::TAU / within(self.response, 1e-3, 1e3)
    }

    fn damping(&self) -> f32 {
        within(self.damping, 0.05, 20.0)
    }

    /// The time it takes to settle, whatever the distance.
    pub fn duration(&self) -> Duration {
        let damping = self.damping();
        // The slowest part of it decays as `exp(-rate * t)`.
        let rate = if damping < 1.0 {
            damping
        } else {
            damping - sqrt(damping * damping - 1.0)
        };
        // Near critical damping the decay has a factor that grows with
        // time, which costs it a little longer.
        let decays = if (damping - 1.0).abs() < 0.2 {
            9.3
        } else {
            7.0
        };
        debug_assert!(exp(-decays) <= REST);
        Duration::from_secs_f32(decays / (rate * self.frequency()))
    }

    /// The seconds [`Self::weights`] measures a speed over.
    pub fn lead_secs(&self) -> f32 {
        2.0 / self.frequency()
    }

    /// What a spring holds after `secs`, as shares of two points:
    /// where it started, and where its speed at the start would have
    /// taken it, in [`Self::lead_secs`], from there. The rest is its
    /// target's share.
    pub fn weights(&self, secs: f32) -> (f32, f32) {
        let (speed, damping) = (self.frequency(), self.damping());
        let t = speed * secs.max(0.0);
        // `kept`: of the distance, from rest. `pushed`: how far a
        // speed of 1 per radian carries it.
        let (kept, pushed) = if (damping - 1.0).abs() < 1e-3 {
            let decay = exp(-t);
            (decay * (1.0 + t), decay * t)
        } else if damping < 1.0 {
            let swing = sqrt(1.0 - damping * damping);
            let decay = exp(-damping * t);
            let (sin, cos) = (sin(swing * t), cos(swing * t));
            let pushed = decay * sin / swing;
            (decay * cos + damping * pushed, pushed)
        } else {
            let spread = sqrt(damping * damping - 1.0);
            let slow = exp((spread - damping) * t);
            let fast = exp(-(spread + damping) * t);
            let pushed = (slow - fast) / (2.0 * spread);
            let kept = ((damping + spread) * slow
                + (spread - damping) * fast)
                / (2.0 * spread);
            (kept, pushed)
        };
        // The lead is two radians away, so its share is half of it.
        let lead = pushed * 0.5;
        (kept - lead, lead)
    }
}

impl Default for Spring {
    fn default() -> Self {
        Self::SMOOTH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value at `secs` of a spring from `from` to 0, which starts
    /// at `speed` per second.
    fn at(spring: Spring, from: f32, speed: f32, secs: f32) -> f32 {
        let (start, lead) = spring.weights(secs);
        start * from + lead * (from + speed * spring.lead_secs())
    }

    const ALL: [Spring; 5] = [
        Spring::SMOOTH,
        Spring::SNAPPY,
        Spring::BOUNCY,
        Spring::new(0.4, 0.2),
        Spring::new(0.4, 2.0),
    ];

    /// The closed form against stepping through the same spring.
    #[test]
    fn it_is_where_stepping_through_it_arrives() {
        for spring in ALL {
            let (mut x, mut v) = (10.0_f64, -35.0_f64);
            let speed = f64::from(spring.frequency());
            let steps = 40_000;
            let dt = 0.4 / f64::from(steps);
            for _ in 0..steps {
                let pull = -speed * speed * x
                    - 2.0 * f64::from(spring.damping) * speed * v;
                v += pull * dt;
                x += v * dt;
            }
            let now = at(spring, 10.0, -35.0, 0.4);
            assert!(
                (f64::from(now) - x).abs() < 0.01,
                "{spring:?}: {now} is not {x}"
            );
        }
    }

    #[test]
    fn it_starts_where_and_as_fast_as_it_was_going() {
        for spring in ALL {
            assert!((at(spring, 3.0, 50.0, 0.0) - 3.0).abs() < 1e-5);
            let h = 1e-4;
            let speed = (at(spring, 3.0, 50.0, h) - 3.0) / h;
            assert!(
                (speed - 50.0).abs() < 1.0,
                "{spring:?}: {speed}"
            );
        }
    }

    #[test]
    fn it_has_settled_when_it_says_so() {
        for spring in ALL {
            let secs = spring.duration().as_secs_f32();
            for late in [secs, secs * 1.3] {
                let left = at(spring, 1.0, 0.0, late).abs();
                assert!(left < 2.0 * REST, "{spring:?}: {left}");
            }
        }
    }

    #[test]
    fn no_number_takes_forever() {
        for wild in [0.0, -1.0, f32::INFINITY, f32::NAN, f32::MAX] {
            for spring in
                [Spring::new(wild, 1.0), Spring::new(1.0, wild)]
            {
                assert!(!spring.duration().is_zero());
                let (first, lead) = spring.weights(0.5);
                assert!(first.is_finite() && lead.is_finite());
            }
        }
    }
}
