//! Allays (mob/kinds/allay.rs) on the flat test world.

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::water_mob_tests::{calm, held, hold, nbt, of_type, run, sounds};
use super::*;
use crate::game::mob::brain::Mem;
use crate::game::mob::kinds::allay;
use crate::game::mob::types_gen::{id as ty, meta};

/// Run mobs, blocks and dropped items until `done`, `max` ticks at most.
fn until(s: &mut Sim, max: u32, mut done: impl FnMut(&mut Sim) -> bool) -> bool {
    for _ in 0..max {
        run(s, 1);
        s.tick_entities();
        s.tick_listeners();
        if done(s) {
            return true;
        }
    }
    false
}

fn summon(t: &mut Sim, at: [f64; 3]) -> i32 {
    t.summon_nbt("allay", at, &nbt("{}")).unwrap()
}

fn drop(t: &mut Sim, item: &str, n: u8, at: [f64; 3]) -> i32 {
    t.spawn_entity(at, [0.0; 3], Body::Item { stack: stack(item, n), pickup_delay: 0 })
}

/// What lies on the ground.
fn lying(t: &Sim) -> Vec<(&'static str, u8, [f64; 3])> {
    t.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some((stack.info().name, stack.count, e.pos)) } else { None }).collect()
}

fn near(a: [f64; 3], b: [f64; 3], d: f64) -> bool {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>() < d * d
}

#[test]
fn an_allay_brings_more_of_what_it_was_given() {
    let mut t = sim("allay-gather");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [0.5, -60.0, 0.5]);
    t.adv_join(p);
    let a = summon(&mut t, [2.5, -59.0, 0.5]);
    run(&mut t, 2);
    hold(&mut t, p, stack("cobblestone", 3));
    sounds(&mut rp);
    t.interact_mob(p, a, 0);
    assert_eq!(held(&t, p).count, 2);
    assert_eq!(allay::hand(&t.mobs.list[&a]).info().name, "cobblestone");
    assert!(!sounds(&mut rp).contains(&"entity.allay.item_given"), "the player's own client plays it");
    // More does not fit in its hand.
    t.interact_mob(p, a, 0);
    assert_eq!(held(&t, p).count, 2);
    // It brings cobblestone and leaves dirt.
    let dirt = drop(&mut t, "dirt", 5, [9.5, -60.0, 1.5]);
    let stones = drop(&mut t, "cobblestone", 5, [9.5, -60.0, 0.5]);
    assert!(until(&mut t, 2000, |t| !t.entities.contains_key(&stones)), "it picks them up");
    assert_eq!(allay::collected(&t.mobs.list[&a]).count, 5);
    assert!(t.entities.contains_key(&dirt));
    t.players.get_mut(&p).unwrap().inv.slots.iter_mut().for_each(|s| *s = ItemStack::EMPTY);
    let count = |t: &Sim| t.players[&p].inv.slots.iter().filter(|s| s.info().name == "cobblestone").map(|s| s.count as u32).sum::<u32>();
    let mut heard = false;
    assert!(
        until(&mut t, 4000, |t| {
            heard |= sounds(&mut rp).contains(&"entity.allay.item_thrown");
            allay::collected(&t.mobs.list[&a]).is_empty()
        }),
        "it throws them one by one"
    );
    let _ = heard;
    assert!(t.mobs.list[&a].ai.mind.has(Mem::ItemPickupCooldownTicks));
    until(&mut t, 60, |t| count(t) == 5);
    let thrown: u32 = lying(&t).iter().filter(|(n, _, at)| *n == "cobblestone" && near(*at, [0.5, -60.0, 0.5], 6.0)).map(|l| l.1 as u32).sum();
    assert_eq!(count(&t) + thrown, 5, "{:?}", lying(&t));
    // You've Got a Friend in Me: the items know that an allay threw them.
    if count(&t) == 0 {
        let at = lying(&t).iter().find(|l| l.0 == "cobblestone").unwrap().2;
        t.players.get_mut(&p).unwrap().snap.pos.x = at[0];
        t.players.get_mut(&p).unwrap().snap.pos.z = at[2];
        assert!(until(&mut t, 40, |t| count(t) > 0));
    }
    let friend = t.cmd.adv.tree.get("minecraft:husbandry/allay_deliver_item_to_player").unwrap();
    assert!(t.cmd.adv.is_done(p, friend));
}

#[test]
fn an_allay_hands_back_its_item_and_spares_its_friend() {
    let mut t = sim("allay-friend");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    let a = summon(&mut t, [2.5, -59.5, 0.5]);
    run(&mut t, 5);
    hold(&mut t, p, stack("dirt", 1));
    t.interact_mob(p, a, 0);
    let hurt = |t: &mut Sim| {
        let before = t.mobs.list[&a].health;
        t.with_mob(a, |m, cx| mob::combat::hurt(m, cx, mob::Damage::by(DamageKind::PlayerAttack, p), 3.0));
        t.mobs.list[&a].health < before
    };
    assert!(!hurt(&mut t), "its friend cannot hurt it");
    // The empty hand takes the item back, and what it collected falls out.
    if let mob::kinds::Kind::Allay(s) = &mut t.mobs.list.get_mut(&a).unwrap().kind {
        s.inventory = stack("dirt", 7);
    }
    assert!(held(&t, p).is_empty());
    t.interact_mob(p, a, 0);
    assert_eq!(t.players[&p].inv.slots.iter().filter(|s| s.info().name == "dirt").map(|s| s.count).sum::<u8>(), 1);
    assert_eq!(lying(&t).iter().map(|l| (l.0, l.1)).collect::<Vec<_>>(), [("dirt", 7)]);
    assert!(allay::hand(&t.mobs.list[&a]).is_empty());
    assert!(hurt(&mut t), "they are no friends any more");
    assert!(until(&mut t, 400, |t| t.mobs.list[&a].health >= 20.0), "it heals by itself");
}

