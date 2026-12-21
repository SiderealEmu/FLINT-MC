//! Villager gossip (kinds/villager.rs) and villagers meeting (`TradeWithVillager` in
//! brain/village.rs) on the flat test world.

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::kinds::villager;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const GROUND: f64 = -60.0;

fn events(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// The NBT form of a UUID (four ints).
fn uuid_nbt(u: uuid::Uuid) -> String {
    let b = u.as_u128();
    let parts = [(b >> 96) as u32 as i32, (b >> 64) as u32 as i32, (b >> 32) as u32 as i32, b as u32 as i32];
    format!("[I;{},{},{},{}]", parts[0], parts[1], parts[2], parts[3])
}

fn gossip_of(t: &Sim, v: i32, who: uuid::Uuid) -> Vec<(&'static str, i32)> {
    let mut g: Vec<_> = villager::gossips(&t.mobs.list[&v]).into_iter().filter(|g| g.0 == who).map(|g| (g.1, g.2)).collect();
    g.sort();
    g
}

#[test]
fn gossip_fades_once_a_day() {
    let mut t = sim("gossip-decay");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, GROUND, 0.5]);
    let u = t.players[&p].snap.uuid;
    let g = |kind: &str, v: i32| format!("{{Target:{},Type:\"{kind}\",Value:{v}}}", uuid_nbt(u));
    let data = format!("{{PersistenceRequired:1b,NoAI:1b,Gossips:[{},{},{}]}}", g("minor_positive", 10), g("trading", 3), g("major_positive", 20));
    let v = t.summon_nbt("villager", [0.5, GROUND, 3.5], &nbt(&data)).unwrap();
    assert_eq!(villager::reputation(&t.mobs.list[&v], u), 10 + 3 + 100);
    // The first tick only notes the time; a day later each kind fades by its own amount.
    t.world.set_game_time(1000);
    run(&mut t, 1);
    t.world.set_game_time(1000 + 23999);
    run(&mut t, 1);
    assert_eq!(gossip_of(&t, v, u).len(), 3, "not a whole day yet");
    t.world.set_game_time(1000 + 24001);
    run(&mut t, 1);
    // Minor positive loses 1, trading 2 (under 2 is forgotten), major positive nothing.
    assert_eq!(gossip_of(&t, v, u), [("major_positive", 20), ("minor_positive", 9)]);
    // The decay time is saved.
    let mut c = crate::nbt::Compound::new();
    let m = &t.mobs.list[&v];
    m.b.save(m, &mut c);
    assert!(c.get("LastGossipDecay").and_then(crate::nbt::Tag::as_i64).is_some_and(|d| d >= 1000 + 24001));
}

#[test]
fn hurting_a_villager_spreads_word_and_killing_one_more() {
    let mut t = sim("gossip-hurt");
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [0.5, GROUND, 0.5]);
    let u = t.players[&p].snap.uuid;
    // The witness must still be in the victim's sight (16 blocks) when it dies: Slowness
    // keeps the victim from running off (only the blows push it), and the witness stands
    // still (and so hears no gossip from the victim either).
    let slow = "active_effects:[{id:\"minecraft:slowness\",amplifier:10b,duration:99999}]";
    let victim = t.summon_nbt("villager", [0.5, GROUND, 2.0], &nbt(&format!("{{PersistenceRequired:1b,{slow}}}"))).unwrap();
    let witness = t.summon_nbt("villager", [2.5, GROUND, 2.0], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    // Their senses need a moment to see each other.
    run(&mut t, 30);
    events(&mut rx);
    t.handle(ToGame::Attack { id: p, target: victim });
    assert_eq!(gossip_of(&t, victim, u), [("minor_negative", 25)]);
    let ev = events(&mut rx);
    use crate::game::mob::track::MobUpdate;
    let angry = ev.iter().any(|e| matches!(&**e, Event::MobUpdates(v) if v.iter().any(|m| matches!(m, MobUpdate::Event { id, event: 13 } if *id == victim))));
    assert!(angry, "the villager shows it is angry");
    assert_eq!(villager::reputation(&t.mobs.list[&victim], u), -25);
    // A second blow adds up (the most is 200).
    run(&mut t, 20);
    t.hurt_mob(victim, 1.0, DamageKind::PlayerAttack, Some(p));
    assert_eq!(gossip_of(&t, victim, u), [("minor_negative", 50)]);
    // Killed in sight of another villager: that one now thinks badly of the killer.
    run(&mut t, 20);
    t.hurt_mob(victim, 100.0, DamageKind::PlayerAttack, Some(p));
    assert!(!t.mobs.list.get(&victim).is_some_and(|m| m.alive()), "the villager died");
    run(&mut t, 1);
    assert_eq!(gossip_of(&t, witness, u), [("major_negative", 25)]);
    assert_eq!(villager::reputation(&t.mobs.list[&witness], u), -125);
}

