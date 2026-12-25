//! Dispensers, droppers and crafters firing, ported from vanilla 26.4.1
//! (`DispenserBlock.dispenseFrom`, `DispenserBlockEntity`, `DispenseBehavior` with the
//! data-driven behaviour lists in data/minecraft/dispense_behavior, `DropperBlock`,
//! `CrafterBlock.dispenseFrom` and `CrafterBlockEntity.serverTick`).
//!
//! A dispenser fires a random filled slot: the item's `dispense_behavior` component names a
//! list of behaviours, tried in order until one succeeds or stops. A dropper always uses
//! the `dropper` list (into the container in front, else drop the item). A crafter crafts
//! its grid and puts the result into the container in front, or drops it.
//!
//! Behaviours that make or touch entities (projectiles, primed TNT, boats, minecarts,
//! armor stands, spawn eggs, golems, the wither, and equipping, shearing or brushing mobs)
//! go through `dispense_entity`, which fails until the simulation has those entities.
//! Buckets, flint and steel and bone meal come with flowing fluids, fire and crops.

use super::hopper::{Face, Inv};
use super::update::*;
use super::*;
use crate::game::fluid;
use crate::game::mob::own;
use crate::game::kind::{self, Kind};
use crate::game::machine::Machine;
use crate::nbt::{Compound, Tag};
use crate::plugin::Say;
use serde_json::Value;
use std::borrow::Cow;
use std::sync::OnceLock;

/// One entry of a behaviour list (vanilla `DispenseBehaviorTypes`).
#[derive(Clone, Debug)]
pub(super) enum Behavior {
    DropItem,
    InsertIntoContainer,
    Equip,
    EquipSulfurCube,
    EquipChest,
    PlaceBlock,
    FillBucket,
    EmptyBucket,
    FillBottle,
    Ignite,
    TransformBlock(String),
    ChargeRespawnAnchor,
    ConvertToMud,
    Shear,
    GrowPlant,
    BrushArmadillo,
    /// `shoot_projectile`, with its settings as the data gives them.
    ShootProjectile(Value),
    SpawnTnt,
    SpawnMob,
    PlaceBoat,
    PlaceMinecart,
    PlaceArmorStand,
    SpawnGolemFromCarvedPumpkin,
    SpawnWitherFromWitherSkeletonSkull,
    Unknown,
}

fn parse(v: &Value) -> Behavior {
    let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
    match ty.strip_prefix("minecraft:").unwrap_or(ty) {
        "drop_item" => Behavior::DropItem,
        "insert_into_container" => Behavior::InsertIntoContainer,
        "equip" => Behavior::Equip,
        "equip_sulfur_cube" => Behavior::EquipSulfurCube,
        "equip_chest" => Behavior::EquipChest,
        "place_block" => Behavior::PlaceBlock,
        "fill_bucket" => Behavior::FillBucket,
        "empty_bucket" => Behavior::EmptyBucket,
        "fill_bottle" => Behavior::FillBottle,
        "ignite" => Behavior::Ignite,
        "transform_block" => Behavior::TransformBlock(v.get("transformer").and_then(|t| t.as_str()).unwrap_or("").to_string()),
        "charge_respawn_anchor" => Behavior::ChargeRespawnAnchor,
        "convert_to_mud" => Behavior::ConvertToMud,
        "shear" => Behavior::Shear,
        "grow_plant" => Behavior::GrowPlant,
        "brush_armadillo" => Behavior::BrushArmadillo,
        "shoot_projectile" => Behavior::ShootProjectile(v.clone()),
        "spawn_tnt" => Behavior::SpawnTnt,
        "spawn_mob" => Behavior::SpawnMob,
        "place_boat" => Behavior::PlaceBoat,
        "place_minecart" => Behavior::PlaceMinecart,
        "place_armor_stand" => Behavior::PlaceArmorStand,
        "spawn_golem_from_carved_pumpkin" => Behavior::SpawnGolemFromCarvedPumpkin,
        "spawn_wither_from_wither_skeleton_skull" => Behavior::SpawnWitherFromWitherSkeletonSkull,
        _ => Behavior::Unknown,
    }
}

/// A behaviour list by id ("default", "dropper"...), parsed once; empty if unknown.
pub(super) fn behaviors(id: &str) -> &'static [Behavior] {
    static ALL: OnceLock<HashMap<String, Vec<Behavior>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let mut m = HashMap::new();
        for path in items::datapack_list("dispense_behavior/") {
            let Some(Value::Array(list)) = items::datapack_json(path) else { continue };
            m.insert(path.trim_start_matches("dispense_behavior/").to_string(), list.iter().map(parse).collect());
        }
        m
    });
    all.get(id.strip_prefix("minecraft:").unwrap_or(id)).map_or(&[], |v| v.as_slice())
}

/// The list an item uses: its `dispense_behavior` component (a name, or the list itself), else
/// its item's default.
fn item_behaviors(s: &ItemStack) -> Cow<'static, [Behavior]> {
    match s.component("dispense_behavior") {
        Some(Tag::String(id)) => Cow::Borrowed(behaviors(id)),
        Some(Tag::List(_, own)) => own.iter().map(|b| parse(&crate::game::predicate::tag_json(b))).collect(),
        _ => Cow::Borrowed(usual_behaviors(s)),
    }
}

