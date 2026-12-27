//! Projectiles (vanilla `Projectile`, `AbstractArrow`, `ThrowableItemProjectile` and their
//! subclasses): the state an arrow, trident or thrown item carries, how it is saved, and the
//! aiming maths. Projectiles are entities of the mob framework, so they are saved, tracked,
//! summoned and selected like mobs; the sim flies them and applies their hits
//! (`sim/projectile.rs`), because a hit touches blocks, players and mobs at once.
//!
//! A mob shoots by building one here and pushing `Action::Spawn`, for example a skeleton:
//! `let mut a = projectile::mob_arrow(&shooter, &ammo, power, Some(&bow), cx.difficulty);`
//! then `projectile::shoot(&mut a, d, 1.6, inaccuracy)` and `cx.push(Action::Spawn(Spawned(Box::new(a))))`.

use super::kinds::{Behavior, Kind};
use super::types_gen::{base, id, meta};
use super::angle_of;
use super::{Cx, DEG, Damage, Difficulty, Mob, SpawnReason, cos, sin};
use crate::game::ItemStack;
use crate::game::enchant::JavaRandom;
use crate::game::enchant_fx::What;
use crate::game::sim::enchant_fx::of_item;
use crate::nbt::{Compound, Tag};
use uuid::Uuid;

/// `AbstractArrow` base damage.
pub const ARROW_BASE_DAMAGE: f64 = 2.0;
/// Ticks an arrow shakes after sticking into a block (no pickup meanwhile).
pub const SHAKE_TIME: i32 = 7;

/// Who may pick an arrow up (vanilla `AbstractArrow.Pickup`, saved as its ordinal).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Pickup {
    #[default]
    Disallowed,
    Allowed,
    CreativeOnly,
}

/// The vanilla class family a projectile type flies as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// `AbstractArrow`: arrows, spectral arrows, tridents.
    Arrow,
    /// `ThrowableItemProjectile`: snowballs, eggs, ender pearls, bottles, potions.
    Throwable,
    /// `AbstractHurtingProjectile`: wind charges, fireballs, wither skulls, dragon fireballs.
    Hurting,
    /// `FireworkRocketEntity`.
    Firework,
    /// `FishingHook`: the bobber a fishing rod casts.
    Bobber,
    /// `LlamaSpit`.
    Spit,
    /// `ShulkerBullet`: homes in on its target along the block grid.
    Bullet,
    /// `EyeOfEnder`: not a vanilla projectile (no owner, hits nothing), but it flies here
    /// the same way.
    Eye,
}

/// The class a type flies as, for the types Flint flies.
pub fn class(ty: u16) -> Option<Class> {
    match ty {
        id::ARROW | id::SPECTRAL_ARROW | id::TRIDENT => Some(Class::Arrow),
        id::SNOWBALL | id::EGG | id::ENDER_PEARL | id::EXPERIENCE_BOTTLE | id::SPLASH_POTION | id::LINGERING_POTION => Some(Class::Throwable),
        id::WIND_CHARGE | id::BREEZE_WIND_CHARGE | id::FIREBALL | id::SMALL_FIREBALL | id::WITHER_SKULL | id::DRAGON_FIREBALL => Some(Class::Hurting),
        id::FIREWORK_ROCKET => Some(Class::Firework),
        id::FISHING_BOBBER => Some(Class::Bobber),
        id::LLAMA_SPIT => Some(Class::Spit),
        id::SHULKER_BULLET => Some(Class::Bullet),
        id::EYE_OF_ENDER => Some(Class::Eye),
        _ if super::types::get(ty).name == "ice_ball" => Some(Class::Throwable),
        _ => None,
    }
}

/// What an arrow at `pos` hangs on by: the block at `at` in this state, whose shape it touches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub pos: [f64; 3],
    pub at: [i32; 3],
    pub state: u16,
}

/// What a projectile carries (the fields of `Projectile`, `AbstractArrow` and its subclasses).
#[derive(Clone, Debug, Default)]
pub struct Proj {
    /// The entity that shot or threw it (`Projectile.owner`, kept by UUID) and its id when
    /// known (0 when not, as after loading).
    pub owner: Option<Uuid>,
    pub owner_id: i32,
    pub owner_player: bool,
    pub left_owner: bool,
    /// The entity that turned it back last (`lastDeflectedBy`).
    pub last_deflected_by: Option<i32>,
    pub left_owner_checked: bool,
    pub has_been_shot: bool,
    /// Blocks it may break whoever shot it (`canBreak`): the `can_break` of an arrow's item.
    pub can_break: Option<Box<Tag>>,
    /// `Entity.firstTick`.
    pub first_tick: bool,
    // ----- AbstractArrow -----
    pub in_ground: bool,
    pub in_ground_time: i32,
    /// The block it stuck in (`lastState`).
    pub last_state: Option<u16>,
    /// The moving structure it stuck in instead, which takes it along.
    pub stuck: Option<Stuck>,
    /// The block that keeps it from falling, as it was when that was looked at last.
    pub held: Option<Held>,
    pub life: i32,
    pub shake: i32,
    pub base_damage: f64,
    pub pickup: Pickup,
    /// What a player picks up (arrows, tridents), or the thrown item (snowballs...).
    pub item: ItemStack,
    /// The bow or crossbow that fired it (`firedFromWeapon`).
    pub weapon: Option<ItemStack>,
    pub crit: bool,
    pub pierce_level: u8,
    /// Entities already pierced (`piercingIgnoreEntityIds`).
    pub pierced: Option<Vec<i32>>,
    /// Entities and moving structures that plugins let it fly through.
    pub passed: Vec<i32>,
    /// Entities a piercing arrow killed, with their types (`piercedAndKilledEntities`, for
    /// the killed_by_arrow advancement trigger).
    pub pierced_killed: Option<Vec<(i32, String)>>,
    /// Sound on hitting a block (Java name).
    pub sound: &'static str,
    pub no_physics: bool,
    /// `Entity.wasTouchingWater`, as of the last base tick.
    pub in_water: bool,
    // ----- ThrownEnderpearl -----
    /// Ticks until it renews the ticket of the chunks around it (`ticketTimer`).
    pub ticket_timer: i32,
    // ----- SpectralArrow -----
    pub duration: i32,
    // ----- ThrownTrident -----
    pub dealt_damage: bool,
    pub return_ticks: i32,
    // ----- AbstractHurtingProjectile -----
    /// `accelerationPower`: added along the motion each tick (none for wind charges
    /// that somebody throws; one that is only made, by a command or a spawner, has it).
    pub acceleration: f64,
    /// `WindCharge.noDeflectTicks`.
    pub no_deflect: i32,
    /// `LargeFireball.explosionPower`.
    pub explosion_power: i32,
    // ----- FireworkRocketEntity -----
    /// The age it bursts at (`lifetime`; `life` counts up to it).
    pub lifetime: i32,
    /// The entity it is fastened to (`attachedToEntity`): a gliding player it pushes along.
    pub attached: Option<i32>,
    // ----- FishingHook -----
    pub hook: Hook,
    // ----- ShulkerBullet -----
    pub bullet: Bullet,
    // ----- EyeOfEnder -----
    /// Where it flies (`target`), and whether it drops as an item at the end (else it
    /// shatters).
    pub signal: Option<[f64; 3]>,
    pub survive: bool,
}

