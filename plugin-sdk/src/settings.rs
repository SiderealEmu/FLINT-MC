//! What the server's owner can set about your plugin.
//!
//! Name the settings, and Flint does the rest: it writes `plugins/<id>/config.toml` with a comment
//! above each, checks what the owner puts there, says which line is wrong, and lets operators
//! change them in the game with `/plugins settings <id>`.
//!
//! ```ignore
//! fn info(info: PluginInfo) -> PluginInfo {
//!     info.settings([
//!         Setting::toggle("welcome", true, "Greet players who join."),
//!         Setting::text("message", "Hello {player}!", "What they are told."),
//!         Setting::whole("homes.most", 3, 1..=20, "How many homes a player may have."),
//!     ])
//! }
//! ```
//!
//! Then ask for one whenever it matters. It costs next to nothing, and what the owner changes
//! counts at once:
//!
//! ```ignore
//! if settings::toggle("welcome") {
//!     player.send_message(&settings::text("message"));
//! }
//! ```
//!
//! The settings are there from the beginning: in `content`, in `enable`, in jobs and where land is
//! made, too. A plugin that did something with one when it started hears of changes in
//! [`Plugin::on_settings_change`](crate::Plugin::on_settings_change).
//!
//! Asking for a setting that the plugin did not name, or for another kind of value than it has, is
//! a mistake in the plugin and panics.

use crate::{ChoiceSetting, Error, NumberSetting, PluginInfo, Setting, SettingTakes, SettingValue, WholeSetting, server};
use std::ops::{Bound, RangeBounds};

impl PluginInfo {
    /// What the server's owner can set: see [`settings`](crate::settings).
    pub fn settings(mut self, settings: impl IntoIterator<Item = Setting>) -> PluginInfo {
        self.settings.extend(settings);
        self
    }
}

/// A setting begins with its name (lowercase letters, digits, `-` and `_`; `prices.sword` is `sword`
/// in the table `[prices]` of the file), then what it is until the owner changes it, and ends with
/// what it is for, in a sentence to the owner. What may be put there is told by itself.
impl Setting {
    fn new(name: &str, takes: SettingTakes, about: &str) -> Setting {
        Setting { name: name.to_string(), about: about.to_string(), takes, secret: false }
    }
    /// Yes or no.
    pub fn toggle(name: &str, initial: bool, about: &str) -> Setting {
        Setting::new(name, SettingTakes::Toggle(initial), about)
    }
    /// A number without a point, within bounds: `1..=20`, `0..`, or `..` for any.
    pub fn whole(name: &str, initial: i64, bounds: impl RangeBounds<i64>, about: &str) -> Setting {
        let least = match bounds.start_bound() {
            Bound::Included(n) => Some(*n),
            Bound::Excluded(n) => Some(*n + 1),
            Bound::Unbounded => None,
        };
        let most = match bounds.end_bound() {
            Bound::Included(n) => Some(*n),
            Bound::Excluded(n) => Some(*n - 1),
            Bound::Unbounded => None,
        };
        Setting::new(name, SettingTakes::Whole(WholeSetting { initial, least, most }), about)
    }
    /// A number within bounds: `0.0..=1.0`, `0.0..`, or `..` for any.
    pub fn number(name: &str, initial: f64, bounds: impl RangeBounds<f64>, about: &str) -> Setting {
        let bound = |b: Bound<&f64>| match b {
            Bound::Included(n) | Bound::Excluded(n) => Some(*n),
            Bound::Unbounded => None,
        };
        let (least, most) = (bound(bounds.start_bound()), bound(bounds.end_bound()));
        Setting::new(name, SettingTakes::Number(NumberSetting { initial, least, most }), about)
    }
    pub fn text(name: &str, initial: &str, about: &str) -> Setting {
        Setting::new(name, SettingTakes::Text(initial.to_string()), about)
    }
    /// A password, a token, an address nobody else may know: neither the game nor the log shows it.
    /// It is a text, and empty at first.
    pub fn secret(name: &str, about: &str) -> Setting {
        Setting { secret: true, ..Setting::text(name, "", about) }
    }
    /// One of these words. It is a text to whoever reads it.
    pub fn choice(name: &str, initial: &str, options: &[&str], about: &str) -> Setting {
        let options = options.iter().map(|o| o.to_string()).collect();
        Setting::new(name, SettingTakes::Choice(ChoiceSetting { initial: initial.to_string(), options }), about)
    }
    /// A length of time in ticks (20 a second). The owner writes `30s`, `10m`, `1h 30m` or `7d`.
    pub fn time(name: &str, initial: u32, about: &str) -> Setting {
        Setting::new(name, SettingTakes::Time(initial), about)
    }
    /// Any number of texts.
    pub fn texts(name: &str, initial: &[&str], about: &str) -> Setting {
        Setting::new(name, SettingTakes::Texts(initial.iter().map(|t| t.to_string()).collect()), about)
    }
    /// Any number of names, each with a number: prices of items.
    pub fn numbers(name: &str, initial: &[(&str, f64)], about: &str) -> Setting {
        Setting::new(name, SettingTakes::Numbers(initial.iter().map(|(n, x)| (n.to_string(), *x)).collect()), about)
    }
    /// Any number of names, each with a text: servers and their addresses.
    pub fn words(name: &str, initial: &[(&str, &str)], about: &str) -> Setting {
        Setting::new(name, SettingTakes::Words(initial.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect()), about)
    }
}

