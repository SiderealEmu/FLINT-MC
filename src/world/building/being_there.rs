//! The other way of being.rs: what Java saves of a creature or a thing, told as Bedrock saves it.
//! (Its place, its turns and its name are done before.)

use super::being::{AXOLOTLS, CATS, FROGS, HORSES_OWN, PROFESSIONS, REGIONS, WEATHERED, WOLVES, own_paces};
use crate::bedrock::item_saved_nbt;
use crate::data::bedrock_states;
use crate::game::attribute::MAX_HEALTH;
use crate::game::container::read_items;
use crate::game::mob::decor;
use crate::game::mob::types::MobType;
use crate::game::mob::types_gen::base;
use crate::game::{ItemStack, effect as effects};
use crate::nbt::{Compound, Tag};

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// A place with nothing in it.
fn nothing() -> Compound {
    let mut c = Compound::new();
    c.insert("Name", Tag::String(String::new()));
    c.insert("Count", Tag::Byte(0));
    c.insert("Damage", Tag::Short(0));
    c.insert("WasPickedUp", Tag::Byte(0));
    c
}

fn saved(s: &ItemStack) -> Tag {
    Tag::Compound(item_saved_nbt(s).unwrap_or_else(nothing))
}

/// All places of a list with their numbers, empty ones as well.
pub fn slots(all: &[ItemStack]) -> Tag {
    let one = |(i, s): (usize, &ItemStack)| {
        let mut c = item_saved_nbt(s).unwrap_or_else(nothing);
        c.insert("Slot", Tag::Byte(i as i8));
        Tag::Compound(c)
    };
    Tag::List(10, all.iter().enumerate().map(one).collect())
}

/// One of Bedrock's attributes. `base` is what it goes back to: all its health, for one.
pub fn attribute(name: &str, now: f32, base: f32, most: f32) -> Tag {
    let mut c = Compound::new();
    for (k, v) in [("Base", base), ("Current", now), ("DefaultMax", most), ("DefaultMin", 0.0), ("Max", most), ("Min", 0.0)] {
        c.insert(k, Tag::Float(v));
    }
    c.insert("Name", Tag::String(name.into()));
    Tag::Compound(c)
}

/// What `e` has of an attribute of Java's, if it is its own.
fn own_attribute(e: &Compound, name: &str) -> Option<f32> {
    let a = e.list("attributes")?.iter().filter_map(Tag::as_compound).find(|a| a.str("id").map(short) == Some(name))?;
    a.float("base").map(|v| v as f32)
}

/// How much health `e` can have.
pub fn most_health(e: &Compound, usual: f64) -> f32 {
    own_attribute(e, "max_health").unwrap_or(usual as f32)
}

pub fn active_effects(e: &Compound) -> Option<Tag> {
    let one = |t: &Tag| {
        let e = t.as_compound()?;
        let id = effects::bedrock_id(effects::by_name(e.str("id")?)?);
        let mut c = Compound::new();
        c.insert("Id", Tag::Byte(Some(id).filter(|id| *id != 0)? as i8));
        c.insert("Amplifier", Tag::Byte(e.int("amplifier").unwrap_or(0) as i8));
        let long = Tag::Int(e.int("duration").unwrap_or(0) as i32);
        for k in ["Duration", "DurationEasy", "DurationNormal", "DurationHard"] {
            c.insert(k, long.clone());
        }
        c.insert("Ambient", Tag::Byte(e.flag("ambient") as i8));
        c.insert("ShowParticles", Tag::Byte(e.bool("show_particles").unwrap_or(true) as i8));
        c.insert("DisplayOnScreenTextureAnimation", Tag::Byte(0));
        Some(Tag::Compound(c))
    };
    let all: Vec<Tag> = e.list("active_effects")?.iter().filter_map(one).collect();
    (!all.is_empty()).then_some(Tag::List(10, all))
}

/// What `e` wears: the four pieces and, for beasts, what lies on their backs. And what it holds.
pub fn gear(e: &Compound, c: &mut Compound) {
    let of = |place: &str| e.compound("equipment").and_then(|g| g.compound(place)).map_or(ItemStack::EMPTY, ItemStack::from_nbt);
    c.insert("Armor", Tag::List(10, ["head", "chest", "legs", "feet", "body"].map(|p| saved(&of(p))).to_vec()));
    c.insert("Mainhand", Tag::List(10, vec![saved(&of("mainhand"))]));
    c.insert("Offhand", Tag::List(10, vec![saved(&of("offhand"))]));
}