/// Where an arrow or a trident sticks in a moving structure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stuck {
    pub structure: i32,
    /// The block it hit, by its place in the structure.
    pub at: [i32; 3],
    /// Where it is and which way it points, in the structure as it was before any turn.
    pub pos: [f64; 3],
    pub points: [f64; 3],
    /// Where that was in the world last: who moves it elsewhere pulls it out.
    pub was: [f64; 3],
}

/// A shulker bullet's own state (the fields of `ShulkerBullet`).
#[derive(Clone, Debug, Default)]
pub struct Bullet {
    /// What it homes in on (`finalTarget`), and its id when known (0 when not, as after
    /// loading).
    pub target: Option<Uuid>,
    pub target_id: i32,
    /// The grid direction it is heading (`currentMoveDirection`, as a 3D data value:
    /// down, up, north, south, west, east), if any.
    pub dir: Option<u8>,
    /// Ticks until it picks a new direction (`flightSteps`).
    pub steps: i32,
    /// The motion it steers towards (`targetDeltaX/Y/Z`).
    pub delta: [f64; 3],
    /// Set by `shulker_bullet`: the first direction is picked on its first tick (it needs
    /// the world), keeping off this axis (0 x, 1 y, 2 z).
    pub first_pick: Option<u8>,
}

/// What a fishing bobber is doing (`FishingHook.FishHookState`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HookState {
    #[default]
    Flying,
    HookedInEntity,
    Bobbing,
}

/// A fishing bobber's own state (the fields of `FishingHook`). Bobbers are never saved.
#[derive(Clone, Debug, Default)]
pub struct Hook {
    pub state: HookState,
    /// The entity it is caught on (`hookedIn`): a living entity, a projectile or an item.
    pub hooked: Option<i32>,
    pub biting: bool,
    pub out_of_water: i32,
    /// Ticks left to reel in a fish that bit (`nibble`).
    pub nibble: i32,
    pub until_lured: i32,
    pub until_hooked: i32,
    pub fish_angle: f32,
    pub open_water: bool,
    /// From the rod: luck of the sea's bonus, and lure's head start in ticks.
    pub luck: i32,
    pub lure_speed: i32,
    /// `synchronizedRandom`: clients draw the same dips.
    pub synced: JavaRandom,
}

/// `Fireball`: the large and small fireballs, which carry an item (a fire charge).
pub fn is_fireball(ty: u16) -> bool {
    matches!(ty, id::FIREBALL | id::SMALL_FIREBALL)
}

impl Proj {
    fn new(ty: u16) -> Proj {
        let item = if class(ty) == Some(Class::Hurting) && !is_fireball(ty) { ItemStack::EMPTY } else { default_item(ty) };
        Proj {
            first_tick: true,
            base_damage: ARROW_BASE_DAMAGE,
            item,
            sound: default_sound(ty),
            duration: 200,
            acceleration: 0.1,
            no_deflect: if ty == id::WIND_CHARGE { 5 } else { 0 },
            explosion_power: 1,
            ..Default::default()
        }
    }
}

/// `getDefaultPickupItem` / `getDefaultItem`.
pub fn default_item(ty: u16) -> ItemStack {
    let name = match ty {
        id::ARROW => "arrow",
        id::SPECTRAL_ARROW => "spectral_arrow",
        id::TRIDENT => "trident",
        id::SNOWBALL => "snowball",
        id::EGG => "egg",
        id::ENDER_PEARL => "ender_pearl",
        id::EXPERIENCE_BOTTLE => "experience_bottle",
        id::SPLASH_POTION => "splash_potion",
        id::LINGERING_POTION => "lingering_potion",
        id::FIREBALL | id::SMALL_FIREBALL => "fire_charge",
        id::EYE_OF_ENDER => "ender_eye",
        _ => super::types::get(ty).name,
    };
    crate::data::items::item_id(name).map_or(ItemStack::EMPTY, |i| ItemStack::new(i, 1))
}

/// `getDefaultHitGroundSoundEvent`.
pub fn default_sound(ty: u16) -> &'static str {
    if ty == id::TRIDENT { "item.trident.hit_ground" } else { "entity.arrow.hit" }
}

fn sound_by_name(n: &str) -> Option<&'static str> {
    let n = n.strip_prefix("minecraft:").unwrap_or(n);
    ["entity.arrow.hit", "item.crossbow.hit", "item.trident.hit_ground", "entity.arrow.hit_player"].into_iter().find(|s| *s == n)
}

pub fn proj(m: &Mob) -> Option<&Proj> {
    match &m.kind {
        Kind::Projectile(p) => Some(p),
        _ => None,
    }
}

/// `getWeaponItem`: what it was shot with. Tridents and snowballs are their own weapon.
pub fn weapon(m: &Mob) -> Option<&ItemStack> {
    let p = proj(m)?;
    if m.ty == id::TRIDENT || m.ty == id::SNOWBALL || m.t.name == "ice_ball" { Some(&p.item) } else { p.weapon.as_ref() }
}

pub fn proj_mut(m: &mut Mob) -> Option<&mut Proj> {
    match &mut m.kind {
        Kind::Projectile(p) => Some(p),
        _ => None,
    }
}

/// The entity shooting or throwing (a player or a mob), as the constructors need it.
#[derive(Clone, Copy, Debug)]
pub struct Shooter {
    pub id: i32,
    pub uuid: Uuid,
    pub player: bool,
    pub pos: [f64; 3],
    pub eye_height: f64,
    /// `getKnownMovement`: what the shooter moved last tick.
    pub vel: [f64; 3],
    pub on_ground: bool,
    pub yaw: f32,
    pub pitch: f32,
}

impl Shooter {
    /// A mob as a shooter (its eyes, facing and motion).
    pub fn of_mob(m: &Mob) -> Shooter {
        Shooter {
            id: m.id,
            uuid: m.uuid,
            player: false,
            pos: m.pos,
            eye_height: m.eye_height(),
            vel: m.vel,
            on_ground: m.on_ground,
            yaw: m.yaw,
            pitch: m.pitch,
        }
    }
}

/// A bare projectile of a type at a position (dispensers, `/summon`): no owner.
pub fn new(ty: u16, pos: [f64; 3]) -> Mob {
    Mob::new(ty, 0, pos, SpawnReason::Triggered)
}

/// A projectile leaving a shooter's eyes (`(x, eyeY - 0.1, z)`), owned by it, carrying an
/// item (the arrow, trident or thrown item) and maybe the weapon that fired it.
pub fn from_shooter(ty: u16, s: &Shooter, item: ItemStack, weapon: Option<ItemStack>) -> Mob {
    let pos = [s.pos[0], s.pos[1] + s.eye_height - 0.1_f32 as f64, s.pos[2]];
    let mut m = new(ty, pos);
    let intangible = item.component("intangible_projectile").is_some();
    set_item(&mut m, item.with_count(1));
    if let Some(p) = proj_mut(&mut m).filter(|_| intangible && class(ty) == Some(Class::Arrow)) {
        p.pickup = Pickup::CreativeOnly;
    }
    if let Some(w) = weapon.filter(|w| !w.is_empty()) {
        // `EnchantmentHelper.getPiercingCount` (projectile_piercing: piercing adds its level).
        let ammo = proj(&m).map_or(ItemStack::EMPTY, |p| p.item.clone());
        let pierce = of_item(What::Piercing, &w, &ammo, 0.0, &mut || m.rng.float()).map_or(w.enchantment("piercing"), |v| v as u8);
        if class(ty) == Some(Class::Arrow) && pierce > 0 {
            set_pierce_level(&mut m, pierce);
        }
        if let Some(p) = proj_mut(&mut m) {
            p.weapon = Some(w);
        }
    }
    set_owner(&mut m, Some((s.id, s.uuid, s.player)));
    m
}

