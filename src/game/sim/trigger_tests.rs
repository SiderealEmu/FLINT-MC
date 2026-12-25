//! What the advancements of data packs are told: when, and how the player and the others are at
//! that moment. Compared with vanilla by tools/parity/triggers.py.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, stack, st};
use super::*;
use crate::game::codec::of_json;
use crate::game::predicate::{json_tag, tag_json};
use crate::nbt::Tag;
use serde_json::{Value, json};

/// A player whom advancements of one criterion each listen to.
struct Watched {
    s: TestSim,
    p: i32,
    names: Vec<String>,
}

impl Watched {
    fn new(world: &str, watch: &[(&str, &str, Value)]) -> Watched {
        let mut s = sim(world);
        for (name, trigger, conditions) in watch {
            let v = json!({"criteria": {"a": {"trigger": trigger, "conditions": conditions}}});
            let read = of_json(|| crate::game::advancement_format::advancement(&json_tag(&v))).result().unwrap_or_else(|e| panic!("{name}: {e}"));
            s.cmd.fns.add_advancement(&format!("test:{name}"), tag_json(&read));
        }
        run(&mut s, "gamerule spawn_mobs false");
        let (p, _) = join(&mut s, [0.5, -60.0, 0.5]);
        s.adv_join(p);
        let mut w = Watched { s, p, names: watch.iter().map(|w| w.0.to_string()).collect() };
        w.told();
        w
    }

    /// The names of those that were met since the last look.
    fn told(&mut self) -> Vec<&str> {
        self.s.flush();
        self.s.tell_inventory(self.p);
        let mut out = Vec::new();
        for n in &self.names {
            let i = self.s.cmd.adv.tree.get(&format!("test:{n}")).unwrap();
            if self.s.cmd.adv.is_done(self.p, i) {
                self.s.revoke(self.p, i, 0);
                out.push(n.as_str());
            }
        }
        out
    }

    fn hold(&mut self, item: &str, n: u8) {
        let p = self.s.players.get_mut(&self.p).unwrap();
        let slot = p.inv.selected;
        p.inv.set(slot, if n == 0 { ItemStack::EMPTY } else { stack(item, n) });
        self.told();
    }

    fn held(&self) -> String {
        let s = self.s.players[&self.p].inv.held();
        if s.is_empty() { "nothing".into() } else { format!("{} {}", s.count, s.info().name) }
    }

    fn click(&mut self, at: [i32; 3], face: u8) {
        self.s.use_item_on(self.p, 0, at[0], at[1], at[2], face, [0.5, 1.0, 0.5], false);
    }
}

