//! A music disc, a goat horn's call and two paintings of a plugin's own, for players of both
//! editions: `/gallery` hands over all of them, `/gallery disc` just the one.
//!
//! The disc also lies in the chests of dungeons, and the painting of a spark turns up by chance when
//! somebody hangs one of the game's own painting items. The other one is only for who has its item.
//!
//! And the game's own jukeboxes look a little different: the disc on top of them turns.
//!
//! The tune, the call and the pictures were made for this example.

use flint_plugin::prelude::*;

/// What `/gallery` can be asked for.
const PIECES: [&str; 4] = ["disc", "horn", "dawn", "spark"];

fn piece(name: &str) -> ItemStack {
    match name {
        "disc" => ItemStack::new("gallery:waltz_disc", 1),
        "horn" => ItemStack::horn("gallery:muster"),
        _ => ItemStack::painting(&format!("gallery:{name}")),
    }
}

struct Gallery;

impl Plugin for Gallery {
    fn content() -> Content {
        let waltz = CustomSound::new("waltz", include_bytes!("../assets/waltz.ogg")).category(SoundCategory::Record).long();
        let muster = CustomSound::new("muster", include_bytes!("../assets/muster.ogg")).category(SoundCategory::Record).subtitle("A horn musters");
        Content::new()
            .sound(waltz)
            .song(CustomSong::new("waltz", "waltz", "Flint - Waltz for Sparks").comparator(9))
            .item(CustomItem::new("waltz_disc", "Music Disc", include_bytes!("../assets/waltz_disc.png")).disc("waltz").rarity(Rarity::Uncommon))
            .loot(LootChange::table("minecraft:chests/simple_dungeon").add(LootPool::new().item("gallery:waltz_disc", 1..=1, 1).chance(0.2)))
            .sound(muster)
            .horn(CustomHorn::new("muster", "muster", "Muster").seconds(3.0).range(128.0))
            .painting(CustomPainting::new("dawn", include_bytes!("../assets/dawn.png"), 4, 2).title("Dawn over the Hills").author("Flint"))
            .painting(CustomPainting::new("spark", include_bytes!("../assets/spark.png"), 1, 1).title("Spark").author("Flint").common())
            .picture_change(PictureChange::new("block/jukebox_top", include_bytes!("../assets/jukebox_top.png")).moves(PictureMoves::every(3)))
            .language("de_de", include_str!("../lang/de_de.json"))
    }

    fn enable() -> Result<Self, String> {
        Command::new("gallery").description("Take something from the gallery").op_level(2).form([]).form([part::choice("piece", &PIECES)]).register()?;
        Ok(Gallery)
    }

    fn on_command(&mut self, sender: CommandSender, _: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can take something from the gallery");
            return Outcome::Allow;
        };
        for name in PIECES.iter().filter(|name| args.first().is_none_or(|one| one == *name)) {
            if let Err(e) = p.give_stack(&piece(name)) {
                server::refuse(&e);
            }
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Gallery);
