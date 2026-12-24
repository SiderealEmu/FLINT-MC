//! `Panda`: two genes decide its character (lazy, worried, playful, brown, weak, aggressive
//! or normal). It sits down to eat bamboo, rolls, sneezes, lies on its back, and breeds only
//! where bamboo grows.

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, adjusted, flag, reduced};
use super::super::goals::animal::{Breed, FollowParent, Tempt};
use super::super::goals::basic::{Float, Panic, PanicCause, RandomLookAround, RandomStroll};
use super::super::goals::combat::{AvoidEntity, MeleeAttack};
use super::super::goals::target::HurtByTarget;
use super::super::goals::{Targeting, nav, nav_of};
use super::super::nav::{MoveKind, look_at, standard_move};
use super::super::scene::{Ent, ItemEnt};
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{attr, base, id as ty, meta};
use super::super::{Action, Cx, DEG, Damage, HitSound, Mob, OnHit, SpawnReason, combat, cos, motion, sin, slot, types};
use super::animal::{ItemTag, age_up, ageable_interact, baby_dims, can_age_up, drop_gift, set_in_love, speed_up_seconds, use_item};
use super::{Behavior, Interact, Kind};
use crate::data::blocks::{flag as bflag, registry};
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

static PANDA_FOOD: ItemTag = ItemTag::new("panda_food");
static EATS_FROM_GROUND: ItemTag = ItemTag::new("panda_eats_from_ground");

const SNEEZE: u8 = 2;
const ROLL: u8 = 4;
const SIT: u8 = 8;
const ON_BACK: u8 = 16;

/// `Panda.Gene`, by id.
const GENES: [&str; 7] = ["normal", "lazy", "worried", "playful", "brown", "weak", "aggressive"];
const LAZY: i8 = 1;
const WORRIED: i8 = 2;
const PLAYFUL: i8 = 3;
const BROWN: i8 = 4;
const WEAK: i8 = 5;
const AGGRESSIVE: i8 = 6;

pub struct Panda;
pub static PANDA: Panda = Panda;

#[derive(Clone, Debug, Default)]
pub struct State {
    /// A player calmed it with bamboo, or it bit back once: enough of the fight.
    got_bamboo: bool,
    did_bite: bool,
    roll_counter: i32,
    roll: [f64; 2],
    /// Whom it looks at (`PandaLookAtPlayerGoal.lookAt`), which breeding without bamboo sets.
    look_at: Option<i32>,
    /// `PandaBreedGoal.unhappyCooldown` (age).
    unhappy_cooldown: i32,
    /// A thunderstorm rages (as of this tick): worried pandas hide their faces.
    thunder: bool,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Panda(_)) {
        m.kind = Kind::Panda(State::default());
    }
    match &mut m.kind {
        Kind::Panda(s) => s,
        _ => unreachable!(),
    }
}

fn has(m: &Mob, f: u8) -> bool {
    m.data.flag(meta::PANDA_ID_FLAGS, f)
}
fn set(m: &mut Mob, f: u8, on: bool) {
    m.data.set_flag(meta::PANDA_ID_FLAGS, f, on);
}
fn eating(m: &Mob) -> bool {
    m.data.int(meta::PANDA_EAT_COUNTER) > 0
}
fn eat(m: &mut Mob, on: bool) {
    m.data.set_int(meta::PANDA_EAT_COUNTER, on as i32);
}
fn held(m: &Mob) -> &ItemStack {
    &m.equipment[slot::MAINHAND]
}

fn genes(m: &Mob) -> (i8, i8) {
    (m.data.byte(meta::PANDA_MAIN_GENE) as i8, m.data.byte(meta::PANDA_HIDDEN_GENE) as i8)
}
fn set_genes(m: &mut Mob, main: i8, hidden: i8) {
    m.data.set_byte(meta::PANDA_MAIN_GENE, main as _);
    m.data.set_byte(meta::PANDA_HIDDEN_GENE, hidden as _);
}

