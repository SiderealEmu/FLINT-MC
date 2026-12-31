//! What Bedrock saves of a creature or a thing, told as Java saves it: its health, what it wears and
//! carries, its colours and kinds, what a villager trades. (Names and turns are done before.)

use super::bedrock::{items, state};
use crate::bedrock::item_from_disk;
use crate::data::start_files::full;
use crate::game::banner::DYES;
use crate::game::mob::decor;
use crate::game::mob::types::{self, MobType};
use crate::game::mob::types_gen::base;
use crate::game::{ItemStack, effect as effects};
use crate::nbt::{Compound, Tag};

/// Bedrock's numbers of professions and biomes, by Java's names.
pub const PROFESSIONS: [&str; 15] = [
    "none", "farmer", "fisherman", "shepherd", "fletcher", "librarian", "cartographer", "cleric", "armorer", "weaponsmith", "toolsmith", "butcher", "leatherworker", "mason", "nitwit",
];
pub const REGIONS: [&str; 7] = ["plains", "desert", "jungle", "savanna", "snow", "swamp", "taiga"];
pub const CATS: [&str; 11] = ["white", "black", "red", "siamese", "british_shorthair", "calico", "persian", "ragdoll", "tabby", "all_black", "jellie"];
pub const WOLVES: [&str; 9] = ["pale", "ashen", "black", "chestnut", "rusty", "snowy", "spotted", "striped", "woods"];
pub const FROGS: [&str; 3] = ["temperate", "cold", "warm"];
/// The numbers of an axolotl's colours are Java's but for two that are the other way round.
pub const AXOLOTLS: [i32; 5] = [0, 3, 2, 1, 4];
pub const WEATHERED: [&str; 4] = ["unoxidized", "exposed", "weathered", "oxidized"];
pub const WOODS: [&str; 11] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "bamboo", "cherry", "pale_oak", "poplar"];

/// Java's name of an effect by its number there.
pub fn effect(id: i64) -> Option<&'static str> {
    effects::from_bedrock(id as i32).flatten().map(effects::name)
}

/// Java has a boat of every wood, Bedrock one of many.
pub fn boat(id: &str, e: &Compound) -> Option<(&'static MobType, Compound)> {
    let chest = match id {
        "minecraft:boat" => "",
        "minecraft:chest_boat" => "chest_",
        _ => return None,
    };
    let wood = WOODS.get(e.int("Variant").unwrap_or(0) as usize).unwrap_or(&"oak");
    let ty = types::by_name(&format!("{wood}_{chest}{}", if *wood == "bamboo" { "raft" } else { "boat" }))?;
    let mut c = Compound::new();
    c.insert("id", Tag::String(full(types::get(ty).name)));
    Some((types::get(ty), c))
}

/// One of its attributes (`health`, `movement`…): what it is now, and what it goes back to. As it is now
/// is left out if that is the same.
pub fn attribute(e: &Compound, name: &str) -> Option<(f32, Option<f32>)> {
    let mut all = e.list("Attributes")?.iter().filter_map(Tag::as_compound);
    let of = all.find(|a| a.str("Name").is_some_and(|n| n.trim_start_matches("minecraft:") == name))?;
    let base = of.float("Base").map(|v| v as f32);
    Some((of.float("Current").map(|v| v as f32).or(base)?, base))
}

/// Whether every one of them has a speed and a leap of its own.
pub fn own_paces(ty: &MobType) -> bool {
    matches!(ty.name, "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse")
}

/// What it has of its own: how healthy it can be and, if it is a horse, how fast it is and how far it jumps.
fn own_attributes(ty: &MobType, e: &Compound) -> Tag {
    let many = if own_paces(ty) { 3 } else { 1 };
    let one = |(theirs, ours): (&str, &str)| {
        let mut c = Compound::new();
        c.insert("id", Tag::String(full(ours)));
        c.insert("base", Tag::Double(attribute(e, theirs)?.1? as f64));
        Some(Tag::Compound(c))
    };
    Tag::List(10, HORSES_OWN.into_iter().take(many).filter_map(one).collect())
}

