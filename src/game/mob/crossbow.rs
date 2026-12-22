//! Crossbows in the hands of mobs (vanilla `CrossbowAttackMob`, `CrossbowItem` as mobs use
//! it): loading takes a second and a quarter, the shot flies at the target with the aim a
//! mob has on the world's difficulty.

use super::projectile as pj;
use super::scene::Ent;
use super::types_gen::id as ty;
use super::{Action, Cx, Mob, Spawned, combat, slot};
use crate::game::enchant_fx::{self, What};
use crate::game::item::ItemStack;
use crate::game::sim::enchant_fx::of_item;
use crate::nbt::Tag;

pub fn is_crossbow(item: &ItemStack) -> bool {
    !item.is_empty() && item.info().name == "crossbow"
}

/// `ProjectileUtil.getWeaponHoldingHand(mob, CROSSBOW)`: the main hand if it holds one,
/// else the off hand.
pub fn hand(m: &Mob) -> Option<usize> {
    [slot::MAINHAND, slot::OFFHAND].into_iter().find(|&s| is_crossbow(&m.equipment[s]))
}

/// What a crossbow holds (`charged_projectiles`).
pub fn charged(cb: &ItemStack) -> Vec<ItemStack> {
    match cb.component("charged_projectiles") {
        Some(Tag::List(_, l)) => l.iter().filter_map(|t| t.as_compound()).map(ItemStack::from_nbt).filter(|x| !x.is_empty()).collect(),
        _ => Vec::new(),
    }
}

/// `CrossbowItem.getChargeDuration`: 1.25 s, a quarter second less a level of Quick Charge.
pub fn charge_ticks(cb: &ItemStack, rng: &mut dyn FnMut() -> f32) -> i32 {
    let secs = if enchant_fx::has_any(cb) { enchant_fx::plain(cb, What::CrossbowTime, 1.25, rng) } else { 1.25 - 0.25 * cb.enchantment("quick_charge") as f32 };
    (secs * 20.0).floor().max(0.0) as i32
}

/// `CrossbowItem.onUseTick`: the loading sounds a fifth and half of the way (Quick Charge
/// has one sound of its own). `started` and `mid` remember what was played.
pub fn loading_sounds(m: &Mob, cx: &mut Cx, cb: &ItemStack, pulled: i32, full: i32, started: &mut bool, mid: &mut bool) {
    let power = pulled as f32 / full.max(1) as f32;
    let (mut start, mut middle) = match cb.enchantment("quick_charge") {
        0 => (Some(("item.crossbow.loading_start", "crossbow.loading.start")), Some(("item.crossbow.loading_middle", "crossbow.loading.middle"))),
        1 => (Some(("item.crossbow.quick_charge_1", "crossbow.quick_charge.start")), None),
        2 => (Some(("item.crossbow.quick_charge_2", "crossbow.quick_charge.start")), None),
        _ => (Some(("item.crossbow.quick_charge_3", "crossbow.quick_charge.start")), None),
    };
    if let Some(own) = enchant_fx::charging_sounds(cb) {
        start = own.start.as_ref().map(|h| (h.id.as_str(), ""));
        middle = own.mid.as_ref().map(|h| (h.id.as_str(), ""));
    }
    if power < 0.2 {
        *started = false;
        *mid = false;
    }
    let mut play = |s: (&'static str, &'static str)| {
        cx.push(Action::Sound { java: s.0, bedrock: s.1, pos: m.pos, volume: 0.5, pitch: 1.0, source: 7, mob: None, block: 0 })
    };
    if power >= 0.2 && !*started {
        *started = true;
        start.map(&mut play);
    }
    if let Some(middle) = middle.filter(|_| power >= 0.5 && !*mid) {
        *mid = true;
        play(middle);
    }
}

