//! Movement sounds: `Entity.playStepSound` with every type override that only picks a sound
//! (Behavior::step_sound's default), swimming sounds, the amethyst chime and `nextStep`.

use super::super::types_gen::{base, id};
use super::super::{Action, Cx, Mob, combat};
use crate::data::blocks::{flag as bflag, registry};
use crate::data::sounds::block_sounds;

/// A step sound. Java plays `java`; Bedrock plays the entity's own "step" event, which falls
/// back to the stepped-on block's step sound for entities without one.
pub fn step(m: &Mob, java: &'static str, volume: f32, pitch: f32, state: u16) -> Action {
    let bedrock = match java {
        "entity.strider.step_lava" => "step_lava",
        "entity.camel.step_sand" | "entity.camel_husk.step_sand" => "step_sand",
        "entity.turtle.shamble_baby" => "step.baby",
        _ => "step",
    };
    Action::Sound { java, bedrock, pos: m.pos, volume, pitch, source: m.b.sound_source(m), mob: Some((m.ty, m.is_baby())), block: state }
}

fn tag_has(tag: &str, state: u16) -> bool {
    crate::data::items::tags().block(tag).is_some_and(|t| t.contains(registry().block_index(state)))
}

/// `Entity.getMovementEmission().emitsSounds()`: squids, silverfish, endermites, guardians,
/// breezes, bats, boats and minecarts only emit game events, shulkers nothing.
pub fn emits_sounds(ty: u16) -> bool {
    !super::super::types::get(ty).is_a(base::VEHICLEENTITY) && !matches!(ty, id::BAT | id::SQUID | id::GLOW_SQUID | id::SILVERFISH | id::ENDERMITE | id::GUARDIAN | id::ELDER_GUARDIAN | id::BREEZE | id::SHULKER)
}

/// `Entity.getMovementEmission().emitsEvents()`: what moves quietly enough that sculk
/// does not hear its steps (items, arrows, falling blocks, primed TNT, orbs, hooks).
pub fn emits_events(ty: u16) -> bool {
    !matches!(ty, id::SHULKER | id::ITEM | id::ARROW | id::SPECTRAL_ARROW | id::TRIDENT | id::FALLING_BLOCK | id::TNT | id::EXPERIENCE_ORB | id::FISHING_BOBBER | id::END_CRYSTAL)
}

/// `Entity.getMovementEmission().emitsAnything()`.
pub fn emits_anything(ty: u16) -> bool {
    ty != id::SHULKER
}

/// `Entity.nextStep`: the walked distance of the next step sound.
pub fn next_step(m: &Mob) -> f32 {
    match m.ty {
        id::TURTLE => m.move_dist + 0.15,
        id::STRIDER => m.move_dist + 0.6,
        id::WARDEN => m.move_dist + 0.55,
        _ => m.move_dist as i32 as f32 + 1.0,
    }
}

/// `Entity.playStepSound` (the stepped-on block's step sound).
pub fn block_step(m: &mut Mob, cx: &mut Cx, state: u16) {
    if let Some(s) = block_sounds(state).filter(|s| !s.step.is_empty()) {
        cx.push(step(m, s.step, s.volume * 0.15, s.pitch, state));
    }
}

/// `playStepSound` of every vanilla class without a Behavior of its own that changes it.
pub fn type_step_sound(m: &mut Mob, cx: &mut Cx, pos: [i32; 3], state: u16) {
    let t = super::super::types::get(m.ty);
    let own = super::super::types_gen::SOUNDS[m.ty as usize][3];
    let simple = |m: &Mob, java: &'static str, cx: &mut Cx| cx.push(step(m, java, 0.15, 1.0, state));
    match m.ty {
        // Fish, tadpoles, bees, allays, nautiluses and happy ghasts are silent.
        id::BEE | id::ALLAY | id::HAPPY_GHAST | id::NAUTILUS | id::ZOMBIE_NAUTILUS => {}
        _ if t.is_a(base::ABSTRACTFISH) => {}
        id::CAMEL | id::CAMEL_HUSK => {
            let sand = tag_has("camel_sand_step_sound_blocks", state);
            let (java, volume) = match (m.ty == id::CAMEL, sand) {
                (true, true) => ("entity.camel.step_sand", 1.0),
                (true, false) => ("entity.camel.step", 1.0),
                (false, true) => ("entity.camel_husk.step_sand", 0.4),
                (false, false) => ("entity.camel_husk.step", 0.4),
            };
            cx.push(step(m, java, volume, 1.0, state));
        }
        id::IRON_GOLEM | id::COPPER_GOLEM => cx.push(step(m, own, 1.0, 1.0, state)),
        // Bedrock clients play these by themselves.
        id::WARDEN => combat::mob_sound(m, cx, own, "", 10.0, 1.0),
        id::STRIDER => {
            let java = if m.in_lava() { "entity.strider.step_lava" } else { "entity.strider.step" };
            cx.push(step(m, java, 1.0, 1.0, state));
        }
        id::TURTLE => {
            let java = if m.is_baby() { "entity.turtle.shamble_baby" } else { "entity.turtle.shamble" };
            simple(m, java, cx);
        }
        id::LLAMA | id::TRADER_LLAMA => simple(m, "entity.llama.step", cx),
        _ if t.is_a(base::ABSTRACTHORSE) => horse_step(m, cx, pos, state),
        id::MOOSHROOM => simple(m, "entity.cow.step", cx),
        id::CAVE_SPIDER => simple(m, "entity.spider.step", cx),
        _ if !own.is_empty() => simple(m, own, cx),
        _ if t.is_a(base::ZOMBIE) => simple(m, "entity.zombie.step", cx),
        _ => block_step(m, cx, state),
    }
}

