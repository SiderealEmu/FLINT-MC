//! Armor stands (mob/decor/stand.rs, sim/decor.rs). The rules come from vanilla 26.4.1:
//! tools/parity/entities/stands.txt has Flint and vanilla agree on every tick, and
//! tools/stand_bot.py passes on both.

use super::decor_tests::{items, nbt, step, there};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;
use crate::game::mob::decor::stand;
use crate::game::mob::slot;
use crate::game::mob::track::MobUpdate;
use crate::nbt::Tag;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A flat world with one survival player at 8.5 -60 8.5, well after the world's first
/// ticks (a hit within five ticks of game time 0 would count as a second hit).
fn world(name: &str) -> (TestSim, i32, Rx) {
    let mut t = sim(name);
    let (id, rx) = join(&mut t, [8.5, -60.0, 8.5]);
    t.world.set_game_time(100);
    (t, id, rx)
}

fn stand_at(s: &mut Sim, pos: [f64; 3], data: &str) -> i32 {
    s.summon_nbt("armor_stand", pos, &nbt(data)).unwrap()
}

fn hold(s: &mut Sim, player: i32, item: ItemStack) {
    let p = s.players.get_mut(&player).unwrap();
    let i = p.inv.selected;
    p.inv.set(i, item);
}

/// What the player holds: its name and count.
fn held(s: &Sim, player: i32) -> (&'static str, u8) {
    let h = s.players[&player].inv.held();
    if h.is_empty() { ("air", 0) } else { (h.info().name, h.count) }
}

fn wears(s: &Sim, id: i32, part: usize) -> &'static str {
    let w = &s.mobs.list[&id].equipment[part];
    if w.is_empty() { "air" } else { w.info().name }
}

fn click(s: &mut Sim, player: i32, id: i32, height: f32) {
    s.interact_mob_at(player, id, 0, [0.0, height, 0.0]);
}

fn flag_of(c: &crate::nbt::Compound, key: &str) -> Option<i64> {
    c.int(key)
}

fn wait(s: &mut Sim, ticks: u64) {
    s.world.set_game_time(s.world.game_time() + ticks);
}

/// What a stand saves, and the sizes its switches give it.
#[test]
fn stands_keep_their_settings() {
    let (mut t, _, _rx) = world("stand_save");
    let s = &mut *t;
    let plain = stand_at(s, [2.5, -60.0, 2.5], "{}");
    let m = &s.mobs.list[&plain];
    let c = mob::save::save(m);
    for key in ["Invisible", "Small", "ShowArms", "NoBasePlate", "DisabledSlots"] {
        assert_eq!(flag_of(&c, key), Some(0), "{key}");
    }
    assert!(c.get("Marker").is_none(), "Marker is only saved when set");
    assert!(c.compound("Pose").is_some_and(|p| p.0.is_empty()), "poses left alone are not saved");
    assert_eq!((m.width(), m.height()), (0.5, 1.975000023841858));
    assert_eq!(m.yaw, 0.0, "a summoned stand faces south, not a random way");

    let odd = stand_at(
        s,
        [4.5, -60.0, 4.5],
        "{Small:1b,ShowArms:1b,NoBasePlate:1b,Invisible:1b,DisabledSlots:4144959,Pose:{Head:[10f,20f,30f],LeftArm:[-10f,0f,-10f]}}",
    );
    let m = &s.mobs.list[&odd];
    let c = mob::save::save(m);
    for key in ["Invisible", "Small", "ShowArms", "NoBasePlate"] {
        assert_eq!(flag_of(&c, key), Some(1), "{key}");
    }
    assert_eq!(flag_of(&c, "DisabledSlots"), Some(4144959));
    let pose = c.compound("Pose").unwrap();
    assert!(pose.get("Head").is_some(), "a turned head is saved");
    assert!(pose.get("LeftArm").is_none(), "an arm at its usual angle is not");
    assert!(stand::is_small(m) && stand::shows_arms(m) && stand::is_invisible(m));
    assert_eq!(m.width(), 0.25);
    assert!((m.height() - 0.987500011920929).abs() < 1e-12, "{}", m.height());

    let marker = stand_at(s, [6.5, -58.0, 6.5], "{Marker:1b}");
    let m = &s.mobs.list[&marker];
    assert_eq!(flag_of(&mob::save::save(m), "Marker"), Some(1));
    assert_eq!((m.width(), m.height()), (0.0, 0.0), "a marker has no box");
    assert!(m.no_physics);
}

