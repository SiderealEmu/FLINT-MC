//! Leads and leash knots (mob/leash.rs, mob/decor/knot.rs, sim/leash.rs). The rules come
//! from vanilla 26.4.1: tools/parity/entities/leads.txt has Flint and vanilla agree on
//! every tick, and tools/lead_bot.py passes on both.

use super::decor_tests::{items, nbt, step, there};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::update::P;
use super::*;
use crate::game::mob::Leash;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::id as ty;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const FENCE: P = [9, -60, 8];

/// A flat world with one survival player at 8.5 -60 8.5.
fn world(name: &str) -> (TestSim, i32, Rx) {
    let mut t = sim(name);
    let (id, rx) = join(&mut t, [8.5, -60.0, 8.5]);
    (t, id, rx)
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

fn click(s: &mut Sim, player: i32, id: i32) {
    s.interact_mob_at(player, id, 0, [0.0; 3]);
}

fn click_block(s: &mut Sim, player: i32, p: P) {
    s.use_item_on(player, 0, p[0], p[1], p[2], 1, [0.5; 3], false);
}

fn sneak(s: &mut Sim, player: i32, on: bool) {
    s.players.get_mut(&player).unwrap().env.sneaking = on;
}

/// Who holds an entity's lead.
fn holder(s: &Sim, id: i32) -> Option<i32> {
    s.mobs.list[&id].leash.and_then(|l| l.holder())
}

fn fence(s: &mut Sim, p: P) {
    s.set_block(p[0], p[1], p[2], st("oak_fence", &[]), false);
}

/// A cow that stands where it is put.
fn cow(s: &mut Sim, pos: [f64; 3], data: &str) -> i32 {
    s.summon_nbt("cow", pos, &nbt(&format!("{{NoAI:1b{}{data}}}", if data.is_empty() { "" } else { "," }))).unwrap()
}

fn knots(s: &Sim) -> Vec<i32> {
    s.mobs.list.values().filter(|m| m.ty == ty::LEASH_KNOT && !m.removed).map(|m| m.id).collect()
}

/// What players were told about an entity's lead since the last look (with its spawn when
/// it was first shown leashed, or as an update), and the lead sounds they heard.
fn told(s: &mut Sim, rx: &mut Rx, id: i32) -> (Vec<Option<i32>>, Vec<&'static str>) {
    s.track_mobs();
    let (mut links, mut sounds) = (Vec::new(), Vec::new());
    while let Ok(ev) = rx.try_recv() {
        match &*ev {
            Event::MobsShown(list) => links.extend(list.iter().filter(|m| m.id == id && m.leash.is_some()).map(|m| m.leash)),
            Event::MobUpdates(list) => links.extend(list.iter().filter_map(|u| match u {
                MobUpdate::Leash { id: i, holder } if *i == id => Some(*holder),
                _ => None,
            })),
            Event::MobSound { java, .. } if java.starts_with("item.lead.") || *java == "item.shears.snip" => sounds.push(*java),
            _ => {}
        }
    }
    (links, sounds)
}

/// A lead in the hand goes onto a mob, the next click takes it off again, and players
/// are told both times.
#[test]
fn a_lead_goes_on_and_comes_off() {
    let (mut t, p, mut rx) = world("lead_on_off");
    let s = &mut *t;
    let c = cow(s, [10.5, -60.0, 8.5], "");
    told(s, &mut rx, c);
    hold(s, p, stack("lead", 2));
    click(s, p, c);
    assert_eq!(holder(s, c), Some(p));
    assert_eq!(held(s, p), ("lead", 1), "the lead is used up");
    assert_eq!(told(s, &mut rx, c), (vec![Some(p)], vec!["item.lead.tied"]));
    assert!(s.mobs.list[&c].b.requires_persistence(&s.mobs.list[&c]), "a leashed mob does not despawn");

    click(s, p, c);
    assert_eq!(holder(s, c), None);
    assert_eq!((items(s, "lead"), held(s, p)), (1, ("lead", 1)), "it falls to the ground, whatever the hand holds");
    assert_eq!(told(s, &mut rx, c), (vec![None], vec!["item.lead.untied"]));

    // Creative players keep the lead they use and get none back.
    s.players.get_mut(&p).unwrap().gamemode = 1;
    click(s, p, c);
    assert_eq!((holder(s, c), held(s, p)), (Some(p), ("lead", 1)));
    click(s, p, c);
    assert_eq!((holder(s, c), items(s, "lead")), (None, 1));
    s.players.get_mut(&p).unwrap().gamemode = 0;

    // Monsters, villagers and fish take no lead; boats do.
    for kind in ["zombie", "villager", "cod"] {
        let m = s.summon_nbt(kind, [8.5, -60.0, 10.5], &nbt("{NoAI:1b}")).unwrap();
        click(s, p, m);
        assert_eq!((s.mobs.list[&m].leash, held(s, p)), (None, ("lead", 1)), "{kind}");
        s.mobs.list.get_mut(&m).unwrap().removed = true;
    }
    let boat = s.summon("oak_boat", [8.5, -60.0, 10.5]).unwrap();
    click(s, p, boat);
    assert_eq!((holder(s, boat), held(s, p)), (Some(p), ("air", 0)));
}

/// The sounds of leads Bedrock players get, by the names and places Mojang's Bedrock server
/// gives them.
#[test]
fn bedrock_hears_leads() {
    let (mut t, p, mut rx) = world("lead_bedrock_sounds");
    let s = &mut *t;
    fence(s, FENCE);
    let c = cow(s, [10.5, -60.0, 8.5], "");
    let mut heard = |s: &mut Sim| {
        s.track_mobs();
        let mut out = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            if let Event::LevelSound { name, pos, .. } = &*ev
                && (name.starts_with("lead.") || name.starts_with("leashknot."))
            {
                out.push((*name, *pos));
            }
        }
        out
    };
    heard(s);
    hold(s, p, stack("lead", 1));
    click(s, p, c);
    let cow_middle = [10.5, -60.0 + s.mobs.list[&c].height() / 2.0, 8.5];
    assert_eq!(heard(s), [("lead.leash", cow_middle)]);
    click_block(s, p, FENCE);
    assert_eq!(heard(s), [("leashknot.place", [9.5, -59.5, 8.5])]);
    let knot = s.knot_at(FENCE).unwrap();
    click(s, p, knot);
    let names: Vec<&str> = heard(s).into_iter().map(|h| h.0).collect();
    assert_eq!(names, ["lead.leash", "leashknot.break"]);
    click(s, p, c);
    let names: Vec<&str> = heard(s).into_iter().map(|h| h.0).collect();
    assert_eq!(names, ["lead.unleash"]);
}