/// `Gene.getVariantFromGenes`: brown and weak show only when both genes agree.
pub fn variant_of(main: i8, hidden: i8) -> i8 {
    if matches!(main, BROWN | WEAK) && main != hidden { 0 } else { main }
}
fn variant(m: &Mob) -> i8 {
    let (a, b) = genes(m);
    variant_of(a, b)
}

/// `Gene.getRandom`.
fn random_gene(m: &mut Mob) -> i8 {
    match m.rng.int(16) {
        0 => LAZY,
        1 => WORRIED,
        2 => PLAYFUL,
        4 => AGGRESSIVE,
        n if n < 9 => WEAK,
        n if n < 11 => BROWN,
        _ => 0,
    }
}

/// `setAttributes`: weak pandas have half the health, lazy ones half the speed.
fn set_attributes(m: &mut Mob) {
    match variant(m) {
        WEAK => {
            m.attrs.set_base(attr::MAX_HEALTH, 10.0);
            m.health = m.health.min(m.max_health());
        }
        LAZY => m.attrs.set_base(attr::MOVEMENT_SPEED, 0.07_f32 as f64),
        _ => {}
    }
}

fn scared(m: &Mob) -> bool {
    variant(m) == WORRIED && matches!(&m.kind, Kind::Panda(s) if s.thunder)
}

/// `canPerformAction`.
fn can_act(m: &Mob) -> bool {
    !has(m, ON_BACK | ROLL | SIT) && !scared(m) && !eating(m)
}

/// `canPickUpAndEat`.
fn edible(i: &ItemEnt) -> bool {
    !i.delayed && EATS_FROM_GROUND.has(i.stack.id)
}

fn try_to_sit(m: &mut Mob) {
    if !m.in_water() {
        m.zza = 0.0;
        nav_of(m).stop();
        set(m, SIT, true);
    }
}

fn panda_food(item: u16) -> bool {
    PANDA_FOOD.has(item)
}
fn player(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.player && !e.has(Ent::SPECTATOR)
}
fn monster(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    !e.player && types::get(e.ty).is_a(base::MONSTER)
}

fn nearest_player(m: &mut Mob, cx: &Cx, range: f64, from: [f64; 3]) -> Option<i32> {
    let cond = Targeting::non_combat().range(range);
    let mut best: Option<(f64, i32)> = None;
    for p in cx.scene.players() {
        let d = p.dist_sqr(from);
        if best.is_none_or(|(b, _)| d < b) && cond.test(m, cx, p) {
            best = Some((d, p.id));
        }
    }
    best.map(|b| b.1)
}

/// `PandaBreedGoal.canFindBamboo`.
fn bamboo_near(m: &Mob, cx: &Cx) -> bool {
    let b = m.block_pos();
    // The rings vanilla walks cover seven blocks each way, three high.
    (0..3).any(|y| (-7..=7).any(|x| (-7..=7).any(|z| registry().block_of(cx.view.block(b[0] + x, b[1] + y, b[2] + z)).name == "bamboo")))
}

/// `PandaBreedGoal.canUse` once it has a partner: with no bamboo around it only complains.
fn may_breed(m: &mut Mob, cx: &mut Cx) -> bool {
    if m.data.int(meta::PANDA_UNHAPPY_COUNTER) != 0 {
        return false;
    }
    if bamboo_near(m, cx) {
        return true;
    }
    if st(m).unhappy_cooldown <= m.age as i32 {
        m.data.set_int(meta::PANDA_UNHAPPY_COUNTER, 32);
        st(m).unhappy_cooldown = m.age as i32 + 600;
        let from = m.pos;
        let p = nearest_player(m, cx, 8.0, from);
        st(m).look_at = p;
    }
    false
}

fn sound(m: &Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str) {
    combat::mob_sound(m, cx, java, bedrock, 1.0, 1.0);
}