/// A stand falls like anything living; a marker or a stand without gravity stays put.
#[test]
fn markers_and_weightless_stands_hang_in_the_air() {
    let (mut t, _, _rx) = world("stand_physics");
    let s = &mut *t;
    let falls = stand_at(s, [2.5, -57.0, 8.5], "{}");
    let marker = stand_at(s, [4.5, -57.0, 8.5], "{Marker:1b}");
    let light = stand_at(s, [6.5, -57.0, 8.5], "{NoGravity:1b}");
    step(s, 40);
    assert_eq!(s.mobs.list[&falls].pos[1], -60.0);
    assert!(s.mobs.list[&falls].on_ground);
    assert_eq!(s.mobs.list[&marker].pos, [4.5, -57.0, 8.5]);
    assert_eq!(s.mobs.list[&light].pos, [6.5, -57.0, 8.5]);
    // At rest its fall speed is vanilla's to the last digit (gravity is a double there).
    assert_eq!(s.mobs.list[&falls].vel[1], -0.0784000015258789);
}

/// An empty hand takes what the clicked height wears: boots low, leggings, chestplate,
/// helmet at the top; on a small stand the heights are halved.
#[test]
fn the_clicked_height_picks_the_part() {
    let (mut t, p, _rx) = world("stand_click");
    let s = &mut *t;
    let armor = r#"equipment:{head:{id:"iron_helmet"},chest:{id:"iron_chestplate"},legs:{id:"iron_leggings"},feet:{id:"iron_boots"}}"#;
    let id = stand_at(s, [6.5, -60.0, 8.5], &format!("{{{armor}}}"));
    for (height, part) in [(0.3, "iron_boots"), (0.7, "iron_leggings"), (1.2, "iron_chestplate"), (1.7, "iron_helmet")] {
        hold(s, p, ItemStack::EMPTY);
        click(s, p, id, height);
        assert_eq!(held(s, p), (part, 1), "height {height}");
    }
    hold(s, p, ItemStack::EMPTY);
    click(s, p, id, 1.0);
    assert_eq!(held(s, p), ("air", 0), "nothing left to take");

    let small = stand_at(s, [7.5, -60.0, 6.5], &format!("{{Small:1b,{armor}}}"));
    // 0.5 up a small stand is 1.0 up a big one: past the boots (which reach to 0.9 on a
    // small stand), in the leggings.
    for (height, part) in [(0.5, "iron_leggings"), (0.4, "iron_boots"), (0.7, "iron_chestplate"), (0.9, "iron_helmet")] {
        hold(s, p, ItemStack::EMPTY);
        click(s, p, small, height);
        assert_eq!(held(s, p), (part, 1), "small, height {height}");
    }
}

