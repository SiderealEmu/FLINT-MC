//! What a door and the machines behind it say to each other (`docs/elastic-scaling.md`).

pub mod door;
pub mod frames;
pub mod machine;
pub mod machines;
pub mod program;
pub mod wire;
pub mod words;

#[cfg(test)]
pub mod check;
#[cfg(test)]
mod tests;
