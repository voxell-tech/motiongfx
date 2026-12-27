//! Where a node is among its siblings: a text between the texts of its
//! neighbours.
//!
//! A list of children would be one value that two people cannot change
//! at once. With this, putting a node somewhere writes that node and
//! no other.

use alloc::string::String;

const DIGITS: &[u8; 62] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const MIDDLE: usize = 31;

/// A text after `after` and before `before`, `None` being the start
/// and the end.
pub(crate) fn between(
    after: Option<&str>,
    before: Option<&str>,
) -> String {
    let digit = |text: &str, at: usize| {
        let byte = *text.as_bytes().get(at)?;
        // One that somebody typed in can have any letter.
        Some(DIGITS.partition_point(|digit| *digit < byte).min(61))
    };
    let after = after.unwrap_or_default();
    let mut before = before;
    let mut text = String::new();
    for at in 0.. {
        let low = digit(after, at);
        let high = before.and_then(|before| digit(before, at));
        let next = match (low, high) {
            (None, None) => Some(MIDDLE),
            (None, Some(high)) if high > 1 => Some(high - 1),
            // Goes on after the last one for long before it grows.
            (Some(low), None) if low < 61 => Some(low + 1),
            (Some(low), Some(high)) if high > low + 1 => {
                Some(low.midpoint(high))
            }
            _ => None,
        };
        if let Some(next) = next {
            text.push(char::from(DIGITS[next]));
            break;
        }
        let low = low.unwrap_or(0);
        text.push(char::from(DIGITS[low]));
        if high != Some(low) {
            before = None;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn there_is_always_room() {
        // Anywhere among them, in an order that has no pattern.
        let mut texts = Vec::<String>::new();
        let mut random = 7_usize;
        for _ in 0..3000 {
            random = random.wrapping_mul(1_103_515_245) + 12_345;
            let at = (random >> 16) % (texts.len() + 1);
            let after = at.checked_sub(1).map(|at| &*texts[at]);
            let before = texts.get(at).map(|text| &**text);
            let text = between(after, before);
            assert!(after.is_none_or(|after| after < &*text));
            assert!(before.is_none_or(|before| &*text < before));
            texts.insert(at, text);
        }
    }

    #[test]
    fn many_in_a_row_stay_short() {
        for is_last in [true, false] {
            let mut text = between(None, None);
            for _ in 0..1000 {
                text = match is_last {
                    true => between(Some(&text), None),
                    false => between(None, Some(&text)),
                };
            }
            assert!(text.len() < 40, "{}", text.len());
        }
    }

    #[test]
    fn a_strange_text_is_no_trouble() {
        let strange = ["", "0", "00", "é", "z!", "\u{7f}", "a", "a0"];
        for after in strange {
            for before in strange {
                assert!(
                    !between(Some(after), Some(before)).is_empty()
                );
            }
        }
        assert_eq!(vec![between(None, None)], ["V"]);
    }
}
