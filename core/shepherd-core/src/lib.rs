pub mod commands;
pub mod error;
pub mod lease;
pub mod model;
pub mod portability;
pub mod queries;
pub mod storage;
pub mod workflow;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests;