/// The wares of a trader. `tier`: the rank a villager has.
fn offers(e: &Compound, tier: i32) -> Option<Tag> {
    let list = e.compound("Offers")?.list("Recipes")?;
    let cost = |r: &Compound, key: &str| {
        let c = r.compound(key)?;
        let s = ItemStack::from_nbt(c);
        Some((item_saved_nbt(&s)?, c.int("count").unwrap_or(1) as i32))
    };
    let one = |(n, t): (usize, &Tag)| {
        let r = t.as_compound()?;
        let (a, many) = cost(r, "buy")?;
        let mut c = Compound::new();
        c.insert("buyA", Tag::Compound(a));
        c.insert("buyCountA", Tag::Int(many));
        let (b, many) = cost(r, "buyB").unwrap_or((nothing(), 0));
        if many > 0 {
            c.insert("buyB", Tag::Compound(b));
        }
        c.insert("buyCountB", Tag::Int(many));
        c.insert("sell", Tag::Compound(item_saved_nbt(&ItemStack::from_nbt(r.compound("sell")?))?));
        for (ours, theirs, usual) in [("uses", "uses", 0), ("maxUses", "maxUses", 4), ("demand", "demand", 0), ("xp", "traderExp", 1)] {
            c.insert(theirs, Tag::Int(r.int(ours).unwrap_or(usual) as i32));
        }
        c.insert("rewardExp", Tag::Byte(r.bool("rewardExp").unwrap_or(true) as i8));
        c.insert("priceMultiplierA", Tag::Float(r.float("priceMultiplier").unwrap_or(0.0) as f32));
        c.insert("priceMultiplierB", Tag::Float(0.0));
        // (Two come with every rank.)
        c.insert("tier", Tag::Int((n as i32 / 2).min(tier)));
        Some(Tag::Compound(c))
    };
    let all: Vec<Tag> = list.iter().enumerate().filter_map(one).collect();
    let mut c = Compound::new();
    c.insert("Recipes", Tag::List(10, all));
    let need = [0, 10, 70, 150, 250].iter().enumerate().map(|(i, n)| Tag::Compound(Compound::of(vec![(i.to_string(), Tag::Int(*n))])));
    c.insert("TierExpRequirements", Tag::List(10, need.collect()));
    Some(Tag::Compound(c))
}

fn villager(e: &Compound, c: &mut Compound) {
    let d = e.compound("VillagerData").cloned().unwrap_or_default();
    let at = |all: &[&str], k: &str| d.str(k).map(short).and_then(|n| all.iter().position(|p| *p == n)).unwrap_or(0) as i32;
    let (profession, level) = (at(&PROFESSIONS, "profession"), d.int("level").unwrap_or(1).clamp(1, 5) as i32);
    c.insert("Variant", Tag::Int(profession));
    c.insert("PreferredProfession", Tag::String(PROFESSIONS[profession as usize].into()));
    c.insert("MarkVariant", Tag::Int(at(&REGIONS, "type")));
    c.insert("TradeTier", Tag::Int(level - 1));
    c.insert("TradeExperience", Tag::Int(e.int("Xp").unwrap_or(0) as i32));
    if let Some(o) = offers(e, level - 1) {
        c.insert("Offers", o);
    }
}

