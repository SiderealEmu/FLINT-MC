//! Spellcasting illagers (vanilla `SpellcasterIllager`): evokers and illusioners. A caster
//! holds still while a spell's countdown runs (`CastingSpell`); each spell is a goal
//! (`UseSpell`) that starts the countdown, waits out a warm-up and then casts.

use super::super::combat::mob_sound;
use super::super::goal::{Goal, flag, reduced};
use super::super::goals::nav_of;
use super::super::scene::Ent;
use super::super::types_gen::{id as ty, meta};
use super::super::{Cx, Mob};
use super::{Kind, evoker, illusioner};
use crate::goal_any;
use crate::nbt::{Compound, Tag};

/// `SpellcasterIllager.IllagerSpell` (the id is the synced byte).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spell {
    #[default]
    None = 0,
    SummonVex = 1,
    Fangs = 2,
    Wololo = 3,
    Disappear = 4,
    Blindness = 5,
}

/// A caster's state.
#[derive(Clone, Debug, Default)]
pub struct Caster {
    /// `spellCastingTickCount`.
    pub ticks: i32,
    pub spell: Spell,
    /// An evoker's `wololoTarget`: the blue sheep it is turning red.
    pub wololo: Option<i32>,
}

pub fn caster(m: &Mob) -> Option<&Caster> {
    match &m.kind {
        Kind::Spellcaster(c) => Some(c),
        _ => None,
    }
}

fn caster_mut(m: &mut Mob) -> &mut Caster {
    if !matches!(m.kind, Kind::Spellcaster(_)) {
        m.kind = Kind::Spellcaster(Box::default());
    }
    match &mut m.kind {
        Kind::Spellcaster(c) => c,
        _ => unreachable!(),
    }
}

pub fn create(m: &mut Mob) {
    m.kind = Kind::Spellcaster(Box::default());
}

/// `isCastingSpell` (server side: the countdown).
pub fn is_casting(m: &Mob) -> bool {
    caster(m).is_some_and(|c| c.ticks > 0)
}

pub fn spell(m: &Mob) -> Spell {
    caster(m).map_or(Spell::None, |c| c.spell)
}

/// `setIsCastingSpell`.
pub fn set_spell(m: &mut Mob, s: Spell) {
    caster_mut(m).spell = s;
    m.data.set_byte(meta::SPELLCASTER_ILLAGER_SPELL_CASTING, s as u8);
}

pub fn wololo_target(m: &Mob) -> Option<i32> {
    caster(m).and_then(|c| c.wololo)
}

pub fn set_wololo_target(m: &mut Mob, t: Option<i32>) {
    caster_mut(m).wololo = t;
}

/// `customServerAiStep`: the countdown.
pub fn tick_down(m: &mut Mob) {
    let c = caster_mut(m);
    if c.ticks > 0 {
        c.ticks -= 1;
    }
}

pub fn save(m: &Mob, c: &mut Compound) {
    c.insert("SpellTicks", Tag::Int(caster(m).map_or(0, |k| k.ticks)));
}

pub fn load(m: &mut Mob, c: &Compound) {
    caster_mut(m).ticks = c.int("SpellTicks").unwrap_or(0) as i32;
}

/// `getCastingSoundEvent`.
fn cast_sound(m: &Mob) -> &'static str {
    if m.ty == ty::ILLUSIONER { "entity.illusioner.cast_spell" } else { "entity.evoker.cast_spell" }
}

/// `SpellcasterCastingSpellGoal` (and the evoker's, which also watches its sheep): stand
/// still and look at the target while the spell runs.
#[derive(Clone)]
pub struct CastingSpell;

impl Goal for CastingSpell {
    fn flags(&self) -> u8 {
        flag::MOVE | flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        is_casting(m)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set_spell(m, Spell::None);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (yr, xr) = (m.b.max_head_y_rot(m) as f32, m.b.max_head_x_rot(m) as f32);
        let look = m.target.or(if m.ty == ty::EVOKER { wololo_target(m) } else { None });
        if let Some(t) = look.and_then(|id| cx.scene.get(id)) {
            m.ai.look.set_with(t.eye(), yr, xr);
        }
    }
    goal_any!();
}