/// The list of an item that says nothing about it.
fn usual_behaviors(s: &ItemStack) -> &'static [Behavior] {
    // (The egg of a plugin's own mob does as the game's eggs do.)
    if let Some((_, Some(_))) = own::hatched_by(s) {
        return behaviors("spawn_egg");
    }
    static BY_ITEM: OnceLock<HashMap<u16, &'static str>> = OnceLock::new();
    let by_item = BY_ITEM.get_or_init(|| crate::data::dispense_gen::DISPENSE.iter().filter_map(|&(item, b)| Some((items::item_id(item)?, b))).collect());
    // (Nor does it matter whose liquid is in a bucket.)
    let id = if super::buckets::content_of(s).is_some_and(|c| c != 0) { items::item_id("water_bucket").unwrap_or(s.id) } else { s.id };
    behaviors(by_item.get(&id).copied().unwrap_or("default"))
}

/// The settings of an item's `shoot_projectile` behaviour, if it has one (an ominous item
/// spawner shoots with them too).
pub(super) fn shoot_config(s: &ItemStack) -> Option<Cow<'static, Value>> {
    let cfg = |b: Behavior| if let Behavior::ShootProjectile(cfg) = b { Some(cfg) } else { None };
    match item_behaviors(s) {
        Cow::Borrowed(l) => l.iter().find_map(|b| if let Behavior::ShootProjectile(cfg) = b { Some(Cow::Borrowed(cfg)) } else { None }),
        Cow::Owned(l) => l.into_iter().find_map(cfg).map(Cow::Owned),
    }
}

/// What a behaviour did (vanilla `DispenseResult`).
enum Res {
    /// Done: the slot now holds this.
    Success(ItemStack),
    /// Not done: try the next behaviour.
    Failure,
    /// Not done, and no other behaviour may try (`stoppingFailure`).
    Stop,
}

/// The firing block (vanilla `BlockSource`) and the slot it fires from.
#[derive(Clone, Copy)]
struct Src {
    p: P,
    facing: u8,
    inv: Inv,
    slot: usize,
}

impl Src {
    fn front(&self) -> P {
        rel(self.p, self.facing)
    }
}

fn center(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

/// The face of the block in front that items go in through.
fn entry_face(facing: u8) -> Face {
    match opposite(facing) {
        UP => Face::Up,
        DOWN => Face::Down,
        _ => Face::Side,
    }
}

fn in_tag(tag: &str, state: u16) -> bool {
    tags().block(tag).is_some_and(|t| t.contains(registry().block_index(state)))
}

/// The potion of a potion item (`potion_contents`, either the bare id or `{potion: id}`).
pub(super) fn potion_of(s: &ItemStack) -> Option<&str> {
    match s.component("potion_contents")? {
        Tag::String(p) => Some(p),
        Tag::Compound(c) => c.str("potion"),
        _ => None,
    }
}

pub(super) fn water_bottle() -> ItemStack {
    let mut s = ItemStack::new(items::item_id("potion").unwrap_or(0), 1);
    let mut c = Compound::new();
    c.insert("potion", Tag::String("minecraft:water".into()));
    s.set_component("potion_contents", Tag::Compound(c));
    s
}

fn item(name: &str) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap_or(0), 1)
}

/// Wear an item down with nobody holding it (`hurtAndBreak` with no player): Unbreaking
/// may skip each point, and a worn-out item is used up.
fn wear(stack: &mut ItemStack, amount: i32) {
    let n = super::enchant_fx::wear(stack, amount, &mut fastrand::f32);
    if n == 0 {
        return;
    }
    let d = (stack.damage() as i32 + n).max(0) as u16;
    stack.set_damage(d);
    if d >= stack.max_damage() {
        stack.shrink(1);
    }
}

/// What Mojang's Bedrock server says along with a dispenser's click.
enum Click {
    Data(i32),
    Block(u16),
}

/// Which way that smoke goes, as Bedrock counts it.
fn smoke_data(dir: u8) -> i32 {
    match dir {
        DOWN | UP => 4,
        NORTH => 1,
        SOUTH => 7,
        WEST => 3,
        _ => 5,
    }
}

/// Where a dispenser at `p` smokes and clicks for Bedrock players: just out of its mouth.
pub(super) fn smoke_from(p: P, dir: u8) -> [f64; 3] {
    let c = center(p);
    let off = match dir {
        DOWN => [0.0, -0.9, 0.0],
        UP => [0.0, 0.5, 0.0],
        NORTH => [0.0, -0.2, -0.7],
        SOUTH => [0.0, -0.2, 0.7],
        WEST => [-0.7, -0.2, 0.0],
        _ => [0.7, -0.2, 0.0],
    };
    [c[0] + off[0], c[1] + off[1], c[2] + off[2]]
}

impl Sim {
    /// A dispenser, dropper or crafter fires (vanilla `dispenseFrom`, from its scheduled
    /// tick).
    pub(super) fn dispense_from(&mut self, k: Kind, state: u16, p: P) {
        if k == Kind::Crafter {
            return self.crafter_fire(state, p);
        }
        let Some(inv) = self.hopper_inv(p) else { return };
        if !matches!(inv.ty, "dispenser" | "dropper") {
            return;
        }
        // `getRandomSlot`: each filled slot replaces the pick with odds 1/n.
        let mut slot = None;
        let mut odds = 1u32;
        for i in 0..9 {
            if !self.inv_get(&inv, i).is_empty() {
                if fastrand::u32(..odds) == 0 {
                    slot = Some(i);
                }
                odds += 1;
            }
        }
        let Some(slot) = slot else {
            self.dispense_sound(p, false);
            self.bedrock_click(p.map(f64::from), false, Click::Block(state));
            self.game_event_at(GameEvent::BlockActivate, p, GameCtx::block(state));
            return;
        };
        let src = Src { p, facing: kind::get_dir(state, "facing").unwrap_or(NORTH), inv, slot };
        let stack = self.inv_get(&inv, slot);
        // A plugin may keep it in (`on-dispense`).
        if !self.plugin_dispense(p, &stack) {
            return;
        }
        let list = if k == Kind::Dropper { Cow::Borrowed(behaviors("dropper")) } else { item_behaviors(&stack) };
        let mut out = self.dispense(&list, &src, stack);
        if k == Kind::Dropper && self.container_at(src.front()).is_none() {
            // (Mojang's dropper clicks once more by itself.)
            self.bedrock_click(p.map(f64::from), true, Click::Block(state));
        }
        // `setItem` cuts a stack that a command made too big (`limitSize`).
        out.count = out.count.min(out.max_stack());
        self.inv_put(&inv, slot, out);
    }