/// `afterSneeze`: every grown panda within ten blocks jumps with fright.
fn after_sneeze(m: &mut Mob, cx: &mut Cx) {
    sound(m, cx, "entity.panda.sneeze", "sneeze");
    let area = m.bb().inflate(10.0, 10.0, 10.0);
    let near: Vec<i32> = cx.scene.near_of(&area, Kinds::One(ty::PANDA)).filter(|e| e.ty == ty::PANDA && !e.player && !e.has(Ent::BABY) && e.bb.intersects(&area)).map(|e| e.id).collect();
    for id in near {
        cx.push(Action::Tell {
            id,
            about: m.id,
            f: |m, cx, _| {
                if m.on_ground && !m.in_water() && can_act(m) {
                    motion::jump_from_ground(m, cx);
                }
            },
        });
    }
    if cx.mob_drops {
        drop_gift(m, cx, "gameplay/panda_sneeze");
    }
}

/// `handleRoll`: over it goes, with a small hop at each turn.
fn roll(m: &mut Mob) {
    st(m).roll_counter += 1;
    let n = st(m).roll_counter;
    if n > 32 {
        set(m, ROLL, false);
        return;
    }
    let v = m.vel;
    if n == 1 {
        let a = m.yaw * DEG;
        let f = if m.is_baby() { 0.1_f32 } else { 0.2 };
        let d = [v[0] + (-sin(a) * f) as f64, v[2] + (cos(a) * f) as f64];
        st(m).roll = d;
        m.vel = [d[0], 0.27, d[1]];
    } else if !matches!(n, 7 | 15 | 23) {
        let d = st(m).roll;
        m.vel = [d[0], v[1], d[1]];
    } else {
        m.vel = [0.0, if m.on_ground { 0.27 } else { v[1] }, 0.0];
    }
}

/// `handleEating`: sitting with bamboo (or cake) in its paws, it eats for a few seconds.
fn handle_eating(m: &mut Mob, cx: &mut Cx) {
    if !eating(m) && has(m, SIT) && !scared(m) && !held(m).is_empty() && m.rng.int(80) == 1 {
        eat(m, true);
    } else if held(m).is_empty() || !has(m, SIT) {
        eat(m, false);
    }
    if !eating(m) {
        return;
    }
    let n = m.data.int(meta::PANDA_EAT_COUNTER);
    if n % 5 == 0 {
        let volume = 0.5 + 0.5 * m.rng.int(2) as f32;
        let pitch = (m.rng.float() - m.rng.float()) * 0.2 + 1.0;
        combat::mob_sound(m, cx, "entity.panda.eat", "", volume, pitch);
        // (Bedrock's crumbs crunch by themselves.)
        cx.push(Action::Fed { id: m.id, item: held(m).with_count(1), grows: false });
    }
    if n > 80 && m.rng.int(20) == 1 {
        if n > 100 && EATS_FROM_GROUND.has(held(m).id) {
            m.set_item(slot::MAINHAND, ItemStack::EMPTY);
            cx.push(Action::GameEvent { event: GameEvent::Eat, pos: m.pos, by: Some(m.id), state: None });
            set(m, SIT, false);
        }
        eat(m, false);
        return;
    }
    m.data.set_int(meta::PANDA_EAT_COUNTER, n + 1);
}

