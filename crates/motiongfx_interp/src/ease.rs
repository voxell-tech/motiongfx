use core::f32::consts::PI;

use crate::ops::*;

/// What a curve is: `0.0` at the start, `1.0` at the end.
pub type EaseFn = fn(f32) -> f32;

pub fn linear(t: f32) -> f32 {
    t
}

// Easing taken from https://easings.net/

const C1: f32 = 1.70158;
const C2: f32 = C1 * 1.525;
const C3: f32 = C1 + 1.0;
const C4: f32 = PI * 2.0 / 3.0;
const C5: f32 = PI * 2.0 / 4.5;

pub mod sine {
    use super::*;

    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        1.0 - cos(t * PI * 0.5)
    }

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        sin(t * PI * 0.5)
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        -(cos(PI * t) - 1.0) * 0.5
    }
}

pub mod quad {
    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        t * t
    }

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        let t = 1.0 - t;
        1.0 - t * t
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        if t < 0.5 {
            2.0 * t * t
        } else {
            let t = 1.0 - t;
            1.0 - t * t * 2.0
        }
    }
}

pub mod cubic {
    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        t * t * t
    }

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        let t = 1.0 - t;
        1.0 - t * t * t
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        if t < 0.5 {
            4.0 * t * t * t
        } else {
            let t = 1.0 - t;
            1.0 - t * t * t * 4.0
        }
    }
}

pub mod quart {
    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        t * t * t * t
    }

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        let t = 1.0 - t;
        1.0 - t * t * t * t
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        if t < 0.5 {
            8.0 * t * t * t * t
        } else {
            let t = 1.0 - t;
            1.0 - t * t * t * t * 8.0
        }
    }
}

pub mod quint {
    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        t * t * t * t * t
    }

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        let t = 1.0 - t;
        1.0 - t * t * t * t * t
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        if t < 0.5 {
            16.0 * t * t * t * t * t
        } else {
            let t = 1.0 - t;
            1.0 - t * t * t * t * t * 16.0
        }
    }
}

pub mod expo {
    use super::*;

    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        if t == 0.0 {
            0.0
        } else {
            powf(2.0, 10.0 * t - 10.0)
        }
    }

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        if t == 1.0 {
            1.0
        } else {
            1.0 - powf(2.0, -10.0 * t)
        }
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        if t == 0.0 {
            0.0
        } else if t == 1.0 {
            1.0
        } else if t < 0.5 {
            powf(2.0, 20.0 * t - 10.0) * 0.5
        } else {
            (2.0 - powf(2.0, -20.0 * t + 10.0)) * 0.5
        }
    }
}

pub mod circ {
    use super::*;

    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        1.0 - sqrt(1.0 - t * t)
    }

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        let t = t - 1.0;
        sqrt(1.0 - t * t)
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        if t < 0.5 {
            let t = 2.0 * t;
            (1.0 - sqrt(1.0 - t * t)) * 0.5
        } else {
            let t = 1.0 - t;
            (sqrt(1.0 - t * t * 4.0) + 1.0) * 0.5
        }
    }
}

pub mod back {
    use super::*;

    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        C3 * t * t * t - C1 * t * t
    }

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        let t = t - 1.0;
        1.0 + C3 * t * t * t + C1 * t * t
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        if t < 0.5 {
            let t = 2.0 * t;
            (t * t * ((C2 + 1.0) * t - C2)) * 0.5
        } else {
            let t = 2.0 * t - 2.0;
            (t * t * ((C2 + 1.0) * t + C2) + 2.0) * 0.5
        }
    }
}

pub mod elastic {
    use super::*;

    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        if t == 0.0 {
            0.0
        } else if t == 1.0 {
            1.0
        } else {
            let t = 10.0 * t;
            -powf(2.0, t - 10.0) * sin((t - 10.75) * C4)
        }
    }

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        if t == 0.0 {
            0.0
        } else if t == 1.0 {
            1.0
        } else {
            let t = 10.0 * t;
            powf(2.0, -t) * sin((t - 0.75) * C4) + 1.0
        }
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        if t == 0.0 {
            0.0
        } else if t == 1.0 {
            1.0
        } else {
            let t20 = 20.0 * t;
            if t < 0.5 {
                -powf(2.0, t20 - 10.0)
                    * sin((t20 - 11.125) * C5)
                    * 0.5
            } else {
                powf(2.0, -t20 + 10.0)
                    * sin((t20 - 11.125) * C5)
                    * 0.5
                    + 1.0
            }
        }
    }
}

/// A ball dropped onto the target: it lands, rebounds in smaller and
/// smaller hops, and comes to rest (Robert Penner's bounce).
pub mod bounce {
    /// The bounce's stiffness and the share of the curve each hop
    /// takes (Penner's constants).
    const STIFFNESS: f32 = 7.5625;
    const HOP_SHARE: f32 = 2.75;

    #[inline]
    pub fn ease_out(t: f32) -> f32 {
        if t < 1.0 / HOP_SHARE {
            STIFFNESS * t * t
        } else if t < 2.0 / HOP_SHARE {
            let t = t - 1.5 / HOP_SHARE;
            STIFFNESS * t * t + 0.75
        } else if t < 2.5 / HOP_SHARE {
            let t = t - 2.25 / HOP_SHARE;
            STIFFNESS * t * t + 0.9375
        } else {
            let t = t - 2.625 / HOP_SHARE;
            STIFFNESS * t * t + 0.984375
        }
    }

    #[inline]
    pub fn ease_in(t: f32) -> f32 {
        1.0 - ease_out(1.0 - t)
    }

    #[inline]
    pub fn ease_in_out(t: f32) -> f32 {
        if t < 0.5 {
            (1.0 - ease_out(1.0 - 2.0 * t)) * 0.5
        } else {
            (1.0 + ease_out(2.0 * t - 1.0)) * 0.5
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn starts_and_rests_on_its_ends() {
            for ease in [ease_in, ease_out, ease_in_out] {
                assert!(ease(0.0).abs() < 1e-5);
                assert!((ease(1.0) - 1.0).abs() < 1e-5);
            }
            // The first landing, at 1/2.75 of the way, reaches the target.
            assert!((ease_out(1.0 / HOP_SHARE) - 1.0).abs() < 1e-5);
        }
    }
}
