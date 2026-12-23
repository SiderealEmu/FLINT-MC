//! A wardrobe of skins (`Player::set_skin`): `/skin` opens it, `/skin of <player>` borrows the skin
//! of anybody who plays the game, and `/skin off` brings back one's own.
//!
//! Three skins are this plugin's own. Everybody sees them, on both editions. Java players see them on
//! themself, too, if the server's owner has a key to have them signed (`mineskin_key` in flint.toml).
//!
//! What somebody chose is kept under their id, and they have it on again when they come back.

use flint_plugin::prelude::*;
use flint_plugin::storage;
use std::collections::HashMap;

/// This plugin's skins: the name, what the menu calls it, the picture, and whether the arms are slim.
const OWN: [(&str, &str, &[u8], bool); 3] = [
    ("diver", "Diver", include_bytes!("../assets/diver.png"), false),
    ("knight", "Knight", include_bytes!("../assets/knight.png"), false),
    ("gardener", "Gardener", include_bytes!("../assets/gardener.png"), true),
];

/// How a skin is written down: `own wardrobe:diver`, `of Notch`.
fn written(skin: &NpcSkin) -> String {
    match skin {
        NpcSkin::Player(name) => format!("of {name}"),
        NpcSkin::Custom(id) => format!("own {id}"),
        _ => String::new(),
    }
}

fn read(skin: &str) -> Option<NpcSkin> {
    match skin.split_once(' ')? {
        ("own", id) => Some(NpcSkin::Custom(id.to_string())),
        ("of", name) => Some(NpcSkin::Player(name.to_string())),
        _ => None,
    }
}

/// What to call a skin.
fn called(skin: &NpcSkin) -> String {
    match skin {
        NpcSkin::Player(name) => format!("{name}'s skin"),
        NpcSkin::Custom(id) => {
            let name = id.rsplit(':').next().unwrap_or(id);
            let own = OWN.iter().find(|o| o.0 == name);
            format!("the {} skin", own.map_or(name, |o| o.1))
        }
        _ => "that skin".to_string(),
    }
}

#[derive(Default)]
struct Wardrobe {
    /// The menus that are open, by their numbers, and whose they are.
    open: HashMap<u32, i32>,
}

fn take_off(p: &Player) {
    storage::delete(&p.uuid);
    p.reset_skin();
    p.send_message("You wear your own skin");
}

/// Somebody who comes back has on what they wore.
fn dress(p: &Player) {
    if let Some(skin) = storage::get(&p.uuid).as_deref().and_then(read) {
        let _ = p.set_skin(skin);
    }
}

impl Plugin for Wardrobe {
    fn content() -> Content {
        OWN.iter().fold(Content::new(), |content, (name, _, picture, slim)| content.skin(name, *picture, *slim))
    }

    fn enable() -> Result<Self, String> {
        Command::new("skin").description("Wear another skin").form([]).form([part::word("of"), part::text("name")]).form([part::word("off")]).register()?;
        server::online_players().iter().for_each(dress);
        Ok(Wardrobe::default())
    }

    fn on_join(&mut self, p: Player) -> Outcome {
        dress(&p);
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players have a skin");
            return Outcome::Allow;
        };
        match args.first().map(String::as_str) {
            Some("of") => {
                let name = Command::given().text("name").unwrap_or_default().to_string();
                if let Err(e) = p.set_skin(NpcSkin::Player(name)) {
                    server::refuse(&e);
                }
            }
            Some("off") => take_off(&p),
            _ => {
                let form = OWN.iter().fold(Form::menu("Wardrobe", "What will you wear?"), |form, own| form.button(own.1));
                match p.show_form(&form.button("My own skin")) {
                    Ok(number) => _ = self.open.insert(number, p.id),
                    Err(e) => server::refuse(&e),
                }
            }
        }
        Outcome::Allow
    }

    fn on_form_response(&mut self, p: Player, form: u32, response: FormResponse) -> Outcome {
        if let (Some(_), FormResponse::Button(n)) = (self.open.remove(&form), response) {
            match OWN.get(n as usize) {
                Some(own) => {
                    if let Err(e) = p.set_skin(NpcSkin::Custom(own.0.to_string())) {
                        p.send_message(&format!("§c{e}"));
                    }
                }
                None => take_off(&p),
            }
        }
        Outcome::Allow
    }

    fn on_skin(&mut self, p: Player, skin: NpcSkin, problem: Option<String>) -> Outcome {
        match problem {
            None => {
                let _ = storage::set(&p.uuid, written(&skin));
                p.send_message(&format!("You wear {} now", called(&skin)));
            }
            Some(why) => p.send_message(&format!("§cYou cannot have {}: {why}", called(&skin))),
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Wardrobe);