impl Behavior for Panda {
    fn create(&self, m: &mut Mob) {
        st(m);
        m.ai.mover.kind = MoveKind::Custom;
        m.can_pick_up_loot = true;
    }
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(2, Panic::with_cause(2.0, PanicCause::Environmental).until(|m| has(m, SIT)));
        m.ai.goals.add(2, Breed::new(1.0).only_if(may_breed));
        m.ai.goals.add(3, MeleeAttack::new(1.2_f32 as f64, true).start_if(can_act));
        m.ai.goals.add(4, Tempt::new(1.0, panda_food, false));
        m.ai.goals.add(6, AvoidEntity::new(player, 8.0, 2.0, 2.0).only(Kinds::One(ty::PLAYER)).start_if(|m| variant(m) == WORRIED && can_act(m)));
        m.ai.goals.add(6, AvoidEntity::new(monster, 4.0, 2.0, 2.0).only(Kinds::Is(base::MONSTER)).start_if(|m| variant(m) == WORRIED && can_act(m)));
        m.ai.goals.add(7, Sit { cooldown: 0 });
        m.ai.goals.add(8, LieOnBack { cooldown: 0 });
        m.ai.goals.add(8, Sneeze);
        m.ai.goals.add(9, Look { time: 0 });
        m.ai.goals.add(10, RandomLookAround::new());
        m.ai.goals.add(12, Roll);
        m.ai.goals.add(13, FollowParent::new(1.25));
        m.ai.goals.add(14, RandomStroll::avoiding_water(1.0));
        m.ai.targets.add(1, PandaHurtBy(HurtByTarget::new().alert_others().alert_only(|o| o.has(Ent::HOT_TEMPERED))));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        let main = random_gene(m);
        let hidden = random_gene(m);
        set_genes(m, main, hidden);
        set_attributes(m);
        if !group.started {
            *group = Group::ageable(true, 0.2);
        }
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.65, 0.625, 0.28125))
    }
    fn scene_flags(&self, m: &Mob) -> u64 {
        if variant(m) == AGGRESSIVE { Ent::HOT_TEMPERED } else { 0 }
    }

    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        st(m).thunder = cx.thundering;
    }
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if can_act(m) {
            standard_move(m, cx);
        }
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if variant(m) == WORRIED {
            if cx.thundering && !m.in_water() {
                set(m, SIT, true);
                eat(m, false);
            } else if !eating(m) {
                set(m, SIT, false);
            }
        }
        let target = m.target.and_then(|id| cx.scene.get(id));
        if target.is_none() {
            let s = st(m);
            s.got_bamboo = false;
            s.did_bite = false;
        }
        let unhappy = m.data.int(meta::PANDA_UNHAPPY_COUNTER);
        if unhappy > 0 {
            if let Some(t) = target {
                m.look_at_entity(t, 90.0, 90.0);
            }
            if matches!(unhappy, 29 | 14) {
                sound(m, cx, "entity.panda.cant_breed", "cant_breed");
            }
            m.data.set_int(meta::PANDA_UNHAPPY_COUNTER, unhappy - 1);
        }
        if has(m, SNEEZE) {
            let n = m.data.int(meta::PANDA_SNEEZE_COUNTER) + 1;
            m.data.set_int(meta::PANDA_SNEEZE_COUNTER, n);
            if n > 20 {
                set(m, SNEEZE, false);
                m.data.set_int(meta::PANDA_SNEEZE_COUNTER, 0);
                after_sneeze(m, cx);
            } else if n == 1 {
                sound(m, cx, "entity.panda.pre_sneeze", "presneeze");
            }
        }
        if has(m, ROLL) {
            roll(m);
        } else {
            st(m).roll_counter = 0;
        }
        if has(m, SIT) {
            m.pitch = 0.0;
        }
        handle_eating(m, cx);
        // updateSitAmount and updateOnBackAnimation, for Bedrock.
        let [sit, lie] = m.data.get_recline();
        let step = |v: u8, on: bool| if on { (v + 1).min(7) } else { v.saturating_sub(1) };
        let next = [step(sit, has(m, SIT)), step(lie, has(m, ON_BACK))];
        m.data.set_recline(next);
    }
    fn hurt_server(&self, m: &mut Mob, _cx: &mut Cx, _d: Damage, _amount: f32) -> Option<bool> {
        set(m, SIT, false);
        None
    }
    /// All but the aggressive ones bite once and leave it at that.
    fn do_hurt_target(&self, m: &mut Mob, cx: &mut Cx, target: i32) {
        if variant(m) != AGGRESSIVE {
            st(m).did_bite = true;
        }
        let sound = (!m.silent).then(|| HitSound {
            java: "entity.panda.bite",
            bedrock: "attack",
            pos: m.pos,
            volume: 1.0,
            pitch: 1.0,
            source: self.sound_source(m),
            mob: Some((m.ty, m.is_baby())),
        });
        combat::do_hurt_target_then(m, cx, target, OnHit { sound, ..Default::default() });
    }

    // ----- items -----
    fn wants_to_pick_up(&self, m: &Mob, _cx: &Cx, item: &ItemStack) -> bool {
        held(m).is_empty() && EATS_FROM_GROUND.has(item.id)
    }
    /// `pickUpItem`: the whole stack, which it drops when it dies.
    fn pick_up_item(&self, m: &mut Mob, cx: &mut Cx, stack: &mut ItemStack) {
        if self.wants_to_pick_up(m, cx, stack) {
            let all = std::mem::replace(stack, ItemStack::EMPTY);
            m.set_item(slot::MAINHAND, all);
            m.drop_chances[slot::MAINHAND] = 2.0;
        }
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        panda_food(item.id)
    }
    /// `mobInteract`: bamboo calms it, makes it fall in love, or gives it something to eat.
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if scared(m) {
            return Interact::Pass;
        }
        if has(m, ON_BACK) {
            set(m, ON_BACK, false);
            return Interact::Success;
        }
        if item.is_empty() || !self.is_food(m, item) {
            return if m.is_baby() { ageable_interact(m, cx, player, item) } else { Interact::Pass };
        }
        if m.target.is_some() {
            st(m).got_bamboo = true;
        }
        if can_age_up(m) {
            let age = m.baby_age;
            age_up(m, speed_up_seconds(-age), true);
        } else if m.is_baby() {
            return Interact::Pass;
        } else if m.baby_age == 0 && self.can_fall_in_love(m) {
            set_in_love(m, cx, Some(player.uuid));
        } else {
            if has(m, SIT) || m.in_water() {
                return Interact::Pass;
            }
            try_to_sit(m);
            eat(m, true);
            let old = held(m).clone();
            if !player.has(Ent::CREATIVE) {
                combat::drop_item(m, cx, old);
            }
            m.set_item(slot::MAINHAND, ItemStack::new(item.id, 1));
        }
        Interact::Consume(use_item(item, player))
    }

    /// `setGeneFromParents`: one gene from each parent, and one in 32 changes.
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        let one = |m: &mut Mob, g: (i8, i8)| if m.rng.bool() { g.0 } else { g.1 };
        let (mine, theirs) = (genes(a), b.map(genes));
        let (mut main, mut hidden) = match theirs {
            None if a.rng.bool() => (one(a, mine), random_gene(a)),
            None => (random_gene(a), one(a, mine)),
            Some(t) if a.rng.bool() => (one(a, mine), one(a, t)),
            Some(t) => (one(a, t), one(a, mine)),
        };
        if a.rng.int(32) == 0 {
            main = random_gene(a);
        }
        if a.rng.int(32) == 0 {
            hidden = random_gene(a);
        }
        set_genes(&mut c, main, hidden);
        set_attributes(&mut c);
        Some(c)
    }

    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        match variant(m) {
            AGGRESSIVE => ("entity.panda.aggressive_ambient", "ambient.aggressive"),
            WORRIED => ("entity.panda.worried_ambient", "ambient.worried"),
            _ => ("entity.panda.ambient", "ambient"),
        }
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let (main, hidden) = genes(m);
        let name = |g: i8| Tag::String(GENES[(g as usize).min(6)].into());
        c.insert("MainGene", name(main));
        c.insert("HiddenGene", name(hidden));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        let gene = |k: &str| c.str(k).and_then(|n| GENES.iter().position(|g| *g == n)).unwrap_or(0) as i8;
        set_genes(m, gene("MainGene"), gene("HiddenGene"));
    }
}

