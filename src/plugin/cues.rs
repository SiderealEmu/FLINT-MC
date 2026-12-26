//! What a movement gives off at moments of it (`particle_effects` and `sound_effects` of an animation, as Blockbench
//! writes them): dust under a foot, a breath, a roar. The server plays such movements along and tells both editions of
//! it alike; the animations in Bedrock's pack go without.

use super::effects::What;
use super::formula::{Facts, Formula};
use super::shapes::{Animation, End, seconds};
use crate::game::command_out::CmdEvent;
use crate::game::wire;
use serde_json::Value as Json;
use std::sync::OnceLock;

/// So much one animation gives off,
const MOST: usize = 256;
/// so many numbers can be said along with one of it,
const MOST_NUMBERS: usize = 16;
/// and so many particles come at once.
const MOST_AT_ONCE: f32 = 64.0;

/// One thing a movement gives off.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    /// Seconds after it began.
    pub at: f32,
    /// The point of the body it comes from, as the file calls it. None: the mob's feet.
    pub on: Option<String>,
    /// The bone this point is on, and where, in the file's frame.
    pub spot: Option<(u16, [f32; 3])>,
    /// The particle, with its options as in `spawn-particle`, or the sound.
    name: String,
    sound: bool,
    /// What `pre_effect_script` says: how many, how loud, or what the particle's file is told.
    numbers: Vec<(String, Formula)>,
    /// What the name stands for, once somebody was told of it.
    what: OnceLock<Option<What>>,
}

/// All that an animation of a file gives off, in turn.
pub fn read(animation: &Json) -> Result<Vec<Cue>, String> {
    let mut all = Vec::new();
    for (key, sound) in [("particle_effects", false), ("sound_effects", true)] {
        for (at, what) in animation.get(key).and_then(Json::as_object).into_iter().flatten() {
            let time = seconds(at)?;
            for one in what.as_array().map_or(std::slice::from_ref(what), Vec::as_slice) {
                all.extend(cue(time, one, sound).map_err(|why| format!("gives something off after {at} seconds that {why}"))?);
            }
        }
    }
    if all.len() > MOST {
        return Err(format!("gives off more than {MOST} things"));
    }
    all.sort_by(|a, b| a.at.total_cmp(&b.at));
    Ok(all)
}

/// None: nothing is named, as Blockbench leaves a moment nobody filled in.
fn cue(at: f32, v: &Json, sound: bool) -> Result<Option<Cue>, String> {
    let text = |key: &str| v.get(key).and_then(Json::as_str).map(str::trim).filter(|t| !t.is_empty());
    let Some(name) = text("effect").or(v.as_str()) else { return Ok(None) };
    let numbers = text("pre_effect_script").map(numbers).transpose()?.unwrap_or_default();
    Ok(Some(Cue { at, on: text("locator").map(Into::into), spot: None, name: name.into(), sound, numbers, what: OnceLock::new() }))
}

/// `variable.count = 8; variable.spread = 0.3;`
fn numbers(script: &str) -> Result<Vec<(String, Formula)>, String> {
    let mut all = Vec::new();
    for one in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let named = one.split_once('=').map(|(name, is)| (name.trim().to_ascii_lowercase(), is));
        let named = named.and_then(|(name, is)| Some((["variable.", "v."].iter().find_map(|f| name.strip_prefix(f))?.to_string(), is)));
        let (name, is) = named
            .filter(|(name, _)| !name.is_empty() && name.len() <= 64 && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._".contains(&c)))
            .ok_or_else(|| format!("has a script with \"{one}\", which is not like \"variable.count = 8\""))?;
        let is = Formula::read(is).map_err(|why| format!("has a script whose {name} {why}"))?;
        all.push((name, is));
    }
    if all.len() > MOST_NUMBERS {
        return Err(format!("has a script with more than {MOST_NUMBERS} numbers"));
    }
    Ok(all)
}

impl Cue {
    /// Whether what it says asks for more than the time.
    pub fn asks(&self) -> bool {
        self.numbers.iter().any(|(_, f)| f.asks()[1])
    }

    /// The whole ids its name may stand for: something of the plugin's own, then something of the game's.
    fn ids(&self, plugin: &str) -> Vec<String> {
        let id = self.name.split('{').next().unwrap_or("").trim();
        if id.contains(':') { vec![id.into()] } else { vec![format!("{plugin}:{id}"), format!("minecraft:{id}")] }
    }

    /// What is wrong with its name, now that all plugins have said what they add (`theirs`: whether a sound, or a particle,
    /// is one of them).
    pub fn wrong(&self, plugin: &str, theirs: impl Fn(&str, bool) -> bool) -> Option<String> {
        let there = |id: &String| {
            theirs(id, self.sound)
                || match self.sound {
                    true => id.strip_prefix("minecraft:").is_some_and(|name| wire::sound_id(name).is_some()),
                    false => crate::game::particle::by_name(id).is_some(),
                }
        };
        let kind = if self.sound { "sound" } else { "particle" };
        (!self.ids(plugin).iter().any(there)).then(|| format!("gives off \"{}\", and there is no {kind} of that name", self.name))
    }