/// What a thrown trident's own constructor sets by its item: how loyal it is, and whether it shines
/// (`ItemStack.hasFoil`).
pub fn set_trident(m: &mut Mob, item: &ItemStack) {
    let shines = match item.component("enchantment_glint_override") {
        Some(t) => t.as_i64() != Some(0),
        None => item.component("enchantments").is_some(),
    };
    m.data.set_byte(meta::THROWN_TRIDENT_ID_LOYALTY, item.enchantment("loyalty").min(127));
    m.data.set_bool(meta::THROWN_TRIDENT_ID_FOIL, shines);
}

/// `Projectile.setOwner` (arrows a player owns become pickable).
pub fn set_owner(m: &mut Mob, owner: Option<(i32, Uuid, bool)>) {
    let arrow = class(m.ty) == Some(Class::Arrow);
    let Some(p) = proj_mut(m) else { return };
    match owner {
        Some((id, uuid, player)) => {
            p.owner = Some(uuid);
            p.owner_id = id;
            p.owner_player = player;
            if arrow && player && p.pickup == Pickup::Disallowed {
                p.pickup = Pickup::Allowed;
            }
        }
        None => {
            p.owner = None;
            p.owner_id = 0;
            p.owner_player = false;
        }
    }
}

/// The carried item: what an arrow gives when picked up, or a thrown item's (shown by the
/// client as entity data).
pub fn set_item(m: &mut Mob, item: ItemStack) {
    let ty = m.ty;
    match class(ty) {
        Some(Class::Arrow) => {
            let item = if item.is_empty() { default_item(ty) } else { item };
            let color = if ty == id::ARROW { potion_color(item.component("potion_contents")) } else { None };
            if let Some(p) = proj_mut(m) {
                p.can_break = item.component("can_break").cloned().map(Box::new);
                p.item = item;
            }
            if ty == id::ARROW {
                m.data.set_int(meta::ARROW_ID_EFFECT_COLOR, color.unwrap_or(-1));
            }
        }
        Some(Class::Throwable) => {
            let item = if item.is_empty() { default_item(ty) } else { item.with_count(1) };
            m.data.set(meta::THROWABLE_ITEM_PROJECTILE_ITEM_STACK, super::data::Value::Item(item.clone()));
            if let Some(p) = proj_mut(m) {
                p.item = item;
            }
        }
        // `Fireball.setItem`: an empty stack shows the default fire charge.
        Some(Class::Hurting) if is_fireball(ty) => {
            let item = if item.is_empty() { default_item(ty) } else { item.with_count(1) };
            m.data.set(meta::FIREBALL_ITEM_STACK, super::data::Value::Item(item.clone()));
            if let Some(p) = proj_mut(m) {
                p.item = item;
            }
        }
        // `EyeOfEnder.setItem`: one of the stack, or the default eye.
        Some(Class::Eye) => {
            let item = if item.is_empty() { default_item(ty) } else { item.with_count(1) };
            m.data.set(meta::EYE_OF_ENDER_ITEM_STACK, super::data::Value::Item(item.clone()));
            if let Some(p) = proj_mut(m) {
                p.item = item;
            }
        }
        // `DATA_ID_FIREWORKS_ITEM`: the rocket, whose explosions the client draws.
        Some(Class::Firework) => {
            let item = if item.is_empty() { default_item(ty) } else { item };
            m.data.set(meta::FIREWORK_ROCKET_ENTITY_ID_FIREWORKS_ITEM, super::data::Value::Item(item.clone()));
            if let Some(p) = proj_mut(m) {
                p.item = item;
            }
        }
        Some(Class::Hurting) | Some(Class::Bobber) | Some(Class::Spit) | Some(Class::Bullet) | None => {}
    }
}

/// `Fireworks.flightDuration` of a rocket item (0 without the component).
pub fn flight_duration(item: &ItemStack) -> i32 {
    match item.component("fireworks") {
        Some(Tag::Compound(c)) => c.int("flight_duration").unwrap_or(0) as i32,
        _ => 0,
    }
}

/// `Fireworks.explosions` of a rocket item.
pub fn explosions(item: &ItemStack) -> Vec<&Compound> {
    match item.component("fireworks") {
        Some(Tag::Compound(c)) => c.list("explosions").unwrap_or(&[]).iter().filter_map(|t| t.as_compound()).collect(),
        _ => Vec::new(),
    }
}

/// `FireworkRocketEntity(level, x, y, z, stack)`: a rocket rising from a point, a little off
/// the vertical, that bursts after ten ticks a flight duration level (one more for the
/// rocket itself) and 0 to 11 more.
pub fn firework(pos: [f64; 3], item: ItemStack) -> Mob {
    let mut m = new(id::FIREWORK_ROCKET, pos);
    let flights = 1 + flight_duration(&item);
    set_item(&mut m, item);
    m.vel = [m.rng.triangle(0.0, 0.002297), 0.05, m.rng.triangle(0.0, 0.002297)];
    let lifetime = 10 * flights + m.rng.int(6) + m.rng.int(7);
    if let Some(p) = proj_mut(&mut m) {
        p.lifetime = lifetime;
    }
    m
}

/// A rocket a gliding entity set off (`FireworkRocketEntity(level, stack, stuckTo)`): it
/// rides along with them, pushing them the way they look.
pub fn firework_attached(item: ItemStack, s: &Shooter) -> Mob {
    let mut m = firework(s.pos, item);
    set_owner(&mut m, Some((s.id, s.uuid, s.player)));
    m.data.set(meta::FIREWORK_ROCKET_ENTITY_ATTACHED_TO_TARGET, super::data::Value::OptUint(Some(s.id as u32)));
    if let Some(p) = proj_mut(&mut m) {
        p.attached = Some(s.id);
    }
    m
}

/// A rocket shot like an arrow (crossbows, dispensers): it keeps the speed it was shot at
/// instead of speeding up (`shotAtAngle`). Aim it with `shoot`.
pub fn firework_shot(item: ItemStack, pos: [f64; 3], owner: Option<(i32, Uuid, bool)>) -> Mob {
    let mut m = firework(pos, item);
    set_owner(&mut m, owner);
    m.data.set_bool(meta::FIREWORK_ROCKET_ENTITY_SHOT_AT_ANGLE, true);
    m
}

/// `isShotAtAngle`.
pub fn shot_at_angle(m: &Mob) -> bool {
    m.data.get(meta::FIREWORK_ROCKET_ENTITY_SHOT_AT_ANGLE).as_bool()
}

