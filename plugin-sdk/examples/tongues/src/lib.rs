//! Tongues: a plugin that speaks to everybody in the language of their own game, on both
//! editions.
//!
//! - The files in `lang/` hold its texts, as those of a mod do (`Content::language`). The
//!   phrasebook, the talking stone and the enchantment are called as they say, in every player's
//!   inventory and chat.
//! - Who joins, and who clicks on a talking stone, is spoken to in their language
//!   (`Player::send_translated`).
//! - `/what` tells what the game calls the item in your hand and the block or mob you look at.
//!   `/what <language>` tells it in another one (`/what ja_jp`). The game's words come from
//!   Mojang, the first time somebody speaks a language or asks for it.

use flint_plugin::prelude::*;

struct Tongues;

impl Plugin for Tongues {
    fn content() -> Content {
        Content::new()
            .item(CustomItem::new("phrasebook", "Phrasebook", include_bytes!("../assets/phrasebook.png")).max_stack(1))
            .block(CustomBlock::new("talking_stone", "Talking Stone", include_bytes!("../assets/talking_stone.png")))
            .enchantment(CustomEnchantment::new("eloquence", "Eloquence", &["tongues:phrasebook"]).levels(3))
            .language("en_us", include_str!("../lang/en_us.json"))
            .language("de_de", include_str!("../lang/de_de.json"))
            .language("es_es", include_str!("../lang/es_es.json"))
    }

    fn enable() -> Result<Self, String> {
        Command::new("what").description("What is this called?").usage("/what [language]").register()?;
        Ok(Tongues)
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        player.send_translated("welcome", &[&player.name]);
        Outcome::Allow
    }

    fn on_interact(&mut self, player: Player, hand: Hand, _item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
        if hand == Hand::MainHand && !player.sneaking && block.is_some_and(|pos| server::get_block(pos) == "tongues:talking_stone") {
            player.send_translated("stone_says", &[]);
        }
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let CommandSender::Player(player) = sender else {
            server::reply("Only players look at things");
            return Outcome::Allow;
        };
        let own = player.language();
        let language = args.first().unwrap_or(&own);
        let say = |key: &str, name: String| server::reply(&player.translate(key, &[&name, language]));
        if let Some(item) = &player.held_item {
            say("in_hand", item.name_in(language));
        }
        match player.looking_at(20.0).map(|hit| hit.target) {
            Some(RayTarget::Block(b)) => say("in_sight", server::name_of(Named::Block, &b.block, language)),
            Some(RayTarget::Entity(e)) => say("in_sight", server::name_of(Named::Entity, &e.kind, language)),
            None => say("biome", server::name_of(Named::Biome, &server::biome(player.location.block()), language)),
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Tongues);