macro_rules! asks {
    ($($(#[$doc:meta])* $name:ident: $case:ident -> $is:ty, $what:literal;)*) => {$(
        $(#[$doc])*
        pub fn $name(name: &str) -> $is {
            match server::get_setting(name) {
                Some(SettingValue::$case(v)) => v,
                _ => panic!("the plugin names no setting {name:?} that is {}", $what),
            }
        }
    )*};
}

asks! {
    /// Whether a setting is on.
    toggle: Toggle -> bool, "true or false";
    whole: Whole -> i64, "a whole number";
    number: Number -> f64, "a number";
    /// A text, a secret, or the word that was chosen.
    text: Text -> String, "a text";
    /// In ticks (20 a second).
    time: Time -> u32, "a time";
    texts: Texts -> Vec<String>, "a list of texts";
    /// Names with a number each, in the order they stand in the file.
    numbers: Numbers -> Vec<(String, f64)>, "names with numbers";
    /// Names with a text each, in the order they stand in the file.
    words: Words -> Vec<(String, String)>, "names with texts";
}

/// The number that goes with a name in a setting made with [`Setting::numbers`].
pub fn number_of(setting: &str, name: &str) -> Option<f64> {
    numbers(setting).into_iter().find(|(n, _)| n == name).map(|(_, x)| x)
}

/// The text that goes with a name in a setting made with [`Setting::words`].
pub fn word_of(setting: &str, name: &str) -> Option<String> {
    words(setting).into_iter().find(|(n, _)| n == name).map(|(_, t)| t)
}

/// Change a setting, in the owner's file, too: `settings::set("homes.most", 5)`. An error says why
/// it cannot be that.
pub fn set(name: &str, value: impl Into<SettingValue>) -> Result<(), Error> {
    server::set_setting(name, &value.into())
}

macro_rules! from {
    ($($is:ty => $case:ident,)*) => {$(
        impl From<$is> for SettingValue {
            fn from(v: $is) -> SettingValue {
                SettingValue::$case(v.into())
            }
        }
    )*};
}

from! {
    bool => Toggle,
    i32 => Whole,
    i64 => Whole,
    f64 => Number,
    &str => Text,
    String => Text,
    Vec<String> => Texts,
    Vec<(String, f64)> => Numbers,
    Vec<(String, String)> => Words,
}