/// A bobber cast by a player (`new FishingHook(player, level, luck, lureSpeed)`): from
/// 0.3 blocks behind the eyes, flung the way they look at about 0.6 a tick. `luck` is luck
/// of the sea's bonus, `lure_speed` lure's head start in ticks.
pub fn fishing_hook(s: &Shooter, luck: i32, lure_speed: i32) -> Mob {
    let (yaw, pitch) = (s.yaw, s.pitch);
    let deg = std::f32::consts::PI / 180.0;
    let y_cos = cos(-yaw * deg - std::f32::consts::PI);
    let y_sin = sin(-yaw * deg - std::f32::consts::PI);
    let x_cos = -cos(-pitch * deg);
    let x_sin = sin(-pitch * deg);
    let pos = [s.pos[0] - y_sin as f64 * 0.3, s.pos[1] + s.eye_height, s.pos[2] - y_cos as f64 * 0.3];
    let mut m = new(id::FISHING_BOBBER, pos);
    let v = [-y_sin as f64, (-(x_sin / x_cos)).clamp(-5.0, 5.0) as f64, -y_cos as f64];
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let mut k = || 0.6 / len + m.rng.triangle(0.5, 0.0103365);
    let (kx, ky, kz) = (k(), k(), k());
    m.vel = [v[0] * kx, v[1] * ky, v[2] * kz];
    let sd = (m.vel[0] * m.vel[0] + m.vel[2] * m.vel[2]).sqrt();
    m.yaw = angle_of(m.vel[0], m.vel[2]);
    m.pitch = angle_of(m.vel[1], sd);
    m.head_yaw = m.yaw;
    m.old_yaw = m.yaw;
    set_owner(&mut m, Some((s.id, s.uuid, s.player)));
    if let Some(p) = proj_mut(&mut m) {
        p.hook = Hook { open_water: true, luck: luck.max(0), lure_speed: lure_speed.max(0), ..Hook::default() };
    }
    m
}

/// `FishingHook.setHookedEntity`: clients find it from its id + 1 (0 for none).
pub fn set_hooked(m: &mut Mob, hooked: Option<i32>) {
    m.data.set_int(meta::FISHING_HOOK_HOOKED_ENTITY, hooked.map_or(0, |id| id + 1));
    if let Some(p) = proj_mut(m) {
        p.hook.hooked = hooked;
    }
}

/// `DATA_BITING`: a fish took the bait. The bobber dips (on both sides, from
/// `onSyncedDataUpdated`).
pub fn set_biting(m: &mut Mob, biting: bool) {
    m.data.set_bool(meta::FISHING_HOOK_BITING, biting);
    if let Some(p) = proj_mut(m) {
        p.hook.biting = biting;
    }
    if biting && let Some(p) = proj_mut(m) {
        // (`Mth.nextFloat(random, 0.6F, 1.0F)`)
        let k = p.hook.synced.next_float() * (1.0_f32 - 0.6) + 0.6;
        m.vel[1] = (-0.4_f32 * k) as f64;
    }
}

/// The hook a bobber is: its state, when it is one.
pub fn hook(m: &Mob) -> Option<&Hook> {
    (m.ty == id::FISHING_BOBBER).then(|| proj(m).map(|p| &p.hook)).flatten()
}

/// A llama's spit (`new LlamaSpit(level, llama)`): in front of its mouth, half its width
/// plus half a block ahead the way its body faces, just under its eyes, owned by it. Aim it
/// with `spit_at`, then spawn it (`Action::Spawn`).
pub fn llama_spit(s: &Shooter, body_yaw: f32, width: f32) -> Mob {
    let r = (body_yaw * (std::f32::consts::PI / 180.0)) as f32;
    let reach = (width + 1.0) as f64 * 0.5;
    let pos = [s.pos[0] - reach * sin(r) as f64, s.pos[1] + s.eye_height - 0.1_f32 as f64, s.pos[2] + reach * cos(r) as f64];
    let mut m = new(id::LLAMA_SPIT, pos);
    set_owner(&mut m, Some((s.id, s.uuid, s.player)));
    m
}

/// `Llama.spit`'s aim: towards a third of the way up the target, lobbed a fifth of the
/// horizontal distance, at 1.5 blocks a tick. `from` is the llama's position (the aim is
/// measured from it sideways and from the spit upwards); `uncertainty` is the llama's
/// `rangedAttackUncertainty`.
pub fn spit_at(m: &mut Mob, from: [f64; 3], target: [f64; 3], target_height: f64, uncertainty: f32) {
    let xd = target[0] - from[0];
    let yd = target[1] + target_height * 0.3333333333333333 - m.pos[1];
    let zd = target[2] - from[2];
    let yo = (xd * xd + zd * zd).sqrt() * 0.2_f32 as f64;
    shoot(m, [xd, yd + yo, zd], 1.5, uncertainty);
}

/// A shulker bullet (`new ShulkerBullet(level, shulker, target, attachFace.getAxis())`):
/// from the middle of the owner's box, homing in on `target` (id and UUID) along the block
/// grid. `avoid_axis` (0 x, 1 y, 2 z: the axis of the face the shulker sits on) is kept
/// off for its first step. Spawn it with `Action::Spawn`; the shulker plays its own shoot
/// sound.
pub fn shulker_bullet(owner: &Mob, target: (i32, Uuid), avoid_axis: u8) -> Mob {
    let bb = owner.bb();
    let pos = [(bb.min[0] + bb.max[0]) * 0.5, (bb.min[1] + bb.max[1]) * 0.5, (bb.min[2] + bb.max[2]) * 0.5];
    let mut m = new(id::SHULKER_BULLET, pos);
    set_owner(&mut m, Some((owner.id, owner.uuid, false)));
    if let Some(p) = proj_mut(&mut m) {
        p.bullet = Bullet { target: Some(target.1), target_id: target.0, dir: Some(1), first_pick: Some(avoid_axis.min(2)), ..Default::default() };
    }
    m
}

/// A shulker bullet's homing state.
pub fn bullet(m: &Mob) -> Option<&Bullet> {
    proj(m).filter(|_| m.ty == id::SHULKER_BULLET).map(|p| &p.bullet)
}

/// An eye of ender at a position, showing one of `item` (`new EyeOfEnder(level, x, y, z)`
/// and `setItem`). Send it off with `signal_to`.
pub fn eye_of_ender(pos: [f64; 3], item: ItemStack) -> Mob {
    let mut m = new(id::EYE_OF_ENDER, pos);
    set_item(&mut m, item);
    m
}

/// `EyeOfEnder.signalTo`: towards `target`, or, when that is over 12 blocks away sideways,
/// to a point 12 blocks its way and 8 up. Four times in five it drops back as an item.
pub fn signal_to(m: &mut Mob, target: [f64; 3]) {
    let d = [target[0] - m.pos[0], target[2] - m.pos[2]];
    let h = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let to = if h > 12.0 { [m.pos[0] + d[0] / h * 12.0, m.pos[1] + 8.0, m.pos[2] + d[1] / h * 12.0] } else { target };
    let survive = m.rng.int(5) > 0;
    if let Some(p) = proj_mut(m) {
        p.signal = Some(to);
        p.life = 0;
        p.survive = survive;
    }
}

/// `PotionContents.getColor` for a tipped arrow (None for an arrow without potion contents).
pub fn potion_color(contents: Option<&Tag>) -> Option<i32> {
    let c = contents?;
    if let Tag::Compound(c) = c {
        if let Some(col) = c.int("custom_color") {
            return Some(col as i32);
        }
    }
    let effects: Vec<(u8, u8)> = crate::game::effect::potion_effects(Some(c), 1.0).iter().filter(|e| e.particles).map(|e| (e.id, e.amplifier)).collect();
    Some(crate::game::effect::mix_color(&effects).map_or(-13083194, |c| c as i32))
}

