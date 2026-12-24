//! What the client is told of its own player's body, which the server's pack draws under the
//! player's eyes (`plugin::own_body`).

use super::*;
use crate::game::inventory;
use crate::plugin::own_body::{Plain, Seen, TELL};

/// How often a client is told again. The game keeps what it was told with the player's body, and
/// makes that anew when it likes to.
const AGAIN: Duration = Duration::from_secs(5);

pub(super) struct OwnBody {
    pub shown: bool,
    /// When the client is told the next time. None: at once.
    pub due: Option<Instant>,
    /// What the player wore as it was told last: chest, legs and feet.
    worn: [ItemStack; 3],
    /// The skin `plain` was made from.
    skin: Option<Arc<BedrockProfile>>,
    plain: Option<Plain>,
}

impl Default for OwnBody {
    fn default() -> OwnBody {
        OwnBody { shown: true, due: None, worn: [ItemStack::EMPTY; 3], skin: None, plain: None }
    }
}

impl Conn {
    pub(super) fn own_body_turn(&mut self) {
        if self.stage != Stage::Playing || !crate::plugin::content::get().is_some_and(|c| c.own_body_on_bedrock) {
            return;
        }
        let worn = [inventory::CHEST, inventory::LEGS, inventory::FEET];
        let same = worn.iter().zip(&self.own_body.worn).all(|(&i, s)| self.inv[i].0 == *s);
        let now = Instant::now();
        if same && self.own_body.due.is_some_and(|due| due > now) {
            return;
        }
        self.own_body.due = Some(now + AGAIN);
        self.own_body.worn = worn.map(|i| self.inv[i].0.clone());
        let known = match (&self.own_body.skin, &self.profile) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !known {
            self.own_body.skin = self.profile.clone();
            self.own_body.plain = self.profile.as_ref().and_then(|p| super::super::skin::plain(&p.skin.encoded()));
        }
        let armour = [&self.own_body.worn[0], &self.own_body.worn[1], &self.own_body.worn[2]];
        let told = Seen { shown: self.own_body.shown, plain: self.own_body.plain, armour }.expression();
        let (packet, body) = super::super::held::animate(self.id, TELL, &told);
        self.send(packet, |b| b.bytes(&body));
    }

    pub(super) fn show_own_body(&mut self, shown: bool) {
        self.own_body.shown = shown;
        self.own_body.due = None;
    }
}
