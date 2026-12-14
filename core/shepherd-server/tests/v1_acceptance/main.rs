// Release acceptance (plan/14) across the router and the built daemon.

mod agents;
#[path = "../common/mod.rs"]
mod common;
#[path = "../daemon/mod.rs"]
mod daemon;
mod live;
mod operations;
mod recovery;
mod security;
mod seeded;
mod work;
