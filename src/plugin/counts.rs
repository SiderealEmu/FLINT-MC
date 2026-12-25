//! Which statistics a plugin hears of (`hear-statistics`).

use crate::game::stats::{Stat, TYPES};
use std::collections::BTreeSet;

#[derive(Debug, Default)]
pub struct Rules {
    /// Whole kinds, a bit for each of `TYPES`.
    kinds: u16,
    single: BTreeSet<Stat>,
}

impl Rules {
    pub fn read(names: &[String]) -> Result<Rules, String> {
        let mut rules = Rules::default();
        for name in names {
            let (kind, what) = name.split_once(':').map_or((name.as_str(), None), |(kind, what)| (kind, Some(what)));
            let Some(ty) = TYPES.iter().position(|t| *t == kind) else {
                return Err(format!("{name:?}: there are statistics of the kinds {}", TYPES.join(", ")));
            };
            match what {
                None => rules.kinds |= 1 << ty,
                Some(what) => _ = rules.single.insert(Stat::parse(kind, what).ok_or_else(|| format!("there is no statistic {kind} {what}"))?),
            }
        }
        Ok(rules)
    }

    pub fn take(&self, stat: Stat) -> bool {
        self.kinds >> stat.ty & 1 != 0 || self.single.contains(&stat)
    }
}

#[test]
fn statistics_by_their_names() {
    use crate::game::stats::{KILLED, MINED, custom};
    let read = |names: &[&str]| Rules::read(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
    let of = |kind: &str, what: &str| Stat::parse(kind, what).unwrap();
    let rules = read(&["killed", "mined:diamond_ore", "custom:minecraft:jump"]).unwrap();
    assert!(rules.take(of("killed", "zombie")) && of("killed", "zombie").ty == KILLED);
    assert!(rules.take(of("mined", "minecraft:diamond_ore")) && !rules.take(of("mined", "stone")) && of("mined", "stone").ty == MINED);
    assert!(rules.take(Stat::custom(custom::JUMP)) && !rules.take(Stat::custom(custom::DEATHS)));
    assert!(!read(&[]).unwrap().take(of("killed", "zombie")));
    assert!(read(&["eaten"]).unwrap_err().contains("mined, crafted"));
    assert_eq!(read(&["mined:diamond"]).unwrap_err(), "there is no statistic mined diamond");
}