    fn what(&self, plugin: &str) -> Option<&What> {
        let make = || {
            let all = super::content::get();
            let own = |id: &String| all.as_ref().is_some_and(|c| if self.sound { c.sound(id).is_some() } else { c.particle(id).is_some() });
            let mut ids = self.ids(plugin);
            let id = ids.iter().position(own).map(|i| ids.swap_remove(i)).or(ids.pop())?;
            if self.sound {
                return Some(What::sound(id, 1.0, 1.0, 0));
            }
            let options = self.name.find('{').map_or("", |i| &self.name[i..]);
            super::effects::particles(&format!("{id}{options}"))
                .map_err(|why| log::error!("plugin {plugin}: a movement gives off \"{}\": {why}", self.name))
                .ok()
        };
        self.what.get_or_init(make).as_ref()
    }

    /// What players are told of it, and how far away it is seen or heard. `category`: of the game's own sounds.
    pub fn event(&self, plugin: &str, facts: Facts, pos: [f64; 3], category: u8, seed: i64) -> Option<(CmdEvent, f64)> {
        let what = self.what(plugin)?;
        let facts = Facts { anim_time: self.at, ..facts };
        let mut said: Vec<(String, f32)> = self.numbers.iter().map(|(name, f)| (name.clone(), f.of(&facts))).collect();
        let number = |name: &str, otherwise: f32| said.iter().rfind(|(n, _)| n == name).map_or(otherwise, |n| n.1);
        let from_file = matches!(what, What::Own(_, o) if o.given.is_some());
        let count = if from_file { 1 } else { number("count", 1.0).clamp(0.0, MOST_AT_ONCE) as i32 };
        let spread = if from_file { 0.0 } else { number("spread", 0.0).clamp(-16.0, 16.0) };
        let speed = if from_file { 0.0 } else { number("speed", 0.0).clamp(-100.0, 100.0) };
        let (volume, pitch) = (number("volume", 1.0).clamp(0.0, 4.0), number("pitch", 1.0).clamp(0.5, 2.0));
        let mut event = what.told(pos, [spread; 3], speed, count, seed);
        let mut range = what.range();
        match &mut event {
            CmdEvent::Burst(b) => b.given.iter_mut().for_each(|g| g.append(&mut said)),
            CmdEvent::Sound { range: own, category: c, volume: v, pitch: p, .. } => {
                (*v, *p) = (volume, pitch);
                range *= volume.max(1.0) as f64;
                if own.is_none() {
                    *c = category;
                }
            }
            _ => {}
        }
        Some((event, range))
    }
}

impl Animation {
    /// What is wrong with what it gives off (`Cue::wrong`).
    pub fn wrong_cues(&self, plugin: &str, theirs: impl Fn(&str, bool) -> bool) -> Vec<String> {
        self.cues.iter().filter_map(|c| Some(format!("its animation \"{}\" {}", self.name, c.wrong(plugin, &theirs)?))).collect()
    }

    /// What it gives off from one time up to another, in seconds after it began.
    pub fn due(&self, from: f64, to: f64) -> impl Iterator<Item = &Cue> {
        let rounds = self.end == End::Again && !self.endless && self.length > 0.0;
        // How often it was given off before a time. (A moment is as near to its tick as its number in the file.)
        let often = move |c: &Cue, t: f64| {
            // (What comes with the end comes a moment before it, as nothing plays by then.)
            let at = if self.end == End::Over { c.at.min(self.length - 0.001).max(0.0) } else { c.at } as f64 + 1e-4;
            match t - at {
                since if since <= 0.0 => 0.0,
                since if rounds => (since / self.length as f64).ceil(),
                _ => 1.0,
            }
        };
        self.cues.iter().filter(move |c| (self.endless || c.at <= self.length) && often(c, to) > often(c, from))
    }
}

#[cfg(test)]
mod tests {
    use super::super::shapes::tests::made;
    use super::*;
    use serde_json::json;

    fn body() -> Json {
        json!([{ "name": "body", "pivot": [0, 4, 0], "cubes": [{ "origin": [-4, 4, -4], "size": [8, 8, 8], "uv": [0, 0] }], "locators": {
            "nose": [0, 8, -5], "tail": { "offset": [1, 6, 4], "rotation": [0, 0, 0] }, "odd": "?",
        } }])
    }

    /// The times, in ticks after an animation began, at which each thing is given off.
    fn given(animation: Json, ticks: u32) -> Vec<(u32, String)> {
        let s = made(body(), Some(json!({ "a.x": animation }))).unwrap();
        let a = &s.animations[0];
        let at = |t: u32| t as f64 * 0.05;
        (0..ticks).flat_map(|t| a.due(at(t), at(t + 1)).map(move |c| (t, c.name.clone()))).collect()
    }