/// `AbstractHorse.playStepSound` for a horse nobody rides (riding comes later).
fn horse_step(m: &mut Mob, cx: &mut Cx, pos: [i32; 3], state: u16) {
    if registry().info(state).has(bflag::LIQUID) {
        return;
    }
    let above = cx.view.block(pos[0], pos[1] + 1, pos[2]);
    let on = if registry().block_of(above).name == "snow" { above } else { state };
    let s = block_sounds(on);
    let (volume, pitch) = s.map_or((1.0, 1.0), |s| (s.volume, s.pitch));
    let java = if s.is_some_and(|s| s.wooden()) {
        "entity.horse.step_wood"
    } else if m.is_baby() {
        "entity.baby_horse.step"
    } else {
        "entity.horse.step"
    };
    cx.push(step(m, java, volume * 0.15, pitch, on));
}

/// `Entity.waterSwimSound` (with the type's `getSwimSound` and `playSwimSound`).
pub fn swim_sound(m: &mut Mob, cx: &mut Cx) {
    let v = m.vel;
    let speed = (((v[0] * v[0] * 0.2 + v[1] * v[1] + v[2] * v[2] * 0.2) as f32).sqrt() * 0.35).min(1.0);
    let t = super::super::types::get(m.ty);
    let (java, volume) = match m.ty {
        id::DOLPHIN => ("entity.dolphin.swim", speed),
        id::AXOLOTL => ("entity.axolotl.swim", speed),
        id::NAUTILUS => (if m.is_baby() { "entity.baby_nautilus.swim" } else { "entity.nautilus.swim" }, speed),
        id::ZOMBIE_NAUTILUS => ("entity.zombie_nautilus.swim", speed),
        id::TURTLE => ("entity.turtle.swim", speed * 1.5),
        id::DROWNED => ("entity.drowned.swim", speed),
        id::HOGLIN => ("entity.hostile.swim", speed),
        id::SKELETON_HORSE => super::horse::skeleton_swim(m, speed),
        _ if t.is_a(base::ABSTRACTFISH) => ("entity.fish.swim", speed),
        _ if t.is_a(base::MONSTER) => ("entity.hostile.swim", speed),
        _ => ("entity.generic.swim", speed),
    };
    let pitch = 1.0 + (m.rng.float() - m.rng.float()) * 0.4;
    cx.push(Action::Sound { java, bedrock: "swim", pos: m.pos, volume, pitch, source: m.b.sound_source(m), mob: Some((m.ty, m.is_baby())), block: 0 });
}

/// `Entity.walkingStepSound`'s amethyst chime: on a crystal sound block, at most once a second,
/// louder and higher the longer the mob keeps walking on them.
pub fn amethyst_chime(m: &mut Mob, cx: &mut Cx, state: u16) {
    if !tag_has("crystal_sound_blocks", state) || (m.age as i64) < m.last_crystal_tick as i64 + 20 {
        return;
    }
    m.crystal_intensity *= 0.997f64.powf((m.age as i64 - m.last_crystal_tick as i64) as f64) as f32;
    m.crystal_intensity = (m.crystal_intensity + 0.07).min(1.0);
    let pitch = 0.5 + m.crystal_intensity * m.rng.float() * 1.2;
    let volume = 0.1 + m.crystal_intensity * 1.2;
    cx.push(Action::Sound {
        java: "block.amethyst_block.chime",
        bedrock: "",
        pos: m.pos,
        volume,
        pitch,
        source: m.b.sound_source(m),
        mob: Some((m.ty, m.is_baby())),
        block: 0,
    });
    m.last_crystal_tick = m.age as i32;
}