// ----- goals -----

/// `PandaHurtByTargetGoal`: over as soon as it got bamboo or bit back.
#[derive(Clone)]
struct PandaHurtBy(HurtByTarget);

impl Goal for PandaHurtBy {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let s = st(m);
        if s.got_bamboo || s.did_bite {
            m.set_target(None);
            return false;
        }
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    goal_any!();
}

/// `canContinueToUse` of sitting and lying on the back: lazy pandas stay longer.
fn stays(m: &mut Mob) -> bool {
    !m.in_water() && (variant(m) == LAZY || m.rng.int(reduced(600)) != 1) && m.rng.int(reduced(2000)) != 1
}

/// `PandaSitGoal`: fetch bamboo from the ground, sit down and eat it.
#[derive(Clone)]
struct Sit {
    cooldown: i32,
}

impl Goal for Sit {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.cooldown > m.age as i32 || m.is_baby() || m.in_water() || !can_act(m) || m.data.int(meta::PANDA_UNHAPPY_COUNTER) > 0 {
            return false;
        }
        let area = m.bb().inflate(6.0, 6.0, 6.0);
        !held(m).is_empty() || cx.scene.items_near(&area).any(edible)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        stays(m)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if held(m).is_empty() {
            let area = m.bb().inflate(8.0, 8.0, 8.0);
            let item = cx.scene.items_near(&area).find(|i| edible(i)).map(|i| i.pos);
            if let Some(p) = item {
                nav(m, |n, m| n.move_to_entity(m, cx, p, 1.2_f32 as f64));
            }
        } else {
            try_to_sit(m);
        }
        self.cooldown = 0;
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        let item = held(m).clone();
        if !item.is_empty() {
            combat::drop_item(m, cx, item);
            m.set_item(slot::MAINHAND, ItemStack::EMPTY);
            let seconds = m.rng.int(if variant(m) == LAZY { 50 } else { 150 }) + 10;
            self.cooldown = m.age as i32 + seconds * 20;
        }
        set(m, SIT, false);
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if !has(m, SIT) && !held(m).is_empty() {
            try_to_sit(m);
        }
    }
    goal_any!();
}

