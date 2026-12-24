//! What the clients around are told of ordinary actions, where a side by side run with
//! Mojang's server (tools/parity/java_diff.py) once found Flint silent or too loud. On the
//! flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::interact_tests::{Rx, block, click, drain, give, held, sounds, survival};
use super::redstone_tests::{TestSim, sim};
use super::update::P;
use super::*;
use crate::nbt::Tag;

const AT: P = [0, -60, 2];

/// Somebody at 0.5 0.5 and an onlooker, both in Survival.
fn pair(name: &str) -> (TestSim, (i32, Rx), (i32, Rx)) {
    let mut s = sim(name);
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [3.5, -60.0, 0.5]);
    survival(&mut s, a);
    survival(&mut s, b);
    s.track_players();
    s.flush();
    drain(&mut ra);
    drain(&mut rb);
    (s, (a, ra), (b, rb))
}

/// What a player has no room for falls with a swing of the arm (`LivingEntity.drop`), which
/// their own client is told of if it could not know.
#[test]
fn what_does_not_fit_falls_with_a_swing() {
    for (kind, own) in [("flower_pot", false), ("bookshelf", true)] {
        let (mut s, (a, mut ra), _) = pair(&format!("session_spill_{kind}"));
        let left = ItemStack::new(crate::data::items::item_id("dirt").unwrap(), 64);
        s.players.get_mut(&a).unwrap().inv.slots.iter_mut().take(36).for_each(|i| *i = left.clone());
        drain(&mut ra);
        s.give_or_drop(a, ItemStack::new(crate::data::items::item_id("stick").unwrap(), 1), own);
        assert_eq!(swings(&drain(&mut ra), a), [own]);
        assert!(s.entities.values().any(|e| matches!(&e.body, Body::Item { stack, .. } if stack.info().name == "stick")));
    }
}

