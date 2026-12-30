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
/// and the end. Without a `before` there always is one, but there is
/// none between two that are the same, or between `"a"` and `"a0"`.
pub(crate) fn between(
    after: Option<&str>,
    before: Option<&str>,
) -> Option<String> {
    let digit = |text: &str, at: usize| {
        let byte = *text.as_bytes().get(at)?;
        // One that somebody typed in can have any letter.
        Some(DIGITS.partition_point(|digit| *digit < byte).min(61))
    };
    let after = after.unwrap_or_default();
    let is_digit = |letter: char| letter.is_ascii_alphanumeric();
    // Nothing is after a letter that is no digit, so it stays.
    let strange = after.rfind(|letter| !is_digit(letter));
    let end =
        strange.map_or(0, |at| after.ceil_char_boundary(at + 1));
    let (start, rest) = after.split_at(end);
    let mut before_rest = before.and_then(|b| b.strip_prefix(start));
    let mut text = String::from(start);
    for at in 0.. {
        let low = digit(rest, at);
        let high = before_rest.and_then(|before| digit(before, at));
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
            before_rest = None;
        }
    }
    let is_before = before.is_none_or(|before| *text < *before);
    (*text > *after && is_before).then_some(text)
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
            let text = between(after, before).unwrap();
            assert!(after.is_none_or(|after| after < &*text));
            assert!(before.is_none_or(|before| &*text < before));
            texts.insert(at, text);
        }
    }

    #[test]
    fn many_in_a_row_stay_short() {
        for is_last in [true, false] {
            let mut text = between(None, None).unwrap();
            for _ in 0..1000 {
                text = match is_last {
                    true => between(Some(&text), None),
                    false => between(None, Some(&text)),
                }
                .unwrap();
            }
            assert!(text.len() < 40, "{}", text.len());
        }
    }

    #[test]
    fn a_strange_text_is_no_trouble() {
        let mut strange = [
            "", "0", "00", "1", "10", "2", "é", "éa", "z!", "z",
            "-1", " ", "\u{7f}", "a", "a0", "a00", "a1", "a é", "b",
        ];
        strange.sort_unstable();
        for (nr, after) in strange.iter().enumerate() {
            let last = between(Some(after), None).unwrap();
            assert!(**after < *last, "{after:?}, {last:?}");
            // Those after it do not grow with every one.
            let many = core::iter::successors(Some(last), |last| {
                between(Some(last), None)
            });
            let last = many.take(100).last().unwrap();
            assert!(last.len() < after.len() + 5, "{last:?}");
            for before in &strange[nr..] {
                let Some(text) = between(Some(after), Some(before))
                else {
                    // No digit is before 0.
                    let more = before.strip_prefix(after).unwrap();
                    let more = more.trim_start_matches('0');
                    assert!(more < "0", "{after:?}, {before:?}");
                    continue;
                };
                let order = [after, &*text, before];
                assert!(order.is_sorted(), "{order:?}");
                assert!(order[0] != order[1] && order[1] != order[2]);
            }
        }
        assert_eq!(vec![between(None, None).unwrap()], ["V"]);
    }
}
