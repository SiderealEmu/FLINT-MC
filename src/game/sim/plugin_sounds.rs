//! What players are about to hear, as plugins have a say in it (plugin API 0.130: `shape-sounds`,
//! `on-sounds`).
//!
//! Sounds come from everywhere in the game, in the middle of a tick and from several areas side by
//! side, where no plugin can be asked. So those of a player whose sounds are shaped are laid aside as
//! they are sent (`post::Tx::sift`), and once all levels are through, plugins are asked about all of
//! them at once. Everybody else's go straight on: one look at a flag for each thing that is sent.
//!
//! A Bedrock player is told most sounds in Bedrock's own words (`LevelSound`), which say nothing of
//! how the sound is made. The Java sound of the same thing goes out right beside it, to Bedrock
//! players too, whose connections pass over it. So that is what plugins hear of.

use super::plugins::api_loc;
use super::*;
use crate::data::start_files::full;
use crate::game::Blast;
use crate::game::command_out::CmdEvent;
use crate::game::post::{Kept, Sift};
use crate::plugin::{self as pl, sounds};
use std::collections::BTreeMap;

/// How many sounds plugins are told of in a tick, and how many pairs of a sound and who hears it.
/// All others are heard as they are.
const MOST_SOUNDS: usize = 512;
const MOST_HEARD: usize = 8192;

/// Bedrock's sound of something and Java's are not made at quite the same place: one may be at the
/// feet and the other at the head.
const TOGETHER: f64 = 2.0;

/// Music, records and what has the slider of the menus or of everything is no sound of the world's:
/// a melody that `/playsound` plays for somebody.
fn of_the_world(category: u8) -> bool {
    !matches!(category, 0 | 1 | 2 | 10)
}

fn sift_java(ev: &Arc<Event>) -> Sift {
    match &**ev {
        Event::Sound { java, .. } | Event::MobSound { java, .. } | Event::SoundFrom { java, .. } if !java.is_empty() => Sift::Aside,
        ev => sift_other(ev),
    }
}

fn sift_bedrock(ev: &Arc<Event>) -> Sift {
    match &**ev {
        Event::Sound { .. } | Event::MobSound { .. } | Event::SoundFrom { .. } => Sift::Aside,
        Event::LevelSound { .. } | Event::ActorSound { .. } | Event::PlayerSound { .. } | Event::PlayerBlockSound { .. } => Sift::Aside,
        ev => sift_other(ev),
    }
}

fn sift_other(ev: &Event) -> Sift {
    match ev {
        Event::Cmd(cmd) => match &**cmd {
            CmdEvent::Sound { category, .. } | CmdEvent::SoundFrom { category, .. } if of_the_world(*category) => Sift::Aside,
            CmdEvent::StopSound { .. } => Sift::AfterAll,
            _ => Sift::Through,
        },
        // (Afterwards they are somewhere else.)
        ev if ev.places().is_some() => Sift::AfterAll,
        _ => Sift::Through,
    }
}

/// A sound as plugins are told of it.
fn told(ev: &Event) -> Option<pl::HeardSound> {
    let sound = |id: String, category: u8, pos: [f64; 3], volume: f32, pitch: f32, range: Option<f32>, source: Option<i32>| {
        let carries = range.unwrap_or_else(|| pl::content::get().and_then(|c| c.sound(&id)).map_or(16.0, |s| s.range as f32) * volume.max(1.0));
        Some(pl::HeardSound { sound: id, at: pl::Vec3 { x: pos[0], y: pos[1], z: pos[2] }, volume, pitch, category: sounds::numbered(category), carries, source, hearers: Vec::new() })
    };
    match ev {
        Event::Sound { java, pos, volume, pitch, .. } if !java.is_empty() => sound(full(java), crate::java::conn::sound_source(java) as u8, *pos, *volume, *pitch, None, None),
        Event::MobSound { java, pos, volume, pitch, source, .. } if !java.is_empty() => sound(full(java), *source, *pos, *volume, *pitch, None, None),
        Event::SoundFrom { id, java, pos, volume, pitch, source } if !java.is_empty() => sound(full(java), *source, *pos, *volume, *pitch, None, Some(*id)),
        // Bedrock's lids are heard by themselves, a little after Java's.
        Event::LevelSound { pos, name, state, .. } if *state != 0 => {
            let lid = lid_sounds(registry().block_of(*state).name)?;
            let java = [(lid.bedrock_open, lid.open), (lid.bedrock_close, lid.close)].into_iter().find(|(bedrock, _)| bedrock == name)?.1;
            sound(full(java), 4, *pos, 0.5, 0.95, None, None)
        }
        Event::Cmd(cmd) => match &**cmd {
            CmdEvent::Sound { id, range, category, pos, volume, pitch, .. } => sound(id.clone(), *category, *pos, *volume, *pitch, *range, None),
            CmdEvent::SoundFrom { entity, id, range, category, pos, volume, pitch, .. } => sound(id.clone(), *category, *pos, *volume, *pitch, *range, Some(*entity)),
            _ => None,
        },
        _ => None,
    }
}