/// Who builds past the highest or the lowest block is told where the limit is.
#[test]
fn the_build_height_is_told() {
    let (mut s, (a, mut ra), _) = pair("session_limits");
    let mut told = |s: &mut Sim, item: &str, y: i32, face: u8| {
        s.players.get_mut(&a).unwrap().snap.pos.y = y as f64;
        give(s, a, item, 1);
        drain(&mut ra);
        s.use_item_on(a, 0, 0, y, 2, face, [0.5, 0.5, 0.5], false);
        drain(&mut ra)
            .iter()
            .filter_map(|e| match &**e {
                Event::Message { text, overlay: true } => Some(text.to_plain()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    s.command_setblock([0, 319, 2], "stone");
    s.command_setblock([0, -64, 2], "stone");
    let (high, low) = (["The height limit for building is 319"], ["The minimum height for building is -64"]);
    assert_eq!(told(&mut s, "dirt", 319, 1), high);
    assert_eq!(told(&mut s, "water_bucket", 319, 1), high);
    assert!(told(&mut s, "stick", 319, 1).is_empty());
    assert!(told(&mut s, "dirt", 319, 2).is_empty());
    assert_eq!(told(&mut s, "stick", 320, 0), high);
    assert_eq!(told(&mut s, "dirt", -64, 0), low);
    assert_eq!(told(&mut s, "stick", -65, 1), low);
}

/// The hat in the player list is everybody's to see (`PlayerList.broadcastAll`).
#[test]
fn other_dimensions_hear_of_a_hat() {
    let (mut s, (a, _ra), (b, mut rb)) = pair("session_hat");
    s.change_dimension(b, Dim::Nether, Pos { x: 5.0, y: 100.0, z: 5.0, yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    drain(&mut rb);
    let was = s.players.get(&a).unwrap().skin_parts;
    s.handle(ToGame::SkinLayers { id: a, parts: was ^ 0x40, left_handed: false });
    assert!(drain(&mut rb).iter().any(|e| matches!(&**e, Event::HatShown { .. })));
}

fn cmd(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

/// Each swing of `id` in what was heard: whether its own client is told as well.
fn swings(l: &[Arc<Event>], who: i32) -> Vec<bool> {
    l.iter()
        .filter_map(|e| match &**e {
            Event::Swing { id, own, .. } if *id == who => Some(*own),
            _ => None,
        })
        .collect()
}

#[test]
fn a_right_click_that_does_something_swings_the_arm() {
    let (mut s, (a, _ra), (_, mut rb)) = pair("session_swing");
    s.command_setblock(AT, "lever[face=floor]");
    click(&mut s, a, AT);
    assert_eq!(swings(&drain(&mut rb), a), [false], "the player's own client saw it coming");
    // A swing under way goes on for its first half.
    s.tick += 1;
    click(&mut s, a, AT);
    assert_eq!(swings(&drain(&mut rb), a), [false; 0]);
    s.tick += 10;
    s.command_setblock(AT, "stone");
    give(&mut s, a, "stick", 1);
    click(&mut s, a, AT);
    assert_eq!(swings(&drain(&mut rb), a), [false; 0], "nothing happened");
    give(&mut s, a, "dirt", 1);
    s.use_item_on(a, 0, AT[0], AT[1], AT[2], 1, [0.5, 1.0, 0.5], false);
    assert_eq!(block(&s, [AT[0], AT[1] + 1, AT[2]]), "dirt");
    assert_eq!(swings(&drain(&mut rb), a), [false]);
    // Bedrock's game swings by itself and says so.
    s.players.get_mut(&a).unwrap().snap.edition = Edition::Bedrock;
    s.tick += 10;
    s.command_setblock(AT, "lever[face=floor]");
    click(&mut s, a, AT);
    let heard = drain(&mut rb);
    assert_eq!(swings(&heard, a), [false; 0]);
    s.handle(ToGame::SwingFor { id: a, source: "interact" });
    assert_eq!(drain(&mut rb).iter().filter(|e| matches!(&***e, Event::SwingFor { id, .. } if *id == a)).count(), 1);
}

#[test]
fn others_see_the_outer_layer_of_a_skin() {
    let (mut s, (a, mut ra), (_, mut rb)) = pair("session_skin");
    s.handle(ToGame::SkinLayers { id: a, parts: 0x7f, left_handed: true });
    s.tell_of_players();
    for heard in [drain(&mut ra), drain(&mut rb)] {
        assert!(heard.iter().any(|e| matches!(&**e, Event::Look { id, look } if *id == a && look.skin_parts == 0x7f && look.left_handed)));
        assert!(heard.iter().any(|e| matches!(&**e, Event::HatShown { on: true, .. })));
    }
}

#[test]
fn others_are_told_a_players_attributes() {
    let (mut s, (a, _ra), (_, mut rb)) = pair("session_attributes");
    cmd(&mut s, &format!("attribute p{a} scale base set 2"));
    s.tell_of_players();
    assert!(drain(&mut rb).iter().any(|e| matches!(&**e, Event::Attributes { id, list, .. } if *id == a && !list.is_empty())));
}

/// Only what changed of a player's equipment is sent, and hands swapped as just that.
#[test]
fn worn_items_are_told_slot_by_slot() {
    let (mut s, (a, _ra), (_, mut rb)) = pair("session_equipment");
    let mut told = |s: &mut Sim| {
        s.flush();
        let l = drain(&mut rb);
        l.iter()
            .filter_map(|e| match &**e {
                Event::Equipment { id, changed, swapped, .. } if *id == a => Some((*changed, *swapped)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    give(&mut s, a, "torch", 1);
    assert_eq!(told(&mut s), [(1, false)]);
    cmd(&mut s, &format!("item replace entity p{a} armor.head with iron_helmet"));
    assert_eq!(told(&mut s), [(1 << 5, false)]);
    s.handle(ToGame::SwapHands { id: a });
    assert_eq!(told(&mut s), [(3, true)]);
    assert_eq!(told(&mut s), []);
}

/// Blocks with a click of their own that says nothing to the item in the hand.
#[test]
fn blocks_go_up_against_bells_and_vaults() {
    let (mut s, (a, _ra), _) = pair("session_against");
    for b in ["bell[attachment=floor,facing=north]", "vault"] {
        s.command_setblock(AT, b);
        let above = [AT[0], AT[1] + 1, AT[2]];
        s.command_setblock(above, "air");
        give(&mut s, a, "stone", 1);
        s.use_item_on(a, 0, AT[0], AT[1], AT[2], 1, [0.5, 1.0, 0.5], false);
        assert_eq!(block(&s, above), "stone", "on a {b}");
        assert_eq!(held(&s, a).1, 0);
    }
}

#[test]
fn a_beacon_taken_away_powers_down() {
    let (mut s, _, (_, mut rb)) = pair("session_beacon");
    s.command_setblock(AT, "beacon");
    assert!(!sounds(&drain(&mut rb)).contains(&"block.beacon.deactivate"));
    s.command_setblock(AT, "air");
    let heard = sounds(&drain(&mut rb));
    assert_eq!(heard.iter().filter(|n| **n == "block.beacon.deactivate").count(), 1, "{heard:?}");
}

/// A blow of more than two points shows a dark heart for each two; the one who dies hears it.
#[test]
fn hearts_fly_and_the_dying_hear_it() {
    let (mut s, (a, _ra), (b, mut rb)) = pair("session_hearts");
    give(&mut s, a, "netherite_sword", 1);
    let p = s.players.get_mut(&a).unwrap();
    p.dress();
    p.attack_ticker = 1000;
    s.handle(ToGame::Attack { id: a, target: b });
    let heard = drain(&mut rb);
    let hearts = heard.iter().any(|e| matches!(&**e, Event::Cmd(c) if matches!(&**c, crate::game::command_out::CmdEvent::Particle { count, .. } if *count >= 1)));
    assert!(hearts, "{heard:?}");
    cmd(&mut s, &format!("kill p{b}"));
    assert!(drain(&mut rb).iter().any(|e| matches!(&**e, Event::Died { id } if *id == b)));
}

/// `/damage ... explosion at` a place: everybody hears of the place, and the message on the
/// death screen speaks of no TNT, nor of an arrow. A blast that did go off tells of no place.
#[test]
fn harm_from_nobody_tells_its_place() {
    let (mut s, (a, _ra), (_, mut rb)) = pair("session_nobody");
    let place = |heard: &[Arc<Event>]| heard.iter().find_map(|e| if let Event::Hurt { from, direct: None, .. } = &**e { Some(*from) } else { None });
    cmd(&mut s, &format!("damage p{a} 1 explosion at 5 -60 7"));
    s.flush();
    assert_eq!(place(&drain(&mut rb)), Some(Some([5.5, -60.0, 7.5])));
    for (kind, id) in [("explosion", "explosion"), ("arrow", "arrow")] {
        s.players.get_mut(&a).unwrap().invulnerable = 0;
        cmd(&mut s, &format!("damage p{a} 0.1 {kind} at 5 -60 7"));
        assert_eq!(s.death_message(a), crate::text::Text::tr(&format!("death.attack.{id}"), vec![s.display_name(a)]));
    }
    s.flush();
    drain(&mut rb);
    s.players.get_mut(&a).unwrap().invulnerable = 0;
    s.explode([-0.5, -60.0, 0.5], 1.0, false, super::explosion::Interaction::None, None, None);
    s.flush();
    assert_eq!(place(&drain(&mut rb)), Some(None));
}

/// Who whispers sees their own words, but not when a function does it for them
/// (`CommandSourceStack.sendChatMessage`).
#[test]
fn a_function_whispers_without_telling_who_does() {
    let (mut s, (a, mut ra), (b, mut rb)) = pair("session_whisper");
    let mut told = |s: &mut Sim, silent: bool| {
        let mut src = s.player_source(a).unwrap();
        src.silent = silent;
        s.run_command(src, &format!("tell p{b} psst"));
        s.flush();
        [&mut ra, &mut rb].map(|r| drain(r).iter().filter(|e| format!("{e:?}").contains("psst")).count())
    };
    assert_eq!(told(&mut s, false), [1, 1]);
    assert_eq!(told(&mut s, true), [0, 1]);
}

/// `/data merge` changes a mob where it stands: nobody loses sight of it.
#[test]
fn a_mob_changed_by_a_command_stays_in_sight() {
    let (mut s, _, (_, mut rb)) = pair("session_data");
    cmd(&mut s, "summon cow 0.5 -60 3.5 {NoAI:1b,active_effects:[{id:\"speed\",amplifier:1b,duration:-1}]}");
    s.track_mobs();
    assert!(drain(&mut rb).iter().any(|e| matches!(&**e, Event::MobsShown(_))));
    let cow = *s.mobs.list.keys().next().unwrap();
    let speed = |s: &Sim| s.mobs.list[&cow].attrs.get(crate::game::attribute::MOVEMENT_SPEED);
    let was = speed(&s);
    cmd(&mut s, "data merge entity @e[type=cow,limit=1] {CustomName:\"Moo\",Health:4f}");
    s.track_mobs();
    let heard = drain(&mut rb);
    assert!(!heard.iter().any(|e| matches!(&**e, Event::MobsHidden(_) | Event::MobsShown(_))), "{heard:?}");
    assert_eq!(s.mobs.list[&cow].health, 4.0);
    assert_eq!(speed(&s), was, "still quick from its potion");
}

/// A wild wolf's health is cut to its own when anything about it is changed, and its watchers
/// hear of it though the change says nothing of health.
#[test]
fn a_changed_mobs_health_is_told() {
    let (mut s, _, (_, mut rb)) = pair("session_wolf");
    cmd(&mut s, "summon wolf 0.5 -60 3.5 {NoAI:1b,Health:20f,attributes:[{id:\"max_health\",base:20}]}");
    let wolf = *s.mobs.list.keys().next().unwrap();
    let told = |s: &Sim| match s.mobs.list[&wolf].data.get(crate::game::mob::types_gen::meta::LIVING_ENTITY_HEALTH) {
        crate::game::mob::data::Value::Float(h) => *h,
        v => panic!("{v:?}"),
    };
    assert_eq!((s.mobs.list[&wolf].health, told(&s)), (20.0, 20.0));
    s.track_mobs();
    drain(&mut rb);
    cmd(&mut s, "data merge entity @e[type=wolf,limit=1] {Owner:\"Somebody\"}");
    assert_eq!((s.mobs.list[&wolf].health, told(&s)), (8.0, 8.0));
    s.track_mobs();
    assert!(!drain(&mut rb).is_empty());
}

/// A summoned mob that says nothing of its health has all that its attributes allow.
#[test]
fn a_mob_begins_with_all_its_health() {
    let mut s = sim("session_health");
    cmd(&mut s, "summon horse 0.5 -60 3.5 {attributes:[{id:\"max_health\",base:20}]}");
    assert_eq!(s.mobs.list.values().map(|m| m.health).collect::<Vec<_>>(), [20.0]);
}

/// Items go by the name their data gives them.
#[test]
fn items_are_named_in_messages() {
    use super::commands::item_name;
    let key = |item: &str, component: &str, value: Tag| {
        let mut st = ItemStack::new(items::item_id(item).unwrap(), 1);
        st.set_component(component, value);
        format!("{:?}", item_name(&st))
    };
    let text = |s: &str| Tag::String(s.into());
    let mut potion = crate::nbt::Compound::new();
    potion.insert("potion", text("minecraft:long_swiftness"));
    assert!(key("potion", "potion_contents", Tag::Compound(potion)).contains("item.minecraft.potion.effect.swiftness"));
    assert!(key("shield", "base_color", text("red")).contains("item.minecraft.shield.red"));
    let mut book = crate::nbt::Compound::new();
    book.insert("title", text("My days"));
    assert!(key("written_book", "written_book_content", Tag::Compound(book)).contains("My days"));
}

/// Sounds at a place reach Java players as far as they carry, and no farther.
#[test]
fn far_sounds_are_not_sent() {
    let (mut s, _, (b, mut rb)) = pair("session_far");
    let sound = |volume| Event::Sound { java: "block.stone.break", bedrock: "", pos: [23.5, -60.0, 0.5], volume, pitch: 1.0 };
    s.broadcast(sound(1.0));
    assert!(sounds(&drain(&mut rb)).is_empty(), "20 blocks away");
    s.broadcast(sound(2.0));
    assert_eq!(sounds(&drain(&mut rb)).len(), 1);
    s.players.get_mut(&b).unwrap().snap.pos.x = 8.5;
    s.broadcast(sound(1.0));
    assert_eq!(sounds(&drain(&mut rb)).len(), 1);
}
