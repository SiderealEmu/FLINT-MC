//! Feature flags (vanilla `FeatureFlags`): the experiments a world was made with. A world
//! gets them once, when it is created, from the built-in feature packs among
//! `initial_enabled_packs` (vanilla `initial-enabled-packs`), and keeps them in level.dat
//! (`enabled_features`). Java clients are told them in the configuration phase
//! (`update_enabled_features`) and switch on their side of an experiment by them.
//!
//! Flint plays the `minecart_improvements` and `trade_rebalance` experiments (the latter is
//! nothing but data: other trades and loot tables). The third one, `redstone_experiments`, is
//! listed as a pack like vanilla does, but a world cannot be made with it yet.

use crate::nbt::{Compound, Tag};
use std::path::Path;
use std::sync::OnceLock;

/// One experiment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    TradeRebalance,
    RedstoneExperiments,
    MinecartImprovements,
}

impl Flag {
    /// Every experiment, in vanilla's registry order.
    pub const ALL: [Flag; 3] = [Flag::TradeRebalance, Flag::RedstoneExperiments, Flag::MinecartImprovements];

    /// The flag's id, which is also the id of the built-in pack that turns it on.
    pub fn id(self) -> &'static str {
        match self {
            Flag::TradeRebalance => "trade_rebalance",
            Flag::RedstoneExperiments => "redstone_experiments",
            Flag::MinecartImprovements => "minecart_improvements",
        }
    }

    pub fn by_id(id: &str) -> Option<Flag> {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        Flag::ALL.into_iter().find(|f| f.id() == id)
    }

    /// Whether Flint plays this experiment (a world can be made with it).
    pub fn supported(self) -> bool {
        self != Flag::RedstoneExperiments
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// The experiments a world has on (vanilla's `minecraft:vanilla` flag is always on).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Features(u8);

impl Features {
    pub const VANILLA: Features = Features(0);

    pub fn has(self, f: Flag) -> bool {
        self.0 & f.bit() != 0
    }

    pub fn with(self, f: Flag) -> Features {
        Features(self.0 | f.bit())
    }

    /// Whether every flag here is also in `world` (vanilla `isSubsetOf`).
    pub fn within(self, world: Features) -> bool {
        self.0 & !world.0 == 0
    }

    /// The flags of `wanted` this set lacks, as vanilla prints them
    /// (`FeatureFlags.printMissingFlags`): `minecraft:redstone_experiments, ...`.
    pub fn missing(self, wanted: Features) -> String {
        Flag::ALL.into_iter().filter(|f| wanted.has(*f) && !self.has(*f)).map(|f| format!("minecraft:{}", f.id())).collect::<Vec<_>>().join(", ")
    }

    /// The flags' ids as vanilla writes them (level.dat, the Java packet): `minecraft:vanilla`
    /// first, then the experiments in registry order.
    pub fn names(self) -> Vec<String> {
        std::iter::once("minecraft:vanilla".to_string())
            .chain(Flag::ALL.into_iter().filter(|f| self.has(*f)).map(|f| format!("minecraft:{}", f.id())))
            .collect()
    }

    /// The flags a new world gets from its enabled packs: each supported built-in feature pack
    /// turns its flag on; an unsupported one is left out with a warning.
    pub fn from_packs(enabled: &[String]) -> Features {
        let mut f = Features::VANILLA;
        for id in enabled {
            if let Some(flag) = Flag::by_id(id) {
                if flag.supported() {
                    f = f.with(flag);
                } else {
                    log::warn!("Flint does not play the {} experiment yet: the world is made without it", flag.id());
                }
            }
        }
        f
    }

    /// The flags in level.dat's `enabled_features` (vanilla, when the key is missing).
    pub fn from_level(data: &Compound) -> Features {
        let mut f = Features::VANILLA;
        if let Some(list) = data.list("enabled_features") {
            for t in list {
                if let Tag::String(s) = t {
                    match Flag::by_id(s) {
                        Some(flag) if flag.supported() => f = f.with(flag),
                        Some(flag) => log::warn!("This world has the {} experiment on, which Flint does not play yet", flag.id()),
                        None => {}
                    }
                }
            }
        }
        f
    }
}

/// The world's flags: read from level.dat, or, for a world created just now (`initial` holds
/// its enabled packs), worked out from its packs and written there.
pub fn level_features(dir: &Path, initial: Option<&[String]>) -> Features {
    if let Some(packs) = initial {
        let f = Features::from_packs(packs);
        let names = f.names();
        let r = crate::world::update_level_dat(dir, |d| {
            d.insert("enabled_features", Tag::List(8, names.into_iter().map(Tag::String).collect()));
        });
        if let Err(e) = r {
            log::warn!("could not save the world's feature flags in level.dat: {e}");
        }
        return f;
    }
    saved(dir)
}

/// The flags in a world's level.dat.
pub fn saved(dir: &Path) -> Features {
    crate::world::read_gzip_nbt(&dir.join("level.dat")).ok().and_then(|l| l.compound("Data").map(Features::from_level)).unwrap_or_default()
}

static WORLD: OnceLock<Features> = OnceLock::new();

/// The running world's flags, set once at startup (vanilla only until then, and in tests).
/// They never change while the server runs.
pub fn world() -> Features {
    WORLD.get().copied().unwrap_or_default()
}

/// Set the running world's flags (startup, before anything reads them).
pub fn set_world(f: Features) {
    let _ = WORLD.set(f);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_supported_experiments_are_switched_on() {
        let f = Features::from_packs(&["vanilla".into(), "minecart_improvements".into(), "redstone_experiments".into()]);
        assert!(f.has(Flag::MinecartImprovements));
        assert!(!f.has(Flag::RedstoneExperiments));
        assert_eq!(f.names(), vec!["minecraft:vanilla", "minecraft:minecart_improvements"]);
        assert_eq!(Features::VANILLA.names(), vec!["minecraft:vanilla"]);
        let mut level = Compound::new();
        level.insert("enabled_features", Tag::List(8, f.names().into_iter().map(Tag::String).collect()));
        assert_eq!(Features::from_level(&level), f);
        assert_eq!(Features::from_level(&Compound::new()), Features::VANILLA);
    }
}
