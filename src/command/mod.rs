//! The vanilla command system: Brigadier's tree and parser, argument types, entity
//! selectors and SNBT. Running a parsed command is the game's job (`game::sim::commands`).

pub mod grammar;
pub mod reader;
pub mod tree;
pub mod args;
pub mod selector;
pub mod snbt;
pub mod dispatch;
pub mod holder;
pub mod suggest;
pub mod live;