/// A click on a fence ties what the player holds to a knot on it; a click on the knot
/// takes it back, and the empty knot goes away.
#[test]
fn held_mobs_go_onto_a_fence_and_back() {
    let (mut t, p, mut rx) = world("lead_fence");
    let s = &mut *t;
    fence(s, FENCE);
    click_block(s, p, FENCE);
    assert!(knots(s).is_empty(), "nothing in hand to tie: no knot");

    let c = cow(s, [10.5, -60.0, 8.5], "");
    hold(s, p, stack("lead", 1));
    click(s, p, c);
    told(s, &mut rx, c);
    click_block(s, p, FENCE);
    let knot = s.knot_at(FENCE).expect("a knot on the fence");
    assert_eq!(s.mobs.list[&knot].pos, [9.5, -59.625, 8.5]);
    assert_eq!(s.mobs.list[&c].leash, Some(Leash::Tied(knot, FENCE)));
    assert_eq!(told(s, &mut rx, c), (vec![Some(knot)], vec!["item.lead.tied"]));
    let saved = mob::save::save(&s.mobs.list[&c]);
    assert_eq!(saved.get("leash"), Some(&crate::nbt::Tag::IntArray(vec![9, -60, 8])), "a knot is saved as its fence block");

    // Sneaking, a click on the knot gives nothing back.
    sneak(s, p, true);
    click(s, p, knot);
    assert_eq!(holder(s, c), Some(knot));
    sneak(s, p, false);
    click(s, p, knot);
    assert_eq!(holder(s, c), Some(p));
    assert!(!there(s, knot), "the last lead left the knot");
    assert_eq!(told(s, &mut rx, c), (vec![Some(p)], vec!["item.lead.tied"]));
    let saved = mob::save::save(&s.mobs.list[&c]);
    let uuid = saved.compound("leash").and_then(|l| l.get("UUID")).and_then(mob::save::uuid_of);
    assert_eq!(uuid, Some(s.players[&p].snap.uuid), "any other holder is saved by its UUID");

    // Too far from the fence (over 12 blocks from the knot): the mob stays in hand.
    let far: P = [22, -60, 8];
    fence(s, far);
    s.bind_player_mobs(p, far);
    assert_eq!((holder(s, c), knots(s).len()), (Some(p), 0));
}

