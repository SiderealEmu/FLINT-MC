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
    t.set_gamemode(p, 1);
    assert_eq!((fed(&mut t, 8.5), fed(&mut t, 9.2)), (true, false), "two blocks more in creative mode");
    t.set_gamemode(p, 0);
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
    // Whoever clicks a cart gets on, whatever they hold.
    assert!(own(&mut t, "name_tag[custom_name=Bo]", "minecart", "{}"));
    // A lead that comes off is no surprise, sneaking or not; that it goes to another mob is.
    let held = |t: &mut TestSim| {
        let cow = t.summon_nbt("cow", [0.5, -60.0, 2.5], &nbt("{NoAI:1b}")).unwrap();
        t.leash_to(cow, p);
        t.players.get_mut(&p).unwrap().env.sneaking = true;
        cow
    };
    t.console_command("item replace entity @p weapon.mainhand with stick", false);
    let mut swings = |t: &mut TestSim, m: i32| {
        t.tick += 20;
        while rx.try_recv().is_ok() {}
        t.interact_mob(p, m, 0);
        std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| if let Event::Swing { id, own, .. } = &*e { (*id == p).then_some(*own) } else { None })
    };
    let cow = held(&mut t);
    assert_eq!(swings(&mut t, cow), Some(false));
    held(&mut t);
    let pig = t.summon_nbt("pig", [1.5, -60.0, 2.5], &nbt("{NoAI:1b}")).unwrap();
    assert_eq!(swings(&mut t, pig), Some(true));
    // The dying take no name, but the arm moves; the tag stays.
    t.console_command("item replace entity @p weapon.mainhand with name_tag[custom_name=Bo]", false);
    let hen = t.summon_nbt("chicken", [0.5, -60.0, 2.5], &nbt("{NoAI:1b}")).unwrap();
    t.mobs.list.get_mut(&hen).unwrap().health = 0.0;
    assert_eq!(swings(&mut t, hen), Some(false));
    assert!(!t.players[&p].inv.slots[t.players[&p].inv.selected].is_empty());
    // A villager without a job shakes its head, and no arm moves.
    t.console_command("item replace entity @p weapon.mainhand with stick", false);
    let nitwit = t.summon_nbt("villager", [0.5, -60.0, 1.5], &nbt("{NoAI:1b,VillagerData:{profession:nitwit,level:1,type:plains}}")).unwrap();
    assert_eq!(swings(&mut t, nitwit), None);
}

/// What the random clicks on mobs (tools/parity/walk_watch.py, TOUCH=1) found different.
#[test]
fn hits_on_what_takes_none() {
    let (mut t, p) = world("mob-use-hits");
    let health = |t: &TestSim, m: i32| t.mobs.list[&m].health;
    // Creative players hurt what nobody else can.
    let cow = t.summon_nbt("cow", [0.5, -60.0, 2.0], &nbt("{NoAI:1b,Invulnerable:1b}")).unwrap();
    let full = health(&t, cow);
    t.handle(ToGame::Attack { id: p, target: cow });
    assert_eq!(health(&t, cow), full);
    t.set_gamemode(p, 1);
    t.handle(ToGame::Attack { id: p, target: cow });
    assert!(health(&t, cow) < full);
    // Knockback pushes a cart along, and hardly up.
    t.set_gamemode(p, 0);
    let cart = t.summon_nbt("minecart", [0.5, -60.0, 2.0], &nbt("{}")).unwrap();
    t.console_command("item replace entity @p weapon.mainhand with stick[enchantments={knockback:1}]", false);
    t.players.get_mut(&p).unwrap().attack_ticker = 100;
    t.handle(ToGame::Attack { id: p, target: cart });
    assert_eq!(t.mobs.list[&cart].vel[1], 0.1);
    // A llama that gets its chest has another inventory: the screen of the old one closes.
    let llama = t.summon_nbt("llama", [0.5, -60.0, 2.0], &nbt("{NoAI:1b,Tame:1b,Strength:3}")).unwrap();
    t.open_vehicle(p, llama);
    assert!(matches!(t.players[&p].menu.kind, MenuKind::Mount { .. }));
    hold(&mut t, p, "chest", 1);
    t.interact_mob(p, llama, 0);
    t.finish_level();
    assert_eq!(t.players[&p].menu.kind, MenuKind::Inventory);
    // A pet told to sit does so once data says it again.
    let uuid = t.players[&p].snap.uuid;
    let cat = t.summon_nbt("cat", [0.5, -60.0, 2.0], &nbt("{NoAI:1b}")).unwrap();
    t.mobs.list.get_mut(&cat).unwrap().set_owner(Some(uuid));
    t.interact_mob(p, cat, 0);
    assert!(t.mobs.list[&cat].sitting && !t.mobs.list[&cat].in_sitting_pose());
    let c = t.mob_nbt(cat).unwrap();
    t.load_mob_nbt(cat, &c);
    assert!(t.mobs.list[&cat].in_sitting_pose());
}