#[test]
fn gossip_passes_on_with_a_loss_and_waits_a_minute() {
    let mut t = sim("gossip-transfer");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, GROUND, 0.5]);
    let u = t.players[&p].snap.uuid;
    let data = format!(
        "{{PersistenceRequired:1b,NoAI:1b,Gossips:[{{Target:{0},Type:\"major_negative\",Value:40}},{{Target:{0},Type:\"minor_positive\",Value:4}}]}}",
        uuid_nbt(u)
    );
    let teller = t.summon_nbt("villager", [0.5, GROUND, 3.5], &nbt(&data)).unwrap();
    let hearer = t.summon_nbt("villager", [1.5, GROUND, 3.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    t.world.set_game_time(5000);
    t.with_mob(hearer, |m, cx| cx.push(mob::Action::Gossip { id: m.id, with: teller }));
    // Ten picks by weight (major negative 200, minor positive 4): the major negative is
    // told less its loss in the telling (10); the minor positive would keep under 2.
    let heard = gossip_of(&t, hearer, u);
    assert!(heard.contains(&("major_negative", 30)), "{heard:?}");
    assert!(!heard.iter().any(|g| g.0 == "minor_positive"), "4 less 5 is forgotten: {heard:?}");
    assert_eq!(gossip_of(&t, teller, u).len(), 2, "telling does not change the teller");
    // Within a minute neither of them gossips again.
    t.mobs.list.get_mut(&hearer).map(|m| villager::add_gossip(m, u, "major_negative", -20));
    assert_eq!(gossip_of(&t, hearer, u), [("major_negative", 10)]);
    t.world.set_game_time(5000 + 1199);
    t.with_mob(hearer, |m, cx| cx.push(mob::Action::Gossip { id: m.id, with: teller }));
    assert_eq!(gossip_of(&t, hearer, u), [("major_negative", 10)]);
    t.world.set_game_time(5000 + 1200);
    t.with_mob(hearer, |m, cx| cx.push(mob::Action::Gossip { id: m.id, with: teller }));
    assert_eq!(gossip_of(&t, hearer, u), [("major_negative", 30)], "the higher value wins");
}

#[test]
fn a_farmer_with_plenty_hands_food_to_a_villager_it_meets() {
    let mut t = sim("gossip-food");
    calm(&mut t);
    let (_p, _rx) = join(&mut t, [0.5, GROUND, -8.5]);
    super::villager_tests::pen(&mut t, [-6, -5], [6, 6]);
    // Idle time of day; neither has a job site, so both idle and meet each other.
    t.set_clock(crate::game::time::OVERWORLD, 11500);
    let farmer = t
        .summon_nbt(
            "villager",
            [0.5, GROUND, 0.5],
            &nbt("{PersistenceRequired:1b,Xp:1,VillagerData:{profession:\"minecraft:farmer\",level:1,type:\"minecraft:plains\"},Inventory:[{id:\"minecraft:bread\",count:32}]}"),
        )
        .unwrap();
    // (Summoned with data, a mob does not pick things up unless told.)
    let other = t.summon_nbt("villager", [2.5, GROUND, 0.5], &nbt("{PersistenceRequired:1b,CanPickUpLoot:1b}")).unwrap();
    let bread = |t: &Sim, v: i32| {
        villager::state(&t.mobs.list[&v]).map_or(0, |s| s.inventory.iter().filter(|i| i.info().name == "bread").map(|i| i.count as i32).sum::<i32>())
    };
    let mut handed = false;
    for _ in 0..3000 {
        run(&mut t, 1);
        if bread(&t, farmer) < 32 {
            handed = true;
            break;
        }
    }
    assert!(handed, "the farmer never shared its bread");
    // What it had above 24 (half a stack would be over 32) flew off towards the other.
    assert_eq!(bread(&t, farmer), 24);
    let thrown = t.entities.values().find_map(|e| match &e.body {
        Body::Item { stack, .. } if stack.info().name == "bread" => Some((stack.count, e.vel)),
        _ => None,
    });
    let (count, vel) = thrown.expect("the bread is on its way");
    assert_eq!(count, 8);
    let (f, o) = (t.mobs.list[&farmer].pos, t.mobs.list[&other].pos);
    assert!(vel[0] * (o[0] - f[0]) + vel[2] * (o[2] - f[2]) > 0.0, "thrown towards the other villager");
    // Whoever walks over it picks it up; the farmer was summoned with data, so only the
    // other may. It walks to food within 4 blocks of it, but other tasks may come first,
    // so the test puts it on the bread.
    for _ in 0..30 {
        super::decor_tests::step(&mut t, 1);
    }
    let at = t.entities.values().find_map(|e| matches!(&e.body, Body::Item { .. }).then_some(e.pos));
    if let Some(at) = at {
        let m = t.mobs.list.get_mut(&other).unwrap();
        (m.pos, m.old_pos) = (at, at);
    }
    for _ in 0..40 {
        super::decor_tests::step(&mut t, 1);
        if bread(&t, other) > 0 {
            break;
        }
    }
    assert_eq!(bread(&t, other), 8, "the other villager picked the bread up");
}
