//! What functions find at the moment an advancement runs them, in the middle of what somebody does: whether
//! the item is spent by then, the harm done, the entity gone. Compared with vanilla by tools/parity/found.py.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::tag_tests::write_pack;
use super::trigger_tests::run;
use super::*;
use crate::game::sim::commands::start_packs::own_process;

/// A player (`p1000`, at 0.5 -60 0.5) for whom a function takes notes whenever one of these triggers is told.
struct Moments {
    s: TestSim,
    p: i32,
    _news: tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>,
}

const TOLD: [&str; 13] = [
    "consume_item",
    "default_block_use",
    "effects_changed",
    "entity_hurt_player",
    "entity_killed_player",
    "filled_bucket",
    "inventory_changed",
    "item_durability_changed",
    "killed_by_arrow",
    "player_hurt_entity",
    "player_interacted_with_entity",
    "recipe_crafted",
    "villager_trade",
];

/// What the function looks at. (No `/clear … 0`, which tells of what changed in the inventory by itself.)
const LOOK: &str = r#"
data modify storage a:t now.held set from entity @s SelectedItem.id
execute store result storage a:t now.wear int 1 run data get entity @s SelectedItem.components."minecraft:damage"
execute store result storage a:t now.food int 1 run data get entity @s foodLevel
execute store result storage a:t now.health int 1 run data get entity @s Health
execute store result storage a:t now.effects int 1 run data get entity @s active_effects
execute store result storage a:t now.dealt int 1 run scoreboard players get @s dealt
execute store result storage a:t now.alive int 1 if entity @e[type=player]
execute store result storage a:t now.others int 1 if entity @e[type=!player,type=!item]
execute store result storage a:t now.items int 1 if entity @e[type=item]
execute store result storage a:t now.levels int 1 run xp query @s levels
execute store result storage a:t now.slabs int 1 if items entity @s container.* smooth_stone_slab
execute store result storage a:t now.sticks int 1 if items entity @s container.* stick
execute store result storage a:t now.orbs int 1 if entity @e[type=experience_orb]
execute store result storage a:t now.traded int 1 run scoreboard players get @s traded
execute store result storage a:t now.used int 1 run scoreboard players get @s used
execute store result storage a:t now.broken int 1 run scoreboard players get @s broken
data modify storage a:t now.block set value other
execute if block 1 -60 1 oak_log run data modify storage a:t now.block set value log
execute if block 1 -60 1 air run data modify storage a:t now.block set value air
execute if block 1 -60 1 barrel[open=true] run data modify storage a:t now.block set value barrel
data modify storage a:t log append from storage a:t now
"#;

