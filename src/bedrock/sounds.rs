//! Java sound ids to the names Bedrock's PlaySound packet takes, for sounds named by their
//! Java id (`/playsound`, plugins). The table is GeyserMC's (MIT), packed by
//! tools/gen_sounds.py; an id that is not in it has the same name in both editions.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

static TABLE_Z: &[u8] = include_bytes!("../../assets/bedrock_sounds.z");

/// Bedrock name, pitch factor, volume factor.
type Entry = (&'static str, f32, f32);

fn table() -> &'static HashMap<&'static str, Entry> {
    static TABLE: OnceLock<HashMap<&'static str, Entry>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut text = String::new();
        flate2::read::ZlibDecoder::new(TABLE_Z).read_to_string(&mut text).expect("sound table");
        // Read once and kept for good, like the other tables.
        let text: &'static str = Box::leak(text.into_boxed_str());
        text.lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                Some((f.next()?, (f.next()?, f.next()?.parse().ok()?, f.next()?.parse().ok()?)))
            })
            .collect()
    })
}

/// The Bedrock sound for a Java sound id (with or without `minecraft:`) or a plugin's own,
/// and what to multiply the pitch and the volume by.
pub fn bedrock(java: &str) -> (&str, f32, f32) {
    if let Some(own) = crate::plugin::content::get().and_then(|c| c.sound(java)) {
        // (A Bedrock client plays nothing from further away than 16 blocks at volume 1.)
        return (&own.bedrock, 1.0, (own.range as f32 / 16.0).max(1.0));
    }
    let id = java.strip_prefix("minecraft:").unwrap_or(java);
    match table().get(id) {
        Some(&(name, pitch, volume)) => (name, pitch, volume),
        None => (id, 1.0, 1.0),
    }
}

/// The other way: what Java calls a sound of Bedrock's (`random.orb`), without `minecraft:`. Of several that sound
/// so there, the one that sounds most as it does here, and of those the one whose name says most of the same.
pub fn java(bedrock: &str) -> Option<&'static str> {
    let as_it_is = |&(_, pitch, volume): &Entry| (pitch - 1.0).abs() + (volume - 1.0).abs();
    let same = table().iter().filter(|(_, e)| e.0 == bedrock);
    // (`random.orb` is that of `experience_orb`, and `mob.zombie.say` a zombie's, not a zombie villager's.)
    let theirs: Vec<&str> = bedrock.split(['.', '_']).collect();
    let unlike = |java: &str| {
        let ours: Vec<&str> = java.split(['.', '_']).collect();
        (theirs.iter().filter(|w| !ours.contains(w)).count(), ours.iter().filter(|w| !theirs.contains(w)).count())
    };
    same.min_by(|(a, x), (b, y)| as_it_is(x).total_cmp(&as_it_is(y)).then_with(|| unlike(a).cmp(&unlike(b))).then(a.cmp(b))).map(|(java, _)| *java)
}

/// The same for a sound that is heard so many blocks away, whatever is usual for it: a song, a
/// horn's call.
pub fn carried(java: &str, blocks: f32) -> (Cow<'_, str>, f32, f32) {
    let (name, pitch, volume) = bedrock(java);
    if let Some(own) = crate::plugin::content::get().and_then(|c| c.sound(java)) {
        let name = if own.far.is_some() { crate::plugin::sounds::far_name(name).into() } else { name.into() };
        return (name, pitch, (blocks.max(own.range as f32) / 16.0).max(1.0));
    }
    (name.into(), pitch, volume * (blocks / 16.0).max(1.0))
}

/// How far a mob's sound carries in a Bedrock game: 16 blocks at volume 1 and further when
/// louder, by Mojang's own sound list (tools/bedrock_sound_reach.py holds this to it). Only the
/// everyday sounds are looked at; any other may carry as far as it likes.
fn carries(entity: &str, event: &str) -> f64 {
    if !matches!(
        event,
        "step" | "ambient" | "ambient.in.water" | "swim" | "splash" | "flop" | "eat" | "drink" | "hurt" | "hurt.in.water" | "death" | "death.in.water"
    ) {
        return f64::INFINITY;
    }
    match entity.strip_prefix("minecraft:") {
        Some("warden" | "phantom") => 160.0,
        Some("ghast") => 80.0,
        Some("happy_ghast") => 64.0,
        Some("nautilus" | "zombie_nautilus") => 48.0,
        Some("blaze" | "horse" | "sulfur_cube") => 32.0,
        // (Nor is anything known of what a plugin made.)
        Some("ender_dragon") | None => f64::INFINITY,
        Some(_) => 20.0,
    }
}

/// From how far away a mob's sound is worth telling a Bedrock client: a little further than it
/// carries, for whoever comes closer while it lasts, and for the camera behind the player.
pub fn worth_telling(entity: &str, event: &str) -> f64 {
    carries(entity, event) + 12.0
}

/// The Java ids of the sounds that Bedrock has too, and of plugins' own.
pub fn names() -> Vec<String> {
    let mut out: Vec<String> = table().keys().map(|k| k.to_string()).collect();
    out.sort_unstable();
    out.extend(crate::plugin::content::get().into_iter().flat_map(|c| c.sounds()).map(|s| s.id.clone()));
    out
}

#[cfg(test)]
mod tests {
    use super::bedrock;

    #[test]
    fn java_sounds_get_bedrock_names() {
        assert_eq!(bedrock("minecraft:entity.enderman.teleport"), ("mob.endermen.portal", 1.0, 1.0));
        assert_eq!(bedrock("entity.player.levelup"), ("random.levelup", 1.0, 1.0));
        assert_eq!(bedrock("minecraft:entity.camel.saddle"), ("mob.horse.leather", 0.8, 0.5));
        // Same name in both editions, and names nobody knows, go through as they are.
        assert_eq!(bedrock("minecraft:ambient.cave"), ("ambient.cave", 1.0, 1.0));
        assert_eq!(bedrock("mypack:custom.sound"), ("mypack:custom.sound", 1.0, 1.0));
    }

    #[test]
    fn a_plugins_sound_goes_by_its_name_in_the_pack() {
        use crate::plugin::{CustomSound, SoundCategory, content, sounds};
        let files = vec![sounds::tests::ogg(1)];
        let horn = CustomSound { name: "horn".into(), files, subtitle: None, range: Some(40), category: SoundCategory::Block, long: false };
        let declared = content::Declared { sounds: vec![("ship".into(), horn)], ..Default::default() };
        let _content = content::tests::with_content(content::Registry::build(content::check(declared), 900).unwrap());
        assert_eq!((bedrock("ship:horn"), bedrock("ship:bell")), (("ship.horn", 1.0, 2.5), ("ship:bell", 1.0, 1.0)));
    }
}

#[cfg(test)]
mod reach_tests {
    use super::worth_telling;

    #[test]
    fn only_everyday_sounds_of_known_mobs_end_somewhere() {
        assert_eq!(worth_telling("minecraft:cow", "step"), 32.0);
        assert_eq!(worth_telling("minecraft:ghast", "ambient"), 92.0);
        for (entity, event) in
            [("minecraft:ender_dragon", "hurt"), ("minecraft:vindicator", "ambient.in.raid"), ("flint_ships:gull", "ambient"), ("", "splash")]
        {
            assert_eq!(worth_telling(entity, event), f64::INFINITY, "{entity} {event}");
        }
    }
}
