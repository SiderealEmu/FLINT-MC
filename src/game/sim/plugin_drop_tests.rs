//! What plugins make of what blocks, mobs and dying players leave behind (`plugin_drops.rs`):
//! with the examples `showcase` and `graves`.

use super::environment_tests::join;
use super::interact_tests::{drain, items_on_ground, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::nbt::Tag;
use crate::plugin::{self as pl, Host, runtime_tests::settings_with};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A world with a player in it who can die, and these plugins.
fn world(test: &str, plugins: &[&str]) -> Option<(TestSim, i32, Rx)> {
    let settings = settings_with(test, plugins)?;
    let mut s = sim(test);
    s.rules.set("spawn_mobs", 0);
    s.plugins.replace(Some(Box::new(pl::Runtime::load(&settings).expect("plugins load"))));
    s.with_plugins(|rt, h| rt.enable_all(h));
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.players.get_mut(&id).unwrap().spawn_protection = 0;
    drain(&mut rx);
    Some((s, id, rx))
}

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

fn orbs(s: &Sim) -> u32 {
    s.entities.values().map(|e| if let Body::Xp { value, count } = &e.body { *value as u32 * *count as u32 } else { 0 }).sum()
}

/// What lies there now, and the experience; then it is gone.
fn left(s: &mut Sim) -> (Vec<(&'static str, u8)>, u32) {
    let all = (items_on_ground(s), orbs(s));
    s.entities.clear();
    all
}

#[test]
fn plugins_change_what_blocks_drop() {
    let Some((mut s, id, _rx)) = world("drops-blocks", &["showcase"]) else { return };
    s.players.get_mut(&id).unwrap().inv.set(0, stack("stone_pickaxe", 1));
    s.players.get_mut(&id).unwrap().inv.selected = 0;
    let at = [2, -60, 0];
    let mut mined = |block: &str| {
        s.set_block_flags(at, st(block, &[]), update::fl::ALL);
        s.destroy_block(id, at[0], at[1], at[2]);
        assert_eq!(s.bs(at), 0, "{block}");
        left(&mut s)
    };
    assert_eq!(mined("glass"), (vec![("glass", 1)], 0));
    assert_eq!(mined("iron_ore"), (vec![("iron_ingot", 1)], 1));
    assert_eq!(mined("cobweb"), (vec![], 0));
    // Nobody touches the rest, not the experience either.
    let (coal, xp) = mined("coal_ore");
    assert!(coal == [("coal", 1)] && xp <= 2);
    assert_eq!(mined("tinted_glass"), (vec![("tinted_glass", 1)], 0));
    // Under the wrong tool ore drops nothing, whatever the plugin makes of ingots.
    s.players.get_mut(&id).unwrap().inv.set(0, ItemStack::EMPTY);
    s.set_block_flags(at, st("iron_ore", &[]), update::fl::ALL);
    s.destroy_block(id, at[0], at[1], at[2]);
    assert_eq!(left(&mut s), (vec![], 0));
    // Blocks nobody breaks: washed away, blown up. Glass is only for players.
    // (Up in the air, for the blast to find no ground.)
    let at = [2, -50, 0];
    for (block, drops, xp) in [("iron_ore", vec![("iron_ingot", 1)], 1), ("glass", vec![], 0), ("cobweb", vec![], 0), ("dirt", vec![("dirt", 1)], 0)] {
        s.set_block_flags(at, st(block, &[]), update::fl::ALL);
        s.destroy_block_world(at, true, 512);
        assert_eq!(left(&mut s), (drops.clone(), xp), "{block}");
        s.set_block_flags(at, st(block, &[]), update::fl::ALL);
        s.explode([2.5, -49.5, 0.5], 1.0, false, explosion::Interaction::Tnt, None, None);
        assert_eq!(s.bs(at), 0);
        assert_eq!(left(&mut s), (drops, xp), "{block} blown up");
    }
    // The game rule has the last word.
    s.rules.set("block_drops", 0);
    s.set_block_flags(at, st("iron_ore", &[]), update::fl::ALL);
    s.destroy_block_world(at, true, 512);
    assert_eq!(left(&mut s), (vec![], 0));
}

#[test]
fn plugins_change_what_mobs_drop() {
    let Some((mut s, id, _rx)) = world("drops-mobs", &["showcase"]) else { return };
    let snbt = |t: &str| crate::command::snbt::parse_str(t).ok().unwrap().as_compound().unwrap().clone();
    let mut killed = |ty: &str, at: [f64; 3], data: &str, by: Option<i32>| {
        let m = s.summon_nbt(ty, at, &snbt(data)).unwrap();
        s.hurt_mob(m, 1000.0, if by.is_some() { DamageKind::PlayerAttack } else { DamageKind::Generic }, by);
        assert!(s.mobs.list[&m].health <= 0.0 && s.plugins.dying.is_none());
        left(&mut s)
    };
    let far = [3.5, -60.0, 3.5];
    // One with a name leaves that, one without what it always does: what it holds, with its
    // experience.
    let holds = r#"{equipment:{mainhand:{id:"minecraft:golden_hoe",count:1}},drop_chances:{mainhand:2.0f}"#;
    assert_eq!(killed("zombie", far, &format!("{holds},CustomName:\"Bob\"}}"), Some(id)), (vec![("name_tag", 1)], 0));
    let (items, xp) = killed("zombie", far, &format!("{holds}}}"), Some(id));
    assert!(items.contains(&("golden_hoe", 1)) && xp >= 5, "{items:?} {xp}");
    // No experience where no player had a hand in it, and nobody asks where nothing drops.
    assert_eq!(killed("zombie", far, &format!("{holds},CustomName:\"Rob\"}}"), None), (vec![("name_tag", 1)], 0));
    assert_eq!(killed("bat", far, "{CustomName:\"Nat\"}", None), (vec![], 0));
}

fn die(s: &mut Sim, id: i32) {
    let p = s.players.get_mut(&id).unwrap();
    (p.invulnerable, p.spawn_protection) = (0, 0);
    assert!(s.hurt(id, 1000.0, DamageKind::Generic, None, 0.0) && s.players[&id].dead);
}

/// The graves example: there is no block for its graves here, so everything falls as ever, but
/// for what is bound to the player. (With a grave: plugin/tests.rs.)
#[test]
fn players_keep_what_a_plugin_lets_them_keep() {
    let Some((mut s, id, mut rx)) = world("drops-players", &["graves"]) else { return };
    let bound = |name: &str| {
        let mut b = stack(name, 1);
        b.set_component("lore", Tag::List(8, vec![Tag::String("§7Soulbound".into())]));
        b
    };
    let mut cursed = stack("golden_boots", 1);
    let vanishing = crate::game::enchant::by_key("vanishing_curse").unwrap().id;
    crate::game::enchant::write(&mut cursed, "enchantments", &[(vanishing, 1)]);
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set(4, bound("diamond_sword"));
    p.inv.set(38, bound("iron_chestplate"));
    for (i, it) in [(5, stack("dirt", 64)), (20, stack("bread", 3)), (36, cursed), (39, stack("iron_helmet", 1))] {
        p.inv.set(i, it);
    }
    p.xp_level = 5;
    die(&mut s, id);
    assert_eq!(left(&mut s), (vec![("bread", 3), ("dirt", 64), ("iron_helmet", 1)], 35), "the cursed boots are gone");
    let has = |s: &Sim| s.players[&id].inv.slots.iter().enumerate().filter(|(_, s)| !s.is_empty()).map(|(i, s)| (i, s.info().name)).collect::<Vec<_>>();
    assert_eq!(has(&s), [(4, "diamond_sword"), (38, "iron_chestplate")]);
    s.respawn(id);
    survival(&mut s, id);
    assert_eq!(s.players[&id].xp_level, 0);
    assert_eq!(has(&s), [(4, "diamond_sword"), (38, "iron_chestplate")], "and has it as they come back");
    assert_eq!(s.players[&id].inv.slots[4], bound("diamond_sword"), "as it was");

    // Where the game rule lets them keep it all, the plugin leaves it at that.
    s.rules.set("keep_inventory", 1);
    s.apply_rules();
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set(5, stack("dirt", 2));
    p.xp_level = 7;
    die(&mut s, id);
    assert_eq!(left(&mut s), (vec![], 0));
    assert_eq!(has(&s), [(4, "diamond_sword"), (5, "dirt"), (38, "iron_chestplate")]);
    assert_eq!(s.players[&id].xp_level, 7);
    drain(&mut rx);
}

/// Each answer a plugin can give, without a plugin.
#[test]
fn belongings_go_where_the_answer_says() {
    let mut s = sim("drops-answers");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set(3, stack("dirt", 10));
    p.xp_level = 3;
    // Nobody asked: everything goes.
    let (pos, drops, xp) = s.part_with_belongings(id, false, None);
    assert_eq!((pos, xp), ([0.5, -60.0, 0.5], 21));
    assert_eq!(drops, [stack("dirt", 10)]);
    let p = &s.players[&id];
    assert!(p.inv.slots.iter().all(|s| s.is_empty()) && p.xp_level == 3, "the levels stay until the new body comes");
    // The rule: nothing does.
    s.players.get_mut(&id).unwrap().inv.set(3, stack("dirt", 10));
    assert_eq!(s.part_with_belongings(id, true, None), ([0.5, -60.0, 0.5], vec![], 0));
    assert_eq!(s.players[&id].inv.slots[3], stack("dirt", 10));
}

/// The levels stay with the body, and the rule at rebirth says what the new one gets of what the
/// old one still had or was given.
#[test]
fn a_new_body_has_nothing_of_the_old_one() {
    let mut s = sim("drops-rebirth");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    for (at_death, at_rebirth) in [(false, false), (true, false), (false, true), (true, true)] {
        let rule = |s: &mut TestSim, keep: bool| {
            s.rules.set("keep_inventory", keep as i32);
            s.apply_rules();
        };
        rule(&mut s, at_death);
        let p = s.players.get_mut(&id).unwrap();
        p.inv.slots.fill(ItemStack::EMPTY);
        p.inv.set(12, stack("dirt", 10));
        p.xp_level = 5;
        s.run_tick();
        drain(&mut rx);
        die(&mut s, id);
        s.run_tick();
        assert_eq!(s.players[&id].xp_level, 5);
        // The client learns of the one slot that is empty now, and nothing of its levels.
        let told = drain(&mut rx);
        let slots: Vec<usize> = told.iter().filter_map(|e| if let Event::Inventory { slots, .. } = &**e { Some(slots.len()) } else { None }).collect();
        assert_eq!(slots, if at_death { vec![] } else { vec![1] });
        assert!(!told.iter().any(|e| matches!(**e, Event::Experience { .. })));
        s.players.get_mut(&id).unwrap().inv.set(3, stack("stick", 1));
        rule(&mut s, at_rebirth);
        s.respawn(id);
        survival(&mut s, id);
        let p = &s.players[&id];
        let has: Vec<_> = p.inv.slots.iter().filter(|s| !s.is_empty()).map(|s| s.info().name).collect();
        let all = if at_death { vec!["stick", "dirt"] } else { vec!["stick"] };
        assert_eq!((has, p.xp_level), if at_rebirth { (all, 5) } else { (vec![], 0) }, "{at_death} {at_rebirth}");
        s.console_command("kill @e[type=!player]", false);
    }
}

#[test]
fn trees_grow_only_where_plugins_let_them() {
    let Some((mut s, id, mut rx)) = world("drops-trees", &["showcase"]) else { return };
    let mut grown = |sapling: &str, p: [i32; 3]| {
        s.set_block_flags(rel_down(p), st("dirt", &[]), update::fl::ALL);
        s.set_block_flags(p, st(sapling, &[("stage", "1")]), update::fl::ALL);
        s.plugins.gardener = Some(id);
        let state = s.bs(p);
        for _ in 0..40 {
            if s.bs(p) == state {
                s.advance_tree(state, p);
            }
        }
        s.plugins.gardener = None;
        registry().block_of(s.bs(p)).name
    };
    assert_eq!(grown("oak_sapling", [4, -60, 4]), "oak_log");
    assert_eq!(grown("birch_sapling", [-5, -60, 4]), "birch_sapling");
    let told: Vec<String> = drain(&mut rx).iter().filter_map(|e| bar(e)).collect();
    let birch: Vec<&String> = told.iter().filter(|t| t.contains("Atchoo")).collect();
    assert_eq!(birch.len(), 40, "{told:?}");
    let blocks: u32 = birch[0].split(' ').find_map(|w| w.parse().ok()).unwrap();
    assert!((40..100).contains(&blocks), "{blocks} blocks of a birch");
}

/// What an event says over the hotbar.
fn bar(e: &Event) -> Option<String> {
    if let Event::Message { text, overlay: true } = e { Some(text.to_plain()) } else { None }
}

fn rel_down([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x, y - 1, z]
}

#[test]
fn a_plugin_turns_a_player_to_a_slot() {
    let mut s = sim("held-slot");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(6, stack("compass", 1));
    drain(&mut rx);
    assert_eq!(Host::held_slot(&*s, id), Some(0));
    Host::set_held_slot(&mut *s, id, 6).unwrap();
    assert_eq!(Host::held_slot(&*s, id), Some(6));
    assert_eq!(s.api_player(id).unwrap().held_item.unwrap().id, "minecraft:compass");
    assert!(drain(&mut rx).iter().any(|e| matches!(**e, Event::SelectSlot(6))));
    Host::set_held_slot(&mut *s, id, 6).unwrap();
    assert!(!drain(&mut rx).iter().any(|e| matches!(**e, Event::SelectSlot(_))), "they are there already");
    assert_eq!(Host::set_held_slot(&mut *s, id, 9).unwrap_err(), "the hotbar has slots 0 to 8, not 9");
    assert_eq!((Host::held_slot(&*s, 5555), Host::set_held_slot(&mut *s, 5555, 1).unwrap_err().as_str()), (None, "that player is not online"));
}
