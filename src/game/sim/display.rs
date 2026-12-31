//! What display and interaction entities need from the simulation (the entities
//! themselves are in `mob::decor::display`).

use super::commands::{Origin, Source};
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::mob::decor::display;
use crate::game::mob::types_gen::id as ty;
use crate::text::Text;

impl Sim {
    /// `Interaction.skipAttackInteraction`: an interaction entity notes the player who hit
    /// it. True when the hit ends there (the entity gives no response); with a response
    /// the attack goes on and lands on nothing, with its sound. Either way it counts as harm
    /// done to it (`player_hurt_entity`: 1 of generic damage), which is how packs hear of it.
    pub(super) fn interaction_hit(&mut self, player: i32, target: i32) -> bool {
        let now = self.world.game_time() as i64;
        let Some(uuid) = self.players.get(&player).map(|p| p.snap.uuid) else { return false };
        let Some(m) = self.mobs.list.get_mut(&target).filter(|m| !m.removed) else { return false };
        let Some(c) = display::clicks_mut(m) else { return false };
        c.attack = Some((uuid, now));
        self.adv_hurt(player, super::commands::triggers::kind::PLAYER_HURT_ENTITY, &mob::Damage::of(DamageKind::Generic), 1.0, 1.0, false, Some(target));
        !self.mobs.list.get(&target).is_some_and(|m| display::responds(m))
    }

    /// A click on an interaction entity was noted. A Java client swings the arm itself when
    /// the entity responds; a Bedrock client sees only an invisible stand there and does
    /// not, so the server shows the swing to that player and to everybody watching.
    pub(super) fn interaction_clicked(&mut self, player: i32, target: i32) {
        if !self.mobs.list.get(&target).is_some_and(|m| m.ty == ty::INTERACTION && display::responds(m)) {
            return;
        }
        if self.players.get(&player).is_some_and(|p| p.snap.edition == Edition::Bedrock) {
            self.broadcast(Event::Cmd(Arc::new(CmdEvent::SwingArm { id: player, hand: 0, kind: 1, duration: 6 })));
        }
    }

    /// `/execute on attacker` and `on target` for an interaction entity
    /// (`Interaction.getLastAttacker`, `getTarget`): the player who last hit or clicked it,
    /// if they are in its level and their body is.
    pub(super) fn interaction_player(&self, id: i32, attacker: bool) -> Option<i32> {
        let c = display::clicks(self.mobs.list.get(&id)?)?;
        let (uuid, _) = if attacker { c.attack? } else { c.interaction? };
        self.players.values().find(|p| p.snap.uuid == uuid && !p.body_gone()).map(|p| p.snap.id)
    }

    /// `TextDisplay.readAdditionalSaveData` resolves the text once, as the entity itself
    /// with a game master's rights: selectors, scores and data in it are filled in there
    /// and then, and what is stored and shown is the result.
    pub(super) fn resolve_display_text(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id) else { return };
        if m.ty != ty::TEXT_DISPLAY {
            return;
        }
        let Some(raw) = display::text(m).filter(|t| display::needs_resolving(t)) else { return };
        let src = Source {
            origin: Origin::Quiet,
            level: 2,
            entity: Some(id),
            pos: m.pos,
            rot: [m.yaw, m.pitch],
            eyes: false,
            silent: true,
            told: Default::default(),
            dim: self.world.dim(),
        };
        // A text that cannot be resolved stays as it was written (vanilla logs and goes on).
        let Ok(resolved) = self.resolve_text(&Text((**raw).clone()), &src, Some(id), 0) else { return };
        if let Some(m) = self.mobs.list.get_mut(&id) {
            display::set_text(m, resolved.0);
        }
    }
}
