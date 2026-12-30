//! Measures what cases cost, by themselves or against another version
//! of what they use. For benchmarks: see "Performance" in the README
//! of the repository.

mod compare;
mod measure;

pub use compare::{Benchmark, run};
pub use measure::Case;

/// The `main` of a benchmark, with what returns its cases.
#[macro_export]
macro_rules! main {
    ($cases:expr) => {
        fn main() -> ::std::process::ExitCode {
            let benchmark = $crate::Benchmark {
                name: env!("CARGO_CRATE_NAME"),
                package: env!("CARGO_MANIFEST_DIR"),
                kept: env!("CARGO_TARGET_TMPDIR"),
            };
            $crate::run(&benchmark, $cases)
        }
    };
}