/// `ArmorStand.swapItem`: one of a stack goes on, a full slot only trades with a single
/// item, hands need arms, and creative players hand out copies.
#[test]
fn hand_and_stand_trade_items() {
    let (mut t, p, _rx) = world("stand_swap");
    let s = &mut *t;
    let id = stand_at(s, [6.5, -60.0, 8.5], "{}");
    hold(s, p, stack("carved_pumpkin", 3));
    click(s, p, id, 1.0);
    assert_eq!((wears(s, id, slot::HEAD), held(s, p)), ("carved_pumpkin", ("carved_pumpkin", 2)), "one of the stack goes on");
    click(s, p, id, 1.0);
    assert_eq!((wears(s, id, slot::HEAD), held(s, p)), ("carved_pumpkin", ("carved_pumpkin", 2)), "a stack cannot trade with a full slot");
    hold(s, p, stack("iron_helmet", 1));
    click(s, p, id, 1.0);
    assert_eq!((wears(s, id, slot::HEAD), held(s, p)), ("iron_helmet", ("carved_pumpkin", 1)), "a single item trades places");
    hold(s, p, stack("iron_sword", 1));
    click(s, p, id, 1.0);
    assert_eq!((wears(s, id, slot::MAINHAND), held(s, p)), ("air", ("iron_sword", 1)), "no arms, no hands");

    let arms = stand_at(s, [7.5, -60.0, 6.5], r#"{ShowArms:1b,equipment:{offhand:{id:"shield"}}}"#);
    hold(s, p, ItemStack::EMPTY);
    click(s, p, arms, 1.0);
    assert_eq!((wears(s, arms, slot::OFFHAND), held(s, p)), ("air", ("shield", 1)), "with only the off hand full, an empty hand takes from it");
    hold(s, p, stack("iron_sword", 1));
    click(s, p, arms, 1.0);
    assert_eq!((wears(s, arms, slot::MAINHAND), held(s, p)), ("iron_sword", ("air", 0)));
    hold(s, p, stack("shield", 1));
    click(s, p, arms, 1.0);
    assert_eq!(wears(s, arms, slot::OFFHAND), "shield", "a shield goes to the off hand");

    // Creative: an empty slot gets a copy, a full one still trades.
    s.players.get_mut(&p).unwrap().gamemode = 1;
    let bare = stand_at(s, [9.5, -60.0, 6.5], "{}");
    hold(s, p, stack("iron_helmet", 1));
    click(s, p, bare, 1.0);
    assert_eq!((wears(s, bare, slot::HEAD), held(s, p)), ("iron_helmet", ("iron_helmet", 1)));
    hold(s, p, stack("diamond_helmet", 1));
    click(s, p, bare, 1.0);
    assert_eq!((wears(s, bare, slot::HEAD), held(s, p)), ("diamond_helmet", ("iron_helmet", 1)));
}

/// `DisabledSlots`: bit 4 switches the head off (the helmet then goes to the hand), bit 12
/// stops taking the helmet, bit 20 stops putting one on.
#[test]
fn disabled_slots_refuse() {
    let (mut t, p, _rx) = world("stand_disabled");
    let s = &mut *t;
    let off = stand_at(s, [6.5, -60.0, 8.5], "{DisabledSlots:16}");
    hold(s, p, stack("iron_helmet", 1));
    click(s, p, off, 1.7);
    assert_eq!((wears(s, off, slot::HEAD), wears(s, off, slot::MAINHAND), held(s, p)), ("air", "air", ("iron_helmet", 1)));
    let off_arms = stand_at(s, [7.5, -60.0, 6.5], "{DisabledSlots:16,ShowArms:1b}");
    click(s, p, off_arms, 1.7);
    assert_eq!((wears(s, off_arms, slot::MAINHAND), held(s, p)), ("iron_helmet", ("air", 0)), "a switched-off head sends the helmet to the hand");

    let keep = stand_at(s, [9.5, -60.0, 6.5], r#"{DisabledSlots:4096,equipment:{head:{id:"iron_helmet"}}}"#);
    hold(s, p, ItemStack::EMPTY);
    click(s, p, keep, 1.7);
    assert_eq!((wears(s, keep, slot::HEAD), held(s, p)), ("iron_helmet", ("air", 0)), "the helmet cannot be taken");
    hold(s, p, stack("diamond_helmet", 1));
    click(s, p, keep, 1.7);
    assert_eq!((wears(s, keep, slot::HEAD), held(s, p)), ("iron_helmet", ("diamond_helmet", 1)), "nor traded");

    let bare = stand_at(s, [10.5, -60.0, 8.5], "{DisabledSlots:1048576}");
    click(s, p, bare, 1.7);
    assert_eq!((wears(s, bare, slot::HEAD), held(s, p)), ("air", ("diamond_helmet", 1)), "no helmet can be put on");

    // A marker takes no clicks at all.
    let marker = stand_at(s, [8.5, -60.0, 10.5], "{Marker:1b}");
    click(s, p, marker, 0.0);
    assert_eq!((wears(s, marker, slot::HEAD), held(s, p)), ("air", ("diamond_helmet", 1)));
}

fn wobbles(rx: &mut Rx, id: i32) -> usize {
    let mut n = 0;
    while let Ok(ev) = rx.try_recv() {
        if let Event::MobUpdates(list) = &*ev {
            n += list.iter().filter(|u| matches!(u, MobUpdate::Event { id: i, event: 32 } if *i == id)).count();
        }
    }
    n
}

/// A player's first hit only makes it wobble; a second within five ticks breaks it into
/// its item (keeping its name) and what it wore. A creative player breaks it at once and
/// gets nothing; an adventure player cannot.
#[test]
fn two_quick_hits_break_it() {
    let (mut t, p, mut rx) = world("stand_hits");
    let s = &mut *t;
    let id = stand_at(s, [6.5, -60.0, 8.5], r#"{CustomName:"Stan",equipment:{head:{id:"iron_helmet"}}}"#);
    s.attack_mob(p, id);
    step(s, 1);
    assert!(there(s, id));
    assert_eq!(wobbles(&mut rx, id), 1, "the first hit shows as a wobble (entity event 32)");
    wait(s, 6);
    assert!(s.hurt_mob(id, 1.0, DamageKind::PlayerAttack, Some(p)));
    assert!(there(s, id), "a hit six ticks later is a first hit again");
    wait(s, 5);
    assert!(s.hurt_mob(id, 1.0, DamageKind::PlayerAttack, Some(p)));
    assert!(!there(s, id), "five ticks later is soon enough");
    assert_eq!((items(s, "armor_stand"), items(s, "iron_helmet")), (1, 1));
    let named = s
        .entities
        .values()
        .any(|e| matches!(&e.body, Body::Item { stack, .. } if stack.info().name == "armor_stand" && stack.component("custom_name").is_some()));
    assert!(named, "the dropped stand keeps its name");

    let id = stand_at(s, [6.5, -60.0, 10.5], r#"{equipment:{head:{id:"golden_helmet"}}}"#);
    s.players.get_mut(&p).unwrap().gamemode = 2;
    assert!(!s.hurt_mob(id, 1.0, DamageKind::PlayerAttack, Some(p)), "adventure players may not build or break");
    s.players.get_mut(&p).unwrap().gamemode = 1;
    assert!(s.hurt_mob(id, 1.0, DamageKind::PlayerAttack, Some(p)));
    assert!(!there(s, id), "one creative hit");
    assert_eq!((items(s, "armor_stand"), items(s, "golden_helmet")), (1, 0), "creative breaking drops nothing");
}

/// Bedrock clients are told how a stand shakes (Java's time it themselves from entity
/// event 32), leaning to the other side with every hit, and get level events for the hits
/// and for breaking instead of Java's sounds.
#[test]
fn bedrock_is_told_how_it_shakes() {
    let (mut t, p, mut rx) = world("stand_shakes");
    let s = &mut *t;
    let id = stand_at(s, [6.5, -60.0, 8.5], "{}");
    let wobble = |s: &Sim| s.mobs.list[&id].data.snapshot().wobble;
    assert_eq!(wobble(s), (0, 0));
    let events = |rx: &mut Rx| {
        let mut out = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            if let Event::BedrockLevelEvent { id, .. } = &*ev {
                out.push(*id);
            }
        }
        out
    };
    events(&mut rx);
    for lean in [-1, 1] {
        wait(s, 10);
        s.attack_mob(p, id);
        assert_eq!(events(&mut rx), [1061]);
        for left in (0..10).rev() {
            step(s, 1);
            assert_eq!(wobble(s), (left, lean));
        }
        step(s, 3);
        assert_eq!(wobble(s), (0, lean));
    }
    wait(s, 10);
    s.attack_mob(p, id);
    s.attack_mob(p, id);
    assert!(!there(s, id));
    let mut seen = events(&mut rx);
    seen.sort_unstable();
    assert_eq!(seen, [1060, 1061, 1061, 2017]);
}

/// What other damage does: arrows break it at once, blasts break it without its item,
/// most damage is ignored, `/kill` just removes it, and an invisible stand or a marker
/// shrugs off everything but the void.
#[test]
fn damage_by_kind() {
    let (mut t, _, _rx) = world("stand_damage");
    let s = &mut *t;
    let helmet = r#"equipment:{head:{id:"iron_helmet"}}"#;
    let id = stand_at(s, [2.5, -60.0, 8.5], &format!("{{{helmet}}}"));
    for kind in [DamageKind::Generic, DamageKind::Fall, DamageKind::Cactus, DamageKind::Lava, DamageKind::MobAttack, DamageKind::Magic] {
        assert!(!s.hurt_mob(id, 5.0, kind, None), "{kind:?}");
    }
    assert_eq!(s.mobs.list[&id].health, 20.0);
    assert!(s.hurt_mob(id, 2.0, DamageKind::Arrow, None));
    assert!(!there(s, id));
    assert_eq!((items(s, "armor_stand"), items(s, "iron_helmet")), (1, 1), "an arrow breaks it like a player would");

    let id = stand_at(s, [4.5, -60.0, 8.5], &format!("{{{helmet}}}"));
    s.hurt_mob(id, 30.0, DamageKind::Explosion, None);
    assert!(!there(s, id));
    assert_eq!((items(s, "armor_stand"), items(s, "iron_helmet")), (1, 2), "a blast leaves only what it wore");

    let id = stand_at(s, [6.5, -60.0, 10.5], &format!("{{{helmet}}}"));
    s.hurt_mob(id, f32::MAX, DamageKind::Kill, None);
    assert!(!there(s, id));
    assert_eq!((items(s, "armor_stand"), items(s, "iron_helmet")), (1, 2), "/kill drops nothing");

    for data in ["{Invisible:1b}", "{Marker:1b}", "{Invulnerable:1b}"] {
        let id = stand_at(s, [10.5, -60.0, 10.5], data);
        for kind in [DamageKind::Arrow, DamageKind::Explosion, DamageKind::PlayerExplosion, DamageKind::OnFire] {
            s.hurt_mob(id, 30.0, kind, None);
            assert!(there(s, id), "{data} {kind:?}");
        }
        s.hurt_mob(id, 30.0, DamageKind::Void, None);
        assert!(!there(s, id), "{data}: the void takes everything");
    }
    assert_eq!(items(s, "armor_stand"), 1);
}

/// Mobs cannot break stands when mob griefing is off.
#[test]
fn mob_griefing_rule_protects_stands() {
    let (mut t, _, _rx) = world("stand_griefing");
    let s = &mut *t;
    let id = stand_at(s, [6.5, -60.0, 8.5], "{}");
    let skeleton = s.summon_nbt("skeleton", [6.5, -60.0, 12.5], &nbt("{NoAI:1b}")).unwrap();
    s.rules.set("mob_griefing", 0);
    assert!(!s.hurt_mob(id, 2.0, DamageKind::Arrow, Some(skeleton)));
    assert!(there(s, id));
    s.rules.set("mob_griefing", 1);
    assert!(s.hurt_mob(id, 2.0, DamageKind::Arrow, Some(skeleton)));
    assert!(!there(s, id));
}

/// Fire: standing in it sets the stand alight (five seconds), then eats 0.15 a time;
/// burning takes 4 a time, and at half a heart it falls apart, leaving what it wore.
#[test]
fn fire_wears_it_down() {
    let (mut t, _, _rx) = world("stand_fire");
    let s = &mut *t;
    let id = stand_at(s, [6.5, -60.0, 8.5], r#"{equipment:{head:{id:"iron_helmet"}}}"#);
    s.hurt_mob(id, 1.0, DamageKind::InFire, None);
    assert_eq!((s.mobs.list[&id].fire_ticks, s.mobs.list[&id].health), (100, 20.0));
    s.hurt_mob(id, 1.0, DamageKind::InFire, None);
    assert!((s.mobs.list[&id].health - 19.85).abs() < 1e-5);
    for left in [15.85, 11.85, 7.85, 3.85] {
        s.hurt_mob(id, 1.0, DamageKind::OnFire, None);
        assert!((s.mobs.list[&id].health - left).abs() < 1e-5, "{}", s.mobs.list[&id].health);
    }
    s.hurt_mob(id, 1.0, DamageKind::OnFire, None);
    assert!(!there(s, id));
    assert_eq!((items(s, "armor_stand"), items(s, "iron_helmet")), (0, 1));
}

/// `ArmorStandItem.useOn`: the stand goes on the clicked block, turned to the nearest
/// eighth facing the player, and the item's name and entity data go with it.
#[test]
fn the_item_places_a_stand() {
    use super::update::{DOWN, UP};
    let (mut t, p, _rx) = world("stand_item");
    let s = &mut *t;
    s.players.get_mut(&p).unwrap().snap.pos.yaw = 100.0;
    hold(s, p, stack("armor_stand", 2));
    assert!(s.use_armor_stand_item(p, 0, [4, -61, 4], UP));
    let id = *s.mobs.list.iter().find(|(_, m)| stand::is_stand(m)).unwrap().0;
    let m = &s.mobs.list[&id];
    assert_eq!((m.pos, m.yaw), ([4.5, -60.0, 4.5], -90.0));
    assert_eq!(held(s, p), ("armor_stand", 1));
    assert!(!s.use_armor_stand_item(p, 0, [4, -61, 4], UP), "something stands there already");
    s.set_block(6, -58, 6, st("stone", &[]), true);
    assert!(!s.use_armor_stand_item(p, 0, [6, -58, 6], DOWN), "not under a block");
    assert_eq!(held(s, p), ("armor_stand", 1));

    // Every eighth of a turn.
    for (look, yaw) in [(0.0, -180.0), (44.0, -135.0), (-90.0, 90.0), (179.0, 0.0), (-170.0, 0.0), (-22.0, 180.0)] {
        s.players.get_mut(&p).unwrap().snap.pos.yaw = look;
        hold(s, p, stack("armor_stand", 1));
        for m in s.mobs.list.values_mut() {
            m.removed = true;
        }
        step(s, 1);
        assert!(s.use_armor_stand_item(p, 0, [4, -61, 4], UP));
        let m = s.mobs.list.values().find(|m| stand::is_stand(m)).unwrap();
        assert_eq!(m.yaw, yaw, "looking {look}");
    }

    // A named item with entity data; creative players keep the item.
    s.players.get_mut(&p).unwrap().gamemode = 1;
    let mut item = stack("armor_stand", 1);
    item.set_component("custom_name", Tag::String("Stan".into()));
    item.set_component("entity_data", Tag::Compound(nbt(r#"{id:"minecraft:armor_stand",Small:1b,ShowArms:1b}"#)));
    hold(s, p, item);
    assert!(s.use_armor_stand_item(p, 0, [10, -61, 4], UP));
    let m = s.mobs.list.values().find(|m| stand::is_stand(m) && m.pos[0] == 10.5).unwrap();
    assert!(stand::is_small(m) && stand::shows_arms(m));
    assert!(m.custom_name.is_some());
    assert_eq!(held(s, p), ("armor_stand", 1));
}

/// Dispensers: an armor stand item becomes a stand in front, facing the way the
/// dispenser does; armor goes onto a stand standing there, once per free slot.
#[test]
fn dispensers_place_and_dress_stands() {
    let (mut t, _, _rx) = world("stand_dispenser");
    let s = &mut *t;
    let d = [2, -60, 2];
    s.put_container(d, st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("armor_stand", 1)]);
    s.pulse([2, -59, 2]);
    let id = *s.mobs.list.iter().find(|(_, m)| stand::is_stand(m)).expect("a stand").0;
    let m = &s.mobs.list[&id];
    assert_eq!((m.pos, m.yaw), ([3.5, -60.0, 2.5], 270.0));
    assert_eq!(items(s, "armor_stand"), 0);

    // A second dispenser on the stand's other side, with two helmets.
    s.put_container([4, -60, 2], st("dispenser", &[("facing", "west")]), "dispenser", 9, &[stack("iron_helmet", 1), stack("diamond_helmet", 1)]);
    s.pulse([4, -59, 2]);
    s.pulse([4, -59, 2]);
    let worn = wears(s, id, slot::HEAD);
    assert!(worn == "iron_helmet" || worn == "diamond_helmet", "{worn}");
    let other = if worn == "iron_helmet" { "diamond_helmet" } else { "iron_helmet" };
    assert_eq!(items(s, other), 1, "the second helmet finds the head taken and is thrown out");
}

/// `ArmorStand.pushEntities`: a minecart to ride within half a block is shoved away and
/// the stand a quarter as hard the other way (the numbers are vanilla's).
#[test]
fn a_stand_shoves_a_minecart() {
    let (mut t, _, _rx) = world("stand_cart");
    let s = &mut *t;
    for x in 2..=8 {
        s.set_block(x, -60, 4, st("rail", &[("shape", "east_west")]), true);
    }
    let cart = s.summon("minecart", [5.5, -60.0, 4.5]).unwrap();
    let id = stand_at(s, [5.2, -60.0, 4.5], "{}");
    step(s, 1);
    assert_eq!(s.mobs.list[&cart].vel[0], 0.05000000074505806);
    assert_eq!(s.mobs.list[&cart].pos[0], 5.5, "the cart rolls from the next tick on");
    assert_eq!(s.mobs.list[&id].vel[0], -0.012500000186264515);
    step(s, 1);
    assert!(s.mobs.list[&cart].pos[0] > 5.5);
    // A chest cart is not one to ride: left alone.
    let chest = s.summon("chest_minecart", [3.5, -60.0, 4.5]).unwrap();
    let id = stand_at(s, [3.2, -60.0, 4.5], "{}");
    step(s, 3);
    assert_eq!(s.mobs.list[&chest].pos[0], 3.5);
    assert_eq!(s.mobs.list[&id].pos[0], 3.2);
}

/// `Rotations`: whole turns are left out, and what is no number is no turn.
#[test]
fn a_pose_goes_round_once_at_most() {
    let mut w = sim("stand-pose-turns");
    let id = stand_at(&mut w, [0.5, -60.0, 0.5], "{Pose:{Head:[370f,-725f,1e39d]}}");
    let c = mob::save::save(&w.mobs.list[&id]);
    assert_eq!(c.compound("Pose").unwrap().numbers::<3>("Head"), Some([10.0, -5.0, 0.0]));
}