/// The rest of what `e` is, into `c`. Whether Bedrock has anything of it.
pub fn tell(ty: &'static MobType, e: &Compound, c: &mut Compound) -> bool {
    let byte = |on: bool| Tag::Byte(on as i8);
    let named = |k: &str, all: &[&str]| Tag::Int(e.str(k).map(short).and_then(|n| all.iter().position(|v| *v == n)).unwrap_or(0) as i32);
    let number = |k: &str| e.int(k).unwrap_or(0) as i32;
    // What decides about the groups it is made of.
    let mut is = Vec::new();
    let mut properties = Compound::new();
    let property = |all: &mut Compound, name: &str, v: Tag| all.insert(format!("minecraft:{name}"), v);
    let baby = number("Age") < 0 || e.flag("IsBaby");
    let mut health = None;
    if ty.has(MobType::LIVING) {
        is.push(if baby { "baby" } else { "adult" });
        let most = most_health(e, ty.attr(MAX_HEALTH).unwrap_or(20.0));
        let now = e.float("Health").map_or(most, |h| h as f32);
        health = Some(attribute("minecraft:health", now, most.max(now), most.max(now)));
        if let Some(all) = active_effects(e) {
            c.insert("ActiveEffects", all);
        }
        gear(e, c);
        let on = |place: &str| e.compound("equipment").and_then(|g| g.compound(place)).map_or(ItemStack::EMPTY, ItemStack::from_nbt);
        let saddle = on("saddle");
        if !saddle.is_empty() {
            c.insert("Saddled", byte(true));
        }
        is.push(if saddle.is_empty() { "unsaddled" } else { "saddled" });
        is.push(if on("body").is_empty() { "unharnessed" } else { "harnessed" });
        is.push(if e.compound("equipment").and_then(|g| g.compound("mainhand")).and_then(|i| i.str("id")).map(short) == Some("crossbow") { "crossbow" } else { "melee" });
        if ty.is_a(base::ABSTRACTHORSE) {
            // What it is ridden with lies first in its chest there.
            let mut chest = vec![saddle, on("body")];
            let chested = e.flag("ChestedHorse");
            if chested {
                chest.extend(read_items(e.list("Items"), 15));
                c.insert("Chested", byte(true));
            }
            is.push(if chested { "chested" } else { "bare" });
            c.insert("ChestItems", slots(&chest));
        }
        let tame = e.flag("Tame") || (ty.is_a(base::TAMABLEANIMAL) && e.get("Owner").is_some());
        if tame {
            c.insert("IsTamed", byte(true));
        }
        is.push(if tame { "tame" } else { "wild" });
        if e.flag("Sitting") {
            c.insert("Sitting", byte(true));
        }
        if number("InLove") > 0 {
            c.insert("InLove", Tag::Int(number("InLove")));
        }
    }
    match ty.name {
        "item" => {
            let Some(item) = e.compound("Item").map(ItemStack::from_nbt).as_ref().and_then(item_saved_nbt) else { return false };
            c.insert("Item", Tag::Compound(item));
            c.insert("Age", Tag::Short(e.short("Age").unwrap_or(0).max(0)));
            c.insert("Health", Tag::Short(5));
        }
        "experience_orb" => {
            c.insert("experience value", Tag::Int(number("Value").max(1)));
            c.insert("Age", Tag::Short(e.short("Age").unwrap_or(0)));
        }
        "falling_block" => {
            let state = e.get("BlockState").and_then(crate::world::chunk::state_of);
            let Some(block) = state.and_then(bedrock_states::named) else { return false };
            c.insert("FallingBlock", Tag::Compound(block));
            c.insert("Time", Tag::Byte(number("Time").clamp(1, 100) as i8));
        }
        "tnt" => {
            c.insert("Fuse", Tag::Byte(number("fuse").clamp(0, 127) as i8));
            c.insert("IsFuseLit", byte(true));
        }
        "painting" => {
            let kind = e.str("variant").map(short).unwrap_or("kebab");
            let Some(v) = (0..crate::data::java_registry("painting_variant").len() as i32).find(|v| short(decor::variant_name(*v)) == kind) else { return false };
            c.insert("Motif", Tag::String(crate::bedrock::painting_title(v).into()));
            c.insert("Direction", Tag::Byte(number("facing").rem_euclid(4) as i8));
        }
        "end_crystal" => c.insert("ShowBottom", byte(e.bool("ShowBottom").unwrap_or(true))),
        "armor_stand" => {
            let of = |limb: &str| e.compound("Pose").and_then(|p| p.numbers::<3>(limb)).map(|r| r.map(|v| v as f32));
            let limbs = ["Head", "Body", "LeftArm", "RightArm", "LeftLeg", "RightLeg"].map(of);
            // The one of Bedrock's thirteen that is most like it.
            let far = |pose: &[[f32; 3]; 6]| limbs.iter().zip(pose).filter_map(|(a, b)| Some(a.as_ref()?.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f32>())).sum::<f32>();
            let nearest = crate::bedrock::STAND_POSES.iter().enumerate().min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map_or(0, |p| p.0);
            let mut pose = Compound::new();
            pose.insert("PoseIndex", Tag::Int(if e.compound("Pose").is_some_and(|p| !p.0.is_empty()) { nearest as i32 } else { 0 }));
            pose.insert("LastSignal", Tag::Int(0));
            c.insert("Pose", Tag::Compound(pose));
        }
        "chest_minecart" => c.insert("ChestItems", slots(&read_items(e.list("Items"), 27))),
        "hopper_minecart" => c.insert("ChestItems", slots(&read_items(e.list("Items"), 5))),
        "command_block_minecart" => c.insert("Command", Tag::String(e.str("Command").unwrap_or("").into())),
        // (Java has a boat of every wood, Bedrock one of many.)
        n if n.ends_with("_boat") || n.ends_with("_raft") => {
            let wood = n.trim_end_matches("_boat").trim_end_matches("_raft").trim_end_matches("_chest");
            c.insert("Variant", Tag::Int(super::being::WOODS.iter().position(|w| *w == wood).unwrap_or(0) as i32));
            if ty.is_a(base::ABSTRACTCHESTBOAT) {
                c.insert("ChestItems", slots(&read_items(e.list("Items"), 27)));
            }
        }
        "sheep" => {
            c.insert("Color", Tag::Byte(number("Color") as i8));
            c.insert("Sheared", byte(e.flag("Sheared")));
            is.push(if e.flag("Sheared") { "sheared" } else { "woolly" });
        }
        "wolf" | "cat" => {
            c.insert("Variant", named("variant", if ty.name == "cat" { &CATS } else { &WOLVES }));
            if c.flag("IsTamed") {
                c.insert("Color", Tag::Byte(e.int("CollarColor").unwrap_or(14) as i8));
            }
            if ty.name == "wolf" {
                for (k, on) in [("has_increased_max_health", c.flag("IsTamed")), ("is_armorable", c.flag("IsTamed")), ("was_upgraded_to_1_21_100", true)] {
                    property(&mut properties, k, byte(on));
                }
            }
        }
        "frog" => c.insert("Variant", named("variant", &FROGS)),
        "pig" | "cow" | "chicken" => property(&mut properties, "climate_variant", Tag::String(e.str("variant").map_or("temperate", short).into())),
        "horse" => {
            c.insert("Variant", Tag::Int(number("Variant") & 255));
            c.insert("MarkVariant", Tag::Int(number("Variant") >> 8 & 255));
        }
        "llama" | "trader_llama" => {
            c.insert("Variant", Tag::Int(number("Variant")));
            c.insert("Strength", Tag::Int(number("Strength").clamp(1, 5)));
            c.insert("StrengthMax", Tag::Int(5));
            // (With what the trader hangs about them.)
            if ty.name == "trader_llama" {
                c.insert("MarkVariant", Tag::Int(1));
            }
        }
        "axolotl" => c.insert("Variant", Tag::Int(AXOLOTLS.iter().position(|v| *v == number("Variant")).unwrap_or(0) as i32)),
        "parrot" => c.insert("Variant", Tag::Int(number("Variant"))),
        "rabbit" => c.insert("Variant", Tag::Int(number("RabbitType"))),
        "tropical_fish" => {
            let v = number("Variant");
            c.insert("Variant", Tag::Int(v & 1));
            c.insert("MarkVariant", Tag::Int(v >> 8 & 7));
            c.insert("Color", Tag::Byte((v >> 16 & 15) as i8));
            c.insert("Color2", Tag::Byte((v >> 24 & 15) as i8));
        }
        "fox" => c.insert("Variant", Tag::Int((e.str("Type") == Some("snow")) as i32)),
        "mooshroom" => {
            c.insert("Variant", Tag::Int((e.str("Type") == Some("brown")) as i32));
            // (Which flower it was fed.)
            c.insert("MarkVariant", Tag::Int(-1));
        }
        "panda" => {
            // (Two of the genes show only if both have them.)
            let genes = ["normal", "lazy", "worried", "playful", "brown", "weak", "aggressive"];
            let gene = |k: &str| e.str(k).unwrap_or("normal");
            let shown = Some(gene("MainGene")).filter(|g| !matches!(*g, "brown" | "weak") || *g == gene("HiddenGene")).unwrap_or("normal");
            c.insert("Variant", Tag::Int(genes.iter().position(|g| *g == shown).unwrap_or(0) as i32));
        }
        "goat" => {
            let horns = ["HasLeftHorn", "HasRightHorn"].iter().filter(|h| e.bool(h).unwrap_or(true)).count();
            c.insert("GoatHornCount", Tag::Int(horns as i32));
            c.insert("Variant", Tag::Int(e.flag("IsScreamingGoat") as i32));
        }
        "bee" => {
            property(&mut properties, "has_nectar", byte(e.flag("HasNectar")));
            c.insert("MarkVariant", Tag::Int(e.flag("HasStung") as i32));
        }
        "turtle" => {
            c.insert("IsPregnant", byte(e.flag("has_egg")));
            is.extend(e.flag("has_egg").then_some("pregnant"));
            if let Some(home) = e.ints::<3>("home_pos") {
                c.insert("HomePos", Tag::List(5, home.map(|v| Tag::Float(v as f32)).to_vec()));
            }
        }
        "shulker" => {
            let color = e.int("Color").unwrap_or(16) as i32;
            c.insert("Variant", Tag::Int(if (0..16).contains(&color) { 15 - color } else { 16 }));
        }
        "slime" | "magma_cube" | "sulfur_cube" => {
            let size = number("Size").clamp(0, 126) + 1;
            c.insert("Variant", Tag::Int(size));
            c.insert("Size", Tag::Byte(size as i8));
            is.push(if size >= 4 { "large" } else if size >= 2 { "medium" } else { "small" });
        }
        "creeper" => is.extend(e.flag("powered").then_some("powered")),
        "iron_golem" => is.push(if e.flag("PlayerCreated") { "built" } else { "born" }),
        "snow_golem" => is.extend((!e.bool("Pumpkin").unwrap_or(true)).then_some("sheared")),
        "ocelot" => {
            c.insert("IsTrusting", byte(e.flag("Trusting")));
            is.push(if e.flag("Trusting") { "trusting" } else { "shy" });
        }
        "copper_golem" => {
            let is = ["unaffected", "exposed", "weathered", "oxidized"].iter().position(|w| e.str("weather_state") == Some(w)).unwrap_or(0);
            property(&mut properties, "oxidation_level", Tag::String(WEATHERED[is].into()));
        }
        "villager" | "zombie_villager" => villager(e, c),
        "wandering_trader" => {
            if let Some(o) = offers(e, 0) {
                c.insert("Offers", o);
            }
        }
        // What flies about, burns or falls for a moment and is gone, and what Bedrock has no such thing for.
        "player" | "fishing_bobber" | "area_effect_cloud" | "lightning_bolt" | "evoker_fangs" | "leash_knot" | "eye_of_ender" | "marker" | "interaction" | "mannequin" => return false,
        n if n.ends_with("_display") => return false,
        _ if ty.is_a(base::PROJECTILE) => return false,
        _ => {}
    }
    super::bedrock::treasure_there(e, c);
    if !properties.0.is_empty() {
        c.insert("properties", Tag::Compound(properties));
    }
    if let Some(health) = health {
        let own = |theirs: &str| HORSES_OWN[1..].iter().find(|o| o.0 == theirs && own_paces(ty)).and_then(|o| own_attribute(e, o.1));
        let mut all = vec![health];
        for (name, usual) in super::made_of::paces(ty.bedrock, &is).into_iter().chain(own_paces(ty).then_some(("horse.jump_strength", 0.5))) {
            let v = own(name).unwrap_or(usual);
            all.push(attribute(&format!("minecraft:{name}"), v, v, f32::MAX));
        }
        c.insert("Attributes", Tag::List(10, all));
    }
    let made = super::made_of::definitions(ty.bedrock, &is, c);
    c.insert("definitions", made);
    true
}
