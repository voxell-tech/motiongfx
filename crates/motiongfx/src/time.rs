//! Time conversion helpers.
//!
//! Timing is stored as [`Duration`], which adds up exactly. Float
//! seconds are not associative, so a fragment's duration and its last
//! clip's end would drift apart by a few ULPs.

use core::time::Duration;

/// Whole seconds as a [`Duration`].
#[inline]
#[must_use]
pub const fn s(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

/// Whole centiseconds (hundredths of a second) as a [`Duration`].
#[inline]
#[must_use]
pub const fn cs(centis: u64) -> Duration {
    Duration::from_millis(centis.saturating_mul(10))
}

/// Whole milliseconds as a [`Duration`].
#[inline]
#[must_use]
pub const fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Whole nanoseconds as a [`Duration`].
#[inline]
#[must_use]
pub const fn ns(nanos: u64) -> Duration {
    Duration::from_nanos(nanos)
}

/// `None` for what is centuries long. 64 bits are much quicker than
/// the 128 of [`Duration::as_nanos`] to divide and to convert.
pub(crate) fn nanos(time: Duration) -> Option<u64> {
    let secs = time.as_secs().checked_mul(1_000_000_000)?;
    secs.checked_add(time.subsec_nanos().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_helpers_agree_with_duration_constructors() {
        assert_eq!(s(2), ms(2_000));
        assert_eq!(cs(150), ms(1_500));
        assert_eq!(ms(1), ns(1_000_000));
        assert_eq!(cs(u64::MAX), Duration::from_millis(u64::MAX));
    }
}