/// A lead read from saved data finds its knot (or makes it) in the first tick; a knot
/// whose fence is gone falls off within a hundred ticks and the lead with it.
#[test]
fn a_knot_needs_its_fence() {
    let (mut t, _p, mut rx) = world("lead_knot");
    let s = &mut *t;
    fence(s, FENCE);
    let c = cow(s, [11.5, -60.0, 8.5], "leash:[I;9,-60,8]");
    assert_eq!(s.mobs.list[&c].leash, Some(Leash::Knot(FENCE)), "waiting for its knot");
    step(s, 1);
    let knot = s.knot_at(FENCE).expect("the knot is made");
    assert_eq!(s.mobs.list[&c].leash, Some(Leash::Tied(knot, FENCE)));
    assert_eq!(told(s, &mut rx, c).0, vec![Some(knot)]);
    // A second one tied to the same fence shares the knot.
    let d = cow(s, [9.5, -60.0, 10.5], "leash:[I;9,-60,8]");
    step(s, 1);
    assert_eq!((holder(s, d), knots(s)), (Some(knot), vec![knot]));

    s.set_block(FENCE[0], FENCE[1], FENCE[2], 0, false);
    step(s, 101);
    assert!(!there(s, knot), "no fence, no knot");
    assert_eq!((holder(s, c), holder(s, d), items(s, "lead")), (None, None, 2));
    let (links, sounds) = told(s, &mut rx, c);
    assert_eq!(links, vec![None]);
    assert!(sounds.contains(&"item.lead.untied"), "{sounds:?}");

    // A dead mob's lead falls off and makes no knot; with entity drops off it is just gone.
    fence(s, FENCE);
    s.hurt_mob(d, 100.0, DamageKind::Generic, None);
    s.mobs.list.get_mut(&d).unwrap().leash = Some(Leash::Knot(FENCE));
    step(s, 1);
    assert_eq!((s.mobs.list[&d].leash, items(s, "lead"), knots(s).len()), (None, 3, 0));
}

/// A stretched lead pulls what hangs on it toward the holder; past twelve blocks it snaps.
#[test]
fn a_lead_pulls_and_snaps() {
    let (mut t, _p, mut rx) = world("lead_pull");
    let s = &mut *t;
    fence(s, FENCE);
    // A boat 9 blocks east of the fence: 3 blocks of stretch.
    let boat = s.summon_nbt("oak_boat", [18.5, -60.0, 8.5], &nbt("{leash:[I;9,-60,8]}")).unwrap();
    step(s, 1);
    let m = &s.mobs.list[&boat];
    assert!(m.leash.is_some_and(|l| l.holder().is_some()));
    assert!(m.vel[0] < -0.1, "pulled west, toward the fence: {:?}", m.vel);
    let before = m.pos[0];
    step(s, 40);
    let m = &s.mobs.list[&boat];
    assert!(m.pos[0] < before - 1.0, "it slides in: {} -> {}", before, m.pos[0]);
    assert!(holder(s, boat).is_some());
    told(s, &mut rx, boat);

    // 13 blocks from another fence: the lead snaps in the first tick, and no knot is kept.
    fence(s, [3, -60, 8]);
    let far = cow(s, [3.5, -60.0, 21.5], "leash:[I;3,-60,8]");
    step(s, 1);
    assert_eq!((s.mobs.list[&far].leash, items(s, "lead")), (None, 1));
    assert_eq!(told(s, &mut rx, far), (vec![], vec!["item.lead.break"]), "nobody ever saw that lead");
    assert_eq!(knots(s).len(), 1, "only the boat's knot");

    // A held mob left behind: the lead snaps as the holder walks off.
    let p2 = join(s, [0.5, -60.0, 0.5]).0;
    let c = cow(s, [2.5, -60.0, 0.5], "");
    hold(s, p2, stack("lead", 1));
    click(s, p2, c);
    step(s, 1);
    assert_eq!(holder(s, c), Some(p2));
    s.players.get_mut(&p2).unwrap().snap.pos.z = -14.0;
    step(s, 1);
    assert_eq!((holder(s, c), items(s, "lead")), (None, 2));
}