    #[test]
    fn each_moment_comes_once() {
        let said = |list: Vec<(u32, String)>| list.iter().map(|(t, n)| format!("{t} {n}")).collect::<Vec<_>>().join(", ");
        let cues = json!({ "0.0": { "effect": "a" }, "0.27": [{ "effect": "b" }, { "effect": "c", "locator": "NOSE" }], "0.5": { "effect": "end" }, "0.3": { "effect": "" }, "0.7": { "effect": "late" } });
        let of = |ends: Json| json!({ "animation_length": 0.5, "loop": ends, "sound_effects": cues, "particle_effects": { "0.1": { "effect": "p" } } });
        assert_eq!(said(given(of(json!(false)), 40)), "0 a, 2 p, 5 b, 5 c, 9 end");
        assert_eq!(said(given(of(json!("hold_on_last_frame")), 40)), "0 a, 2 p, 5 b, 5 c, 10 end");
        assert_eq!(said(given(of(json!(true)), 22)), "0 a, 2 p, 5 b, 5 c, 10 a, 10 end, 12 p, 15 b, 15 c, 20 a, 20 end");
        // However long it goes on, no moment is lost, and none comes twice.
        let hour = given(json!({ "animation_length": 0.35, "loop": true, "sound_effects": { "0.2": { "effect": "x" } } }), 72_000);
        assert_eq!(hour.len(), (3600.0f64 / 0.35 - 0.2 / 0.35).ceil() as usize);
        assert!(hour.windows(2).all(|w| (6..=8).contains(&(w[1].0 - w[0].0))));
        // It takes as long as its last moment if nothing else is said.
        assert_eq!(said(given(json!({ "sound_effects": { "1.0": "x" } }), 40)), "19 x");
    }

    #[test]
    fn it_comes_from_a_point_of_the_body() {
        let cues = json!({ "a.x": { "particle_effects": { "0.0": [{ "effect": "p", "locator": "tail" }, { "effect": "p" }, { "effect": "p", "locator": "body" }] } } });
        let s = made(body(), Some(cues)).unwrap();
        let spots: Vec<_> = s.animations[0].cues.iter().map(|c| c.spot).collect();
        assert_eq!(spots, [Some((0, [1.0, 6.0, 4.0])), None, Some((0, [0.0, 4.0, 0.0]))]);
    }

    #[test]
    fn what_makes_no_sense_is_told() {
        let why = |cue: Json| made(body(), Some(json!({ "a.x": { "particle_effects": cue } }))).unwrap_err();
        let told = why(json!({ "0.0": { "effect": "p", "locator": "ear" } }));
        assert_eq!(told, "its animation \"x\" gives something off at \"ear\", and its geometry has no locator or bone of that name");
        assert!(why(json!({ "soon": { "effect": "p" } })).contains("animation \"x\" has the moment \"soon\""));
        let script = |s: &str| why(json!({ "0.5": { "effect": "p", "pre_effect_script": s } }));
        assert_eq!(
            script("count = 8;"),
            "its animation \"x\" gives something off after 0.5 seconds that has a script with \"count = 8\", which is not like \"variable.count = 8\""
        );
        assert!(script("variable.count = math.nothing(8);").contains("has a script whose count "));

        // Names nobody has.
        let cues = json!({ "0.0": [{ "effect": "p" }, { "effect": "own" }, { "effect": "flame" }, { "effect": "minecraft:dust{color:[1.0,0.0,0.0],scale:1.0}" }, { "effect": "other:x" }] });
        let s = made(body(), Some(json!({ "a.x": { "particle_effects": cues, "sound_effects": { "0.0": [{ "effect": "entity.cow.ambient" }, { "effect": "own" }, { "effect": "zoo:none" }] } } }))).unwrap();
        let wrong = s.wrong_cues(|id, sound| (id, sound) == ("zoo:own", false));
        let no = |name: &str, kind: &str| format!("its animation \"x\" gives off \"{name}\", and there is no {kind} of that name");
        assert_eq!(wrong, [no("p", "particle"), no("other:x", "particle"), no("own", "sound"), no("zoo:none", "sound")]);
    }

    #[test]
    fn a_script_says_how_much_comes() {
        let cues =
            json!({ "0.0": { "effect": "flame", "pre_effect_script": "variable.count = 2 + 3; v.spread = 0.25; variable.speed = query.ground_speed;" } });
        let s = made(body(), Some(json!({ "a.x": { "particle_effects": cues, "sound_effects": { "0.0": { "effect": "entity.cow.ambient", "pre_effect_script": "variable.volume = 2; variable.pitch = 9" } } } }))).unwrap();
        let a = &s.animations[0];
        assert!(a.asks);
        let facts = Facts { speed: 1.5, ..Default::default() };
        let told: Vec<_> = a.cues.iter().map(|c| c.event("zoo", facts, [1.0, 2.0, 3.0], 6, 7).unwrap()).collect();
        let CmdEvent::Particle { pos, delta, speed, count, .. } = &told[0].0 else { panic!("{told:?}") };
        assert_eq!((*pos, *delta, *speed, *count, told[0].1), ([1.0, 2.0, 3.0], [0.25; 3], 1.5, 5, 32.0));
        let CmdEvent::Sound { id, category, volume, pitch, .. } = &told[1].0 else { panic!("{told:?}") };
        assert_eq!((id.as_str(), *category, *volume, *pitch, told[1].1), ("minecraft:entity.cow.ambient", 6, 2.0, 2.0, 32.0));
    }
}
