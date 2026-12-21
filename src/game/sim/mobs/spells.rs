//! What spellcasting illagers' spells do to other mobs, applied by the sim after the mob
//! pass (the spells themselves are in `mob::kinds::spellcaster` and `evoker`).

use crate::game::mob::kinds::animal;
use crate::game::mob::types_gen::id as ty;
use crate::game::sim::Sim;

/// `DyeColor.RED`.
const RED: u8 = 14;

impl Sim {
    /// `EvokerWololoSpellGoal.performSpellCasting`: the evoker's blue sheep turns red (if it
    /// is still a living sheep).
    pub(crate) fn wololo(&mut self, id: i32) {
        if let Some(m) = self.mobs.list.get_mut(&id).filter(|m| m.ty == ty::SHEEP && m.alive() && !m.removed) {
            animal::set_sheep_color(m, RED);
        }
    }
}
