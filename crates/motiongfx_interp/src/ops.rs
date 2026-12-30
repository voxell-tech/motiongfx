//! Float math used by [`crate::ease`] and integer interpolation:
//! `std`'s intrinsics when available, `libm` otherwise and with the
//! feature `deterministic`. Replaces `bevy_math::ops`, which
//! pulled in `glam`/`itertools` for four functions.

#[cfg(all(feature = "std", not(feature = "deterministic")))]
#[inline]
pub fn sin(x: f32) -> f32 {
    x.sin()
}

#[cfg(any(not(feature = "std"), feature = "deterministic"))]
#[inline]
pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

#[cfg(all(feature = "std", not(feature = "deterministic")))]
#[inline]
pub fn cos(x: f32) -> f32 {
    x.cos()
}

#[cfg(any(not(feature = "std"), feature = "deterministic"))]
#[inline]
pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

#[cfg(all(feature = "std", not(feature = "deterministic")))]
#[inline]
pub fn sqrt(x: f32) -> f32 {
    x.sqrt()
}

#[cfg(any(not(feature = "std"), feature = "deterministic"))]
#[inline]
pub fn sqrt(x: f32) -> f32 {
    libm::sqrtf(x)
}

#[cfg(all(feature = "std", not(feature = "deterministic")))]
#[inline]
pub fn powf(x: f32, y: f32) -> f32 {
    x.powf(y)
}

#[cfg(any(not(feature = "std"), feature = "deterministic"))]
#[inline]
pub fn powf(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}

#[cfg(all(feature = "std", not(feature = "deterministic")))]
#[inline]
pub fn round(x: f64) -> f64 {
    x.round()
}

#[cfg(any(not(feature = "std"), feature = "deterministic"))]
#[inline]
pub fn round(x: f64) -> f64 {
    libm::round(x)
}

#[cfg(all(feature = "std", not(feature = "deterministic")))]
#[inline]
pub fn exp(x: f32) -> f32 {
    x.exp()
}

#[cfg(any(not(feature = "std"), feature = "deterministic"))]
#[inline]
pub fn exp(x: f32) -> f32 {
    libm::expf(x)
}

#[cfg(all(
    test,
    any(not(feature = "std"), feature = "deterministic")
))]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_same_everywhere() {
        let bits = [sin(1.3), cos(1.3), powf(2.0, 0.3), exp(-2.7)]
            .map(f32::to_bits);
        assert_eq!(
            bits,
            [1064741824, 1049163165, 1067292196, 1032430347]
        );
    }
}