/// What one player beside a mob is told in the next `n` ticks: Bedrock's sounds, level events (with their data), meals
/// (`fed`, `grows`) and hearts, and the names of Java's sounds and particles.
fn told_of(t: &mut Sim, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>, n: u32) -> Vec<String> {
    use crate::game::command_out::CmdEvent;
    use crate::game::mob::track::MobUpdate;
    use crate::game::particle::by_name;
    let mut all = Vec::new();
    for _ in 0..n {
        t.run_tick();
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::MobSound { java, bedrock, entity, .. } => {
                    all.extend((!java.is_empty()).then(|| java.to_string()));
                    all.extend((!bedrock.is_empty()).then(|| format!("{bedrock}/{entity}")));
                }
                Event::Sound { bedrock, .. } if !bedrock.is_empty() => all.push(format!("{bedrock}/")),
                Event::BedrockLevelEvent { id, data, .. } => all.push(format!("{id}:{data}")),
                Event::Cmd(c) => {
                    if let CmdEvent::Drifting { particle, .. } | CmdEvent::Particle { particle, .. } = c.as_ref() {
                        let named = ["happy_villager", "pause_mob_growth", "explosion", "item"].into_iter().find(|n| by_name(&format!("minecraft:{n}")) == Some(particle.ty));
                        all.extend(named.map(|n| format!("*{n}")));
                    }
                }
                Event::MobUpdates(u) => all.extend(u.iter().filter_map(|u| match u {
                    MobUpdate::Fed { item, grows, .. } => Some(format!("fed {} {grows}", item.info().name)),
                    MobUpdate::Hearts { .. } => Some("hearts".to_string()),
                    _ => None,
                })),
                _ => {}
            }
        }
    }
    all
}

/// Items used on mobs are seen and heard on both editions (Bedrock's side as BDS 1.26.71 has it).
#[test]
fn meals_dyes_and_births_are_seen_and_heard() {
    let (mut t, p) = world("meals-heard");
    let (_q, mut rx) = join(&mut t, [3.5, -60.0, 2.5]);
    let mut click = |t: &mut TestSim, kind: &str, data: &str, items: &[&str], ticks: u32| {
        let m = t.summon_nbt(kind, [2.5, -60.0, 0.5], &crate::command::snbt::parse_str(&format!("{{NoAI:1b{data}}}")).ok().unwrap().as_compound().unwrap().clone()).unwrap();
        t.run_tick();
        let mut told = Vec::new();
        for i in items {
            hold(t, p, i, 2);
            told_of(t, &mut rx, 1);
            t.interact_mob(p, m, 0);
            told = told_of(t, &mut rx, ticks);
        }
        t.mobs.list.retain(|_, m| m.removed);
        told_of(t, &mut rx, 2);
        told
    };
    let count = |told: &[String], what: &str| told.iter().filter(|s| *s == what).count();
    let cow = click(&mut t, "cow", "", &["wheat"], 40);
    assert_eq!((count(&cow, "fed wheat false"), count(&cow, "hearts")), (1, 2), "{cow:?}");
    let pig = click(&mut t, "pig", "", &["carrot"], 1);
    assert!(pig.contains(&"fed carrot false".into()) && !pig.iter().any(|s| s.starts_with("eat/")), "its client chews: {pig:?}");
    let calf = click(&mut t, "cow", ",Age:-24000", &["wheat"], 45);
    assert_eq!((count(&calf, "fed wheat true"), count(&calf, "*happy_villager"), count(&calf, "hearts")), (1, 10, 0), "{calf:?}");
    let locked = click(&mut t, "cow", ",Age:-24000", &["golden_dandelion"], 45);
    assert_eq!(count(&locked, "*pause_mob_growth"), 20);
    assert!(["2009:99", "pause_growth/", "fed golden_dandelion false"].iter().all(|w| count(&locked, w) == 1), "{locked:?}");
    let sheep = click(&mut t, "sheep", ",Color:0b", &["red_dye"], 1);
    assert_eq!(count(&sheep, "1065:0"), 1, "{sheep:?}");
    let milk = click(&mut t, "cow", "", &["bucket"], 1);
    assert_eq!(count(&milk, "milk/minecraft:cow"), 1, "{milk:?}");
    let shorn = click(&mut t, "mooshroom", "", &["shears"], 1);
    assert!(["*explosion", "2009:16", "shear/minecraft:mooshroom"].iter().all(|w| count(&shorn, w) == 1), "{shorn:?}");
    let egg = click(&mut t, "cow", "", &["cow_spawn_egg"], 1);
    assert_eq!((count(&egg, "born/minecraft:cow"), count(&egg, "hearts")), (1, 1), "{egg:?}");
    let pig = click(&mut t, "pig", "", &["saddle", "shears"], 1);
    assert_eq!((count(&pig, "unsaddle/minecraft:pig"), count(&pig, "item.saddle.unequip")), (1, 1), "{pig:?}");
}