/// A lead whose holder never shows up falls off after a hundred ticks; one whose holder
/// is there is found by UUID.
#[test]
fn saved_leads_find_their_holder() {
    let (mut t, _p, _rx) = world("lead_saved");
    let s = &mut *t;
    let post = cow(s, [10.5, -60.0, 8.5], "");
    let uuid = s.mobs.list[&post].uuid;
    let (a, b, c, d) = ((uuid.as_u128() >> 96) as i32, (uuid.as_u128() >> 64) as i32, (uuid.as_u128() >> 32) as i32, uuid.as_u128() as i32);
    let tied = cow(s, [12.5, -60.0, 8.5], &format!("leash:{{UUID:[I;{a},{b},{c},{d}]}}"));
    let lost = cow(s, [8.5, -60.0, 12.5], "leash:{UUID:[I;1,2,3,4]}");
    step(s, 1);
    assert_eq!(holder(s, tied), Some(post), "a mob can hold a lead too");
    assert_eq!(holder(s, lost), None);
    step(s, 99);
    assert!(s.mobs.list[&lost].leash.is_some(), "still waiting");
    step(s, 2);
    assert_eq!((s.mobs.list[&lost].leash, items(s, "lead")), (None, 1));
    // The holder dies: its lead comes off.
    s.hurt_mob(post, 100.0, DamageKind::Generic, None);
    step(s, 2);
    assert_eq!((holder(s, tied), items(s, "lead")), (None, 2));
}

/// Shears cut every lead on an entity, the one it hangs on and the ones it holds;
/// sneaking with mobs in hand ties them to the mob that is clicked.
#[test]
fn shears_cut_every_lead() {
    let (mut t, p, mut rx) = world("lead_shears");
    let s = &mut *t;
    let a = cow(s, [10.5, -60.0, 8.5], "");
    let b = cow(s, [8.5, -60.0, 10.5], "");
    hold(s, p, stack("lead", 2));
    click(s, p, a);
    click(s, p, b);
    assert_eq!((holder(s, a), holder(s, b), held(s, p)), (Some(p), Some(p), ("air", 0)));
    // Sneaking, a click on one of them ties the other to it.
    sneak(s, p, true);
    click(s, p, a);
    assert_eq!((holder(s, a), holder(s, b)), (Some(p), Some(a)));
    told(s, &mut rx, a);
    hold(s, p, stack("shears", 1));
    click(s, p, a);
    assert_eq!((holder(s, a), holder(s, b), items(s, "lead")), (None, None, 2));
    assert_eq!(told(s, &mut rx, a), (vec![None], vec!["item.shears.snip"]));
    let shears = s.players[&p].inv.held().clone();
    assert_eq!(shears.damage(), 1, "the shears wear");
    // Nothing to cut: the shears do what they do otherwise (nothing to a cow).
    click(s, p, a);
    assert_eq!(s.players[&p].inv.held().damage(), 1);
    sneak(s, p, false);

    // A dispenser's shears cut the leads of what stands in front of it.
    fence(s, FENCE);
    s.mobs.list.get_mut(&a).unwrap().leash = Some(Leash::Knot(FENCE));
    step(s, 1);
    let knot = s.knot_at(FENCE).unwrap();
    assert!(!s.dispenser_shears([20, -60, 20], &ItemStack::EMPTY), "nobody there");
    assert!(s.dispenser_shears([10, -60, 8], &ItemStack::EMPTY));
    assert_eq!((holder(s, a), there(s, knot), items(s, "lead")), (None, false, 3));
    // Shears on a knot cut everything tied to it.
    s.mobs.list.get_mut(&a).unwrap().leash = Some(Leash::Knot(FENCE));
    s.mobs.list.get_mut(&b).unwrap().leash = Some(Leash::Knot(FENCE));
    step(s, 1);
    let knot = s.knot_at(FENCE).unwrap();
    click(s, p, knot);
    assert_eq!((holder(s, a), holder(s, b), there(s, knot), items(s, "lead")), (None, None, false, 5));
    assert_eq!(s.players[&p].inv.held().damage(), 2);
}

/// Shears used on a player cut the leads that player holds (vanilla `Entity.interact`;
/// players hold leads but wear none).
#[test]
fn shears_cut_the_leads_a_player_holds() {
    let (mut t, p, _rx) = world("lead_shears_player");
    let s = &mut *t;
    let (q, _qrx) = join(s, [9.5, -60.0, 9.5]);
    let a = cow(s, [10.5, -60.0, 8.5], "");
    let b = cow(s, [8.5, -60.0, 10.5], "");
    hold(s, q, stack("lead", 2));
    click(s, q, a);
    click(s, q, b);
    assert_eq!((holder(s, a), holder(s, b)), (Some(q), Some(q)));
    // Not with an empty hand, nor with something else.
    click(s, p, q);
    hold(s, p, stack("stick", 1));
    click(s, p, q);
    assert_eq!((holder(s, a), holder(s, b)), (Some(q), Some(q)));
    hold(s, p, stack("shears", 1));
    click(s, p, q);
    assert_eq!((holder(s, a), holder(s, b), items(s, "lead")), (None, None, 2));
    assert_eq!(s.players[&p].inv.held().damage(), 1, "the shears wear");
    // Nothing left to cut: the shears are not used.
    click(s, p, q);
    assert_eq!(s.players[&p].inv.held().damage(), 1);
}

