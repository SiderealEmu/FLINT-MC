//! Weather that is in some places of a dimension and not in others: areas with rain and thunder of
//! their own, which plugins lay out (`set-weather-areas`). While a dimension has any said for it,
//! the world's own weather does nothing there: it rains in the areas, and is fine everywhere else.
//! Or a dimension has a weather of its own, the same everywhere in it (`set-weather` with a dimension).

use crate::world::dim::Dim;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Where some weather is: all of it up to `edge` blocks from the rim, and less and less from
/// there on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub z: f64,
    pub radius: f64,
    pub edge: f64,
    pub rain: f32,
    pub thunder: f32,
}

impl Area {
    /// How much of its weather there is at a place, 0 to 1.
    fn share(&self, x: f64, z: f64) -> f32 {
        let (dx, dz) = (x - self.x, z - self.z);
        let far = dx * dx + dz * dz;
        if far >= self.radius * self.radius {
            return 0.0;
        }
        if self.edge <= 0.0 { 1.0 } else { ((self.radius - far.sqrt()) / self.edge).min(1.0) as f32 }
    }
}

/// How strong the rain and the thunder are at a place, where areas say it. (The thunder is what
/// clients are told: it counts as much as it rains, as the world's does.)
pub fn at(areas: &[Area], x: f64, z: f64) -> (f32, f32) {
    areas.iter().fold((0.0, 0.0), |(rain, thunder), a| {
        let share = a.share(x, z);
        (f32::max(rain, a.rain * share), f32::max(thunder, a.thunder * share))
    })
}

/// `Level.isRaining` and `Level.isThundering`, of strengths.
pub fn rains((rain, _): (f32, f32)) -> bool {
    rain as f64 > 0.2
}

pub fn thunders((rain, thunder): (f32, f32)) -> bool {
    (rain * thunder) as f64 > 0.9
}

/// The weather a dimension has for itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Own {
    pub rain: f32,
    pub thunder: f32,
    /// The game time from which on it is the world's again.
    pub until: Option<u64>,
}

