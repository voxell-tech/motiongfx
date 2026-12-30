//! What of the benchmark `timeline` version 0.5 can do.

#[path = "../../crates/motiongfx/benches/timeline/play.rs"]
mod play;
mod version;

benchmark::main!(play::cases());