    /// Vanilla `DispenseBehavior.dispense`: the first behaviour that does something wins.
    fn dispense(&mut self, list: &[Behavior], src: &Src, mut stack: ItemStack) -> ItemStack {
        let fired = stack.info().name;
        for b in list {
            match self.run_behavior(b, src, &mut stack) {
                Res::Failure => continue,
                Res::Stop => {
                    if !matches!(b, Behavior::InsertIntoContainer) {
                        self.dispense_smoke(src.p, src.facing);
                        self.dispense_sound(src.p, false);
                        self.bedrock_click(smoke_from(src.p, src.facing), false, Click::Data(1000));
                    }
                    return stack;
                }
                Res::Success(rest) => {
                    self.bedrock_success(b, src, fired);
                    match b {
                        Behavior::InsertIntoContainer => {}
                        Behavior::Ignite => {
                            self.dispense_smoke(src.p, src.facing);
                            self.flint_and_steel_sound(src.front(), false);
                        }
                        // The projectile's own sound played as it left.
                        Behavior::ShootProjectile(_) => self.dispense_smoke(src.p, src.facing),
                        Behavior::FillBottle => {
                            self.dispense_smoke(src.p, src.facing);
                            let (dx, dy, dz) = place::DIRS[src.facing as usize];
                            let c = center(src.p);
                            self.sound_at([c[0] + 0.5 * dx as f64, c[1] + 0.5 * dy as f64, c[2] + 0.5 * dz as f64], "item.bottle.fill", "", 1.0, 1.0);
                        }
                        _ => {
                            self.dispense_smoke(src.p, src.facing);
                            self.dispense_sound(src.p, true);
                        }
                    }
                    return rest;
                }
            }
        }
        self.dispense_sound(src.p, false);
        self.dispense_smoke(src.p, src.facing);
        // (Shears that find nothing to cut are silent there.)
        match list {
            [Behavior::Shear] => {}
            [Behavior::Ignite] => self.bedrock_click(smoke_from(src.p, src.facing), false, Click::Data(-1)),
            _ => self.bedrock_click(smoke_from(src.p, src.facing), false, Click::Data(1000)),
        }
        stack
    }

    /// What Bedrock players hear of an item that went well: Mojang's server clicks for most of
    /// them, and has no sound for what a bucket, a bottle or an igniter does there.
    fn bedrock_success(&self, b: &Behavior, src: &Src, fired: &str) {
        let extra = match b {
            // They only have a launch (`shoot_sound`), or are put down without a sound.
            Behavior::ShootProjectile(_) if !matches!(fired, "arrow" | "spectral_arrow" | "tipped_arrow" | "firework_rocket" | "wind_charge") => return,
            Behavior::InsertIntoContainer | Behavior::PlaceBlock => return,
            // The block it falls out at.
            Behavior::DropItem => Click::Block(self.bs(src.front())),
            Behavior::EmptyBucket => Click::Data(1000),
            _ => Click::Data(-1),
        };
        self.bedrock_click(smoke_from(src.p, src.facing), true, extra);
    }

    /// The click of a dispenser as Mojang's Bedrock server sends it.
    fn bedrock_click(&self, at: [f64; 3], ok: bool, of: Click) {
        let extra = match of {
            Click::Data(n) => n,
            Click::Block(state) => crate::data::java_to_bedrock()[state as usize] as i32,
        };
        self.broadcast_near(at, 64.0, Event::LevelSound { pos: at, name: if ok { "block.click" } else { "block.click.fail" }, extra, state: 0, entity: "" });
    }

