//! Random runs.

use std::panic;

pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        let mut random =
            Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        random.below(1);
        random
    }

    pub fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % end as u64) as usize
    }

    pub fn pick<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())].clone()
    }
}

/// Goes through `count` seeds, or through `SEEDS` of them from
/// `FIRST_SEED` on, and shows the shortest of what `check` panics
/// with.
pub fn check_seeds(count: u64, check: fn(u64)) {
    let read = |name: &str| std::env::var(name).ok()?.parse().ok();
    let first = read("FIRST_SEED").unwrap_or(1);
    let count = read("SEEDS").unwrap_or(count);
    panic::set_hook(Box::new(|_| {}));
    let mut wrong = Vec::new();
    for seed in first..first + count {
        if let Err(error) = panic::catch_unwind(|| check(seed)) {
            let what = match error.downcast::<String>() {
                Ok(what) => *what,
                Err(error) => match error.downcast::<&str>() {
                    Ok(what) => what.to_string(),
                    Err(_) => "something".into(),
                },
            };
            wrong.push(format!("seed {seed}: {what}"));
        }
    }
    let _ = panic::take_hook();
    wrong.sort_by_key(String::len);
    let count = wrong.len();
    wrong.truncate(3);
    assert_eq!(count, 0, "{}", wrong.join("\n\n"));
}