/// Bedrock's names of attributes that every horse has its own of, and Java's.
pub const HORSES_OWN: [(&str, &str); 3] = [("health", "max_health"), ("movement", "movement_speed"), ("horse.jump_strength", "jump_strength")];

/// The stacks of a list, those that are none among them.
fn stacks(e: &Compound, key: &str) -> Vec<ItemStack> {
    e.list(key).unwrap_or(&[]).iter().filter_map(Tag::as_compound).map(item_from_disk).collect()
}

/// What `e` wears and holds, by Java's names of the places.
pub fn gear(e: &Compound) -> Compound {
    let mut out = Compound::new();
    let mut put = |place: &str, s: Option<&ItemStack>| {
        if let Some(s) = s.filter(|s| !s.is_empty()) {
            out.insert(place, Tag::Compound(s.to_nbt()));
        }
    };
    put("mainhand", stacks(e, "Mainhand").first());
    put("offhand", stacks(e, "Offhand").first());
    let armor = stacks(e, "Armor");
    for (i, place) in ["head", "chest", "legs", "feet", "body"].into_iter().enumerate() {
        put(place, armor.get(i));
    }
    out
}

fn active_effects(e: &Compound) -> Option<Tag> {
    let one = |t: &Tag| {
        let e = t.as_compound()?;
        let mut c = Compound::new();
        c.insert("id", Tag::String(full(effect(e.int("Id")?)?)));
        c.insert("amplifier", Tag::Byte(e.int("Amplifier").unwrap_or(0) as i8));
        c.insert("duration", Tag::Int(e.int("Duration").unwrap_or(0) as i32));
        c.insert("ambient", Tag::Byte(e.flag("Ambient") as i8));
        c.insert("show_particles", Tag::Byte(e.bool("ShowParticles").unwrap_or(true) as i8));
        c.insert("show_icon", Tag::Byte(1));
        Some(Tag::Compound(c))
    };
    let all: Vec<Tag> = e.list("ActiveEffects")?.iter().filter_map(one).collect();
    (!all.is_empty()).then_some(Tag::List(10, all))
}

/// What every living thing has.
pub fn body(e: &Compound, c: &mut Compound) {
    if let Some((h, _)) = attribute(e, "health") {
        c.insert("Health", Tag::Float(h));
    }
    if let Some(all) = active_effects(e) {
        c.insert("active_effects", all);
    }
}

/// Which wares Java's villagers of this rank show: Bedrock's know those to come as well.
fn offers(e: &Compound, tier: i64) -> Option<Compound> {
    let cost = |r: &Compound, key: &str, count: &str| {
        let s = item_from_disk(r.compound(key)?);
        let mut c = Compound::new();
        c.insert("id", Tag::String(s.to_nbt().str("id").filter(|_| !s.is_empty())?.into()));
        c.insert("count", Tag::Int(r.int(count).filter(|n| *n > 0).unwrap_or(s.count as i64) as i32));
        Some(Tag::Compound(c))
    };
    let one = |t: &Tag| {
        let r = t.as_compound().filter(|r| r.int("tier").unwrap_or(0) <= tier)?;
        let sell = r.compound("sell").map(item_from_disk).filter(|s| !s.is_empty())?;
        let mut c = Compound::new();
        c.insert("buy", cost(r, "buyA", "buyCountA")?);
        if let Some(b) = cost(r, "buyB", "buyCountB") {
            c.insert("buyB", b);
        }
        c.insert("sell", Tag::Compound(sell.to_nbt()));
        for (theirs, ours, usual) in [("uses", "uses", 0), ("maxUses", "maxUses", 4), ("demand", "demand", 0), ("traderExp", "xp", 1)] {
            c.insert(ours, Tag::Int(r.int(theirs).unwrap_or(usual) as i32));
        }
        c.insert("rewardExp", Tag::Byte(r.bool("rewardExp").unwrap_or(true) as i8));
        c.insert("priceMultiplier", Tag::Float(r.float("priceMultiplierA").unwrap_or(0.0) as f32));
        Some(Tag::Compound(c))
    };
    let all: Vec<Tag> = e.compound("Offers")?.list("Recipes")?.iter().filter_map(one).collect();
    let mut c = Compound::new();
    c.insert("Recipes", Tag::List(10, all));
    Some(c)
}