/// `Projectile.getMovementToShoot` and `shoot`: aim along a direction at a speed, spread by
/// `uncertainty`, and face the way it flies.
pub fn shoot(m: &mut Mob, d: [f64; 3], pow: f32, uncertainty: f32) {
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let n = if len < 1.0e-5 { [0.0; 3] } else { [d[0] / len, d[1] / len, d[2] / len] };
    let spread = 0.0172275 * uncertainty as f64;
    let v = [
        (n[0] + m.rng.triangle(0.0, spread)) * pow as f64,
        (n[1] + m.rng.triangle(0.0, spread)) * pow as f64,
        (n[2] + m.rng.triangle(0.0, spread)) * pow as f64,
    ];
    m.vel = v;
    m.mark_moved();
    let sd = (v[0] * v[0] + v[2] * v[2]).sqrt();
    m.yaw = angle_of(v[0], v[2]);
    m.pitch = angle_of(v[1], sd);
    m.old_yaw = m.yaw;
    m.head_yaw = m.yaw;
    if let Some(p) = proj_mut(m) {
        p.life = 0;
    }
}

/// A wind charge somebody or something throws: it flies on at the speed it has.
pub fn thrown_wind(ty: u16, pos: [f64; 3]) -> Mob {
    let mut m = new(ty, pos);
    if let Some(p) = proj_mut(&mut m) {
        p.acceleration = 0.0;
    }
    m
}

/// A wind charge thrown by a player (`WindChargeItem.use`): from the player's feet at eye
/// height, owned by them, at 1.5 blocks a tick the way they look.
pub fn wind_charge(s: &Shooter) -> Mob {
    let mut m = thrown_wind(id::WIND_CHARGE, [s.pos[0], s.pos[1] + s.eye_height, s.pos[2]]);
    set_owner(&mut m, Some((s.id, s.uuid, s.player)));
    shoot_from_rotation(&mut m, s, s.pitch, s.yaw, 0.0, 1.5, 1.0);
    m
}

/// `AbstractHurtingProjectile(type, x, y, z, direction)`: at a position, moving along
/// `dir` at its acceleration power (0.1 a tick), with no owner (dispensed fire charges).
pub fn hurting_at(ty: u16, pos: [f64; 3], dir: [f64; 3]) -> Mob {
    let mut m = new(ty, pos);
    let speed = proj(&m).map_or(0.1, |p| p.acceleration);
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    m.vel = if len < 1.0e-5 { [0.0; 3] } else { [dir[0] / len * speed, dir[1] / len * speed, dir[2] / len * speed] };
    m.mark_moved();
    m
}

/// `AbstractHurtingProjectile(type, mob, direction)`: at the shooter's feet (a ghast or
/// blaze moves it to where it should leave from), owned by it and facing as it faces.
pub fn hurting_from(ty: u16, s: &Shooter, dir: [f64; 3]) -> Mob {
    let mut m = hurting_at(ty, s.pos, dir);
    set_owner(&mut m, Some((s.id, s.uuid, s.player)));
    m.yaw = s.yaw;
    m.pitch = s.pitch;
    m.old_yaw = s.yaw;
    m.head_yaw = s.yaw;
    m
}

/// A ghast's fireball (`LargeFireball(level, mob, direction, explosionPower)`).
pub fn large_fireball(s: &Shooter, dir: [f64; 3], power: i32) -> Mob {
    let mut m = hurting_from(id::FIREBALL, s, dir);
    if let Some(p) = proj_mut(&mut m) {
        p.explosion_power = power;
    }
    m
}

/// A blaze's fireball (`SmallFireball(level, mob, direction)`).
pub fn small_fireball(s: &Shooter, dir: [f64; 3]) -> Mob {
    hurting_from(id::SMALL_FIREBALL, s, dir)
}

/// A breeze's wind charge (`BreezeWindCharge(breeze, level)`), to be shot from `pos`.
pub fn breeze_wind_charge(s: &Shooter, pos: [f64; 3]) -> Mob {
    let mut m = thrown_wind(id::BREEZE_WIND_CHARGE, pos);
    set_owner(&mut m, Some((s.id, s.uuid, s.player)));
    m
}

/// A wither's skull (`WitherSkull(level, mob, direction)`); blue skulls are dangerous.
pub fn wither_skull(s: &Shooter, dir: [f64; 3], dangerous: bool) -> Mob {
    let mut m = hurting_from(id::WITHER_SKULL, s, dir);
    set_dangerous(&mut m, dangerous);
    m
}

/// The ender dragon's fireball (`DragonFireball(level, mob, direction)`).
pub fn dragon_fireball(s: &Shooter, dir: [f64; 3]) -> Mob {
    hurting_from(id::DRAGON_FIREBALL, s, dir)
}

/// `WitherSkull.setDangerous`: a blue skull, slower and better at breaking blocks.
pub fn set_dangerous(m: &mut Mob, on: bool) {
    m.data.set_bool(meta::WITHER_SKULL_DANGEROUS, on);
}

pub fn is_dangerous(m: &Mob) -> bool {
    m.ty == id::WITHER_SKULL && m.data.bool(meta::WITHER_SKULL_DANGEROUS)
}

/// Whether `deflect` works on it now (`WindCharge.deflect` refuses for its first 5 ticks).
pub fn can_deflect(m: &Mob) -> bool {
    proj(m).is_none_or(|p| p.no_deflect <= 0)
}

/// `onDeflection`: a hurting projectile batted back speeds up at 0.1 again; one turned
/// aside otherwise keeps half its acceleration.
pub fn on_deflection(m: &mut Mob, by_attack: bool) {
    if class(m.ty) != Some(Class::Hurting) {
        return;
    }
    if let Some(p) = proj_mut(m) {
        p.acceleration = if by_attack { 0.1 } else { p.acceleration * 0.5 };
    }
}

/// `Projectile.shootFromRotation`: thrown the way the shooter looks (pitch raised by
/// `y_offset`), plus the shooter's own motion (not vertical when on the ground).
pub fn shoot_from_rotation(m: &mut Mob, s: &Shooter, pitch: f32, yaw: f32, y_offset: f32, pow: f32, uncertainty: f32) {
    let xd = -sin(yaw * DEG) * cos(pitch * DEG);
    let yd = -sin((pitch + y_offset) * DEG);
    let zd = cos(yaw * DEG) * cos(pitch * DEG);
    shoot(m, [xd as f64, yd as f64, zd as f64], pow, uncertainty);
    m.vel[0] += s.vel[0];
    m.vel[1] += if s.on_ground { 0.0 } else { s.vel[1] };
    m.vel[2] += s.vel[2];
}

pub fn set_crit(m: &mut Mob, on: bool) {
    if let Some(p) = proj_mut(m) {
        p.crit = on;
    }
    m.data.set_flag(meta::ABSTRACT_ARROW_ID_FLAGS, 1, on);
}

pub fn set_no_physics(m: &mut Mob, on: bool) {
    if let Some(p) = proj_mut(m) {
        p.no_physics = on;
    }
    m.no_physics = on;
    m.data.set_flag(meta::ABSTRACT_ARROW_ID_FLAGS, 2, on);
}

pub fn set_pierce_level(m: &mut Mob, n: u8) {
    if let Some(p) = proj_mut(m) {
        p.pierce_level = n;
    }
    m.data.set_byte(meta::ABSTRACT_ARROW_PIERCE_LEVEL, n);
}

pub fn set_in_ground(m: &mut Mob, on: bool) {
    if let Some(p) = proj_mut(m) {
        p.in_ground = on;
    }
    m.data.set_bool(meta::ABSTRACT_ARROW_IN_GROUND, on);
}

