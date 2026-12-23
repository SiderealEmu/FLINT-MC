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