/// The sound of an explosion by itself, as players' games make it when they are told of one.
pub(super) fn bang(center: [f64; 3], blast: Blast) -> Option<Event> {
    let (id, range) = match blast {
        Blast::Own(own, _) => own.sound.as_ref().map(|s| (full(&s.id), s.range))?,
        blast => (blast.look().2.to_string(), None),
    };
    let pitch = (1.0 + (fastrand::f32() - fastrand::f32()) * 0.2) * 0.7;
    Some(Event::Cmd(Arc::new(CmdEvent::Sound { id, range, category: 4, pos: center, volume: 4.0, pitch, seed: fastrand::i64(..) })))
}

/// Where a sound for Bedrock's players alone is made.
fn bedrock_only(ev: &Event) -> Option<[f64; 3]> {
    match ev {
        Event::LevelSound { pos, .. } | Event::ActorSound { pos, .. } | Event::PlayerSound { pos, .. } | Event::PlayerBlockSound { pos, .. } => Some(*pos),
        _ => None,
    }
}

/// Where a sound is made that Bedrock's players are told of in other words, if they are.
fn java_only(ev: &Event) -> Option<[f64; 3]> {
    match ev {
        Event::Sound { bedrock: "", pos, .. } | Event::MobSound { bedrock: "", pos, .. } | Event::SoundFrom { pos, .. } => Some(*pos),
        _ => None,
    }
}

/// What is one and the same for all who hear it. (What a command or a plugin plays is wrapped for each of
/// them by itself.)
fn same(ev: &Arc<Event>) -> *const () {
    match &**ev {
        Event::Cmd(cmd) => Arc::as_ptr(cmd).cast(),
        _ => Arc::as_ptr(ev).cast(),
    }
}

/// One sound a player is about to hear: which of what was laid aside tells what it is, and which else
/// is the same sound.
struct Heard {
    named: usize,
    other: Option<usize>,
}

/// What a Bedrock player hears of all this: of two that stand together, the Java sound says what the
/// Bedrock one is.
fn heard_on_bedrock(kept: &[Kept<Arc<Event>>]) -> Vec<Heard> {
    let mut taken = vec![false; kept.len()];
    let mut heard = Vec::new();
    for (i, k) in kept.iter().enumerate() {
        if k.note && java_only(&k.what).is_none() {
            // Their own game makes this one: their landing, their swing, their work at an anvil.
            continue;
        }
        if let Some(at) = bedrock_only(&k.what) {
            let same = |j: &usize| {
                let there = kept.get(*j).filter(|_| !taken[*j]).and_then(|k| java_only(&k.what));
                there.is_some_and(|p| (0..3).map(|a| (p[a] - at[a]).powi(2)).sum::<f64>() <= TOGETHER * TOGETHER)
            };
            match i.checked_sub(1).into_iter().chain([i + 1]).find(same) {
                Some(j) => {
                    taken[j] = true;
                    heard.push(Heard { named: j, other: Some(i) });
                }
                None => heard.push(Heard { named: i, other: None }),
            }
        } else if java_only(&k.what).is_none() {
            heard.push(Heard { named: i, other: None });
        }
    }
    heard
}

impl Sim {
    /// A plugin has a say in what a player hears from now on.
    pub(super) fn plug_shape_sounds(&mut self, id: i32) -> Result<(), String> {
        let p = self.players.get(&id).ok_or_else(|| format!("no player has the id {id}"))?;
        p.tx.sift(Some(if p.snap.edition == Edition::Java { sift_java } else { sift_bedrock }));
        self.plugins.shaping = true;
        Ok(())
    }