/// `AbstractArrow.setBaseDamageFromMob`: `power * 2` plus a little more on harder
/// difficulties.
pub fn set_base_damage_from_mob(m: &mut Mob, power: f32, difficulty: Difficulty) {
    let d = power as f64 * 2.0 + m.rng.triangle(difficulty as i32 as f64 * 0.11, 0.57425);
    if let Some(p) = proj_mut(m) {
        p.base_damage = d;
    }
}

/// `ProjectileUtil.getMobArrow`: the arrow a mob fires from its ammo (spectral and tipped
/// arrows stay what they are; anything else fires a plain arrow).
pub fn mob_arrow(s: &Shooter, ammo: &ItemStack, power: f32, weapon: Option<&ItemStack>, difficulty: Difficulty) -> Mob {
    let name = ammo.info().name;
    let (ty, item) = match name {
        "spectral_arrow" => (id::SPECTRAL_ARROW, ammo.clone()),
        "arrow" | "tipped_arrow" => (id::ARROW, ammo.clone()),
        _ => (id::ARROW, default_item(id::ARROW)),
    };
    let mut m = from_shooter(ty, s, item, weapon.cloned());
    set_base_damage_from_mob(&mut m, power, difficulty);
    m
}

/// `Entity.calculateViewVector` style direction from a mob towards a target point, for
/// `shoot` (skeletons aim at the target's lower third and lob by distance).
pub fn aim_at(from: [f64; 3], target: [f64; 3], lob: f64) -> [f64; 3] {
    let (dx, dz) = (target[0] - from[0], target[2] - from[2]);
    let dy = target[1] - from[1];
    let dist = (dx * dx + dz * dz).sqrt();
    [dx, dy + dist * lob, dz]
}

// ---------- crossbows ----------

/// JOML `Vector3f.rotateAxis`: turn `v` by `angle` radians about `a` (not normalised, so a
/// longer axis also scales, as in vanilla).
fn rotate_axis(v: [f32; 3], angle: f32, a: [f32; 3]) -> [f32; 3] {
    let h = angle * 0.5;
    let s = (h as f64).sin() as f32;
    let (qx, qy, qz, qw) = (a[0] * s, a[1] * s, a[2] * s, (h as f64).cos() as f32);
    let (w2, x2, y2, z2) = (qw * qw, qx * qx, qy * qy, qz * qz);
    let (zw, xy, xz, yw, yz, xw) = (qz * qw, qx * qy, qx * qz, qy * qw, qy * qz, qx * qw);
    let [x, y, z] = v;
    [
        (w2 + x2 - z2 - y2) * x + (-zw + xy - zw + xy) * y + (yw + xz + xz + yw) * z,
        (xy + zw + zw + xy) * x + (y2 - z2 + w2 - x2) * y + (yz + yz - xw - xw) * z,
        (xz - yw + xz - yw) * x + (yz + yz + xw + xw) * y + (z2 - y2 - x2 + w2) * z,
    ]
}

/// JOML `Quaternionf.setAngleAxis` then `transform`: a rotation about `a` (normalised by the
/// quaternion's length).
fn rotate_quat(v: [f32; 3], angle: f32, a: [f32; 3]) -> [f32; 3] {
    let h = angle * 0.5;
    let s = (h as f64).sin() as f32;
    let (x, y, z, w) = (a[0] * s, a[1] * s, a[2] * s, (h as f64).cos() as f32);
    let (xx, yy, zz, ww) = (x * x, y * y, z * z, w * w);
    let (xy, xz, yz, xw, zw, yw) = (x * y, x * z, y * z, x * w, z * w, y * w);
    let k = 1.0 / (xx + yy + zz + ww);
    let [vx, vy, vz] = v;
    [
        ((xx - yy - zz + ww) * k).mul_add(vx, (2.0 * (xy - zw) * k).mul_add(vy, (2.0 * (xz + yw) * k) * vz)),
        (2.0 * (xy + zw) * k).mul_add(vx, ((yy - xx - zz + ww) * k).mul_add(vy, (2.0 * (yz - xw) * k) * vz)),
        (2.0 * (xz - yw) * k).mul_add(vx, (2.0 * (yz + xw) * k).mul_add(vy, ((zz - xx - yy + ww) * k) * vz)),
    ]
}

fn to_f32(v: [f64; 3]) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

/// `CrossbowItem.shootProjectile` with no target: the shooter's view turned `angle` degrees
/// about its up vector (Multishot's side arrows).
pub fn crossbow_direction(pitch: f32, yaw: f32, angle: f32) -> [f64; 3] {
    let view = to_f32(super::motion::view_vector(pitch, yaw));
    let up = to_f32(super::motion::view_vector(pitch - 90.0, yaw));
    let v = rotate_quat(view, angle * (std::f64::consts::PI / 180.0) as f32, up);
    [v[0] as f64, v[1] as f64, v[2] as f64]
}

/// `CrossbowItem.getProjectileShotVector`: a mob's shot towards `dir` (target offset, lobbed
/// by a fifth of the distance) turned `angle` degrees about the axis above it.
pub fn crossbow_aim(dir: [f64; 3], up: [f64; 3], angle: f32) -> [f64; 3] {
    let d = to_f32(dir);
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let view = if len > 0.0 { [d[0] / len, d[1] / len, d[2] / len] } else { d };
    // view x (0, 1, 0)
    let mut right = [-view[2], 0.0, view[0]];
    if right[0] * right[0] + right[1] * right[1] + right[2] * right[2] <= 1.0e-7 {
        let u = to_f32(up);
        right = [view[1] * u[2] - view[2] * u[1], view[2] * u[0] - view[0] * u[2], view[0] * u[1] - view[1] * u[0]];
    }
    let axis = rotate_axis(view, std::f32::consts::FRAC_PI_2, right);
    let v = rotate_axis(view, angle * (std::f64::consts::PI / 180.0) as f32, axis);
    [v[0] as f64, v[1] as f64, v[2] as f64]
}

/// `ProjectileWeaponItem.shoot`'s angles for `n` projectiles spread over `max` degrees
/// (Multishot: 0, then one side, then the other).
pub fn spread_angles(n: usize, max: f32) -> Vec<f32> {
    let step = if n == 1 { 0.0 } else { 2.0 * max / (n - 1) as f32 };
    let offset = ((n as i32 - 1) % 2) as f32 * step / 2.0;
    let mut dir = 1.0;
    (0..n)
        .map(|i| {
            let a = offset + dir * ((i + 1) / 2) as f32 * step;
            dir = -dir;
            a
        })
        .collect()
}

/// `CrossbowItem.getShotPitch`.
pub fn crossbow_shot_pitch(index: usize) -> f32 {
    if index == 0 {
        return 1.0;
    }
    let range = if index & 1 == 1 { 0.63 } else { 0.43 };
    1.0 / (fastrand::f32() * 0.5 + 1.8) + range
}

// ---------- behaviour: setup and saving ----------

/// The projectile types' entity behaviour: their state, saving, and `hurtServer` (they are
/// not hurt, only nudged into syncing).
pub struct ProjectileBehavior;
pub static PROJECTILE: ProjectileBehavior = ProjectileBehavior;

