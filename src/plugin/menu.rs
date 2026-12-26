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
    /// Take it out of the folder.
    Remove {
        plugin: String,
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
    /// Ask what kind of new one they look for.
    Find,
    /// See which plugins there are at an address.
    There(String),
    /// Get this one: what `/plugins get` takes. `sure`: they were asked whether to.
    Get {
        what: String,
        sure: bool,
    },
    /// Load the plugins again: all, what changed, or one.
    Reload(Again),
    /// Show what they kept from happening, and how much room is left for what they add.
    Room,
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
    /// What a new plugin is to be for.
    Find,
    /// Something takes a moment. What was said of it so far, and what is shown when it is done.
    Wait { said: Vec<String>, then: Do },
}
