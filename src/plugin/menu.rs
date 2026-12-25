//! `/plugins menu`: what an operator has before them of it, and what the buttons do. (The forms
//! themselves: `src/game/sim/plugin_menu.rs`.)

use super::Again;
use super::powers::Power;

/// What a button does. Plugins go by their ids.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Show the plugins there are, from this one on.
    List(usize),
    /// Show one of them.
    Show(String),
    /// Show its settings.
    Settings(String),
    /// Show what it may do beyond the game itself.
    Powers(String),
    /// Switch it on or off. `sure`: they were asked whether to.
    Switch {
        plugin: String,
        on: bool,
        sure: bool,
    },
    /// Get the newest version of one, or of all.
    Update(Option<String>),
    /// Put the version before back.
    Back(String),
    /// Ask whether there are newer versions.
    Look,
    /// Ask for the address of a new one.
    Address,
    /// Load the plugins again: all, what changed, or one.
    Reload(Again),
    /// Show what one of them takes of each tick, or all of them, and of the room there is.
    Takes(Option<String>),
    Close,
}

pub enum Page {
    /// Buttons, and what each does.
    Buttons(Vec<Do>),
    /// A question: what a yes does, and what a no.
    Sure(Do, Do),
    /// Which of these things a plugin may do.
    Powers(String, Vec<Power>),
    /// Where to get a new plugin from.
    Address,
    /// Something takes a moment. What was said of it so far, and what is shown when it is done.
    Wait { said: Vec<String>, then: Do },
}
