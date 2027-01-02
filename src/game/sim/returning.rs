//! Players on their way back from a live update that changed the lists their games were told on
//! joining (upgrade/told.rs). A Java game goes through its configuration again, a Bedrock game
//! joins anew by itself. For a moment they are not here, but they never left: their place is
//! kept, nobody is told that they come, and only if they stay away do the others hear that they
//! are gone.

use super::*;
use std::time::{Duration, Instant};

pub(super) struct Returning {
    uuid: Uuid,
    name: Arc<str>,
    until: Instant,
}

impl Sim {
    /// Somebody is on the way back, and has this long.
    pub(super) fn expect_back(&mut self, uuid: Uuid, name: Arc<str>, patience: Duration) {
        self.returning.retain(|r| r.uuid != uuid);
        self.returning.push(Returning { uuid, name, until: crate::journal::instant() + patience });
    }

    /// They are here.
    pub(super) fn is_back(&mut self, uuid: Uuid) {
        self.returning.retain(|r| r.uuid != uuid);
    }

    pub(super) fn expects(&self, uuid: Uuid) -> bool {
        self.returning.iter().any(|r| r.uuid == uuid)
    }

    /// Those who will not come any more are gone: `who`, and whoever takes too long.
    pub(super) fn not_back(&mut self, who: Option<Uuid>) {
        if self.returning.is_empty() {
            return;
        }
        let now = crate::journal::instant();
        let gone: Vec<Returning> = self.returning.extract_if(.., |r| Some(r.uuid) == who || r.until <= now).collect();
        for Returning { uuid, name, .. } in gone {
            log::info!("{name} did not come back after the update; {} online", self.players.total());
            self.cmd.control.notify().send("players/left", || crate::management::player_json(uuid, &name));
            let line = Text::tr("multiplayer.player.left", vec![self.profile_display_name(uuid, &name)]).color("yellow");
            self.broadcast_message(line);
        }
    }
}