/// A wolf's armour is heard as it goes on, cracks with splinters and breaks as other gear does (`Wolf.actuallyHurt`).
#[test]
fn a_wolfs_armour_is_heard() {
    use crate::game::mob::slot::BODY;
    let (mut t, p) = world("wolf-armour");
    let (_q, mut rx) = join(&mut t, [3.5, -60.0, 2.5]);
    let owner = crate::nbt::Tag::IntArray(t.players[&p].snap.uuid.as_u128().to_be_bytes().chunks(4).map(|c| i32::from_be_bytes(c.try_into().unwrap())).collect());
    let mut data = crate::nbt::Compound::new();
    data.insert("Owner", owner);
    data.insert("NoAI", crate::nbt::Tag::Byte(1));
    let w = t.summon_nbt("wolf", [2.5, -60.0, 0.5], &data).unwrap();
    hold(&mut t, p, "wolf_armor", 1);
    told_of(&mut t, &mut rx, 2);
    t.interact_mob(p, w, 0);
    let told = told_of(&mut t, &mut rx, 1);
    assert!(["item.armor.equip_wolf", "armor.equip_wolf/minecraft:wolf"].iter().all(|s| told.iter().any(|t| t == s)), "{told:?}");
    t.hurt_mob(w, 8.0, DamageKind::Generic, None);
    let told = told_of(&mut t, &mut rx, 1);
    assert!(["item.wolf_armor.crack", "*item"].iter().all(|s| told.iter().any(|t| t == s)), "{told:?}");
    t.run_tick();
    for _ in 0..25 {
        t.run_tick();
    }
    t.hurt_mob(w, 100.0, DamageKind::Generic, None);
    assert!(t.mobs.list[&w].equipment[BODY].is_empty() && !t.mobs.list[&w].dead, "it took the blow");
    let told = told_of(&mut t, &mut rx, 1);
    assert!(told.iter().any(|t| t == "item.wolf_armor.crack") && !told.iter().any(|t| t == "item.wolf_armor.break"), "clients play the break by its event: {told:?}");
}

/// `Entity.playSound` asks whether the mob is silent; `Level.playSound(null, mob, ..)`, as when a goat eats, does not.
#[test]
fn mobs_told_to_be_silent_make_no_sound_of_their_own() {
    use super::horse_tests::sounds;
    use crate::game::command_out::CmdEvent;
    let (mut t, p) = world("silent-mobs");
    let (_q, mut rx) = join(&mut t, [3.5, -60.0, 2.5]);
    let mut heard = |t: &mut TestSim, kind: &str, data: &str, item: &str| {
        let m = t.summon_nbt(kind, [2.5, -60.0, 0.5], &nbt(&format!("{{NoAI:1b,PersistenceRequired:1b{data}}}"))).unwrap();
        hold(t, p, item, 2);
        t.run_tick();
        sounds(&mut rx);
        t.interact_mob(p, m, 0);
        t.run_tick();
        let all: Vec<_> = sounds(&mut rx).into_iter().filter(|s| s.starts_with("entity.") && !s.starts_with("entity.item")).collect();
        t.mobs.list.retain(|_, m| m.removed);
        all
    };
    let owner = "Owner:[I;0,0,0,1]";
    for (kind, data, item, own) in [
        ("cat", format!(",{owner}"), "cod", "entity.cat.eat"),
        ("iron_golem", ",Health:50f".to_string(), "iron_ingot", "entity.iron_golem.repair"),
        ("armadillo", String::new(), "brush", "entity.armadillo.brush"),
        ("creeper", String::new(), "flint_and_steel", "entity.creeper.primed"),
    ] {
        assert!(heard(&mut t, kind, &data, item).contains(&own), "{own}");
        assert_eq!(heard(&mut t, kind, &format!("{data},Silent:1b"), item), [""; 0], "{kind}");
    }
    // (As any animal, and once more as a goat.)
    assert_eq!(heard(&mut t, "goat", ",Silent:1b", "wheat"), ["entity.goat.eat"; 2]);
    // A flower for a brown mooshroom: the sparkle rises (`ALTERNATIVE_WITH_SPEED`).
    let m = t.summon_nbt("mooshroom", [2.5, -60.0, 0.5], &nbt("{NoAI:1b,Type:\"brown\"}")).unwrap();
    hold(&mut t, p, "allium", 2);
    t.run_tick();
    while rx.try_recv().is_ok() {}
    for count in [4, 2] {
        t.interact_mob(p, m, 0);
        t.run_tick();
        let puffs: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|e| match &*e {
                Event::Cmd(c) => match &**c {
                    CmdEvent::Drifting { spread, speed, random, count, .. } => Some((*spread, *speed, *random, *count)),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(puffs, [([0.5, 0.0, 0.5], [0.0, 0.2, 0.0], 2, count)]);
    }
}
