//! What a door and the machines behind it say to each other (`docs/elastic-scaling.md`). So far: how it is
//! written. Nothing uses it in a running server yet.
#![cfg_attr(not(test), allow(dead_code))]

pub mod wire;

#[cfg(test)]
pub mod check;
