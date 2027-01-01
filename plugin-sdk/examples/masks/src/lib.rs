//! Masks: put one on, and everybody else sees somebody else (`Player::disguise`).
//!
//! The fox mask makes a fox of whoever wears it, the stranger's mask a person in this plugin's own
//! skin whom nobody knows: no name over their head, no face of theirs. Whoever takes it off is
//! themself again. Only the look is changed: they run, fight and die as ever, and the player list
//! still names them.
//!
//! The paper wings go with either of them. They are a chestplate that glides (`ArmourSpec::glides`)
//! and of which nothing but the wings is seen, for as long as paper lasts.
//!
//! The tortoise shell is a chestplate too, and looks like none: what is seen on its wearer's back is a model
//! (`Player::wear_model`), which goes wherever their body goes.
//!
//! `/mask as <what> [more]` makes operators look like anything there is: `/mask as sheep {Color:14b}`,
//! `/mask as gems:ruby_beetle`. `/mask off` ends it, and `/mask who <player>` tells who is behind it.

use flint_plugin::prelude::*;

const FOX: &str = "masks:fox_mask";
const STRANGER: &str = "masks:stranger_mask";
const SHELL: &str = "masks:tortoise_shell";
/// The slots of an inventory that are worn on the head and the trunk.
const HEAD: usize = 39;
const CHEST: usize = 38;

/// What a thing on somebody's head makes of them.
fn behind(item: Option<&ItemStack>) -> Option<Disguise> {
    match item?.id.as_str() {
        FOX => Some(Disguise::of("minecraft:fox").nameless()),
        STRANGER => Some(Disguise::person(NpcSkin::Custom("stranger".into())).nameless()),
        _ => None,
    }
}

fn put_on(p: &Player, look: &Disguise) {
    match p.disguise(look) {
        Ok(()) => p.send_action_bar("Nobody knows you now"),
        Err(e) => p.send_action_bar(&format!("§c{e}")),
    }
}

/// The shell on their back, or nothing there.
fn carry(p: &Player, chest: Option<&ItemStack>) {
    if chest.is_none_or(|i| i.id != SHELL) {
        p.take_off_model("shell");
    } else if let Err(e) = p.wear_model("shell", &WornModel::new("tortoise_shell")) {
        p.send_action_bar(&format!("§c{e}"));
    }
}

/// Somebody who comes with a mask or the shell on.
fn look_at(p: &Player) {
    let on = server::inventory(p.id);
    let at = |slot: usize| on.get(slot).and_then(Option::as_ref);
    if let Some(look) = behind(at(HEAD)) {
        put_on(p, &look);
    }
    carry(p, at(CHEST));
}

struct Masks;

impl Plugin for Masks {
    fn content() -> Content {
        let mask = |id: &str, name: &str, picture: &[u8], worn: &[u8]| {
            CustomItem::new(id, name, picture).armour(ArmourSpec::new(ArmourPiece::Helmet, ArmourLook::Leather).protection(0).worn(worn).no_shade())
        };
        let wings = ArmourSpec::new(ArmourPiece::Chestplate, ArmourLook::Leather)
            .protection(0)
            .durability(60)
            .glides()
            .worn(&[])
            .wings(include_bytes!("../assets/paper_wings_worn.png"));
        // (`worn(&[])`: no armour is drawn on them.)
        // (All clear: what is seen is the model on their back.)
        let shell = ArmourSpec::new(ArmourPiece::Chestplate, ArmourLook::Leather).protection(5).durability(300).worn(include_bytes!("../assets/nothing_worn.png"));
        Content::new()
            .item(CustomItem::new("paper_wings", "Paper Wings", include_bytes!("../assets/paper_wings.png")).armour(wings))
            .model(
                CustomModel::new("tortoise_shell", include_str!("../assets/tortoise_shell.json"))
                    .texture("plates", include_bytes!("../assets/tortoise_shell_worn.png"))
                    .texture("rim", include_bytes!("../assets/tortoise_shell_rim.png")),
            )
            .item(CustomItem::new("tortoise_shell", "Tortoise Shell", include_bytes!("../assets/tortoise_shell.png")).armour(shell))
            .item(mask("fox_mask", "Fox Mask", include_bytes!("../assets/fox_mask.png"), include_bytes!("../assets/fox_mask_worn.png")))
            .item(mask("stranger_mask", "Stranger's Mask", include_bytes!("../assets/stranger_mask.png"), include_bytes!("../assets/stranger_mask_worn.png")))
            .skin("stranger", include_bytes!("../assets/stranger.png"), false)
            .recipe(CustomRecipe::shaped("fox_mask", &["o o", "ooo", " w "]).key('o', "minecraft:orange_wool").key('w', "minecraft:white_wool").makes(FOX, 1))
            .recipe(CustomRecipe::shaped("stranger_mask", &["pap"]).key('p', "minecraft:purple_wool").key('a', "minecraft:amethyst_shard").makes(STRANGER, 1))
            .recipe(
                CustomRecipe::shaped("paper_wings", &["pdp", "psp", "p p"])
                    .key('p', "minecraft:paper")
                    .key('d', "minecraft:purple_dye")
                    .key('s', "minecraft:string")
                    .makes("masks:paper_wings", 1),
            )
            .recipe(CustomRecipe::shaped("tortoise_shell", &["sss", "sss", "s s"]).key('s', "minecraft:turtle_scute").makes(SHELL, 1))
    }

    fn enable() -> Result<Self, String> {
        Command::new("mask")
            .description("Look like somebody else")
            .op_level(2)
            .form([part::word("as"), part::rest("what")])
            .form([part::word("off")])
            .form([part::word("who"), part::player("player")])
            .register()?;
        server::online_players().iter().for_each(look_at);
        Ok(Masks)
    }

    fn on_join(&mut self, p: Player) {
        look_at(&p);
    }

    fn on_wear(&mut self, p: Player, slot: EquipmentSlot, item: Option<ItemStack>, was: Option<ItemStack>) {
        if slot == EquipmentSlot::Chest {
            return carry(&p, item.as_ref());
        }
        if slot != EquipmentSlot::Head {
            return;
        }
        match behind(item.as_ref()) {
            Some(look) => put_on(&p, &look),
            None if behind(was.as_ref()).is_some() => {
                p.undisguise();
                p.send_action_bar("You are yourself again");
            }
            None => {}
        }
    }

    fn on_command(&mut self, sender: CommandSender, _: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players have a face to hide");
            return Outcome::Allow;
        };
        match args.first().map(String::as_str) {
            Some("as") => {
                let look = Disguise::of(&args[1]).data(&args[2..].join(" "));
                match p.disguise(&look) {
                    Ok(()) => server::reply(&format!("Everybody takes you for a {} now", look.kind)),
                    Err(e) => server::refuse(&e),
                }
            }
            Some("off") => {
                p.undisguise();
                server::reply("You are yourself again");
            }
            _ => {
                let Some(who) = Command::given().players("player").pop() else { return Outcome::Allow };
                server::reply(&match who.disguised_as() {
                    Some(d) => format!("That {} is {}", d.kind, who.name),
                    None => format!("{} looks like {}", who.name, who.name),
                });
            }
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Masks);