fn villager(e: &Compound, c: &mut Compound) {
    let named = e.str("PreferredProfession").filter(|p| PROFESSIONS.contains(p));
    let profession = named.or_else(|| PROFESSIONS.get(e.int("Variant").unwrap_or(0) as usize).copied()).unwrap_or("none");
    let tier = e.int("TradeTier").unwrap_or(0).clamp(0, 4);
    let mut d = Compound::new();
    d.insert("profession", Tag::String(full(profession)));
    d.insert("type", Tag::String(full(REGIONS.get(e.int("MarkVariant").unwrap_or(0) as usize).unwrap_or(&"plains"))));
    d.insert("level", Tag::Int(tier as i32 + 1));
    c.insert("VillagerData", Tag::Compound(d));
    c.insert("VillagerDataFinalized", Tag::Byte(1));
    c.insert("Xp", Tag::Int(e.int("TradeExperience").unwrap_or(0) as i32));
    if let Some(o) = offers(e, tier) {
        c.insert("Offers", Tag::Compound(o));
    }
}

/// The rest of what `e` is, into `c`. Whether there is anything of it here.
pub fn tell(ty: &'static MobType, e: &Compound, c: &mut Compound) -> bool {
    let number = |k: &str| e.int(k).unwrap_or(0) as i32;
    let byte = |on: bool| Tag::Byte(on as i8);
    let made_of = |part: &str| e.list("definitions").is_some_and(|l| l.iter().filter_map(Tag::as_str).any(|d| d.strip_prefix('+').is_some_and(|d| d == part)));
    let property = |name: &str| e.compound("properties").and_then(|p| p.get(name));
    let variant = number("Variant");
    if ty.has(MobType::LIVING) {
        body(e, c);
        let mut gear = gear(e);
        // What it is ridden with may lie in its chest.
        let mut chest = Vec::new();
        for s in stacks(e, "ChestItems").into_iter().filter(|s| !s.is_empty()) {
            let name = s.info().name;
            if name == "saddle" {
                gear.insert("saddle", Tag::Compound(s.to_nbt()));
            } else if name.ends_with("_horse_armor") || (ty.is_a(base::LLAMA) && name.ends_with("_carpet")) || name.ends_with("_nautilus_armor") {
                gear.insert("body", Tag::Compound(s.to_nbt()));
            } else {
                chest.push(s);
            }
        }
        if e.flag("Saddled") && gear.get("saddle").is_none() {
            gear.insert("saddle", Tag::Compound(ItemStack::new(crate::data::items::item_id("saddle").unwrap(), 1).to_nbt()));
        }
        if !gear.0.is_empty() {
            c.insert("equipment", Tag::Compound(gear));
        }
        if e.flag("Persistent") {
            c.insert("PersistenceRequired", byte(true));
        }
        if ty.is_a(base::ABSTRACTCHESTEDHORSE) {
            c.insert("ChestedHorse", byte(e.flag("Chested") || !chest.is_empty()));
            c.insert("Items", crate::game::container::write_items(&chest));
        }
        if e.flag("IsTamed") {
            c.insert("Tame", byte(true));
        }
        if ty.is_a(base::TAMABLEANIMAL) {
            c.insert("Sitting", byte(e.flag("Sitting")));
        }
        if ty.is_a(base::ANIMAL) {
            c.insert("InLove", Tag::Int(number("InLove").clamp(0, 600)));
        }
        // (A wither is twice as tough there.)
        let usual = ty.attr(crate::game::attribute::MAX_HEALTH).unwrap_or(20.0) as f32;
        if ty.is_a(base::ABSTRACTHORSE) || ty.name != "wither" && attribute(e, "health").is_some_and(|h| h.1.is_some_and(|most| most != usual)) {
            c.insert("attributes", own_attributes(ty, e));
        }
    }
    let dyed = || Tag::Byte(number("Color").clamp(0, 15) as i8);
    match ty.name {
        "item" => {
            let Some(item) = e.compound("Item").map(item_from_disk).filter(|s| !s.is_empty()) else { return false };
            c.insert("Item", Tag::Compound(item.to_nbt()));
            c.insert("Age", Tag::Short(e.short("Age").unwrap_or(0)));
        }
        "experience_orb" => {
            c.insert("Value", Tag::Short(number("experience value").clamp(1, 32_767) as i16));
            c.insert("Age", Tag::Short(e.short("Age").unwrap_or(0)));
        }
        "falling_block" => {
            let Some(s) = e.compound("FallingBlock").and_then(|b| state(b).ok()) else { return false };
            c.insert("BlockState", crate::world::chunk::state_tag(s));
            c.insert("Time", Tag::Int(number("Time").max(1)));
        }
        "tnt" => c.insert("fuse", Tag::Short(e.short("Fuse").unwrap_or(80))),
        "painting" => {
            let title = e.str("Motif").or_else(|| e.str("Motive")).unwrap_or("Kebab");
            let Some(v) = (0..crate::data::java_registry("painting_variant").len() as i32).find(|v| crate::bedrock::painting_title(*v) == title) else { return false };
            c.insert("variant", Tag::String(full(decor::variant_name(v))));
            c.insert("facing", Tag::Byte(e.int("Direction").or_else(|| e.int("Dir")).unwrap_or(0).rem_euclid(4) as i8));
        }
        "end_crystal" => c.insert("ShowBottom", byte(e.flag("ShowBottom"))),
        "armor_stand" => {
            // (Bedrock's all have arms.)
            c.insert("ShowArms", byte(true));
            let pose = e.compound("Pose").and_then(|p| p.int("PoseIndex")).unwrap_or(0);
            let mut turned = Compound::new();
            for (limb, r) in ["Head", "Body", "LeftArm", "RightArm", "LeftLeg", "RightLeg"].into_iter().zip(crate::bedrock::STAND_POSES[pose.clamp(0, 12) as usize]) {
                turned.insert(limb, Tag::List(5, r.map(Tag::Float).to_vec()));
            }
            c.insert("Pose", Tag::Compound(turned));
        }
        "chest_minecart" | "hopper_minecart" => c.insert("Items", items(e.list("ChestItems").unwrap_or(&[]), |i| i)),
        "command_block_minecart" => c.insert("Command", Tag::String(e.str("Command").unwrap_or("").into())),
        "tnt_minecart" => c.insert("fuse", Tag::Int(-1)),
        _ if ty.is_a(base::ABSTRACTCHESTBOAT) => c.insert("Items", items(e.list("ChestItems").unwrap_or(&[]), |i| i)),
        "sheep" => {
            c.insert("Color", dyed());
            c.insert("Sheared", byte(e.flag("Sheared")));
        }
        "wolf" | "cat" => {
            let of: &[&str] = if ty.name == "cat" { &CATS } else { &WOLVES };
            c.insert("variant", Tag::String(full(of.get(variant as usize).unwrap_or(&of[0]))));
            if e.flag("IsTamed") {
                c.insert("CollarColor", dyed());
            }
        }
        "frog" => c.insert("variant", Tag::String(full(FROGS.get(variant as usize).unwrap_or(&FROGS[0])))),
        "pig" | "cow" | "chicken" => {
            let climate = property("minecraft:climate_variant").and_then(Tag::as_str).filter(|v| matches!(*v, "temperate" | "warm" | "cold"));
            c.insert("variant", Tag::String(full(climate.unwrap_or("temperate"))));
        }
        "horse" => c.insert("Variant", Tag::Int(variant & 255 | (number("MarkVariant") & 255) << 8)),
        "llama" | "trader_llama" => {
            c.insert("Variant", Tag::Int(variant));
            c.insert("Strength", Tag::Int(number("Strength").clamp(1, 5)));
        }
        "axolotl" => c.insert("Variant", Tag::Int(AXOLOTLS[variant.clamp(0, 4) as usize])),
        "parrot" => c.insert("Variant", Tag::Int(variant)),
        "rabbit" => c.insert("RabbitType", Tag::Int(variant)),
        "tropical_fish" => c.insert("Variant", Tag::Int(variant & 1 | (number("MarkVariant") & 7) << 8 | (number("Color") & 15) << 16 | (number("Color2") & 15) << 24)),
        "fox" => c.insert("Type", Tag::String(if variant == 1 { "snow" } else { "red" }.into())),
        "mooshroom" => c.insert("Type", Tag::String(if variant == 1 { "brown" } else { "red" }.into())),
        "panda" => {
            let genes = ["normal", "lazy", "worried", "playful", "brown", "weak", "aggressive"];
            let is = genes.get(variant as usize).unwrap_or(&"normal");
            for gene in ["MainGene", "HiddenGene"] {
                c.insert(gene, Tag::String((*is).into()));
            }
        }
        "goat" => {
            let horns = e.int("GoatHornCount").unwrap_or(2);
            c.insert("HasLeftHorn", byte(horns > 0));
            c.insert("HasRightHorn", byte(horns > 1));
            c.insert("IsScreamingGoat", byte(variant == 1));
        }
        "bee" => {
            c.insert("HasNectar", byte(property("minecraft:has_nectar").and_then(Tag::as_i64).is_some_and(|n| n != 0)));
            c.insert("HasStung", byte(number("MarkVariant") == 1));
        }
        "turtle" => {
            c.insert("has_egg", byte(e.flag("IsPregnant")));
            if let Some(home) = super::whole(e.get("HomePos")) {
                c.insert("home_pos", Tag::IntArray(home.to_vec()));
            }
        }
        // (0 to 15 the other way round, 16 for one without a dye.)
        "shulker" => c.insert("Color", Tag::Byte(if (0..16).contains(&variant) { 15 - variant as i8 } else { 16 })),
        "slime" | "magma_cube" | "sulfur_cube" => c.insert("Size", Tag::Int(e.int("Variant").or_else(|| e.int("Size")).unwrap_or(1).clamp(1, 127) as i32 - 1)),
        "creeper" => c.insert("powered", byte(made_of("minecraft:charged_creeper"))),
        "iron_golem" => c.insert("PlayerCreated", byte(made_of("minecraft:player_created"))),
        "ocelot" => c.insert("Trusting", byte(e.flag("IsTrusting") || made_of("minecraft:ocelot_trusting"))),
        "copper_golem" => {
            let is = property("minecraft:oxidation_level").and_then(Tag::as_str).and_then(|v| WEATHERED.iter().position(|w| *w == v)).unwrap_or(0);
            c.insert("weather_state", Tag::String(["unaffected", "exposed", "weathered", "oxidized"][is].into()));
        }
        "villager" | "zombie_villager" => villager(e, c),
        "wandering_trader" => {
            if let Some(o) = offers(e, 9) {
                c.insert("Offers", Tag::Compound(o));
            }
        }
        // What flies about, burns or falls for a moment and is gone. (Nor are there people among these.)
        "player" | "fishing_bobber" | "area_effect_cloud" | "lightning_bolt" | "evoker_fangs" | "leash_knot" | "eye_of_ender" => return false,
        _ if ty.is_a(base::PROJECTILE) => return false,
        _ => {}
    }
    super::bedrock::treasure(e, c);
    debug_assert_eq!(DYES.len(), 16);
    true
}