/// `SpellcasterUseSpellGoal` and its kinds: a spell cast at the target every so often.
#[derive(Clone)]
pub struct UseSpell {
    pub spell: Spell,
    /// `attackWarmupDelay`.
    warmup: i32,
    /// `nextAttackTickCount`, in the caster's `tickCount`.
    next: i64,
    /// The illusioner's blindness spell: the last target blinded.
    last_target: i32,
}

impl UseSpell {
    pub fn new(spell: Spell) -> UseSpell {
        UseSpell { spell, warmup: 0, next: 0, last_target: 0 }
    }
    /// `getCastWarmupTime`.
    fn warmup_time(&self) -> i32 {
        if self.spell == Spell::Wololo { 40 } else { 20 }
    }
    /// `getCastingTime`.
    fn casting_time(&self) -> i32 {
        match self.spell {
            Spell::SummonVex => 100,
            Spell::Fangs => 40,
            Spell::Wololo => 60,
            _ => 20,
        }
    }
    /// `getCastingInterval`.
    fn interval(&self) -> i32 {
        match self.spell {
            Spell::SummonVex | Spell::Disappear => 340,
            Spell::Fangs => 100,
            Spell::Wololo => 140,
            _ => 180,
        }
    }
    /// `getSpellPrepareSound`.
    fn prepare_sound(&self) -> (&'static str, &'static str) {
        match self.spell {
            Spell::SummonVex => ("entity.evoker.prepare_summon", "prepare.summon"),
            Spell::Fangs => ("entity.evoker.prepare_attack", "prepare.attack"),
            Spell::Wololo => ("entity.evoker.prepare_wololo", "prepare.wololo"),
            // Bedrock has no illusioner (it shows an evoker) and no sounds for its spells.
            Spell::Disappear => ("entity.illusioner.prepare_mirror", ""),
            _ => ("entity.illusioner.prepare_blindness", ""),
        }
    }
    fn target_alive(m: &Mob, cx: &Cx) -> Option<Ent> {
        m.target.and_then(|id| cx.scene.get(id)).filter(|t| t.alive()).cloned()
    }
}

impl Goal for UseSpell {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.spell == Spell::Wololo {
            return m.target.is_none() && !is_casting(m) && m.age as i64 >= self.next && evoker::find_wololo_target(m, cx);
        }
        let Some(t) = Self::target_alive(m, cx) else { return false };
        if is_casting(m) || (m.age as i64) < self.next {
            return false;
        }
        match self.spell {
            Spell::SummonVex => evoker::wants_vexes(m, cx),
            Spell::Disappear => !m.has_effect(crate::game::effect::INVISIBILITY),
            Spell::Blindness => t.id != self.last_target && super::super::difficulty::at(cx, m.block_pos()).effective > 2.0,
            _ => true,
        }
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.spell == Spell::Wololo {
            return wololo_target(m).is_some() && self.warmup > 0;
        }
        Self::target_alive(m, cx).is_some() && self.warmup > 0
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.warmup = reduced(self.warmup_time());
        caster_mut(m).ticks = self.casting_time();
        self.next = m.age as i64 + self.interval() as i64;
        // `Entity.playSound(sound)`: volume and pitch 1, nothing when silent.
        let (java, bedrock) = self.prepare_sound();
        mob_sound(m, cx, java, bedrock, 1.0, 1.0);
        set_spell(m, self.spell);
        if self.spell == Spell::Blindness {
            self.last_target = m.target.unwrap_or(0);
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if self.spell == Spell::Wololo {
            set_wololo_target(m, None);
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.warmup -= 1;
        if self.warmup == 0 {
            match self.spell {
                Spell::Fangs => evoker::cast_fangs(m, cx),
                Spell::SummonVex => evoker::summon_vexes(m, cx),
                Spell::Wololo => evoker::wololo(m, cx),
                Spell::Disappear => illusioner::disappear(m),
                Spell::Blindness => illusioner::blind(m, cx),
                Spell::None => {}
            }
            mob_sound(m, cx, cast_sound(m), "cast.spell", 1.0, 1.0);
        }
    }
    goal_any!();
}
