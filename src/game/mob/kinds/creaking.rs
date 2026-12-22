//! Creakings (vanilla `Creaking`, `CreakingAi`): they walk up to players and hit them, but
//! stand still, whatever pushes them, while a player looks at them.
//!
//! A creaking that a creaking heart sent out (sim/creaking_heart.rs) remembers that block as
//! its home and can't be hurt: a blow only makes it sway, and the heart bleeds resin. It
//! falls apart when its heart breaks or lets go of it.

use super::super::blocks::PathType;
use super::super::brain::animal::swim_if;
use super::super::brain::{self, Activity, Brain, Mem, Status, sense, tasks};
use super::super::data::Value;
use super::super::types_gen::meta;
use super::super::{Action, Cx, Damage, HitSound, Mob, OnHit, combat, goals, types};
use super::enderman::{GAZE_DISGUISE, looking_at_me};
use super::{Behavior, Kind};
use crate::game::gameevent::GameEvent;
use crate::nbt::{Compound, Tag};

pub struct Creaking;

pub static CREAKING: Creaking = Creaking;

/// How long a sway lasts, and the twitching of one whose heart broke.
const SWAY_TICKS: i32 = 8;
const TWITCH_TICKS: u16 = 45;
/// `ACTIVATION_RANGE_SQ`: a look from further off does not wake it.
const WAKES_WITHIN: f64 = 144.0;
/// `Synced.lifetime` in the tick before it crumbles.
pub const CRUMBLES: i32 = 7;

#[derive(Clone, Debug, Default)]
pub struct State {
    /// What is left of a sway; nothing makes it sway again before that.
    sway: i32,
    /// How many times in a row its heart found a player's head inside it.
    stuck: i32,
}

/// What a creaking needs of its heart or the players around (`Action::Creaking`).
#[derive(Clone, Copy, Debug)]
pub enum Ask {
    /// Does the heart at `home` still protect it?
    Protected { home: [i32; 3] },
    /// A blow made it sway; `by_player` ones hurt the heart.
    Swayed { home: [i32; 3], by_player: bool },
    /// It falls apart: the bits of wood of a box this wide and high around `centre`.
    Crumbles { centre: [f64; 3], size: [f64; 2] },
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Creaking(_)) {
        m.kind = Kind::Creaking(State::default());
    }
    let Kind::Creaking(s) = &mut m.kind else { unreachable!() };
    s
}

pub fn can_move(m: &Mob) -> bool {
    m.data.get(meta::CREAKING_CAN_MOVE).as_bool()
}

pub fn active(m: &Mob) -> bool {
    m.data.get(meta::CREAKING_IS_ACTIVE).as_bool()
}

fn tearing_down(m: &Mob) -> bool {
    m.data.get(meta::CREAKING_IS_TEARING_DOWN).as_bool()
}

/// The creaking heart it belongs to.
pub fn home(m: &Mob) -> Option<[i32; 3]> {
    match m.data.get(meta::CREAKING_HOME_POS) {
        Value::Pos(p) => *p,
        _ => None,
    }
}

/// `setTransient`: it belongs to the heart at `pos` and walks through anything but walls.
pub fn set_home(m: &mut Mob, pos: [i32; 3]) {
    m.data.set(meta::CREAKING_HOME_POS, Value::Pos(Some(pos)));
    m.ai.set_malus(PathType::Damaging, 8.0);
    m.ai.set_malus(PathType::PowderSnow, 8.0);
    m.ai.set_malus(PathType::Lava, 8.0);
    m.ai.set_malus(PathType::Fire, 0.0);
    m.ai.set_malus(PathType::FireInNeighbor, 0.0);
}

fn act(m: &Mob, cx: &mut Cx) {
    cx.push(Action::GameEvent { event: GameEvent::EntityAction, pos: m.pos, by: Some(m.id), state: None });
}

fn set_active(m: &mut Mob, cx: &mut Cx, on: bool) {
    act(m, cx);
    let (java, bedrock) = if on { ("entity.creaking.activate", "activate") } else { ("entity.creaking.deactivate", "deactivate") };
    combat::make_sound(m, cx, java, bedrock);
    m.data.set_bool(meta::CREAKING_IS_ACTIVE, on);
}

/// `deactivate`.
fn calm_down(m: &mut Mob, cx: &mut Cx) {
    m.ai.mind.erase(Mem::AttackTarget);
    set_active(m, cx, false);
}