impl Behavior for ProjectileBehavior {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Projectile(Box::new(Proj::new(m.ty)));
        if m.ty == id::ARROW {
            m.data.set_int(meta::ARROW_ID_EFFECT_COLOR, -1);
        }
        if class(m.ty) == Some(Class::Throwable) {
            let item = default_item(m.ty);
            m.data.set(meta::THROWABLE_ITEM_PROJECTILE_ITEM_STACK, super::data::Value::Item(item));
        }
        if is_fireball(m.ty) {
            m.data.set(meta::FIREBALL_ITEM_STACK, super::data::Value::Item(default_item(m.ty)));
        }
        if m.ty == id::FIREWORK_ROCKET {
            m.data.set(meta::FIREWORK_ROCKET_ENTITY_ID_FIREWORKS_ITEM, super::data::Value::Item(default_item(m.ty)));
        }
        if m.ty == id::EYE_OF_ENDER {
            m.data.set(meta::EYE_OF_ENDER_ITEM_STACK, super::data::Value::Item(default_item(m.ty)));
        }
        // Shulker bullets fly through blocks (they still hit them).
        if m.ty == id::SHULKER_BULLET {
            m.no_physics = true;
        }
    }

    fn hurt_non_living(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> bool {
        // `Projectile.hurtServer`: markHurt, never hurt.
        if marks_hurt(m.ty) && !super::combat::invulnerable_to(m, cx, &d) {
            m.tracker.sync_velocity = true;
        }
        false
    }

    fn spawn_data(&self, m: &Mob) -> i32 {
        proj(m).map_or(0, |p| p.owner_id)
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let Some(p) = proj(m) else { return };
        // An eye of ender is no `Projectile`: only its item is saved.
        if m.ty == id::EYE_OF_ENDER {
            c.insert("Item", Tag::Compound(p.item.to_nbt()));
            return;
        }
        if let Some(o) = p.owner {
            c.insert("Owner", super::save::uuid_tag(o));
        }
        if p.left_owner {
            c.insert("LeftOwner", Tag::Byte(1));
        }
        c.insert("HasBeenShot", Tag::Byte(p.has_been_shot as i8));
        if let Some(b) = &p.can_break {
            c.insert("can_break", (**b).clone());
        }
        match class(m.ty) {
            Some(Class::Arrow) => {
                c.insert("life", Tag::Short(p.life as i16));
                if let Some(s) = p.last_state {
                    c.insert("inBlockState", crate::world::chunk::state_tag(s));
                }
                c.insert("shake", Tag::Byte(p.shake as i8));
                c.insert("inGround", Tag::Byte(p.in_ground as i8));
                c.insert("pickup", Tag::Byte(p.pickup as i8));
                c.insert("damage", Tag::Double(p.base_damage));
                c.insert("crit", Tag::Byte(p.crit as i8));
                c.insert("PierceLevel", Tag::Byte(p.pierce_level as i8));
                c.insert("SoundEvent", Tag::String(format!("minecraft:{}", p.sound)));
                c.insert("item", Tag::Compound(p.item.to_nbt()));
                if let Some(w) = &p.weapon {
                    c.insert("weapon", Tag::Compound(w.to_nbt()));
                }
                if m.ty == id::SPECTRAL_ARROW {
                    c.insert("Duration", Tag::Int(p.duration));
                }
                if m.ty == id::TRIDENT {
                    c.insert("DealtDamage", Tag::Byte(p.dealt_damage as i8));
                }
            }
            Some(Class::Throwable) => {
                c.insert("Item", Tag::Compound(p.item.to_nbt()));
            }
            Some(Class::Hurting) => {
                c.insert("acceleration_power", Tag::Double(p.acceleration));
                if is_fireball(m.ty) {
                    c.insert("Item", Tag::Compound(p.item.to_nbt()));
                }
                if m.ty == id::FIREBALL {
                    c.insert("ExplosionPower", Tag::Byte(p.explosion_power as i8));
                }
                if m.ty == id::WITHER_SKULL {
                    c.insert("dangerous", Tag::Byte(is_dangerous(m) as i8));
                }
            }
            Some(Class::Firework) => {
                c.insert("Life", Tag::Int(p.life));
                c.insert("LifeTime", Tag::Int(p.lifetime));
                c.insert("FireworksItem", Tag::Compound(p.item.to_nbt()));
                c.insert("ShotAtAngle", Tag::Byte(shot_at_angle(m) as i8));
            }
            Some(Class::Bullet) => {
                let b = &p.bullet;
                if let Some(t) = b.target {
                    c.insert("Target", super::save::uuid_tag(t));
                }
                if let Some(d) = b.dir {
                    c.insert("Dir", Tag::Byte(d as i8));
                }
                c.insert("Steps", Tag::Int(b.steps));
                c.insert("TXD", Tag::Double(b.delta[0]));
                c.insert("TYD", Tag::Double(b.delta[1]));
                c.insert("TZD", Tag::Double(b.delta[2]));
            }
            Some(Class::Bobber) | Some(Class::Spit) | Some(Class::Eye) | None => {}
        }
    }

    fn load(&self, m: &mut Mob, c: &Compound) {
        let ty = m.ty;
        let owner = c.get("Owner").and_then(super::save::uuid_of);
        let flag = |k: &str| c.flag(k);
        match class(ty) {
            Some(Class::Arrow) => {
                let item = c.compound("item").map(ItemStack::from_nbt).unwrap_or_else(|| default_item(ty));
                set_item(m, item);
                set_crit(m, flag("crit"));
                set_pierce_level(m, c.byte("PierceLevel").unwrap_or(0) as u8);
                set_in_ground(m, flag("inGround"));
                let last = c.get("inBlockState").and_then(crate::world::chunk::state_of);
                let p = proj_mut(m).unwrap();
                p.life = c.short("life").unwrap_or(0) as i32;
                p.last_state = last;
                p.shake = c.byte("shake").unwrap_or(0) as u8 as i32;
                p.base_damage = c.float("damage").unwrap_or(ARROW_BASE_DAMAGE);
                p.pickup = match c.int("pickup").unwrap_or(0) {
                    1 => Pickup::Allowed,
                    2 => Pickup::CreativeOnly,
                    _ => Pickup::Disallowed,
                };
                p.sound = c.str("SoundEvent").and_then(sound_by_name).unwrap_or(default_sound(ty));
                p.weapon = c.compound("weapon").map(ItemStack::from_nbt).filter(|w| !w.is_empty());
                p.duration = c.int("Duration").unwrap_or(200) as i32;
                p.dealt_damage = flag("DealtDamage");
                if ty == id::TRIDENT {
                    let item = p.item.clone();
                    let loyalty = of_item(What::TridentReturn, &item, &item, 0.0, &mut || m.rng.float()).map_or(item.enchantment("loyalty"), |v| v as u8);
                    let loyalty = loyalty.min(127);
                    m.data.set_byte(meta::THROWN_TRIDENT_ID_LOYALTY, loyalty);
                    // (`readAdditionalSaveData` says nothing of its shine: only one thrown since shines.)
                }
            }
            Some(Class::Throwable) => {
                let item = c.compound("Item").map(ItemStack::from_nbt).unwrap_or_else(|| default_item(ty));
                set_item(m, item);
            }
            Some(Class::Hurting) => {
                // As vanilla reads it: 0.1 when missing, even for wind charges.
                proj_mut(m).unwrap().acceleration = c.float("acceleration_power").unwrap_or(0.1);
                if is_fireball(ty) {
                    let item = c.compound("Item").map(ItemStack::from_nbt).unwrap_or_else(|| default_item(ty));
                    set_item(m, item);
                }
                if ty == id::FIREBALL {
                    proj_mut(m).unwrap().explosion_power = c.byte("ExplosionPower").map_or(1, i32::from);
                }
                if ty == id::WITHER_SKULL {
                    set_dangerous(m, flag("dangerous"));
                }
            }
            Some(Class::Firework) => {
                let item = c.compound("FireworksItem").map(ItemStack::from_nbt).unwrap_or_else(|| default_item(ty));
                set_item(m, item);
                m.data.set_bool(meta::FIREWORK_ROCKET_ENTITY_SHOT_AT_ANGLE, flag("ShotAtAngle"));
                let p = proj_mut(m).unwrap();
                p.life = c.int("Life").unwrap_or(0) as i32;
                p.lifetime = c.int("LifeTime").unwrap_or(0) as i32;
            }
            Some(Class::Bullet) => {
                let p = proj_mut(m).unwrap();
                p.bullet = Bullet {
                    target: c.get("Target").and_then(super::save::uuid_of),
                    target_id: 0,
                    dir: c.whole("Dir").map(|d| super::decor::from_3d(d as i8 as i32)),
                    steps: c.int("Steps").unwrap_or(0) as i32,
                    delta: [c.float("TXD").unwrap_or(0.0), c.float("TYD").unwrap_or(0.0), c.float("TZD").unwrap_or(0.0)],
                    first_pick: None,
                };
            }
            Some(Class::Eye) => {
                let item = c.compound("Item").map(ItemStack::from_nbt).unwrap_or_else(|| default_item(ty));
                set_item(m, item);
            }
            Some(Class::Bobber) | Some(Class::Spit) | None => {}
        }
        if let Some(p) = proj_mut(m) {
            p.owner = owner;
            p.left_owner = flag("LeftOwner");
            p.has_been_shot = flag("HasBeenShot");
            p.can_break = c.get("can_break").cloned().map(Box::new);
        }
    }
}

