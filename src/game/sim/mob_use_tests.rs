//! Items used on mobs, where a comparison of every item on every mob with vanilla
//! (tools/parity/interact_sweep.py) found Flint different.

use super::brain_tests::{calm, nbt};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;

fn world(name: &str) -> (TestSim, i32) {
    let mut t = sim(name);
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    (t, p)
}

fn hold(t: &mut Sim, p: i32, item: &str, n: u8) {
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, stack(item, n));
}

#[test]
fn a_players_reach_is_an_attribute() {
    let (mut t, p) = world("mob-use-reach");
    let mut fed = |t: &mut TestSim, far: f64| {
        let c = t.summon_nbt("cow", [0.5, -60.0, far], &nbt("{NoAI:1b}")).unwrap();
        hold(t, p, "wheat", 9);
        t.interact_mob(p, c, 0);
        t.mobs.list[&c].in_love > 0
    };
    // Three blocks and three more, from the eyes to the cow's box (0.45 to each side).
    assert_eq!((fed(&mut t, 6.5), fed(&mut t, 7.2)), (true, false));
    t.players.get_mut(&p).unwrap().gamemode = 1;
    assert_eq!((fed(&mut t, 8.5), fed(&mut t, 9.2)), (true, false), "two blocks more in creative mode");
    t.players.get_mut(&p).unwrap().gamemode = 0;
    t.console_command("attribute @p entity_interaction_range base set 20", false);
    assert_eq!((fed(&mut t, 22.5), fed(&mut t, 26.0)), (true, false));
}

#[test]
fn a_chest_closes_out_of_reach() {
    let (mut t, p) = world("mob-use-chest");
    let mut open = |t: &mut TestSim, z: i32, far: f64| {
        t.command_setblock([0, -60, z], "chest");
        t.players.get_mut(&p).unwrap().snap.pos.z = z as f64 - 1.0;
        t.handle(ToGame::UseItemOn { id: p, x: 0, y: -60, z, face: 2, cursor: [0.5; 3], hand: 0, sneaking: false, seq: 1 });
        t.check_screens();
        assert_ne!(t.players[&p].menu.kind, MenuKind::Inventory, "it opens");
        t.players.get_mut(&p).unwrap().snap.pos.z = z as f64 - far;
        t.check_screens();
        t.players[&p].menu.kind != MenuKind::Inventory
    };
    // Four and a half blocks and four more, from the eyes to the nearest side.
    assert_eq!((open(&mut t, 3, 8.4), open(&mut t, 6, 8.6)), (true, false));
}

/// `Equippable.equipOnTarget`: what goes on with a click goes on whoever it fits, if the click
/// did nothing else.
#[test]
fn what_goes_on_with_a_click_goes_on_anybody_it_fits() {
    let (mut t, p) = world("mob-use-equip");
    let mut at = 1.0;
    let mut used = |t: &mut TestSim, mob: &str, data: &str| {
        at += 0.5;
        let m = t.summon_nbt(mob, [0.5, -60.0, at], &nbt(data)).unwrap();
        t.interact_mob(p, m, 0);
        let left = t.players[&p].inv.held().count;
        (t.mobs.list[&m].equipment.iter().map(|s| if s.is_empty() { "" } else { s.info().name }).collect::<String>(), left)
    };
    hold(&mut t, p, "saddle", 3);
    assert_eq!(used(&mut t, "skeleton_horse", "{NoAI:1b,Tame:0b}"), ("saddle".into(), 2), "a wild one, too");
    assert_eq!(used(&mut t, "donkey", "{NoAI:1b,Tame:0b}"), (String::new(), 2));
    assert_eq!(used(&mut t, "zombie", "{NoAI:1b}"), (String::new(), 2));
    // A pack's hat.
    let hat = nbt("{slot:\"head\",equip_on_interact:1b}");
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.slots[sel] = stack("gold_block", 3);
    pl.inv.slots[sel].set_component("equippable", crate::nbt::Tag::Compound(hat));
    assert_eq!(used(&mut t, "zombie", "{NoAI:1b}"), ("gold_block".into(), 2));
    assert_eq!(used(&mut t, "armor_stand", "{Marker:0b}"), ("gold_block".into(), 1));
    let (other, _rx) = join(&mut t, [0.5, -60.0, 1.5]);
    t.interact_player(p, other, 0);
    assert_eq!(t.players[&other].inv.slots[inventory::HEAD].info().name, "gold_block");
    assert!(t.players[&p].inv.held().is_empty());
}

/// Only what lives takes a name from a tag.
#[test]
fn name_tags_turn_the_item_in_a_frame() {
    let (mut t, p) = world("mob-use-frame");
    t.set_block(0, -59, 1, st("stone", &[]), true);
    let frame = t.summon_nbt("item_frame", [0.5, -59.0, 2.0], &nbt("{Facing:3b,Item:{id:\"minecraft:stone\",count:1}}")).unwrap();
    let cow = t.summon_nbt("cow", [1.5, -60.0, 2.5], &nbt("{NoAI:1b}")).unwrap();
    hold(&mut t, p, "name_tag", 3);
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.slots[sel].set_component("custom_name", crate::nbt::Tag::String("Bob".into()));
    t.interact_mob(p, frame, 0);
    assert_eq!(t.players[&p].inv.held().count, 3);
    let saved = t.mob_nbt(frame).unwrap();
    assert_eq!((saved.int("ItemRotation"), saved.get("CustomName").is_some()), (Some(1), false));
    t.interact_mob(p, cow, 0);
    assert_eq!(t.players[&p].inv.held().count, 2);
    assert!(t.mob_nbt(cow).unwrap().get("CustomName").is_some());
}

#[test]
fn whose_arm_the_server_swings() {
    let mut t = sim("mob-use-arm");
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let mut own = |t: &mut TestSim, item: &str, ty: &str, data: &str| {
        let m = t.summon_nbt(ty, [0.5, -60.0, 2.5], &nbt(data)).unwrap();
        t.console_command(&format!("item replace entity @p weapon.mainhand with {item}"), false);
        t.tick += 20;
        while rx.try_recv().is_ok() {}
        t.interact_mob(p, m, 0);
        t.mobs.list.get_mut(&m).unwrap().removed = true;
        let mut told = Vec::new();
        while let Ok(e) = rx.try_recv() {
            if let Event::Swing { id, own, .. } = &*e
                && *id == p
            {
                told.push(*own);
            }
        }
        told.contains(&true)
    };
    // What the client foresees it swings for itself.
    assert!(!own(&mut t, "name_tag[custom_name=Bo]", "cow", "{NoAI:1b}"));
    assert!(own(&mut t, "cow_spawn_egg", "cow", "{NoAI:1b}"), "a calf");
    assert!(!own(&mut t, "pig_spawn_egg", "cow", "{NoAI:1b}"), "another kind's egg makes no young");
    assert!(!own(&mut t, "golden_dandelion", "cow", "{NoAI:1b,Age:-9000}"));
}