/// `checkCanMove`: not while a player it may attack looks at it. The first look from
/// nearby wakes it, and it calms down when there is nobody left to attack.
fn check_can_move(m: &mut Mob, cx: &mut Cx) -> bool {
    let awake = active(m);
    let (y, eye) = (m.pos[1], m.eye()[1]);
    let heights = [eye, y + 0.5 * m.scale() as f64, (eye + y) / 2.0];
    let mut prey = false;
    for id in m.ai.mind.entities(Mem::NearestPlayers).to_vec() {
        let Some(p) = cx.scene.get(id) else { continue };
        if !tasks::can_attack(m, cx, p) || goals::allied(m, cx.scene, p) {
            continue;
        }
        prey = true;
        if awake && GAZE_DISGUISE.has(p.armor[3]) || !looking_at_me(m, cx, p, 0.5, false, true, &heights) {
            continue;
        }
        if awake {
            return false;
        }
        if m.dist_sqr(p.pos) < WAKES_WITHIN {
            m.ai.mind.set(Mem::AttackTarget, brain::Val::Entity(id));
            set_active(m, cx, true);
            return false;
        }
    }
    if !prey && awake {
        calm_down(m, cx);
    }
    true
}

/// `playerIsStuckInYou`, asked by its heart now and then: a player's head was inside it the
/// last five times.
pub fn holds_player(m: &mut Mob, cx: &Cx) -> bool {
    let bb = m.bb();
    let inside = m.ai.mind.entities(Mem::NearestPlayers).iter().filter_map(|&id| cx.scene.get(id)).any(|p| {
        // `AABB.contains`: the upper sides don't count.
        let e = p.eye();
        (0..3).all(|a| e[a] >= bb.min[a] && e[a] < bb.max[a])
    });
    let s = st(m);
    s.stuck = if inside { s.stuck + 1 } else { 0 };
    s.stuck > 4
}

/// `tearDown`: it falls apart at once.
pub fn tear_down(m: &mut Mob, cx: &mut Cx) {
    let size = [m.width(), m.height()];
    let centre = [m.pos[0], m.pos[1] + size[1] / 2.0, m.pos[2]];
    cx.push(Action::Creaking { id: m.id, ask: Ask::Crumbles { centre, size } });
    combat::make_sound(m, cx, "entity.creaking.death", "death");
    m.removed = true;
}

/// Its heart broke by `d` (`creakingDeathEffects`): it twitches for a while, then falls apart.
pub fn heart_broken(m: &mut Mob, cx: &mut Cx, d: Damage) {
    m.data.set_bool(meta::CREAKING_IS_TEARING_DOWN, true);
    combat::blame(m, cx, &d);
    combat::die(m, cx, d);
    combat::make_sound(m, cx, "entity.creaking.twitch", "");
    m.set_health(0.0);
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.sensor(sense::NearestLiving).sensor(sense::Players);
    b.activity(Activity::Core, 0, vec![swim_if(0.8, can_move), tasks::look_at_target_sink(45, 90), tasks::move_to_target_sink()]);
    b.activity(
        Activity::Idle,
        10,
        vec![
            tasks::start_attacking_if(|m, _| active(m), |m, _| m.ai.mind.entity(Mem::NearestVisibleAttackablePlayer)),
            tasks::look_at_entity_sometimes(8.0, (30, 60)),
            brain::run_one(vec![(tasks::random_stroll(0.3), 2), (tasks::walk_to_look_target_if(|_| true, |_| 0.3, 3), 2), (brain::do_nothing(30, 60), 1)]),
        ],
    );
    let lost = |m: &mut Mob, cx: &Cx, t: &super::super::scene::Ent| {
        !m.ai.mind.entities(Mem::NearestVisibleAttackablePlayers).contains(&t.id) || !tasks::can_attack(m, cx, t)
    };
    b.activity_if(
        Activity::Fight,
        10,
        vec![
            tasks::walk_to_attack_target_if_out_of_reach(|_| 1.0),
            tasks::melee_attack_if(can_move, 40),
            tasks::stop_attacking_if_target_invalid_with(lost, |_, _, _| {}, true),
        ],
        &[(Mem::AttackTarget, Status::Present)],
    );
    b.install(m);
    m.ai.mind.use_default_activity();
}