    fn run_behavior(&mut self, b: &Behavior, src: &Src, stack: &mut ItemStack) -> Res {
        match b {
            Behavior::DropItem => {
                let one = stack.split(1);
                self.spawn_item_from(src.p, src.facing, one);
                Res::Success(stack.clone())
            }
            Behavior::InsertIntoContainer => {
                let Some(into) = self.container_at(src.front()) else { return Res::Failure };
                if !self.dropper_may(&src.inv, &into, stack, entry_face(src.facing)) {
                    return Res::Stop;
                }
                let rest = self.inv_add(Some(&src.inv), &into, stack.with_count(1), Some(entry_face(src.facing)));
                if rest.is_empty() {
                    let mut left = stack.clone();
                    left.shrink(1);
                    Res::Success(left)
                } else {
                    Res::Stop
                }
            }
            // (`canEquipWithDispenser`)
            Behavior::Equip if stack.own_equippable().is_ok_and(|c| c.bool("dispensable") == Some(false)) => Res::Failure,
            Behavior::Equip => match self.equip_player(src, stack) {
                Res::Failure if self.dispense_onto_mob(src.front(), stack) => Res::Success(stack.clone()),
                Res::Failure if self.dispense_onto_stand(src.front(), stack) => Res::Success(stack.clone()),
                Res::Failure => self.dispense_entity(b, src, stack),
                r => r,
            },
            Behavior::EquipSulfurCube if self.dispense_into_cube(src.front(), stack) => Res::Success(stack.clone()),
            Behavior::EquipSulfurCube => Res::Failure,
            Behavior::EquipChest => self.dispense_chest_onto_mount(src.front(), stack),
            Behavior::PlaceBlock => self.dispense_place_block(src, stack),
            Behavior::SpawnGolemFromCarvedPumpkin => {
                // `SpawnGolemFromCarvedPumpkinDispenseBehavior`: only into air, and only to
                // finish a golem (sim/golems.rs builds it from there).
                let f = src.front();
                if !registry().info(self.bs(f)).has(flag::AIR) || !self.can_spawn_golem(f) {
                    return Res::Failure;
                }
                let Some(pumpkin) = registry().block("carved_pumpkin").map(|b| b.default) else { return Res::Failure };
                self.set_block_flags(f, pumpkin, fl::ALL);
                self.game_event_at(crate::game::gameevent::GameEvent::BlockPlace, f, super::gameevent::GameCtx { source: None, state: None });
                stack.shrink(1);
                Res::Success(stack.clone())
            }
            Behavior::SpawnWitherFromWitherSkeletonSkull => {
                // `SpawnWitherFromWitherSkeletonSkullDispenseBehavior`: only to finish a wither.
                let f = src.front();
                if !registry().info(self.bs(f)).has(flag::AIR) || !self.can_spawn_wither(f) {
                    return Res::Failure;
                }
                let Some(skull) = registry().block("wither_skeleton_skull").map(|b| b.default) else { return Res::Failure };
                // `RotationSegment.convertToSegment(facing)`: sixteenths, south 0, west 4.
                let turn = match src.facing {
                    WEST => "4",
                    NORTH => "8",
                    EAST => "12",
                    _ => "0",
                };
                self.set_block_flags(f, registry().with_prop(skull, "rotation", turn), fl::ALL);
                self.game_event_at(crate::game::gameevent::GameEvent::BlockPlace, f, super::gameevent::GameCtx { source: None, state: None });
                self.wither_skull_placed(f);
                stack.shrink(1);
                Res::Success(stack.clone())
            }
            Behavior::FillBottle => {
                let f = src.front();
                let st = self.bs(f);
                if in_tag("beehives", st) && kind::get_int(st, "honey_level") >= 5 {
                    self.dispenser_robs_hive(f, st);
                    self.game_event_at(GameEvent::FluidPickup, src.p, GameCtx::NONE);
                    return self.consume_with_remainder(src, stack, item("honey_bottle"));
                }
                if fluid::of(st).kind == crate::data::behavior::WATER {
                    self.game_event_at(GameEvent::FluidPickup, src.p, GameCtx::NONE);
                    return self.consume_with_remainder(src, stack, water_bottle());
                }
                Res::Failure
            }
            Behavior::ChargeRespawnAnchor => {
                let f = src.front();
                let st = self.bs(f);
                if registry().block_of(st).name != "respawn_anchor" {
                    return Res::Failure;
                }
                let charges = kind::get_int(st, "charges");
                if charges == 4 {
                    return Res::Stop;
                }
                self.anchor_charge(f, st, None);
                stack.shrink(1);
                Res::Success(stack.clone())
            }
            Behavior::ConvertToMud => {
                if !matches!(potion_of(stack), Some("minecraft:water" | "water")) {
                    return Res::Failure;
                }
                let f = src.front();
                if !in_tag("convertible_to_mud", self.bs(f)) {
                    return Res::Failure;
                }
                self.water_splashes(src.p);
                self.sound_at(center(src.p), "item.bottle.empty", "", 1.0, 1.0);
                let at = smoke_from(src.p, src.facing);
                self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "splash", extra: 8_388_607, state: 0, entity: "" });
                self.game_event_at(GameEvent::FluidPlace, src.p, GameCtx::NONE);
                if let Some(mud) = registry().block("mud") {
                    self.set_block_flags(f, mud.default, fl::ALL);
                }
                self.consume_with_remainder(src, stack, item("glass_bottle"))
            }
            Behavior::TransformBlock(id) => {
                if let Some(cost) = self.transform_block(id, src.front(), opposite(src.facing), stack, None, true) {
                    if stack.max_stack() == 1 || stack.damage() > 0 {
                        wear(stack, cost.damage);
                    } else if cost.consume {
                        stack.shrink(1);
                    }
                    Res::Success(stack.clone())
                } else {
                    Res::Failure
                }
            }
            Behavior::Shear => {
                let f = src.front();
                let st = self.bs(f);
                if in_tag("beehives", st) && kind::get_int(st, "honey_level") >= 5 {
                    // `ShearDispenseBehavior.tryShearBeehive`.
                    self.sound_at(center(f), "block.beehive.shear", "block.beehive.shear", 1.0, 1.0);
                    self.drop_honeycomb(f, st, stack, None);
                    self.dispenser_robs_hive(f, st);
                    self.game_event_at(GameEvent::Shear, f, GameCtx::NONE);
                    wear(stack, 1);
                    return Res::Success(stack.clone());
                }
                // `tryShearEntity`: the leads on whatever stands in front are cut first.
                if self.dispenser_cuts_leads(f) {
                    wear(stack, 1);
                    return Res::Success(stack.clone());
                }
                if self.dispenser_shears(f, stack) {
                    self.game_event_at(crate::game::gameevent::GameEvent::Shear, f, super::gameevent::GameCtx::NONE);
                    wear(stack, 1);
                    return Res::Success(stack.clone());
                }
                Res::Failure
            }
            Behavior::BrushArmadillo => {
                if !self.dispenser_brushes(src.front(), stack) {
                    return Res::Failure;
                }
                wear(stack, mob::kinds::armadillo::BRUSH_WEAR as i32);
                Res::Success(stack.clone())
            }
            // With flowing fluids, fire and crops.
            Behavior::FillBucket => {
                // `FillBucketDispenseBehavior`.
                let f = src.front();
                let st = self.bs(f);
                if !crate::data::behavior::bucket_pickup(kind::block(st)) {
                    return Res::Failure;
                }
                let Some((filled, java, _)) = self.pickup_block(f, st, false) else { return Res::Failure };
                self.sound_at(center(f), java, "", 1.0, 1.0);
                self.game_event_at(GameEvent::FluidPickup, f, GameCtx::NONE);
                self.consume_with_remainder(src, stack, super::buckets::bucket_named(filled))
            }
            Behavior::EmptyBucket => {
                // `EmptyBucketDispenseBehavior`.
                if stack.info().name == "powder_snow_bucket" {
                    return match self.empty_powder_snow(src.front()) {
                        true => self.consume_with_remainder(src, stack, item("bucket")),
                        false => Res::Failure,
                    };
                }
                let mob = super::buckets::mob_bucket(stack.info().name);
                let Some(content) = mob.map(|m| m.fluid).or_else(|| super::buckets::content_of(stack).filter(|&c| c != 0)) else { return Res::Failure };
                if !self.empty_contents(None, content, mob, src.front(), None) {
                    return Res::Failure;
                }
                if let Some(m) = mob {
                    self.pour_out_mob(m.mob, stack, src.front(), None);
                }
                self.consume_with_remainder(src, stack, item("bucket"))
            }
            Behavior::GrowPlant => {
                // `GrowPlantDispenseBehavior`: bone meal on the block in front.
                let f = src.front();
                if !self.grow_crop(f) && !self.grow_water_plant(f, None) {
                    return Res::Failure;
                }
                self.bonemeal_particles(f);
                stack.shrink(1);
                Res::Success(stack.clone())
            }
            Behavior::Ignite => {
                // `IgniteDispenseBehavior`: a cube that swallowed TNT comes first.
                let f = src.front();
                let target = self.bs(f);
                if self.dispense_ignites_cube(f) {
                } else if self.fire_can_be_placed_at(f, src.facing) {
                    let s = self.fire_state_at(f);
                    self.set_and_update(f, s);
                    self.game_event_at(GameEvent::BlockPlace, f, GameCtx::NONE);
                } else if super::campfire::can_light(target) {
                    self.set_and_update(f, kind::set_bool(target, "lit", true));
                    self.broadcast_near(center(f), 16.0, Event::LevelSound { pos: f.map(f64::from), name: "ignite", extra: -1, state: 0, entity: "" });
                    self.game_event_at(GameEvent::BlockChange, f, GameCtx::NONE);
                } else if !(kind::of(target) == Kind::Tnt && self.prime_tnt(f, None)) {
                    return Res::Failure;
                } else {
                    self.remove_block(f, false);
                }
                wear(stack, 1);
                Res::Success(stack.clone())
            }
            Behavior::Unknown => Res::Failure,
            _ => self.dispense_entity(b, src, stack),
        }
    }

    /// Behaviours that make or touch entities: spawn eggs hatch their mob, projectiles fly,
    /// TNT is primed. Ones whose entities don't exist yet fail and the next behaviour runs.
    fn dispense_entity(&mut self, b: &Behavior, src: &Src, stack: &mut ItemStack) -> Res {
        match b {
            Behavior::SpawnMob => self.dispense_spawn_egg(src, stack),
            Behavior::ShootProjectile(cfg) => {
                if !self.dispense_projectile(src.p, src.facing, stack, cfg) {
                    return Res::Failure;
                }
                stack.shrink(1);
                Res::Success(stack.clone())
            }
            Behavior::PlaceBoat => {
                if !self.dispense_boat(src.p, src.facing, stack) {
                    return Res::Failure;
                }
                stack.shrink(1);
                Res::Success(stack.clone())
            }
            Behavior::PlaceMinecart => {
                if !self.dispense_minecart(src.p, src.facing, stack) {
                    return Res::Failure;
                }
                stack.shrink(1);
                Res::Success(stack.clone())
            }
            Behavior::PlaceArmorStand => {
                self.dispense_armor_stand(src.p, src.facing, stack);
                stack.shrink(1);
                Res::Success(stack.clone())
            }
            Behavior::SpawnTnt => {
                // `SpawnTNTDispenseBehavior`.
                if !self.rules.bool("tnt_explodes") {
                    return Res::Failure;
                }
                let t = rel(src.p, src.facing);
                let pos = [t[0] as f64 + 0.5, t[1] as f64, t[2] as f64 + 0.5];
                self.spawn_primed_tnt(pos, None, None);
                self.tnt_hiss(pos, smoke_from(src.p, src.facing));
                self.game_event_at(GameEvent::EntityPlace, t, GameCtx::NONE);
                stack.shrink(1);
                Res::Success(stack.clone())
            }
            _ => Res::Failure,
        }
    }

    /// `SpawnMobDispenseBehavior`: the egg's mob appears in front of the dispenser
    /// (`EntityType.spawn` with the Y offset unless facing up).
    fn dispense_spawn_egg(&mut self, src: &Src, stack: &mut ItemStack) -> Res {
        if self.spawn_from_egg(stack, rel(src.p, src.facing), crate::game::mob::SpawnReason::Dispenser, src.facing != UP, false, None).is_none() {
            return Res::Failure;
        }
        stack.shrink(1);
        self.game_event_at(GameEvent::EntityPlace, src.p, GameCtx::maybe(None));
        Res::Success(stack.clone())
    }

    /// `DispenseBehavior.consumeWithRemainder`: use one item; the remainder takes its place
    /// when it was the last one, else goes into the dispenser or out of it.
    fn consume_with_remainder(&mut self, src: &Src, stack: &mut ItemStack, remainder: ItemStack) -> Res {
        stack.shrink(1);
        if stack.is_empty() {
            return Res::Success(remainder);
        }
        // The smaller stack is already in its slot (vanilla shrinks it in place).
        self.set_item_quiet(src.p, src.slot, stack.clone());
        let rest = self.dispenser_insert(src, remainder);
        if !rest.is_empty() {
            self.spawn_item_from(src.p, src.facing, rest);
            self.dispense_sound(src.p, true);
            self.dispense_smoke(src.p, src.facing);
            self.bedrock_click(smoke_from(src.p, src.facing), true, Click::Block(self.bs(src.front())));
        }
        Res::Success(stack.clone())
    }

    /// `DispenserBlockEntity.insertItem`: fill matching stacks and empty slots in order.
    fn dispenser_insert(&mut self, src: &Src, mut stack: ItemStack) -> ItemStack {
        for i in 0..9 {
            let target = self.inv_get(&src.inv, i);
            if target.is_empty() || target.stacks_with(&stack) {
                let max = stack.max_stack().min(99);
                let n = stack.count.min(max.saturating_sub(target.count));
                if n > 0 {
                    if target.is_empty() {
                        let part = stack.split(n);
                        self.inv_put(&src.inv, i, part);
                    } else {
                        stack.shrink(n);
                        self.set_item_quiet(src.p, i, target.with_count(target.count + n));
                    }
                }
                if stack.is_empty() {
                    break;
                }
            }
        }
        stack
    }

    /// Change a slot of a live container without telling comparators (vanilla changes the
    /// stack in place).
    fn set_item_quiet(&mut self, p: P, slot: usize, s: ItemStack) {
        if let Some(c) = self.containers.get_mut(&p) {
            if let Some(x) = c.items.get_mut(slot) {
                *x = s;
                c.version = c.version.wrapping_add(1);
            }
        }
    }

    /// `DropItemDispenseBehavior.spawnItem` with accuracy 6: an item flying out of the face.
    fn spawn_item_from(&mut self, p: P, dir: u8, stack: ItemStack) {
        let (dx, dy, dz) = place::DIRS[dir as usize];
        let c = center(p);
        let mut pos = [c[0] + 0.7 * dx as f64, c[1] + 0.7 * dy as f64, c[2] + 0.7 * dz as f64];
        pos[1] -= if dy != 0 { 0.125 } else { 0.15625 };
        let pow = fastrand::f64() * 0.1 + 0.2;
        let dev = 0.0172275 * 6.0;
        let tri = |mode: f64| mode + dev * (fastrand::f64() - fastrand::f64());
        let vel = [tri(dx as f64 * pow), tri(0.2), tri(dz as f64 * pow)];
        self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 0 });
    }

    /// Level events 1000 (click) and 1001 (failed click), for Java players (`bedrock_click`).
    fn dispense_sound(&self, p: P, ok: bool) {
        let [x, y, z] = p;
        self.broadcast_near(center(p), 64.0, Event::LevelEvent { x, y, z, java: if ok { 1000 } else { 1001 }, bedrock: 0, data: 0 });
    }

    /// Level event 2000: smoke out of the face. Bedrock places it itself (as Geyser does).
    fn dispense_smoke(&self, p: P, dir: u8) {
        let c = center(p);
        self.broadcast_near(c, 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 2000, bedrock: 0, data: dir as i32 });
        self.broadcast_near(c, 64.0, Event::BedrockLevelEvent { pos: smoke_from(p, dir).map(|v| v as f32), id: 2000, data: smoke_data(dir) });
    }

    /// A sound at a point for both editions (Bedrock: a LevelSoundEvent name).
    pub(super) fn sound_at(&self, at: [f64; 3], java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
        let range = 16.0 * volume.max(1.0) as f64;
        if !java.is_empty() {
            self.broadcast_near(at, range, Event::Sound { java, bedrock: "", pos: at, volume, pitch });
        }
        if !bedrock.is_empty() {
            self.broadcast_near(at, range, Event::LevelSound { pos: at, name: bedrock, extra: -1, state: 0, entity: "" });
        }
    }

    /// `EquipDispenseBehavior` for players: armor, heads, carved pumpkins, elytra and
    /// shields go onto the first player in the block in front with that slot free.
    fn equip_player(&mut self, src: &Src, stack: &mut ItemStack) -> Res {
        use crate::game::mob::{decor::stand, pickup};
        let Some(made) = stand::made_for(stack).filter(|&s| pickup::fits_player(stack, s as u8 + 1)) else { return Res::Failure };
        let slot = super::equip::inventory_slot(made);
        let f = src.front();
        let bb = Aabb { min: [f[0] as f64, f[1] as f64, f[2] as f64], max: [f[0] as f64 + 1.0, f[1] as f64 + 1.0, f[2] as f64 + 1.0] };
        let target = self
            .players
            .values()
            .filter(|p| p.alive() && p.gamemode != 3 && p.inv.at(slot.unwrap_or(p.inv.selected)).is_empty())
            .filter(|p| p.bb().intersects(&bb))
            .map(|p| p.snap.id)
            .min();
        let Some(id) = target else { return Res::Failure };
        let one = stack.split(1);
        if let Some(p) = self.players.get_mut(&id) {
            p.inv.set(slot.unwrap_or(p.inv.selected), one);
        }
        Res::Success(stack.clone())
    }

    /// The living mobs with their box in block `f`, in the order vanilla finds them.
    fn mobs_in_block(&self, f: [i32; 3]) -> Vec<i32> {
        let bb = Aabb { min: f.map(|v| v as f64), max: f.map(|v| v as f64 + 1.0) };
        self.mobs.list.near(&bb).into_iter().filter(|m| m.alive()).map(|m| m.id).collect()
    }

    /// `EquipDispenseBehavior` for mobs: saddles, armour, harnesses and carpets on mounts,
    /// and gear on mobs that pick things up.
    fn dispense_onto_mob(&mut self, f: [i32; 3], stack: &mut ItemStack) -> bool {
        use crate::game::mob::gear;
        let found = self.mobs_in_block(f).into_iter().find_map(|id| Some((id, gear::dispenser_slot(&self.mobs.list[&id], stack)?)));
        let Some((id, slot)) = found else { return false };
        let one = stack.split(1);
        self.with_mob(id, |m, cx| {
            gear::set(m, cx, slot, one);
            m.drop_chances[slot] = 2.0;
            m.persistent = true;
        });
        true
    }

    /// `EquipChestBehavior`: a chest goes onto a tame donkey, mule or llama without one.
    fn dispense_chest_onto_mount(&mut self, f: [i32; 3], stack: &mut ItemStack) -> Res {
        use crate::game::mob::kinds::horse;
        let found = self.mobs_in_block(f).into_iter().find(|id| {
            let m = &self.mobs.list[id];
            m.t.is_a(crate::game::mob::types_gen::base::ABSTRACTCHESTEDHORSE) && horse::is_tamed(m) && horse::chest(m).is_none()
        });
        let Some(id) = found else { return Res::Failure };
        if let Some(m) = self.mobs.list.get_mut(&id) {
            horse::add_chest(m);
            let java = horse::chest_sound(m.ty);
            let pitch = (fastrand::f32() - fastrand::f32()) * 0.2 + 1.0;
            self.sound_at(center(f), java, "armor.equip_generic", 1.0, pitch);
        }
        stack.shrink(1);
        Res::Success(stack.clone())
    }

    /// `PlaceBlockDispenseBehavior` (shulker boxes): placed in front, facing away from the
    /// dispenser, or up when there is a block below.
    fn dispense_place_block(&mut self, src: &Src, stack: &mut ItemStack) -> Res {
        let info = stack.info();
        if info.block == items::NONE {
            return Res::Failure;
        }
        let f = src.front();
        if !self.in_height(f[1]) {
            return Res::Failure;
        }
        let r = registry();
        let face = if r.info(self.bs(rel(f, DOWN))).has(flag::AIR) { src.facing } else { UP };
        if !place::can_be_replaced(self.bs(f), info.block) {
            return Res::Failure;
        }
        let mut s = info.block;
        if r.block_of(s).props.iter().any(|p| p.name == "facing") {
            s = r.with_prop(s, "facing", place::DIR_NAMES[face as usize]);
        }
        if self.obstructed(f, s) {
            return Res::Failure;
        }
        self.set_block_flags(f, s, fl::ALL_IMMEDIATE);
        self.apply_item_to_block(f[0], f[1], f[2], stack);
        stack.shrink(1);
        Res::Success(stack.clone())
    }

    // ---------- crafter ----------

    /// `CrafterBlock.dispenseFrom`: craft the grid, put the result (and what the recipe
    /// leaves behind) in front, and use up one of each ingredient.
    fn crafter_fire(&mut self, state: u16, p: P) {
        let Some(inv) = self.hopper_inv(p) else { return };
        if inv.ty != "crafter" {
            return;
        }
        let grid: Vec<ItemStack> = (0..9).map(|i| self.inv_get(&inv, i)).collect();
        let Some((ri, result)) = recipe::recipes().craft(&grid, 3) else {
            return self.crafter_fails(p);
        };
        let rests = recipe::recipes().remaining(ri, &grid);
        let used: Vec<ItemStack> = grid.iter().filter(|s| !s.is_empty()).map(|s| s.with_count(1)).collect();
        let mut made: Vec<ItemStack> = std::iter::once(result).chain(rests).filter(|s| !s.is_empty()).collect();
        match self.plugins_make(p, &used, &made) {
            Say::Usual => {}
            Say::Nothing => return self.crafter_fails(p),
            Say::Other(list) => made = list,
        }
        if let Some(c) = self.containers.get_mut(&p) {
            if let Some(Machine::Crafter(m)) = &mut c.machine {
                m.ticks = 6;
                c.machine_dirty = true;
            }
        }
        self.set_block_flags(p, kind::set_bool(state, "crafting", true), fl::CLIENTS);
        let front = crafter_front(state);
        self.plugin_made(p, || (used, made.clone()));
        for item in made {
            if self.crafter_eject(p, front, &inv, item) {
                self.adv_crafter_crafted(p, ri, &grid);
            }
        }
        for i in 0..9 {
            let mut s = self.inv_get(&inv, i);
            if !s.is_empty() {
                s.shrink(1);
                self.set_item_quiet(p, i, s);
            }
        }
        if let Some(c) = self.containers.get_mut(&p) {
            c.version = c.version.wrapping_add(1);
        }
        self.contents_changed(p);
    }

    /// The click of a crafter that makes nothing.
    fn crafter_fails(&mut self, p: P) {
        self.broadcast_near(center(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 1050, bedrock: 0, data: 0 });
        self.broadcast_near(center(p), 16.0, Event::LevelSound { pos: p.map(f64::from), name: "crafter.fail", extra: -1, state: self.bs(p), entity: "" });
    }

    /// `CrafterBlock.dispenseItem`: true when something was thrown out into the world.
    fn crafter_eject(&mut self, p: P, dir: u8, me: &Inv, results: ItemStack) -> bool {
        let mut left = results;
        if let Some(into) = self.container_at(rel(p, dir)) {
            let face = Some(entry_face(dir));
            if into.ty == "crafter" || left.count > left.max_stack().min(99) {
                while !left.is_empty() {
                    if !self.inv_add(Some(me), &into, left.with_count(1), face).is_empty() {
                        break;
                    }
                    left.shrink(1);
                }
            } else {
                while !left.is_empty() {
                    let before = left.count;
                    left = self.inv_add(Some(me), &into, left, face);
                    if left.count == before {
                        break;
                    }
                }
            }
        }
        if !left.is_empty() {
            self.spawn_item_from(p, dir, left);
            self.broadcast_near(center(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 1049, bedrock: 0, data: 0 });
            self.broadcast_near(center(p), 16.0, Event::LevelSound { pos: p.map(f64::from), name: "crafter.craft", extra: -1, state: self.bs(p), entity: "" });
            // (BDS 1.26.71: white smoke.)
            self.broadcast_near(center(p), 64.0, Event::BedrockLevelEvent { pos: smoke_from(p, dir).map(|v| v as f32), id: 3609, data: smoke_data(dir) });
            self.broadcast_near(center(p), 64.0, Event::LevelEvent { x: p[0], y: p[1], z: p[2], java: 2010, bedrock: 0, data: dir as i32 });
            return true;
        }
        false
    }

    /// `CrafterRecipeCraftedTrigger` for the players (not spectators) within 8.5 blocks of
    /// the crafter's centre on each axis, when it threw an item out.
    fn adv_crafter_crafted(&mut self, p: P, recipe: u16, grid: &[ItemStack]) {
        let c = center(p);
        let area = Aabb { min: c.map(|v| v - 8.5), max: c.map(|v| v + 8.5) };
        let mut near: Vec<i32> = self
            .players
            .values()
            .filter(|q| q.gamemode != 3 && q.bb().intersects(&area))
            .map(|q| q.snap.id)
            .collect();
        near.sort_unstable();
        let key = &recipe::recipes().get(recipe).key;
        for id in near {
            self.adv_recipe_crafted(id, crate::game::sim::commands::triggers::kind::CRAFTER_RECIPE_CRAFTED, key, grid);
        }
    }

    /// `CrafterBlockEntity.serverTick`: the crafting look ends after 6 ticks.
    pub(super) fn tick_crafter(&mut self, p: P) {
        let Some(c) = self.containers.get_mut(&p) else { return };
        let Some(Machine::Crafter(m)) = &mut c.machine else { return };
        let left = m.ticks - 1;
        if left < 0 {
            return;
        }
        m.ticks = left;
        c.machine_dirty = true;
        if left == 0 {
            let state = self.bs(p);
            if kind::of(state) == Kind::Crafter {
                self.set_block_flags(p, kind::set_bool(state, "crafting", false), fl::ALL);
            }
        }
    }
}