pub(super) fn run(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

fn who(p: Value) -> Value {
    json!({"type": "entity_properties", "entity": "this", "predicate": p})
}

fn holding(item: &str) -> Value {
    who(json!({"equipment": {"mainhand": {"items": item}}}))
}

/// The hand of a player as it is at that moment.
#[test]
fn buckets_and_hands() {
    let mut w = Watched::new(
        "trigger-buckets",
        &[
            ("filled", "filled_bucket", json!({"item": {"items": "water_bucket"}})),
            ("filled in hand", "filled_bucket", json!({"player": holding("water_bucket")})),
            ("filled, one left", "filled_bucket", json!({"player": holding("bucket")})),
            ("placed", "placed_block", json!({"player": holding("powder_snow_bucket")})),
            ("poured", "placed_block", json!({"location": {"type": "match_block", "blocks": "water"}})),
            ("used on", "item_used_on_block", json!({"player": holding("bucket")})),
        ],
    );
    let (down, up) = ([2, -61, 0], 1);
    // The bucket is gone already, the full one is not there yet.
    w.s.set_block(2, -60, 0, st("water", &[]), false);
    w.hold("bucket", 1);
    w.s.use_bucket(w.p, 0, Some(([2, -60, 0], up)));
    assert_eq!(w.told(), ["filled"]);
    assert_eq!(w.held(), "1 water_bucket");
    w.s.use_bucket(w.p, 0, Some((down, up)));
    assert_eq!(w.told(), ["poured"]);
    assert_eq!(w.held(), "1 bucket");
    w.hold("bucket", 3);
    w.s.use_bucket(w.p, 0, Some(([2, -60, 0], up)));
    assert_eq!(w.told(), ["filled", "filled, one left"]);
    assert_eq!(w.held(), "2 bucket");
    // Powder snow is placed as a block is, and leaves the bucket.
    w.hold("powder_snow_bucket", 1);
    w.click(down, up);
    assert_eq!(w.told(), ["placed", "used on"]);
    assert_eq!(w.held(), "1 bucket");
    assert_eq!(w.s.world.get_block(2, -60, 0), st("powder_snow", &[]));
}

/// A number a file asks for in an item's data is of the smallest kind that holds it, unless the
/// data is written as a string: `21` is `21b`.
#[test]
fn numbers_in_the_data_of_items() {
    let has = |data: Value| json!({"items": [{"predicates": {"custom_data": data}}]});
    let mut w = Watched::new(
        "trigger-data",
        &[
            ("byte", "inventory_changed", has(json!({"a:kind": 21}))),
            ("short", "inventory_changed", has(json!({"a:kind": 300}))),
            ("int", "inventory_changed", has(json!("{\"a:kind\":21}"))),
            ("in hand", "inventory_changed", json!({"player": who(json!({"equipment": {"mainhand": {"predicates": {"custom_data": {"a:kind": 21}}}}}))})),
        ],
    );
    for (data, met) in [("21b", &["byte", "in hand"][..]), ("21", &["int"]), ("300s", &["short"]), ("300", &[]), ("21s", &[])] {
        run(&mut w.s, "clear @a");
        w.told();
        run(&mut w.s, &format!("item replace entity @a weapon.mainhand with clock[custom_data={{\"a:kind\":{data}}}]"));
        assert_eq!(w.told(), met, "{data}");
    }
}

/// Effects are told of when they come, change and go, with who gave them.
#[test]
fn effects_as_they_come_and_go() {
    let speed = json!({"minecraft:speed": {}});
    let mut w = Watched::new(
        "trigger-effects",
        &[
            ("any", "effects_changed", json!({})),
            ("speed", "effects_changed", json!({"effects": speed})),
            ("speed 2", "effects_changed", json!({"effects": {"speed": {"amplifier": 1}}})),
            ("by a pig", "effects_changed", json!({"source": who(json!({"entity_type": "pig"}))})),
        ],
    );
    let me = "@a";
    run(&mut w.s, &format!("effect give {me} speed 30"));
    assert_eq!(w.told(), ["any", "speed"]);
    run(&mut w.s, &format!("effect give {me} speed 30 1"));
    assert_eq!(w.told(), ["any", "speed", "speed 2"]);
    assert!(run(&mut w.s, &format!("effect give {me} speed 5")).contains("Unable"), "a weaker one changes nothing");
    assert!(w.told().is_empty());
    run(&mut w.s, "summon pig 3.5 -60 0.5");
    run(&mut w.s, &format!("execute as @e[type=pig] run effect give {me} slowness 30"));
    assert_eq!(w.told(), ["any", "speed", "speed 2", "by a pig"]);
    run(&mut w.s, &format!("effect clear {me} speed"));
    assert_eq!(w.told(), ["any"]);
    // Milk takes the last.
    let milk = stack("milk_bucket", 1);
    w.s.consume_effects(w.p, &milk);
    assert_eq!(w.told(), ["any"]);
    w.s.consume_effects(w.p, &milk);
    assert!(w.told().is_empty());
}

/// Whoever hurt a player last, within five seconds, is told of the death; players before mobs.
#[test]
fn who_a_death_is_put_down_to() {
    use crate::game::DamageKind;
    let mut w = Watched::new(
        "trigger-deaths",
        &[
            ("killed", "entity_killed_player", json!({})),
            ("by a zombie", "entity_killed_player", json!({"entity": who(json!({"entity_type": "zombie"}))})),
            ("by a player", "entity_killed_player", json!({"entity": who(json!({"entity_type": "player"}))})),
        ],
    );
    let z = w.s.spawn_mob(mob::types_gen::id::ZOMBIE, [3.5, -60.0, 0.5], mob::SpawnReason::Command, None);
    let (other, _) = join(&mut w.s, [5.5, -60.0, 0.5]);
    let vulnerable = |w: &mut Watched| {
        let p = w.s.players.get_mut(&w.p).unwrap();
        (p.invulnerable, p.spawn_protection) = (0, 0);
    };
    let die = |w: &mut Watched, wait: i32| {
        (0..wait).for_each(|_| w.s.forget_who_hurt(w.p));
        vulnerable(w);
        w.s.hurt(w.p, 1000.0, DamageKind::Fall, None, 0.0);
        assert!(w.s.players[&w.p].dead);
        let told = w.told().join(", ");
        w.s.respawn(w.p);
        w.told();
        vulnerable(w);
        told
    };
    vulnerable(&mut w);
    assert_eq!(die(&mut w, 0), "");
    vulnerable(&mut w);
    w.s.hurt(w.p, 1.0, DamageKind::MobAttack, Some(z), 0.0);
    assert_eq!(die(&mut w, 50), "killed, by a zombie");
    w.s.hurt(w.p, 1.0, DamageKind::MobAttack, Some(z), 0.0);
    assert_eq!(die(&mut w, 101), "");
    w.s.hurt(w.p, 1.0, DamageKind::PlayerAttack, Some(other), 0.0);
    (0..30).for_each(|_| w.s.forget_who_hurt(w.p));
    vulnerable(&mut w);
    w.s.hurt(w.p, 1.0, DamageKind::MobAttack, Some(z), 0.0);
    assert_eq!(die(&mut w, 30), "killed, by a player");
}

/// A screen that opens tells of everything in the main slots, one that closes of what changed.
#[test]
fn what_screens_tell_of() {
    let has = |i: &str| json!({"items": [{"items": i}]});
    let mut w = Watched::new("trigger-screens", &[("stick", "inventory_changed", has("stick")), ("helmet", "inventory_changed", has("iron_helmet")), ("egg", "inventory_changed", has("egg"))]);
    let put = |w: &mut Watched, slot: usize, item: &str| w.s.players.get_mut(&w.p).unwrap().inv.set(slot, stack(item, 1));
    put(&mut w, 3, "stick");
    put(&mut w, inventory::HEAD, "iron_helmet");
    assert_eq!(w.told(), ["stick", "helmet"]);
    put(&mut w, 3, "stick");
    assert!(w.told().is_empty(), "it was there already");
    // (`AbstractContainerMenu.broadcastChanges` looks once a tick.)
    put(&mut w, 3, "egg");
    w.s.flush();
    put(&mut w, 3, "stick");
    assert!(w.told().is_empty(), "it is there again");
    w.s.set_block(2, -60, 0, st("chest", &[]), false);
    w.click([2, -60, 0], 1);
    assert_eq!(w.told(), ["stick"]);
    put(&mut w, inventory::HEAD, "egg");
    assert!(w.told().is_empty(), "a chest's screen has no slot for it");
    w.s.close_screen(w.p, true);
    assert_eq!(w.told(), ["egg"]);
    // A crafter's screen has its result behind the player's own slots.
    w.s.set_block(3, -60, 0, st("crafter", &[]), false);
    w.click([3, -60, 0], 1);
    assert_eq!(w.told(), ["stick"]);
    put(&mut w, 5, "egg");
    assert_eq!(w.told(), ["egg"]);
    w.s.close_screen(w.p, true);
    w.told();
    // What is sent again is no news, and air is nothing.
    w.s.players.get_mut(&w.p).unwrap().inv.all_dirty();
    assert!(w.told().is_empty());
    let nothing = ItemStack::new(0, 1);
    w.s.players.get_mut(&w.p).unwrap().inv.set(20, nothing);
    assert_eq!(w.s.players[&w.p].inv.changed, 0);
}

/// What is worn is told as it was, on the one who wears it, also when that breaks it; and a function
/// that puts something else there is not undone.
#[test]
fn what_wears_is_still_worn() {
    let on = |i: &str| json!({"player": {"condition": "entity_properties", "entity": "this", "predicate": {"equipment": {"head": {"items": i}}}}});
    let mut w = Watched::new("trigger-wear", &[("on", "item_durability_changed", on("iron_helmet")), ("off", "item_durability_changed", json!({"durability": {"max": 0}}))]);
    let wear = |w: &mut Watched, by: u16| {
        let p = w.s.players.get_mut(&w.p).unwrap();
        let mut helmet = stack("iron_helmet", 1);
        helmet.set_damage(100);
        p.inv.set(inventory::HEAD, helmet);
        damage_item(p, inventory::HEAD, by);
        let told = w.told().into_iter().map(String::from).collect::<Vec<_>>();
        let now = &w.s.players[&w.p].inv.slots[inventory::HEAD];
        (told, if now.is_empty() { None } else { Some(now.damage()) })
    };
    assert_eq!(wear(&mut w, 3), (vec!["on".to_string()], Some(103)));
    assert_eq!(wear(&mut w, 200), (vec!["on".to_string(), "off".to_string()], None));
}

/// A loot table is told of by carts too.
#[test]
fn chests_and_carts_with_loot() {
    let mut w = Watched::new(
        "trigger-loot",
        &[
            ("dungeon", "player_generates_container_loot", json!({"loot_tables": "chests/simple_dungeon"})),
            ("igloo", "player_generates_container_loot", json!({"loot_tables": ["chests/igloo_chest", "chests/end_city_treasure"]})),
        ],
    );
    run(&mut w.s, "setblock 2 -60 0 chest{LootTable:'chests/simple_dungeon'}");
    w.click([2, -60, 0], 1);
    assert_eq!(w.told(), ["dungeon"]);
    w.s.close_screen(w.p, true);
    run(&mut w.s, "summon chest_minecart 1.5 -60 1.5 {LootTable:'chests/igloo_chest'}");
    let cart = w.s.mobs.list.values().find(|m| m.t.name == "chest_minecart").unwrap().id;
    w.s.open_vehicle(w.p, cart);
    assert_eq!(w.told(), ["igloo"]);
}

/// A brewing stand somebody typed the data of, and one just placed.
#[test]
fn brewing_stands_with_typed_data() {
    let mut s = sim("trigger-stand");
    run(&mut s, "setblock 1 -60 0 brewing_stand{Items:[]}");
    run(&mut s, "setblock 2 -60 0 brewing_stand");
    let totals = |s: &mut Sim, x: i32| ["total_brew_time", "total_fuel"].map(|k| run(s, &format!("data get block {x} -60 0 {k}")).rsplit(' ').next().unwrap().to_string());
    assert_eq!(totals(&mut s, 1), ["400", "20"]);
    assert_eq!(totals(&mut s, 2), ["0", "0"]);
}

/// Potions as tests write them, and as they are.
#[test]
fn potions_out_of_the_stand() {
    let mut w = Watched::new("trigger-potions", &[("poison", "brewed_potion", json!({"potion": {"potions": "poison"}})), ("any", "brewed_potion", json!({}))]);
    let contents = |p: &str| {
        let mut c = crate::nbt::Compound::new();
        c.insert("potion", Tag::String(p.into()));
        Tag::Compound(c)
    };
    w.s.adv_brewed(w.p, &contents("minecraft:poison"));
    assert_eq!(w.told(), ["poison", "any"]);
    w.s.adv_brewed(w.p, &contents("minecraft:water"));
    assert_eq!(w.told(), ["any"]);
}

/// Lightning makes something else of pigs and villagers.
#[test]
fn lightning_strikes() {
    let mut w = Watched::new("trigger-lightning", &[("struck", "lightning_strike", json!({}))]);
    for mob in ["pig", "villager", "creeper"] {
        run(&mut w.s, &format!("summon {mob} 6.5 -60 0.5 {{NoAI:1b,CustomName:'Bob'}}"));
    }
    run(&mut w.s, "summon lightning_bolt 6.5 -60 0.5");
    for _ in 0..4 {
        w.s.tick += 1;
        w.s.tick_mobs();
    }
    let mut there: Vec<&str> = w.s.mobs.list.values().filter(|m| m.t.name != "lightning_bolt").map(|m| m.t.name).collect();
    there.sort();
    assert_eq!(there, ["creeper", "witch", "zombified_piglin"]);
}

/// `ServerRecipeBook.addRecipes`: a recipe learned counts at once, even if it's taken away again
/// within the same tick.
#[test]
fn a_recipe_learned_and_forgotten_was_learned() {
    let mut w = Watched::new("trigger-recipe", &[("chest", "recipe_unlocked", json!({"recipes": "minecraft:chest"})), ("stick", "recipe_unlocked", json!({"recipes": "minecraft:stick"}))]);
    run(&mut w.s, "recipe give @a chest");
    run(&mut w.s, "recipe take @a chest");
    run(&mut w.s, "recipe give @a stick");
    assert_eq!(w.told(), ["chest", "stick"]);
    run(&mut w.s, "recipe give @a stick");
    assert!(w.told().is_empty(), "known already");
}

/// Recipes are the rewards of advancements, so what is taken away does not come back with the next
/// item of the same kind.
#[test]
fn recipes_are_learned_once() {
    let mut s = sim("trigger-recipes-once");
    let (p, _) = join(&mut s, [0.5, -60.0, 0.5]);
    s.adv_join(p);
    let r = crate::game::recipe::recipes();
    let [stick, boat] = ["minecraft:stick", "minecraft:oak_boat"].map(|k| r.by_key[k]);
    run(&mut s, "give @a oak_planks");
    s.flush();
    assert!(s.players[&p].book.known.contains(&stick) && !s.players[&p].book.known.contains(&boat));
    run(&mut s, "recipe take @a *");
    run(&mut s, "clear @a");
    s.flush();
    run(&mut s, "give @a oak_planks");
    s.flush();
    assert!(s.players[&p].book.known.is_empty());
}

/// A plugin's item counts by its own name, alone or among others (a plugin's log teaches what logs
/// are for), and never as the item it is made of.
#[test]
fn plugins_items_count_by_their_names() {
    let _content = crate::plugin::content::tests::with_test_blocks();
    let made_of = ItemStack::new(crate::plugin::content::carrier().unwrap(), 1).info().name;
    let having = |items: Value| json!({"items": [{"items": items}]});
    let watch = [
        ("own", "inventory_changed", having(json!("flint_test:planks"))),
        ("among", "inventory_changed", having(json!(["minecraft:oak_planks", "flint_test:planks"]))),
        ("made_of", "inventory_changed", having(json!(format!("minecraft:{made_of}")))),
    ];
    let mut w = Watched::new("trigger-own-items", &watch);
    run(&mut w.s, "give @a flint_test:shard");
    assert!(w.told().is_empty());
    run(&mut w.s, "give @a flint_test:planks");
    assert_eq!(w.told(), ["own", "among"]);
    run(&mut w.s, "give @a oak_planks");
    assert_eq!(w.told(), ["among"]);
    run(&mut w.s, &format!("give @a {made_of}"));
    assert_eq!(w.told(), ["made_of"]);
}

/// `ServerPlayer.updateInvisibilityStatus`: effects make no particles around spectators.
#[test]
fn spectators_have_no_swirls() {
    let mut s = sim("trigger-swirls");
    let (p, _) = join(&mut s, [0.5, -60.0, 0.5]);
    run(&mut s, "effect give @a speed 100");
    assert_eq!(s.players[&p].look().particles.len(), 1);
    run(&mut s, "gamemode spectator @a");
    let l = s.players[&p].look();
    assert!(l.particles.is_empty() && l.bedrock == 0 && !l.ambient);
}

/// A client's body is new after death, with the usual attributes.
#[test]
fn the_reborn_are_told_their_attributes() {
    let mut s = sim("trigger-reborn");
    let (p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    run(&mut s, "attribute @p scale base set 2");
    s.tell_of_players();
    while rx.try_recv().is_ok() {}
    run(&mut s, "kill @a");
    s.respawn(p);
    s.tell_of_players();
    let told: Vec<u8> = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::Attributes { list, .. } = &*e { Some(list.iter().map(|a| a.id).collect::<Vec<_>>()) } else { None }).flatten().collect();
    assert_eq!(told, [crate::game::attribute::SCALE]);
}

/// Nor do they fly on, if they died doing so in creative.
#[test]
fn the_reborn_stand_on_the_ground() {
    let mut s = sim("trigger-reborn-flier");
    let (p, _) = join(&mut s, [0.5, -50.0, 0.5]);
    run(&mut s, "gamemode creative @a");
    s.players.get_mut(&p).unwrap().flying = true;
    run(&mut s, "kill @a");
    s.respawn(p);
    assert!(!s.players[&p].flying);
}

/// Who claims to stand where there is nothing is told so, but not again and again
/// (`forceSendPlayerSupportBlocks`).
#[test]
fn who_stands_on_a_ghost_block_is_told() {
    let mut s = sim("trigger-ghost-block");
    let (p, mut rx) = join(&mut s, [0.5, -50.0, 0.5]);
    let mut told = |s: &mut Sim, ticks: u32| {
        for _ in 0..ticks {
            s.run_tick();
        }
        while rx.try_recv().is_ok() {}
        let at = s.players[&p].snap.pos;
        s.moved(p, Pos { x: at.x + 0.1, on_ground: true, ..at });
        std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(**e, Event::BlockChanged { y: -51, .. })).count()
    };
    // (The third step ends above two blocks.)
    assert_eq!([told(&mut s, 210), told(&mut s, 2), told(&mut s, 200)], [1, 0, 2]);
}