impl Behavior for Creaking {
    fn create(&self, m: &mut Mob) {
        m.xp_reward = 0;
        m.ai.nav.can_float = true;
        m.ai.nav.can_pass_doors = true;
        m.data.set_bool(meta::CREAKING_CAN_MOVE, true);
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        make_brain(m);
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        if can_move(m) {
            m.ai.mind.set_activity_to_first_valid(&[Activity::Fight, Activity::Idle]);
        } else {
            m.ai.mind.use_default_activity();
        }
        brain::sync_target(m, cx);
        m.data.set_attack_pose(0, false, m.target.unwrap_or(0));
    }
    /// Its heart may have let go of it, or be gone.
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if let Some(home) = home(m).filter(|_| m.alive()) {
            cx.push(Action::Creaking { id: m.id, ask: Ask::Protected { home } });
        }
    }
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        let s = st(m);
        s.sway = (s.sway - 1).max(0);
        // Bedrock's creaking_swaying_ticks: 1 to 6, then 0.
        let shown = (SWAY_TICKS - s.sway) % SWAY_TICKS;
        m.data.set_lifetime(if shown < CRUMBLES { shown } else { 0 });
        let was_active = active(m);
        let moves = check_can_move(m, cx);
        if moves != can_move(m) {
            act(m, cx);
            if moves {
                combat::make_sound(m, cx, "entity.creaking.unfreeze", if active(m) { "unfreeze" } else { "" });
            } else {
                m.ai.nav.stop();
                (m.xxa, m.yya, m.zza) = (0.0, 0.0, 0.0);
                m.vel = [0.0; 3];
                // Bedrock's own creakings wake without this one.
                combat::make_sound(m, cx, "entity.creaking.freeze", if was_active { "freeze" } else { "" });
            }
            m.data.set_bool(meta::CREAKING_CAN_MOVE, moves);
        }
    }

    // ----- standing still -----
    fn frozen(&self, m: &Mob) -> bool {
        !can_move(m)
    }
    fn turns_body(&self, m: &Mob) -> bool {
        can_move(m)
    }
    fn pushable(&self, m: &Mob) -> bool {
        can_move(m)
    }
    fn takes_knockback(&self, m: &Mob) -> bool {
        can_move(m)
    }
    fn walk_target_value(&self, _m: &Mob, _cx: &Cx, _p: [i32; 3]) -> f32 {
        0.0
    }
    fn path_home(&self, m: &Mob) -> Option<[i32; 3]> {
        home(m)
    }

    // ----- fighting -----
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        cx.push(Action::EntityEvent { id: m.id, event: 4 });
        // `playAttackSound`
        let sound = (!m.silent).then(|| HitSound {
            java: "entity.creaking.attack",
            bedrock: "attack",
            pos: m.pos,
            volume: 1.0,
            pitch: combat::voice_pitch(m),
            source: 5,
            mob: Some((m.ty, false)),
        });
        combat::do_hurt_target_then(m, cx, target, OnHit { sound, ..Default::default() });
    }
    /// One that has a heart only sways, and tells the heart.
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> Option<bool> {
        let home = home(m).filter(|_| !d.kind.bypasses_invulnerability())?;
        if combat::invulnerable_to_source(m, cx, &d) || st(m).sway > 0 || m.health <= 0.0 {
            return Some(false);
        }
        combat::blame(m, cx, &d);
        let by_player = m.last_hurt_by_player.is_some_and(|(id, _)| cx.scene.get(id).is_some());
        // (A projectile may be gone already.)
        let blow = d.direct.is_some_and(|e| match cx.scene.get(e) {
            Some(e) => e.living() || super::super::projectile::class(e.ty).is_some(),
            None => d.kind.is_projectile(),
        });
        if !blow && !by_player {
            return Some(false);
        }
        st(m).sway = SWAY_TICKS;
        cx.push(Action::EntityEvent { id: m.id, event: 66 });
        act(m, cx);
        cx.push(Action::Creaking { id: m.id, ask: Ask::Swayed { home, by_player } });
        Some(true)
    }
    fn fire_immune(&self, m: &Mob) -> bool {
        home(m).is_some() || m.t.has(types::MobType::FIRE_IMMUNE)
    }
    fn crumbles(&self, m: &Mob) -> bool {
        tearing_down(m)
    }
    fn tick_death(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        if home(m).is_none() || !tearing_down(m) {
            return false;
        }
        m.death_time += 1;
        if m.death_time == TWITCH_TICKS {
            m.data.set_lifetime(CRUMBLES);
        }
        if m.death_time > TWITCH_TICKS && !m.removed {
            tear_down(m, cx);
        }
        true
    }

    // ----- sounds -----
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if active(m) { ("", "") } else { ("entity.creaking.ambient", "ambient") }
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        if home(m).is_some() { ("entity.creaking.sway", "") } else { ("entity.hostile.hurt", "") }
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, _pos: [i32; 3], _state: u16) {
        combat::mob_sound(m, cx, "entity.creaking.step", "step", 0.15, 1.0);
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        if let Some(p) = home(m) {
            c.insert("home_pos", Tag::IntArray(p.to_vec()));
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        if let Some(Tag::IntArray(p)) = c.get("home_pos")
            && let [x, y, z] = p[..]
        {
            set_home(m, [x, y, z]);
        }
    }
}