impl Own {
    /// All of a dimension is one area.
    fn area(self) -> Area {
        Area { x: 0.0, z: 0.0, radius: f64::INFINITY, edge: 0.0, rain: self.rain, thunder: self.thunder }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Sky {
    /// What each plugin said.
    by: BTreeMap<Arc<str>, Vec<Area>>,
    /// What there is where none says anything.
    own: Option<Own>,
    all: Arc<[Area]>,
}

impl Sky {
    fn settle(&mut self) {
        self.all = if self.by.is_empty() { self.own.map(Own::area).into_iter().collect() } else { self.by.values().flatten().copied().collect() };
    }
}

/// The areas of all dimensions. (Every level that ticks on a core of its own has a copy of it.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skies(Option<Arc<BTreeMap<Dim, Sky>>>);

impl Skies {
    /// The areas of a dimension; None where the world's weather counts.
    pub fn of(&self, dim: Dim) -> Option<&Arc<[Area]>> {
        self.0.as_ref()?.get(&dim).map(|s| &s.all)
    }

    /// Rain and thunder where they are the same everywhere in a dimension and not the world's.
    pub fn everywhere(&self, dim: Dim) -> Option<(f32, f32)> {
        self.0.as_ref()?.get(&dim).filter(|s| s.by.is_empty())?.own.map(|o| (o.rain, o.thunder))
    }

    /// The weather a dimension has for itself, wherever plugins say more of it.
    pub fn own(&self, dim: Dim) -> Option<Own> {
        self.0.as_ref()?.get(&dim)?.own
    }

    /// The dimension has this weather from now on, or the world's.
    pub fn set_own(&mut self, dim: Dim, own: Option<Own>) {
        if own.is_none() && self.own(dim).is_none() {
            return;
        }
        let all = Arc::make_mut(self.0.get_or_insert_default());
        let sky = all.entry(dim).or_default();
        sky.own = own;
        sky.settle();
        self.tidy();
    }

    /// The dimensions whose own weather is over at a game time.
    pub fn over(&self, now: u64) -> Vec<Dim> {
        let all = self.0.iter().flat_map(|all| all.iter());
        all.filter(|(_, s)| s.own.is_some_and(|o| o.until.is_some_and(|u| u <= now))).map(|(d, _)| *d).collect()
    }

    /// What a plugin says of a dimension from now on. None: nothing any more.
    pub fn set(&mut self, plugin: &str, dim: Dim, areas: Option<Vec<Area>>) {
        if areas.is_none() && self.0.is_none() {
            return;
        }
        let all = Arc::make_mut(self.0.get_or_insert_default());
        let sky = all.entry(dim).or_default();
        match areas {
            Some(a) => _ = sky.by.insert(plugin.into(), a),
            None => _ = sky.by.remove(plugin),
        }
        sky.settle();
        self.tidy();
    }

    /// A plugin is gone.
    pub fn forget(&mut self, plugin: &str) {
        let dims: Vec<Dim> = self.0.iter().flat_map(|all| all.iter()).filter(|(_, s)| s.by.contains_key(plugin)).map(|(d, _)| *d).collect();
        dims.into_iter().for_each(|d| self.set(plugin, d, None));
    }

    /// All plugins are gone. (What dimensions have for themselves stays.)
    pub fn clear(&mut self) {
        let by: Vec<Arc<str>> = self.0.iter().flat_map(|all| all.values()).flat_map(|s| s.by.keys().cloned()).collect();
        by.iter().for_each(|p| self.forget(p));
    }

    fn tidy(&mut self) {
        if let Some(all) = &mut self.0 {
            Arc::make_mut(all).retain(|_, s| !s.by.is_empty() || s.own.is_some());
            if all.is_empty() {
                self.0 = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::dim::Dim;

    fn area(x: f64, radius: f64, edge: f64, rain: f32, thunder: f32) -> Area {
        Area { x, z: 0.0, radius, edge, rain, thunder }
    }

    #[test]
    fn weather_fades_towards_the_rim() {
        let a = [area(0.0, 100.0, 40.0, 1.0, 0.0), area(150.0, 100.0, 0.0, 0.5, 1.0)];
        assert_eq!((at(&a, 0.0, 0.0), at(&a, 60.0, 0.0).0, at(&a, 0.0, 80.0), at(&a, 0.0, 100.0)), ((1.0, 0.0), 1.0, (0.5, 0.0), (0.0, 0.0)));
        // Where two meet, the stronger one counts.
        assert_eq!((at(&a, 55.0, 0.0), at(&a, 90.0, 0.0), at(&a, 249.0, 0.0)), ((1.0, 1.0), (0.5, 1.0), (0.5, 1.0)));
        assert!(rains((0.21, 0.0)) && !rains((0.19, 1.0)) && thunders((1.0, 0.95)) && !thunders((0.5, 1.0)));
    }

    #[test]
    fn each_plugin_has_its_own() {
        let (here, there) = (Dim::Overworld, Dim::End);
        let mut s = Skies::default();
        s.set("b", here, None);
        assert_eq!(s, Skies::default());
        s.set("a", here, Some(vec![area(0.0, 10.0, 0.0, 1.0, 0.0)]));
        s.set("b", here, Some(vec![area(5.0, 10.0, 0.0, 1.0, 0.0)]));
        s.set("b", there, Some(Vec::new()));
        // (None at all is a word too: it is fine everywhere.)
        assert_eq!((s.of(here).map(|a| a.len()), s.of(there).map(|a| a.len()), s.of(Dim::Nether)), (Some(2), Some(0), None));
        s.forget("b");
        assert_eq!((s.of(here).map(|a| a.len()), s.of(there)), (Some(1), None));
        s.set("a", here, None);
        assert_eq!(s, Skies::default());
    }

    #[test]
    fn a_dimension_has_a_weather_of_its_own() {
        let (here, there) = (Dim::Overworld, Dim::End);
        let mut s = Skies::default();
        s.set_own(here, Some(Own { rain: 1.0, thunder: 0.0, until: Some(100) }));
        s.set_own(there, Some(Own { rain: 0.0, thunder: 0.0, until: None }));
        let far = |s: &Skies| s.of(here).map(|a| at(a, -3e7, 3e7));
        assert_eq!((far(&s), s.everywhere(here), s.everywhere(there), s.everywhere(Dim::Nether)), (Some((1.0, 0.0)), Some((1.0, 0.0)), Some((0.0, 0.0)), None));
        // Areas come before it, and it is back when they are gone.
        s.set("a", here, Some(Vec::new()));
        assert_eq!((far(&s), s.everywhere(here), s.own(here).is_some()), (Some((0.0, 0.0)), None, true));
        s.clear();
        assert_eq!((far(&s), s.over(99), s.over(100)), (Some((1.0, 0.0)), vec![], vec![here]));
        s.set_own(here, None);
        s.set_own(there, None);
        assert_eq!(s, Skies::default());
    }
}
