//! What users do with timelines. Written with what it is to them and
//! not with how it works, to be measured in every version.

mod change;
mod play;
mod version;

benchmark::main!(play::cases().into_iter().chain(change::cases()));