/// The way a crafter faces (the first half of its `orientation`, e.g. "north_up").
fn crafter_front(state: u16) -> u8 {
    let o = kind::value(state, "orientation").unwrap_or("north_up");
    let front = o.split('_').next().unwrap_or("north");
    place::DIR_NAMES.iter().position(|n| *n == front).unwrap_or(NORTH as usize) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn behaviour_lists_come_from_the_data() {
        assert!(matches!(behaviors("dropper"), [Behavior::InsertIntoContainer, Behavior::DropItem]));
        assert!(matches!(behaviors("default"), [Behavior::EquipSulfurCube, Behavior::DropItem]));
        assert!(matches!(behaviors("honeycomb"), [Behavior::TransformBlock(t), Behavior::DropItem] if t == "minecraft:honeycomb"));
        let st = |n: &str| ItemStack::new(items::item_id(n).unwrap(), 1);
        assert!(matches!(&*item_behaviors(&st("stone")), [Behavior::EquipSulfurCube, Behavior::DropItem]));
        assert!(matches!(&*item_behaviors(&st("diamond_helmet")), [Behavior::Equip, Behavior::DropItem]));
        assert!(matches!(&*item_behaviors(&st("red_shulker_box")), [Behavior::PlaceBlock]));
        assert!(matches!(&*item_behaviors(&st("arrow")), [Behavior::ShootProjectile(_)]));
        assert!(matches!(&*item_behaviors(&st("water_bucket")), [Behavior::EmptyBucket, Behavior::DropItem]));
        // A stack may bring its own.
        let mut own = st("arrow");
        own.set_component("dispense_behavior", crate::command::snbt::parse_str("[{type:equip},{type:'minecraft:drop_item'}]").ok().unwrap());
        assert!(matches!(&*item_behaviors(&own), [Behavior::Equip, Behavior::DropItem]) && shoot_config(&own).is_none());
        own.set_component("dispense_behavior", Tag::List(10, vec![]));
        assert!(item_behaviors(&own).is_empty());
        assert_eq!(crate::data::dispense_gen::DISPENSE.len(), 254);
        assert!(crate::data::dispense_gen::DISPENSE.iter().all(|(i, b)| items::item_id(i).is_some() && !behaviors(b).is_empty()));
    }
}