impl Moments {
    fn new(world: &str) -> Moments {
        let mut s = sim(world);
        s.run_tick();
        let mut files = Vec::new();
        for t in TOLD {
            let of = if t == "recipe_crafted" { r#","conditions":{"recipes":"stick"}"# } else { "" };
            files.push((format!("a/advancement/{t}.json"), format!(r#"{{"criteria": {{"x": {{"trigger": "{t}"{of}}}}}, "rewards": {{"function": "a:{t}"}}}}"#)));
            files.push((format!("a/function/{t}.mcfunction"), format!("advancement revoke @s only a:{t}\ndata modify storage a:t now set value {{what:\"{t}\"}}{LOOK}")));
        }
        write_pack(&s, "p", &files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect::<Vec<_>>());
        run(&mut s, "scoreboard objectives add dealt minecraft.custom:minecraft.damage_dealt");
        run(&mut s, "scoreboard objectives add traded minecraft.custom:minecraft.traded_with_villager");
        run(&mut s, "scoreboard objectives add used minecraft.used:minecraft.iron_axe");
        run(&mut s, "scoreboard objectives add broken minecraft.broken:minecraft.iron_axe");
        for rule in ["spawn_monsters false", "fire_spread_radius_around_player 0", "spawn_mobs false", "natural_health_regeneration false", "entity_drops false", "mob_drops false"] {
            run(&mut s, &format!("gamerule {rule}"));
        }
        run(&mut s, "datapack list");
        run(&mut s, "datapack enable \"file/p\"");
        let (p, news) = join(&mut s, [0.5, -60.0, 0.5]);
        s.adv_join(p);
        let mut m = Moments { s, p, _news: news };
        m.ticks(3);
        m.told(&[]);
        m
    }

    fn ticks(&mut self, n: usize) {
        for _ in 0..n {
            let p = self.s.players.get_mut(&self.p).unwrap();
            (p.invulnerable, p.spawn_protection) = (0, 0);
            self.s.run_tick();
        }
    }

    fn hold(&mut self, item: &str) {
        run(&mut self.s, &format!("item replace entity p1000 weapon.mainhand with {item}"));
        self.ticks(1);
        self.told(&[]);
    }

    fn mob(&self, name: &str) -> i32 {
        self.s.mobs.list.values().find(|m| m.t.name == name && !m.removed).unwrap().id
    }

    /// Every note since the last time, with what it says of these.
    fn told(&mut self, of: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0.. {
            let mut get = |f: &str| run(&mut self.s, &format!("data get storage a:t log[{i}].{f}"));
            let what = get("what");
            if !what.contains("has the following") {
                break;
            }
            let of_it = |said: String| said.split(": ").nth(1).map_or("nothing".into(), |v| v.trim_matches('"').trim_start_matches("minecraft:").to_string());
            let mut line = of_it(what);
            for f in of {
                line += &format!(" {f} {}", of_it(get(f)));
            }
            out.push(line);
        }
        run(&mut self.s, "data remove storage a:t log");
        out
    }
}

#[test]
fn what_is_done_in_screens_counts_once() {
    let Some(_) = own_process(module_path!(), "what_is_done_in_screens_counts_once") else { return };
    let mut m = Moments::new("moments-screens");
    let p = m.p;
    let click = |m: &mut Moments, slot: i16, button: u8, mode: u8| {
        let who = m.s.players.get_mut(&p).unwrap();
        let window = who.menu.window;
        let state_id = who.inv.state(window);
        m.s.handle(ToGame::Click { id: p, window, state_id, slot, button, mode });
    };

    // What is moved while a chest is open is told as it is moved, and not again when the chest closes.
    m.s.set_block(1, -60, 1, st("chest", &[]), false);
    m.hold("stone 5");
    m.s.use_item_on(p, 0, 1, -60, 1, 1, [0.5, 1.0, 0.5], false);
    m.ticks(1);
    m.told(&[]);
    click(&mut m, 54, 0, mode::QUICK_MOVE);
    assert_eq!(m.told(&["held"]), ["inventory_changed held nothing"]);
    click(&mut m, 0, 0, mode::PICKUP);
    click(&mut m, 54, 0, mode::PICKUP);
    assert_eq!(m.told(&["held"]), ["inventory_changed held stone"]);
    // (The other hand is not in that screen: the inventory learns of it afterwards.)
    run(&mut m.s, "item replace entity p1000 weapon.offhand with stick");
    m.ticks(1);
    assert!(m.told(&[]).is_empty());
    m.s.close_screen(p, true);
    m.ticks(2);
    assert_eq!(m.told(&["held"]), ["inventory_changed held stone"]);

    // What is thrown out of a screen lies there by then.
    click(&mut m, 36, 1, mode::THROW);
    assert_eq!(m.told(&["held", "items"]), ["inventory_changed held nothing items 1"]);
    run(&mut m.s, "kill @e[type=item]");

    // A crafter has looked at the inventory before anybody listens, a chest has not.
    m.s.set_block(1, -60, 1, st("crafter", &[]), false);
    m.hold("stone");
    m.s.use_item_on(p, 0, 1, -60, 1, 1, [0.5, 1.0, 0.5], false);
    m.ticks(1);
    assert_eq!(m.told(&[]), ["default_block_use"]);
    m.s.close_screen(p, true);

    // What an anvil gives is in the inventory before it is paid for, where it goes there at once.
    m.s.set_block(1, -60, 1, st("anvil", &[]), false);
    run(&mut m.s, "xp set p1000 5 levels");
    m.hold("iron_sword");
    m.s.use_item_on(p, 0, 1, -60, 1, 1, [0.5, 1.0, 0.5], false);
    m.ticks(1);
    click(&mut m, 30, 0, mode::QUICK_MOVE);
    m.s.handle(ToGame::Rename { id: p, name: "x".into() });
    m.told(&[]);
    click(&mut m, 2, 0, mode::QUICK_MOVE);
    assert_eq!(m.told(&["levels"]), ["inventory_changed levels 5"]);
    assert_eq!(m.s.players[&p].xp_level, 4);
    m.s.close_screen(p, true);
    run(&mut m.s, "clear p1000");
    m.ticks(1);

    // Everything cut at once: told of each, with what there is by then.
    m.s.set_block(1, -60, 1, st("stonecutter", &[]), false);
    m.hold("smooth_stone 3");
    m.s.use_item_on(p, 0, 1, -60, 1, 1, [0.5, 1.0, 0.5], false);
    m.ticks(1);
    click(&mut m, 29, 0, mode::QUICK_MOVE);
    let window = m.s.players[&p].menu.window;
    m.s.handle(ToGame::Button { id: p, window, button: 0 });
    m.told(&[]);
    click(&mut m, 1, 0, mode::QUICK_MOVE);
    assert_eq!(m.told(&["slabs"]), ["inventory_changed slabs 2", "inventory_changed slabs 4", "inventory_changed slabs 6"]);
    m.s.close_screen(p, true);
    run(&mut m.s, "clear p1000");
    m.ticks(1);
    // So with what is crafted, whose recipe is told each time, the inventory once.
    m.hold("oak_planks 4");
    m.s.close_screen(p, true);
    for (slot, button) in [(36, 0), (1, 1), (1, 1), (3, 1), (3, 1)] {
        click(&mut m, slot, button, mode::PICKUP);
    }
    m.told(&[]);
    click(&mut m, 0, 0, mode::QUICK_MOVE);
    assert_eq!(m.told(&["sticks"]), ["recipe_crafted sticks 4", "recipe_crafted sticks 8", "inventory_changed sticks 8"]);

    // A trade: its experience is there, the statistic comes after it.
    m.hold("emerald 2");
    run(&mut m.s, "summon villager 0.5 -60 2.5 {NoAI:1b,VillagerData:{profession:farmer,level:1,type:plains},Offers:{Recipes:[{maxUses:9,xp:3,buy:{id:emerald},sell:{id:diamond}}]}}");
    let villager = m.mob("villager");
    m.s.interact_mob(p, villager, 0);
    m.ticks(1);
    click(&mut m, 30, 0, mode::PICKUP);
    click(&mut m, 0, 0, mode::PICKUP);
    m.told(&[]);
    click(&mut m, 2, 0, mode::PICKUP);
    assert_eq!(m.told(&["orbs", "traded"]), ["villager_trade orbs 1 traded 0"]);
    m.ticks(1);
    assert_eq!(run(&mut m.s, "scoreboard players get p1000 traded"), "p1000 has 1 [traded]");
}

#[test]
fn functions_find_things_in_the_middle_of_being_done() {
    let Some(_) = own_process(module_path!(), "functions_find_things_in_the_middle_of_being_done") else { return };
    let mut m = Moments::new("moments");
    let p = m.p;

    // A fish is still there when its bucket is in the hand.
    m.hold("water_bucket");
    run(&mut m.s, "summon cod 0.5 -60 2.5 {NoAI:1b}");
    let cod = m.mob("cod");
    m.s.interact_mob(p, cod, 0);
    assert_eq!(m.told(&["held", "others"]), ["filled_bucket held cod_bucket others 1", "player_interacted_with_entity held cod_bucket others 0"]);
    m.ticks(2);
    m.told(&[]);

    // A sheep without wool, or with the color it is to have, is clicked in vain, but clicked.
    m.hold("shears");
    run(&mut m.s, "summon sheep 0.5 -60 2.5 {NoAI:1b,Color:14b}");
    let sheep = m.mob("sheep");
    m.s.interact_mob(p, sheep, 0);
    assert_eq!(m.told(&["wear"]), ["item_durability_changed wear 0", "player_interacted_with_entity wear 1"]);
    m.s.interact_mob(p, sheep, 0);
    assert_eq!(m.told(&["wear"]), ["player_interacted_with_entity wear 1"]);
    run(&mut m.s, "data modify entity @n[type=sheep] Sheared set value 0b");
    m.hold("red_dye");
    m.s.interact_mob(p, sheep, 0);
    assert_eq!(m.told(&["held"]), ["player_interacted_with_entity held red_dye"]);
    run(&mut m.s, "kill @e[type=item]");
    run(&mut m.s, "tp @e[type=sheep] ~ -300 ~");
    run(&mut m.s, "kill @e[type=sheep]");
    m.ticks(1);
    m.told(&[]);

    // A blow: told of before the sword wears and before the statistic counts it.
    m.hold("iron_sword");
    run(&mut m.s, "summon pig 0.5 -60 2.5 {NoAI:1b}");
    let pig = m.mob("pig");
    m.s.attack(p, pig);
    assert_eq!(m.told(&["wear", "dealt"]), ["player_hurt_entity wear 0 dealt 0", "item_durability_changed wear 0 dealt 0"]);
    assert_eq!(m.s.players[&p].inv.held().damage(), 1);
    run(&mut m.s, "tp @e[type=pig] ~ -300 ~");
    run(&mut m.s, "kill @e[type=pig]");
    // So does a blow at an interaction entity, which nothing harms.
    run(&mut m.s, "summon interaction 0.5 -60 2.5");
    let target = m.mob("interaction");
    m.s.attack(p, target);
    assert_eq!(m.told(&["wear", "others"]), ["player_hurt_entity wear 1 others 1"]);
    run(&mut m.s, "kill @e[type=interaction]");
    m.ticks(25);
    m.told(&[]);
    // A guardian's spines prick before it is harmed itself, and still do while it is dying.
    run(&mut m.s, "summon guardian 0.5 -60 2.5 {NoAI:1b,Health:1f}");
    let guardian = m.mob("guardian");
    m.s.attack(p, guardian);
    let told = m.told(&["others"]);
    assert!(told[0] == "entity_hurt_player others 1" && told[1..].iter().all(|t| t.ends_with(" others 0")), "{told:?}");
    m.ticks(1);
    m.told(&[]);
    m.s.attack(p, guardian);
    assert_eq!(m.told(&["others"])[0], "entity_hurt_player others 0");
    m.s.players.get_mut(&p).unwrap().health = 20.0;
    m.ticks(25);
    m.told(&[]);

    // A meal: before it fills.
    m.s.players.get_mut(&p).unwrap().food = 10;
    m.hold("bread");
    m.s.start_using(p, 0);
    m.s.finish_using(p, false);
    assert_eq!(m.told(&["food", "held"]), ["consume_item food 10 held bread"]);
    assert_eq!(m.s.players[&p].food, 15);

    // An instant effect is among the others until it has harmed.
    m.ticks(1);
    m.told(&[]);
    run(&mut m.s, "effect give p1000 instant_damage 1 0");
    assert_eq!(m.told(&["health", "effects"]), ["effects_changed health 20 effects 1"]);
    m.ticks(1);
    assert_eq!(m.told(&["health", "effects"])[..2], ["entity_hurt_player health 14 effects 1", "effects_changed health 14 effects 0"]);
    run(&mut m.s, "effect clear p1000");
    m.ticks(20);

    // What is picked up is in the inventory, and still lies there.
    run(&mut m.s, "summon item 0.5 -60 0.5 {Item:{id:stone,count:1}}");
    m.told(&[]);
    m.ticks(1);
    assert_eq!(m.told(&["items"]), ["inventory_changed items 1"]);
    m.ticks(1);
    run(&mut m.s, "summon arrow 0.5 -60 0.5 {pickup:1b,inGround:1b,inBlockState:{Name:grass_block},shake:0b}");
    m.told(&[]);
    m.ticks(3);
    assert_eq!(m.told(&["others"]), ["inventory_changed others 1"]);

    // An opened chest shows the whole inventory anew, before its click counts.
    m.s.set_block(1, -60, 1, st("chest", &[]), false);
    m.s.use_item_on(p, 0, 1, -60, 1, 1, [0.5, 1.0, 0.5], false);
    let told = m.told(&[]);
    assert!(told.len() > 2 && told[..told.len() - 1].iter().all(|t| t == "inventory_changed") && told[told.len() - 1] == "default_block_use", "{told:?}");
    m.s.close_screen(p, true);
    m.s.set_block(1, -60, 1, 0, false);

    // A barrel is open by then.
    m.s.set_block(1, -60, 1, st("barrel", &[]), false);
    m.s.use_item_on(p, 0, 1, -60, 1, 1, [0.5, 1.0, 0.5], false);
    let told = m.told(&["block"]);
    assert!(told.len() > 2 && told.iter().all(|t| t.ends_with(" block barrel")), "{told:?}");
    m.s.close_screen(p, true);
    m.s.set_block(1, -60, 1, 0, false);

    // A tool pays before the block it works on changes, and before the use is counted.
    m.s.set_block(1, -60, 1, st("oak_log", &[]), false);
    m.hold("iron_axe");
    m.s.use_item_on(p, 0, 1, -60, 1, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(m.told(&["block", "used"]), ["item_durability_changed block log used 0"]);
    assert_eq!(registry().block_of(m.s.bs([1, -60, 1])).name, "stripped_oak_log");
    // What is dug is gone by then, but leaves nothing yet (ice its water). What breaks is counted at once.
    run(&mut m.s, "scoreboard players set p1000 used 0");
    m.s.set_block(1, -60, 1, st("ice", &[]), false);
    m.hold("iron_axe[damage=249]");
    m.s.destroy_block(p, 1, -60, 1);
    assert_eq!(m.told(&["block", "used", "broken"])[0], "item_durability_changed block air used 0 broken 0");
    assert_eq!(registry().block_of(m.s.bs([1, -60, 1])).name, "water");
    m.ticks(1);
    assert_eq!(m.told(&["used", "broken"]), ["inventory_changed used 1 broken 1"]);
    m.s.set_block(1, -60, 1, 0, false);
    m.ticks(3);
    m.told(&[]);

    // An arrow that kills is there until its shooter was told.
    run(&mut m.s, "summon chicken 0.5 -60 6.5 {NoAI:1b}");
    run(&mut m.s, "summon arrow 0.5 -59.6 3.5 {Motion:[0.0,0.0,1.5],damage:20.0d,NoGravity:1b}");
    run(&mut m.s, "data modify entity @n[type=arrow] Owner set from entity p1000 UUID");
    m.ticks(3);
    assert_eq!(m.told(&["others"]), ["player_hurt_entity others 1", "killed_by_arrow others 1"]);

    // TNT is gone before it harms, a pearl and a flash are not.
    let hurt = |m: &mut Moments, n: usize| {
        m.s.players.get_mut(&m.p).unwrap().health = 20.0;
        m.told(&[]);
        m.ticks(n);
        let told = m.told(&["others"]);
        run(&mut m.s, "kill @e[type=!player]");
        m.ticks(25);
        told.into_iter().find(|t| t.starts_with("entity_hurt_player"))
    };
    m.ticks(25);
    run(&mut m.s, "gamerule tnt_explodes true");
    run(&mut m.s, "summon tnt 0.5 -60 3.5 {fuse:1,explosion_power:2.0f}");
    assert_eq!(hurt(&mut m, 2).as_deref(), Some("entity_hurt_player others 0"));
    run(&mut m.s, "summon ender_pearl 0.5 -59 5.5 {Motion:[0.0,-1.5,0.0]}");
    run(&mut m.s, "data modify entity @n[type=ender_pearl] Owner set from entity p1000 UUID");
    assert_eq!(hurt(&mut m, 3).as_deref(), Some("entity_hurt_player others 1"));
    let at = m.s.players[&p].feet();
    run(&mut m.s, &format!("summon lightning_bolt {} {} {}", at[0], at[1], at[2]));
    assert_eq!(hurt(&mut m, 3).as_deref(), Some("entity_hurt_player others 1"));

    // Who dies has no health left, not less, and is not found any more.
    let who = m.s.players.get_mut(&p).unwrap();
    (who.health, who.invulnerable) = (5.0, 0);
    let zombie = m.s.spawn_mob(mob::types_gen::id::ZOMBIE, [3.5, -60.0, 0.5], mob::SpawnReason::Command, None);
    m.told(&[]);
    m.s.hurt(p, 1000.0, crate::game::DamageKind::MobAttack, Some(zombie), 0.0);
    let told = m.told(&["health", "alive"]);
    assert!(told.contains(&"entity_killed_player health 0 alive 0".to_string()), "{told:?}");
}

/// `OwnerHurtTargetGoal`: `LivingEntity.setLastHurtMob` is also set by a blow at a player.
#[test]
fn a_wolf_goes_for_the_player_its_owner_hits() {
    let mut s = sim("wolf-for-players");
    s.run_tick();
    let (a, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, _rx2) = join(&mut s, [0.5, -60.0, 2.5]);
    run(&mut s, "summon wolf 2.5 -60 0.5 {Owner:[I;0,0,0,1000]}");
    let wolf = |s: &TestSim| s.mobs.list.values().find(|m| m.t.name == "wolf").unwrap().target;
    (0..20).for_each(|_| s.run_tick());
    assert_eq!(wolf(&s), None);
    for id in [a, b] {
        let p = s.players.get_mut(&id).unwrap();
        (p.invulnerable, p.spawn_protection) = (0, 0);
    }
    s.attack(a, b);
    assert!(s.players[&b].health < 20.0);
    assert!((0..20).any(|_| {
        s.run_tick();
        wolf(&s) == Some(b)
    }));
}