/// `CrossbowItem.releaseUsing` (`tryLoadProjectiles`): a crossbow pulled all the way gets
/// its arrow (three with Multishot); mobs never run out (`Monster.getProjectile`), and an
/// arrow or firework in the other hand is what gets loaded.
pub fn load(m: &mut Mob, cx: &mut Cx, s: usize) -> bool {
    let mut cb = m.equipment[s].clone();
    if !is_crossbow(&cb) || !charged(&cb).is_empty() {
        return false;
    }
    // `ProjectileWeaponItem.getHeldProjectile`: the off hand first, then the main hand.
    let is_ammo = |st: &ItemStack| !st.is_empty() && (st.info().name.ends_with("arrow") || st.info().name == "firework_rocket");
    let mut ammo = match [slot::OFFHAND, slot::MAINHAND].into_iter().find(|&h| is_ammo(&m.equipment[h])) {
        Some(h) => {
            let mut held = m.equipment[h].clone();
            let one = held.split(1);
            m.set_item(h, held);
            one
        }
        None => pj::default_item(ty::ARROW),
    };
    // `ProjectileWeaponItem.draw`: Infinity's arrows and Multishot's copies are nobody's to
    // pick up but creative players'.
    let own = &mut || m.rng.float();
    let n = of_item(What::Count, &cb, &cb, 1.0, own).map_or(1 + 2 * cb.enchantment("multishot") as i32, |v| v as i32);
    let uses = of_item(What::AmmoUse, &cb, &ammo, 1.0, own).map_or(!(cb.enchantment("infinity") > 0 && ammo.info().name == "arrow") as i32, |v| v as i32);
    if n <= 0 || n == 1 && !(0..=1).contains(&uses) {
        return false;
    }
    let intangible = |s: &mut ItemStack| s.set_component("intangible_projectile", Tag::Compound(crate::nbt::Compound::new()));
    let mut copy = ammo.clone();
    intangible(&mut copy);
    if uses == 0 {
        intangible(&mut ammo);
    }
    let first = (0..=1).contains(&uses).then_some(&ammo);
    let list: Vec<Tag> = first.into_iter().chain((1..n).map(|_| &copy)).map(|s| Tag::Compound(s.to_template())).collect();
    let end = enchant_fx::charging_sounds(&cb).map(|own| own.end.as_ref().map(|h| h.id.as_str()));
    cb.set_component("charged_projectiles", Tag::List(10, list));
    m.set_item(s, cb);
    let pitch = 1.0 / (m.rng.float() * 0.5 + 1.0) + 0.2;
    // A sound at its feet, not its own: BDS 1.26.71 sends it (and the loading sounds) with no
    // entity type.
    let (java, bedrock) = match end {
        None => ("item.crossbow.loading_end", "crossbow.loading.end"),
        Some(Some(own)) => (own, ""),
        Some(None) => return true,
    };
    let source = m.b.sound_source(m);
    cx.push(Action::Sound { java, bedrock, pos: m.pos, volume: 1.0, pitch, source, mob: None, block: 0 });
    true
}

fn arrow_type(item: &ItemStack) -> u16 {
    if item.info().name == "spectral_arrow" { ty::SPECTRAL_ARROW } else { ty::ARROW }
}

/// `CrossbowAttackMob.performCrossbowAttack`: everything the crossbow holds flies at the
/// target (`CrossbowItem.performShooting` with a target: lobbed by a fifth of the distance,
/// less sure the easier the difficulty), and the crossbow wears.
pub fn perform_attack(m: &mut Mob, cx: &mut Cx, target: &Ent, power: f32) {
    if let Some(s) = hand(m) {
        let mut cb = m.equipment[s].clone();
        let loaded = charged(&cb);
        cb.remove_component("charged_projectiles");
        m.set_item(s, cb.clone());
        let uncertainty = (14 - cx.difficulty as i32 * 4) as f32;
        let spread = of_item(What::Spread, &cb, &cb, 0.0, &mut || m.rng.float()).map_or(10.0 * cb.enchantment("multishot") as f32, |v| v.max(0.0));
        let angles = pj::spread_angles(loaded.len(), spread);
        let shooter = pj::Shooter::of_mob(m);
        let up = super::motion::view_vector(m.pitch - 90.0, m.yaw);
        for (i, (stack, angle)) in loaded.into_iter().zip(angles).enumerate() {
            let rocket = stack.info().name == "firework_rocket";
            let mut shot = if rocket {
                // `CrossbowItem.createProjectile`: a rocket starts just below the eyes.
                let at = [m.pos[0], m.eye()[1] - 0.15_f32 as f64, m.pos[2]];
                pj::firework_shot(stack, at, Some((m.id, m.uuid, false)))
            } else {
                let mut a = pj::from_shooter(arrow_type(&stack), &shooter, stack, Some(cb.clone()));
                if let Some(p) = pj::proj_mut(&mut a) {
                    p.sound = "item.crossbow.hit";
                }
                a
            };
            let (xd, zd) = (target.pos[0] - m.pos[0], target.pos[2] - m.pos[2]);
            let dist = (xd * xd + zd * zd).sqrt();
            let third = target.pos[1] + (target.bb.max[1] - target.bb.min[1]) * 0.3333333333333333;
            let yd = third - shot.pos[1] + dist * 0.2_f32 as f64;
            pj::shoot(&mut shot, pj::crossbow_aim([xd, yd, zd], up, angle), power, uncertainty);
            cx.push(Action::Spawn(Spawned(Box::new(shot))));
            // `CrossbowItem.getShotPitch`.
            let pitch = if i == 0 { 1.0 } else { 1.0 / (m.rng.float() * 0.5 + 1.8) + if i & 1 == 1 { 0.63 } else { 0.43 } };
            // BDS 1.26.71: a pillager's shot is its own "shoot".
            let bedrock = if m.ty == ty::PILLAGER { "shoot" } else { "crossbow.shoot" };
            combat::mob_sound(m, cx, "item.crossbow.shoot", bedrock, 1.0, pitch);
            combat::damage_item(m, cx, s, if rocket { 3 } else { 1 });
            if m.equipment[s].is_empty() {
                break;
            }
        }
    }
    // `onCrossbowAttackPerformed`.
    m.no_action_time = 0;
}