/// A mob that starts riding lets go of its lead, a broken boat leaves its lead behind,
/// and a mob that turns into another keeps it.
#[test]
fn riding_breaking_and_converting() {
    let (mut t, p, _rx) = world("lead_misc");
    let s = &mut *t;
    let c = cow(s, [10.5, -60.0, 8.5], "");
    hold(s, p, stack("lead", 3));
    click(s, p, c);
    let cart = s.summon("minecart", [10.5, -60.0, 10.5]).unwrap();
    assert!(s.start_riding(c, cart, true));
    assert_eq!((holder(s, c), items(s, "lead")), (None, 1), "riding drops the lead");
    // The other way round: a lead put on a rider takes it off its seat.
    click(s, p, c);
    assert_eq!((holder(s, c), s.mobs.list[&c].vehicle), (Some(p), None));

    let boat = s.summon("oak_boat", [8.5, -60.0, 10.5]).unwrap();
    click(s, p, boat);
    assert_eq!(holder(s, boat), Some(p));
    s.hurt_mob(boat, 100.0, DamageKind::Generic, None);
    step(s, 1);
    assert!(!there(s, boat));
    assert_eq!((items(s, "lead"), items(s, "oak_boat")), (2, 1), "the boat's lead and the boat");

    // Mob.convertTo: the new mob hangs on the same lead and its viewers hear of it.
    let from = s.mobs.list.get_mut(&c).unwrap();
    let to = mob::convert::single(from, ty::MOOSHROOM, mob::convert::Params { keep_equipment: false, preserve_loot: false });
    assert_eq!(to.leash.and_then(|l| l.holder()), Some(p));
    assert!(to.tracker.leash && from.leash.is_none());
}

/// On a slack lead a walking mob comes to within two blocks of its holder.
#[test]
fn a_led_mob_follows() {
    let (mut t, p, _rx) = world("lead_follow");
    let s = &mut *t;
    let c = s.summon("cow", [13.5, -60.0, 8.5]).unwrap();
    hold(s, p, stack("lead", 1));
    click(s, p, c);
    step(s, 100);
    let m = &s.mobs.list[&c];
    let d = ((m.pos[0] - 8.5).powi(2) + (m.pos[2] - 8.5).powi(2)).sqrt();
    assert!(d < 3.5, "the cow came closer: {d}");
    assert_eq!(holder(s, c), Some(p));
    assert_eq!(m.home, Some(([8, -60, 8], 5)), "and stays around its holder");
}

/// Two boats in a chain: the one at the end is pulled toward where its holder is when it
/// ticks, which is where the holder went this tick if the holder is the older of the two
/// (vanilla ticks entities one after another). The numbers are vanilla 26.4.1's.
#[test]
fn chains_pull_in_the_order_of_age() {
    let (mut t, _p, _rx) = world("lead_chain");
    let s = &mut *t;
    fence(s, [0, -60, 20]);
    fence(s, [0, -60, 40]);
    // The holder is the older one...
    s.summon_nbt("oak_boat", [8.5, -60.0, 20.5], &nbt("{UUID:[I;7,7,7,6],leash:[I;0,-60,20]}")).unwrap();
    let young = s.summon_nbt("oak_boat", [16.5, -60.0, 20.5], &nbt("{leash:{UUID:[I;7,7,7,6]}}")).unwrap();
    // ...and the younger one.
    let old = s.summon_nbt("oak_boat", [16.5, -60.0, 40.5], &nbt("{leash:{UUID:[I;7,7,7,5]}}")).unwrap();
    s.summon_nbt("oak_boat", [8.5, -60.0, 40.5], &nbt("{UUID:[I;7,7,7,5],leash:[I;0,-60,40]}")).unwrap();
    step(s, 1);
    assert_eq!(s.mobs.list[&young].pos, [16.147515409290506, -60.0, 20.469708355485903]);
    assert_eq!(s.mobs.list[&old].pos, [16.20882713963802, -60.0, 40.47497733231264]);
    assert_eq!((s.mobs.list[&young].yaw, s.mobs.list[&old].yaw), (15.908711, 13.901483));
    step(s, 19);
    assert_eq!(s.mobs.list[&young].pos, [13.41641857855466, -60.0, 20.325731019396475]);
    assert_eq!(s.mobs.list[&old].pos, [13.456580668214594, -60.0, 40.3312778317323]);
}