#[test]
fn an_allay_delivers_to_a_note_block_it_heard() {
    let mut t = sim("allay-note");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    let a = summon(&mut t, [2.5, -59.0, 0.5]);
    hold(&mut t, p, stack("dirt", 1));
    run(&mut t, 1);
    t.interact_mob(p, a, 0);
    t.command_setblock([9, -60, 0], "note_block");
    let ring = |t: &mut Sim| t.game_event_at(crate::game::gameevent::GameEvent::NoteBlockPlay, [9, -60, 0], super::gameevent::GameCtx::NONE);
    ring(&mut t);
    assert!(until(&mut t, 30, |t| t.mobs.list[&a].ai.mind.has(Mem::LikedNoteblock)));
    // Another one is not listened to meanwhile.
    t.command_setblock([0, -60, 5], "note_block");
    t.game_event_at(crate::game::gameevent::GameEvent::NoteBlockPlay, [0, -60, 5], super::gameevent::GameCtx::NONE);
    until(&mut t, 20, |_| false);
    assert_eq!(t.mobs.list[&a].ai.mind.global(Mem::LikedNoteblock).map(|g| g.1), Some([9, -60, 0]));
    if let mob::kinds::Kind::Allay(s) = &mut t.mobs.list.get_mut(&a).unwrap().kind {
        s.inventory = stack("dirt", 3);
    }
    assert!(until(&mut t, 560, |t| allay::collected(&t.mobs.list[&a]).is_empty()), "it throws them at the note block");
    let l = lying(&t);
    assert_eq!(l.iter().map(|l| l.1).sum::<u8>(), 3);
    assert!(l.iter().all(|l| near(l.2, [9.5, -59.0, 0.5], 5.0)), "{l:?}");
    // After half a minute of silence it has forgotten it.
    assert!(until(&mut t, 1300, |t| !t.mobs.list[&a].ai.mind.has(Mem::LikedNoteblock)));
}

#[test]
fn an_allay_dances_and_doubles() {
    let mut t = sim("allay-dance");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    t.command_setblock([3, -60, 3], "jukebox");
    let a = summon(&mut t, [2.5, -59.0, 0.5]);
    run(&mut t, 1);
    hold(&mut t, p, stack("amethyst_shard", 2));
    let play = |t: &mut Sim, on: bool| {
        let ev = if on { crate::game::gameevent::GameEvent::JukeboxPlay } else { crate::game::gameevent::GameEvent::JukeboxStopPlay };
        t.game_event_at(ev, [3, -60, 3], super::gameevent::GameCtx::NONE);
    };
    play(&mut t, true);
    assert!(allay::dancing(&t.mobs.list[&a]));
    t.interact_mob(p, a, 0);
    assert_eq!(held(&t, p).count, 1);
    run(&mut t, 1);
    let both = of_type(&t, ty::ALLAY);
    assert_eq!(both.len(), 2);
    assert!(both.iter().all(|id| !t.mobs.list[id].data.bool(meta::ALLAY_CAN_DUPLICATE)));
    // Not again for five minutes: the shard is a gift now.
    t.interact_mob(p, a, 0);
    assert_eq!(allay::hand(&t.mobs.list[&a]).info().name, "amethyst_shard");
    assert_eq!(of_type(&t, ty::ALLAY).len(), 2);
    play(&mut t, false);
    assert!(!allay::dancing(&t.mobs.list[&a]));
    // A jukebox that is gone stops the dance within a second.
    play(&mut t, true);
    assert!(allay::dancing(&t.mobs.list[&a]));
    t.command_setblock([3, -60, 3], "stone");
    run(&mut t, 21);
    assert!(!allay::dancing(&t.mobs.list[&a]));
}

#[test]
fn an_allay_keeps_what_it_carries_until_it_dies() {
    let mut t = sim("allay-save");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [0.5, -60.0, 0.5]);
    let a = t
        .summon_nbt(
            "allay",
            [2.5, -59.0, 0.5],
            &nbt("{equipment:{mainhand:{id:\"minecraft:dirt\",count:1}},Inventory:[{id:\"minecraft:dirt\",count:9}],DuplicationCooldown:40L}"),
        )
        .unwrap();
    assert_eq!(allay::collected(&t.mobs.list[&a]).count, 9);
    let c = mob::save::save(&t.mobs.list[&a]);
    assert_eq!(c.int("DuplicationCooldown"), Some(40));
    assert_eq!(c.int("CanPickUpLoot"), Some(1), "it has something in its hand");
    assert_eq!(c.list("Inventory").map(|l| l.len()), Some(1));
    assert!(c.compound("listener").is_some());
    run(&mut t, 41);
    assert!(t.mobs.list[&a].data.bool(meta::ALLAY_CAN_DUPLICATE));
    t.with_mob(a, |m, cx| mob::combat::hurt(m, cx, mob::Damage::of(DamageKind::Generic), 100.0));
    let mut l: Vec<u8> = lying(&t).iter().map(|l| l.1).collect();
    l.sort();
    assert_eq!(l, [1, 9]);
}