/// `PandaLieOnBackGoal`.
#[derive(Clone)]
struct LieOnBack {
    cooldown: i32,
}

impl Goal for LieOnBack {
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        self.cooldown < m.age as i32 && variant(m) == LAZY && can_act(m) && m.rng.int(reduced(400)) == 1
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        stays(m)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set(m, ON_BACK, true);
        self.cooldown = 0;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set(m, ON_BACK, false);
        self.cooldown = m.age as i32 + 200;
    }
    goal_any!();
}

/// `PandaSneezeGoal`: cubs sneeze, weak ones often.
#[derive(Clone)]
struct Sneeze;

impl Goal for Sneeze {
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.is_baby() && can_act(m) && ((variant(m) == WEAK && m.rng.int(reduced(500)) == 1) || m.rng.int(reduced(6000)) == 1)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set(m, SNEEZE, true);
    }
    goal_any!();
}

/// `PandaRollGoal`: cubs and playful pandas roll about, and over any edge.
#[derive(Clone)]
struct Roll;

impl Goal for Roll {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK | flag::JUMP
    }
    fn interruptible(&self) -> bool {
        false
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let playful = variant(m) == PLAYFUL;
        if !(m.is_baby() || playful) || !m.on_ground || !can_act(m) {
            return false;
        }
        let a = m.yaw * DEG;
        let step = |v: f32| if v.abs() > 0.5 { v.signum() as i32 } else { 0 };
        let p = m.block_pos();
        let ahead = cx.view.block(p[0] + step(-sin(a)), p[1] - 1, p[2] + step(cos(a)));
        registry().info(ahead).has(bflag::AIR) || (playful && m.rng.int(reduced(60)) == 1) || m.rng.int(reduced(500)) == 1
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set(m, ROLL, true);
    }
    goal_any!();
}

/// `PandaLookAtPlayerGoal`: like any animal's, but it keeps whom it was told to look at.
#[derive(Clone)]
struct Look {
    time: i32,
}

impl Goal for Look {
    fn flags(&self) -> u8 {
        flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.rng.float() >= 0.02 {
            return false;
        }
        if st(m).look_at.is_none() {
            let from = m.eye();
            let p = nearest_player(m, cx, 6.0, from);
            st(m).look_at = p;
        }
        can_act(m) && st(m).look_at.is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let t = st(m).look_at.and_then(|id| cx.scene.get(id));
        t.is_some_and(|t| t.alive() && m.dist_sqr(t.pos) <= 36.0) && self.time > 0
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.time = adjusted(self, 40 + m.rng.int(40));
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        st(m).look_at = None;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(t) = st(m).look_at.and_then(|id| cx.scene.get(id)).filter(|t| t.alive()) {
            look_at(m, t.eye());
            self.time -= 1;
        }
    }
    goal_any!();
}
