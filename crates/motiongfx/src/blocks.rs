//! A value for each of many things, and one for every 64 of them that
//! says enough about all of these to pass over them.

use alloc::vec::Vec;

/// What two things are together.
pub(crate) trait Merge: Copy + PartialEq {
    /// What nothing is.
    const NOTHING: Self;

    fn merge(self, other: Self) -> Self;

    /// Whether `all`, which it is a part of, can be another without it.
    fn has_effect(self, all: Self) -> bool;
}

const SIZE: usize = 64;

/// Things are never taken away: one that is gone is
/// [`Merge::NOTHING`].
pub(crate) struct Blocks<T> {
    /// Every 64 come after what they are together.
    all: Vec<T>,
}

impl<T> Default for Blocks<T> {
    fn default() -> Self {
        Self { all: Vec::new() }
    }
}

fn place(nr: usize) -> usize {
    nr + nr / SIZE + 1
}

fn merged<T: Merge>(values: &[T]) -> T {
    values.iter().fold(T::NOTHING, |all, one| all.merge(*one))
}

impl<T: Merge> Blocks<T> {
    pub fn len(&self) -> usize {
        self.all.len() - self.all.len().div_ceil(SIZE + 1)
    }

    pub fn push(&mut self, value: T) {
        if self.all.len().is_multiple_of(SIZE + 1) {
            self.all.push(T::NOTHING);
        }
        self.all.push(T::NOTHING);
        self.set(self.len() - 1, value);
    }

    /// Makes them `count` times `value`.
    pub fn fill(&mut self, count: usize, value: T) {
        self.all.clear();
        self.all.resize(count + count.div_ceil(SIZE), value);
    }

    pub fn set(&mut self, nr: usize, value: T) {
        let old = core::mem::replace(&mut self.all[place(nr)], value);
        let first = nr / SIZE * (SIZE + 1);
        let all = self.all[first].merge(value);
        // Most of the time there is no need to look at the others.
        self.all[first] = if all == value || !old.has_effect(all) {
            all
        } else {
            let end = self.all.len().min(first + SIZE + 1);
            merged(&self.all[first + 1..end])
        };
    }

    /// What all of them are together.
    pub fn all(&self) -> T {
        let blocks = self.all.iter().step_by(SIZE + 1);
        blocks.fold(T::NOTHING, |all, block| all.merge(*block))
    }

    /// `nr`, unless a block starts there that is passed over: then the
    /// start of the next one that is not.
    pub fn pass_over(
        &self,
        nr: usize,
        is_passed: impl Fn(T) -> bool,
    ) -> usize {
        match nr.is_multiple_of(SIZE) {
            true => self.next_block(nr / SIZE, is_passed) * SIZE,
            false => nr,
        }
    }

    /// The first block from `block` on that is not passed over, or the
    /// one after the last. Not inlined, as it is quicker with nothing
    /// else to keep in mind: most of them are passed over.
    #[inline(never)]
    fn next_block(
        &self,
        mut block: usize,
        is_passed: impl Fn(T) -> bool,
    ) -> usize {
        while let Some(all) = self.all.get(block * (SIZE + 1))
            && is_passed(*all)
        {
            block += 1;
        }
        block
    }

    /// Calls `renew` for those that are not passed over, which returns
    /// what they are then. One that `is_passed` together with others
    /// is so by itself.
    pub fn visit(
        &mut self,
        is_passed: impl Fn(T) -> bool,
        mut renew: impl FnMut(usize) -> T,
    ) {
        let mut nr = 0;
        loop {
            nr = self.next_block(nr, &is_passed);
            let first = nr * (SIZE + 1);
            let end = self.all.len().min(first + SIZE + 1);
            let Some([all, each @ ..]) = self.all.get_mut(first..end)
            else {
                break;
            };
            *all = T::NOTHING;
            for (at, one) in each.iter_mut().enumerate() {
                if !is_passed(*one) {
                    *one = renew(nr * SIZE + at);
                }
                *all = all.merge(*one);
            }
            nr += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Merge for u32 {
        const NOTHING: Self = 0;

        fn merge(self, other: Self) -> Self {
            self.max(other)
        }

        fn has_effect(self, all: Self) -> bool {
            self == all
        }
    }

    #[test]
    fn a_block_is_what_its_things_are_together() {
        let mut blocks = Blocks::default();
        for nr in 0..200 {
            assert_eq!(blocks.len(), nr as usize);
            blocks.push(nr);
        }
        assert_eq!(blocks.all(), 199);
        blocks.set(199, 3);
        blocks.set(150, 500);
        assert_eq!(blocks.all(), 500);
        blocks.set(150, 0);
        assert_eq!(blocks.all(), 198);

        let mut visited = Vec::new();
        blocks.visit(
            |value| value < 190,
            |nr| {
                visited.push(nr);
                1
            },
        );
        assert_eq!(visited, (190..199).collect::<Vec<_>>());
        assert_eq!(blocks.all(), 189);
        blocks.fill(65, 7);
        assert_eq!((blocks.len(), blocks.all()), (65, 7));
    }

    #[test]
    fn whole_blocks_are_passed_over() {
        let mut blocks = Blocks::default();
        for nr in 0..450 {
            blocks.push(u32::from([5, 63, 300].contains(&nr)));
        }
        let pass_over = |nr| blocks.pass_over(nr, |one| one == 0);
        for (from, to) in [
            (0, 0),
            (1, 1),
            (63, 63),
            (64, 256),
            (65, 65),
            (320, 512),
        ] {
            assert_eq!(pass_over(from), to);
        }
        let none = Blocks::<u32>::default();
        assert_eq!(none.pass_over(0, |one| one == 0), 0);
    }
}
