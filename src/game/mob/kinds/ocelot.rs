//! `Ocelot`: a wild jungle cat that runs from players until fed raw fish while it stalks
//! them; then it trusts players and stops fleeing. Hunts chickens and baby turtles.

use crate::game::mob::scene::Kinds;
use super::animal::{ItemTag, animal_interact, use_item};
use super::cat::feline_pose;
use super::{Behavior, Interact};
use crate::game::ItemStack;
use crate::game::mob::goal::Goal;
use crate::game::mob::goals::animal::{Breed, Tempt};
use crate::game::mob::goals::basic::{Float, LookAtPlayer, LookTarget, RandomStroll};
use crate::game::mob::goals::combat::{AvoidEntity, LeapAtTarget, OcelotAttack};
use crate::game::mob::goals::target::NearestAttackableTarget;
use crate::game::mob::scene::Ent;
use crate::game::mob::spawn::{Group, finalize_base};
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::{Action, Cx, Mob};
use crate::goal_any;
use crate::nbt::{Compound, Tag};

static OCELOT_FOOD: ItemTag = ItemTag::new("ocelot_food");

/// Java entity events for a feeding try: smoke, then hearts once it trusts.
const TRUSTING_FAILED: u8 = 40;
const TRUSTING_SUCCEEDED: u8 = 41;

pub struct Ocelot;
pub static OCELOT: Ocelot = Ocelot;

fn food(item: u16) -> bool {
    OCELOT_FOOD.has(item)
}

fn trusting(m: &Mob) -> bool {
    m.data.bool(meta::OCELOT_TRUSTING)
}

fn chicken(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    !e.player && e.ty == ty::CHICKEN
}

fn baby_turtle_on_land(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    !e.player && e.ty == ty::TURTLE && e.has(Ent::BABY) && !e.has(Ent::IN_WATER)
}

fn player(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.player
}

/// `OcelotTemptGoal`: a trusting ocelot is no longer scared off by sudden moves.
#[derive(Clone)]
pub struct OcelotTempt(Tempt);

impl Goal for OcelotTempt {
    fn flags(&self) -> u8 {
        self.0.flags()
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_scare = !trusting(m);
        self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_scare = !trusting(m);
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx);
    }
    goal_any!();
}

impl Behavior for Ocelot {
    fn goals(&self, m: &mut Mob) {
        let float = Float::new(m);
        m.ai.goals.add(1, float);
        m.ai.goals.add(3, OcelotTempt(Tempt::new(0.6, food, true)));
        m.ai.goals.add(7, LeapAtTarget::new(0.3));
        m.ai.goals.add(8, OcelotAttack::new());
        m.ai.goals.add(9, Breed::new(0.8));
        m.ai.goals.add(10, RandomStroll::avoiding_water_with(0.8, 1.0000001E-5));
        m.ai.goals.add(11, LookAtPlayer::new(LookTarget::Player, 10.0));
        // reassessTrustingGoals: runs from players until it trusts them (added last).
        m.ai.goals.add(4, AvoidEntity::new(player, 16.0, 0.8, 1.33).only(Kinds::One(ty::PLAYER)).only_if(|m| !trusting(m)));
        m.ai.targets.add(1, NearestAttackableTarget::of(chicken, false).only(Kinds::One(ty::CHICKEN)));
        m.ai.targets.add(1, NearestAttackableTarget::of(baby_turtle_on_land, false).only(Kinds::One(ty::TURTLE)));
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if !group.started {
            *group = Group::ageable(true, 1.0);
        }
        finalize_base(m, cx, group);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        super::animal::baby_dims(m, (0.3, 0.35, 0.34375))
    }
    fn custom_ai(&self, m: &mut Mob, _cx: &mut Cx) {
        feline_pose(m);
    }
    fn ambient_sound_interval(&self, _m: &Mob) -> i32 {
        900
    }
    fn remove_when_far_away(&self, m: &Mob, _dist_sqr: f64) -> bool {
        !trusting(m) && m.age > 2400
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        food(item.id)
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        // Only while it is stalking the player (tempted), within 3 blocks.
        if m.ai.goals.running::<OcelotTempt>() && !trusting(m) && food(item.id) && m.dist_sqr(player.pos) < 9.0 {
            let left = use_item(item, player);
            let ok = m.rng.int(3) == 0;
            if ok {
                m.data.set_bool(meta::OCELOT_TRUSTING, true);
            }
            cx.push(Action::EntityEvent { id: m.id, event: if ok { TRUSTING_SUCCEEDED } else { TRUSTING_FAILED } });
            return Interact::Consume(left);
        }
        animal_interact(m, cx, player, item)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("Trusting", Tag::Byte(trusting(m) as i8));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        m.data.set_bool(meta::OCELOT_TRUSTING, c.int("Trusting").is_some_and(|v| v != 0));
    }
}