    /// All levels are through with their tick, and players are about to be sent what came of it.
    pub(super) fn plugin_sounds(&mut self) {
        if self.plugins.shaping {
            self.shape_sounds();
        }
    }

    fn shape_sounds(&mut self) {
        let here: std::collections::HashSet<i32> = self.players.all_ids().copied().collect();
        let shaped = self.with_plugins(|rt, _| rt.shaped(|id| here.contains(&id))).unwrap_or_default();
        let mut all = Vec::new();
        for p in self.players.all().filter(|p| p.tx.is_sifted()) {
            if shaped.contains(&p.snap.id) {
                all.push((p.snap.id, p.snap.edition, p.tx.take_aside()));
            } else {
                p.tx.sift(None);
            }
        }
        self.plugins.shaping = !shaped.is_empty();
        all.retain(|(_, _, kept)| !kept.is_empty());
        if all.is_empty() {
            return;
        }
        all.sort_unstable_by_key(|a| a.0);

        // What there is to hear, each sound once, and which of them every player hears.
        let mut sounds: Vec<pl::HeardSound> = Vec::new();
        let mut known: HashMap<*const (), Option<u32>> = HashMap::new();
        let mut hearers = Vec::new();
        let mut pairs = 0;
        // By the player's place in `all`: the sound's number, and what of theirs it is.
        let mut theirs: Vec<Vec<(u32, Heard)>> = Vec::with_capacity(all.len());
        for (id, edition, kept) in &all {
            let heard = match edition {
                Edition::Java => (0..kept.len()).map(|named| Heard { named, other: None }).collect(),
                Edition::Bedrock => heard_on_bedrock(kept),
            };
            let mut mine = Vec::new();
            for h in heard {
                let ev = &kept[h.named].what;
                let number = *known.entry(same(ev)).or_insert_with(|| {
                    let s = told(ev).filter(|_| sounds.len() < MOST_SOUNDS)?;
                    sounds.push(s);
                    Some(sounds.len() as u32 - 1)
                });
                if let Some(n) = number.filter(|_| pairs < MOST_HEARD) {
                    pairs += 1;
                    sounds[n as usize].hearers.push(*id);
                    mine.push((n, h));
                }
            }
            if let Some(p) = self.players.get(id).filter(|_| !mine.is_empty()) {
                let [x, y, z] = p.eye();
                let ears = pl::Location { x, y, z, ..api_loc(p.snap.pos, p.snap.dim) };
                let edition = if *edition == Edition::Java { pl::Edition::Java } else { pl::Edition::Bedrock };
                hearers.push(pl::Hearer { player: *id, edition, ears });
            }
            theirs.push(mine);
        }
        let mut instead: BTreeMap<(u32, i32), Vec<pl::PlayedSound>> = match sounds.is_empty() {
            true => BTreeMap::new(),
            false => self.with_plugins(|rt, h| rt.on_sounds(h, &sounds, &hearers)).unwrap_or_default(),
        };

        // Off they go, in the order they came.
        for ((id, _, kept), mine) in all.into_iter().zip(theirs) {
            let Some(p) = self.players.get(&id) else { continue };
            let mut changed: Vec<Option<Vec<Event>>> = Vec::new();
            for (n, h) in mine {
                if let Some(list) = instead.remove(&(n, id)) {
                    changed.resize_with(kept.len(), || None);
                    changed[h.named] = Some(list.into_iter().map(|s| played(s, &sounds[n as usize])).collect());
                    if let Some(o) = h.other {
                        changed[o] = Some(Vec::new());
                    }
                }
            }
            for (i, k) in kept.into_iter().enumerate() {
                match changed.get_mut(i).and_then(Option::take) {
                    Some(list) => list.into_iter().for_each(|ev| p.send_unshaped(ev)),
                    None if k.note => {}
                    None => {
                        let _ = p.tx.send_through(k.what);
                    }
                }
            }
        }
    }
}

/// What a plugin plays in place of `was`, by the same slider.
fn played(s: pl::PlayedSound, was: &pl::HeardSound) -> Event {
    let pos = [s.at.x, s.at.y, s.at.z];
    Event::Cmd(Arc::new(CmdEvent::Sound { id: s.sound, range: None, category: sounds::category(was.category), pos, volume: s.volume, pitch: s.pitch, seed: fastrand::i64(..) }))
}