/// What a shot does not save goes on as it was when `/data merge` reads it anew.
pub fn carry_over(old: &Mob, new: &mut Mob) {
    let (Some(o), Some(n)) = (proj(old), proj_mut(new)) else { return };
    if o.owner == n.owner {
        (n.owner_id, n.owner_player) = (o.owner_id, o.owner_player);
    }
    (n.first_tick, n.left_owner_checked, n.last_deflected_by) = (o.first_tick, o.left_owner_checked, o.last_deflected_by);
    (n.in_ground_time, n.in_water, n.ticket_timer, n.return_ticks, n.no_deflect) = (o.in_ground_time, o.in_water, o.ticket_timer, o.return_ticks, o.no_deflect);
    (n.pierced, n.pierced_killed, n.attached) = (o.pierced.clone(), o.pierced_killed.clone(), o.attached);
    n.passed.clone_from(&o.passed);
    if !o.first_tick && n.shake <= 0 && n.in_ground && !o.in_ground {
        n.shake = 7; // (`AbstractArrow.onSyncedDataUpdated`)
    }
    if old.ty == id::EYE_OF_ENDER {
        (n.life, n.signal, n.survive) = (o.life, o.signal, o.survive);
    }
    if old.ty == id::FISHING_BOBBER {
        *n = o.clone();
    }
}

/// Whether a type is one Flint flies (and so carries `Kind::Projectile`): the projectiles,
/// and eyes of ender.
pub fn is_flown(ty: u16) -> bool {
    class(ty).is_some() && (super::types::get(ty).is_a(base::PROJECTILE) || ty == id::EYE_OF_ENDER)
}

/// Whether blows make the server tell its motion (`Projectile.hurtServer`). An eye of ender is no
/// `Projectile`, and `AbstractHurtingProjectile` minds nothing.
pub fn marks_hurt(ty: u16) -> bool {
    is_flown(ty) && ty != id::EYE_OF_ENDER && class(ty) != Some(Class::Hurting)
}

/// Whether the sim ticks a type itself (`Sim::shot_turn`) instead of `mob::tick`:
/// projectiles and area effect clouds.
pub fn sim_ticked(ty: u16) -> bool {
    ty == id::AREA_EFFECT_CLOUD || ty == id::LIGHTNING_BOLT || ty == id::OMINOUS_ITEM_SPAWNER || is_flown(ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shooting_faces_the_way_it_flies() {
        let mut m = new(id::ARROW, [0.5, 64.0, 0.5]);
        shoot(&mut m, [0.0, 0.0, 1.0], 3.0, 0.0);
        assert!((m.vel[2] - 3.0).abs() < 1e-9);
        assert_eq!(m.yaw, 0.0);
        assert_eq!(m.pitch, 0.0);
        shoot(&mut m, [1.0, 1.0, 0.0], 1.0, 0.0);
        assert!((m.yaw - 90.0).abs() < 1e-4 && (m.pitch - 45.0).abs() < 1e-4);
    }

    #[test]
    fn arrows_save_and_load() {
        let s = Shooter {
            id: 7,
            uuid: Uuid::from_u128(5),
            player: true,
            pos: [0.0, 64.0, 0.0],
            eye_height: 1.62,
            vel: [0.0; 3],
            on_ground: true,
            yaw: 0.0,
            pitch: 0.0,
        };
        let arrow = crate::data::items::item_id("arrow").unwrap();
        let mut m = from_shooter(id::ARROW, &s, ItemStack::new(arrow, 5), None);
        assert!((m.pos[1] - (64.0 + 1.62 - 0.1_f32 as f64)).abs() < 1e-9);
        set_crit(&mut m, true);
        let p = proj(&m).unwrap();
        assert_eq!(p.pickup, Pickup::Allowed);
        assert_eq!(p.item.count, 1);
        let c = super::super::save::save(&m);
        let back = super::super::save::load(&c, 9).unwrap();
        let q = proj(&back).unwrap();
        assert!(q.crit && q.owner == Some(Uuid::from_u128(5)) && q.pickup == Pickup::Allowed);
        assert_eq!(back.data.int(meta::ARROW_ID_EFFECT_COLOR), -1);
    }

    #[test]
    fn fireballs_and_skulls_save_their_power_item_and_danger() {
        let s = Shooter {
            id: 7,
            uuid: Uuid::from_u128(5),
            player: false,
            pos: [0.0, 64.0, 0.0],
            eye_height: 2.6,
            vel: [0.0; 3],
            on_ground: false,
            yaw: 30.0,
            pitch: 10.0,
        };
        let mut f = large_fireball(&s, [0.0, 0.0, 2.0], 3);
        assert!((f.vel[2] - 0.1).abs() < 1e-12 && f.pos == s.pos && f.yaw == 30.0, "from the feet at 0.1, facing as the shooter");
        let charge = crate::data::items::item_id("fire_charge").unwrap();
        set_item(&mut f, ItemStack::new(charge, 4));
        let back = super::super::save::load(&super::super::save::save(&f), 9).unwrap();
        let p = proj(&back).unwrap();
        assert_eq!((p.explosion_power, p.item.count, p.owner), (3, 1, Some(Uuid::from_u128(5))));
        assert!(matches!(back.data.get(meta::FIREBALL_ITEM_STACK), super::super::data::Value::Item(i) if i.id == charge));
        let skull = wither_skull(&s, [1.0, 0.0, 0.0], true);
        let back = super::super::save::load(&super::super::save::save(&skull), 10).unwrap();
        assert!(is_dangerous(&back), "blue skulls stay blue");
        assert!((proj(&back).unwrap().acceleration - 0.1).abs() < 1e-12);
    }
}
