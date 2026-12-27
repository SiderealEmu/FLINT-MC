//! What a client asks for by keys and menus rather than by commands: on Java the game mode
//! switcher (F3 + F4, F3 + N), difficulty, its lock and the game rules in the world options,
//! a spectator's click on somebody and its list of players, and the data of what an operator
//! looks at (F3 + I). Vanilla `ServerGamePacketListenerImpl.handleChangeGameMode` and so on.
//! On Bedrock the settings screen and the list of players: Mojang's server says nothing in the
//! chat about what is changed there, and answers whoever may not with how things are.

use super::management::rule_bounds;
use super::*;
use crate::game::{ClientAsk, Edition};
use crate::game::command_out::CmdEvent;
use crate::game::mob::types_gen::{base, id as kind};
use crate::game::rules::{RULES, enabled};
use crate::game::sim::travel::Trip;

/// `GameRule.deserialize`: a value as the client writes it.
fn read_rule(name: &str, is_bool: bool, value: &str) -> Option<i32> {
    if is_bool {
        return match value {
            "true" => Some(1),
            "false" => Some(0),
            _ => None,
        };
    }
    if !value.bytes().all(|c| c.is_ascii_digit() || c == b'-') {
        return None;
    }
    let (least, most) = rule_bounds(name);
    value.parse().ok().filter(|v| *v >= least && most.is_none_or(|m| *v <= m))
}

fn show_rule(is_bool: bool, v: i32) -> String {
    if is_bool { (v != 0).to_string() } else { v.to_string() }
}

impl Sim {
    pub(in crate::game::sim) fn client_asks(&mut self, id: i32, ask: ClientAsk) {
        let Some(p) = self.players.get(&id) else { return };
        let (name, spectator, bedrock) = (p.snap.name.clone(), p.gamemode == 3, p.snap.edition == Edition::Bedrock);
        // (`Permissions.COMMANDS_GAMEMASTER`.)
        let master = self.level_of(id) >= 2;
        match ask {
            ClientAsk::GameMode(g) if master && bedrock => {
                if self.set_gamemode(id, g) {
                    self.tell_others_of(id, Text::tr("commands.gamemode.success.self", vec![gamemode_text(g)]));
                }
            }
            ClientAsk::GameMode(g) if master => {
                if let Some(src) = self.player_source(id) {
                    self.change_gamemode(&src, id, g);
                }
            }
            ClientAsk::GameMode(g) => log::warn!("Player {name} tried to change game mode to {} without required permissions", gamemode_key(g)),
            ClientAsk::Difficulty(d) if master => {
                if !self.cmd.admin.settings.difficulty_locked {
                    self.s.difficulty = if self.cmd.admin.settings.hardcore { 3 } else { d };
                    crate::config::save_setting("difficulty", &crate::config::toml_string(crate::config::DIFFICULTIES[d as usize & 3]));
                    self.tell_difficulty();
                } else if bedrock {
                    self.tell_asker(id, CmdEvent::Difficulty { difficulty: self.s.difficulty, locked: true });
                }
            }
            ClientAsk::Difficulty(_) if bedrock => {
                let locked = self.cmd.admin.settings.difficulty_locked;
                self.tell_asker(id, CmdEvent::Difficulty { difficulty: self.s.difficulty, locked });
            }
            ClientAsk::Difficulty(_) => log::warn!("Player {name} tried to change difficulty without required permissions"),
            ClientAsk::LockDifficulty(on) => {
                if master {
                    self.cmd.admin.settings.difficulty_locked = on;
                    self.tell_difficulty();
                    crate::world::level_difficulty_locked(&self.worlds.overworld.dir, Some(on));
                }
            }
            ClientAsk::Spectate(target) => {
                if let Some(t) = target.filter(|&t| spectator && !(self.body_is_away(id) && self.watcher_clicks(id, t))) {
                    self.look_through(id, t);
                }
            }
            ClientAsk::TeleportTo(uuid) => {
                if spectator {
                    self.teleport_to_somebody(id, uuid);
                }
            }
            ClientAsk::RuleValues if master => {
                let features = self.s.features;
                let list = RULES.iter().filter(|r| enabled(r.0, features)).map(|r| (r.0, show_rule(r.1, self.rules.get(r.0)))).collect();
                self.tell_asker(id, CmdEvent::RuleValues(list));
            }
            ClientAsk::RuleValues => log::warn!("Player {name} tried to request game rule values without required permissions"),
            ClientAsk::SetRules(list) if master => {
                for (rule, value) in list {
                    let done = self.set_rule_from_menu(rule, &value, bedrock);
                    if let (false, true, Some(r)) = (done, bedrock, RULES.get(rule as usize)) {
                        self.tell_asker(id, CmdEvent::GameRule { rule: r.0.into(), value: self.rules.get(r.0) });
                    }
                }
            }
            ClientAsk::SetRules(_) => log::warn!("Player {name} tried to set game rule values without required permissions"),
            ClientAsk::DefaultGameMode(g) if master => {
                self.default_gamemode(g);
                crate::config::save_setting("gamemode", &crate::config::toml_string(crate::config::GAMEMODES[g as usize & 3]));
                self.tell_others_of(id, Text::tr("commands.defaultgamemode.success", vec![gamemode_text(g)]));
            }
            ClientAsk::DefaultGameMode(_) => self.tell_asker(id, CmdEvent::DefaultGameMode(self.s.gamemode)),
            ClientAsk::Operator { who, op } => self.rank_from_menu(id, who, op),
            ClientAsk::EntityData { query, target } => {
                if let Some(mut data) = Some(()).filter(|_| master).and_then(|_| self.ent_nbt(target)) {
                    // (What only commands see: `NbtPredicate.getEntityTagToCompare`.)
                    data.remove("SelectedItem");
                    // (`saveWithoutId`.)
                    data.remove("id");
                    self.tell_asker(id, CmdEvent::QueriedData { query, data: Some(data) });
                }
            }
            ClientAsk::BlockData { query, pos } => {
                if master {
                    let data = self.block_entity_data(pos).map(|mut c| {
                        ["id", "x", "y", "z"].iter().for_each(|k| {
                            c.remove(k);
                        });
                        c
                    });
                    self.tell_asker(id, CmdEvent::QueriedData { query, data });
                }
            }
        }
    }

    /// `DedicatedServer.sendLowDiskSpaceWarning`.
    pub(in crate::game::sim) fn warn_of_low_disk(&self) {
        log::warn!("Low disk space! Might not be able to save the world.");
        let warning = Arc::new(CmdEvent::LowDiskSpace);
        for p in self.players.all() {
            if self.cmd.admin.level(p.snap.uuid, &p.snap.name) >= 3 {
                p.send(Event::Cmd(warning.clone()));
            }
        }
    }

    fn tell_asker(&self, id: i32, e: CmdEvent) {
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Cmd(Arc::new(e)));
        }
    }

    /// `sendDifficultyUpdate` to everyone.
    pub(in crate::game::sim) fn tell_difficulty(&mut self) {
        self.rules.may_monsters_come();
        let (difficulty, locked) = (self.s.difficulty, self.cmd.admin.settings.difficulty_locked);
        self.broadcast_all(Event::Cmd(Arc::new(CmdEvent::Difficulty { difficulty, locked })));
    }

    /// `handleSpectatorAction`: a spectator clicked on `target` to see through its eyes.
    fn look_through(&mut self, id: i32, target: i32) {
        let target = self.dragon_part(target).map_or(target, |(d, _)| d);
        if target == id || !self.within_border(id, target) {
            return;
        }
        let bb = if let Some(m) = self.mobs.list.get(&target) {
            // `Entity.isPickable`.
            let stand = m.ty == kind::ARMOR_STAND && crate::game::mob::decor::stand::is_marker(m);
            let can = m.t.is_a(base::LIVINGENTITY) || m.pickable_object() || m.tagged("redirectable_projectile") || matches!(m.ty, kind::INTERACTION | kind::SHULKER_BULLET);
            if m.removed || stand || !can {
                return;
            }
            m.bb()
        } else if let Some(p) = self.players.get(&target) {
            if p.gamemode == 3 || p.body_gone() {
                return;
            }
            p.bb()
        } else if let Some(e) = self.entities.get(&target) {
            match e.pickable_box() {
                Some(bb) => bb,
                None => return,
            }
        } else {
            return;
        };
        if self.players.get(&id).is_some_and(|p| p.reaches_entity(&bb, 3.0)) {
            self.set_camera(id, Some(target));
        }
    }

    /// `handleTeleportToEntityPacket`: a spectator chose somebody from its list.
    fn teleport_to_somebody(&mut self, id: i32, uuid: Uuid) {
        let Some(target) = self.ent_by_uuid_anywhere(uuid) else { return };
        let (Some(e), Some(dim)) = (self.ent_anywhere(target), self.ent_level(target)) else { return };
        if self.plugin_teleport(id, dim, e.pos, crate::plugin::TeleportCause::Command) {
            self.teleport_to(id, &Trip::to(dim, e.pos, Some(e.rot)));
        }
    }

    /// Bedrock's list of players: an operator who may use `/op` and `/deop` makes `who` an
    /// operator or takes it back. Everyone hears of a change by `op_changed`; if nothing changes,
    /// the asker hears what the player is.
    fn rank_from_menu(&mut self, id: i32, who: i32, op: bool) {
        let Some((uuid, name)) = self.players.all().find(|p| p.snap.id == who).map(|p| (p.snap.uuid, p.snap.name.clone())) else { return };
        let is = self.cmd.admin.is_op(uuid, &name);
        if self.level_of(id) < 3 || is == op {
            let op = self.level_of(who) >= 2;
            return self.tell_asker(id, CmdEvent::Rank { id: who, op });
        }
        let key = if op {
            self.admin_op(uuid, &name, None, None);
            "commands.op.success"
        } else {
            self.admin_deop(uuid, &name);
            "commands.deop.success"
        };
        self.tell_others_of(id, Text::tr(key, vec![t(&*name)]));
    }

    /// Java's operators hear in the chat what `id` changed on Bedrock's screens, and the log has it.
    fn tell_others_of(&self, id: i32, what: Text) {
        let Some(name) = self.players.get(&id).map(|p| p.snap.name.clone()) else { return };
        log::info!("[{name}: {}]", what.to_plain());
        let text = Arc::new(Text::tr("chat.type.admin", vec![Text::plain(name.to_string()), what]));
        for p in self.players.all() {
            if p.snap.edition == Edition::Java && self.cmd.admin.is_op(p.snap.uuid, &p.snap.name) {
                p.send(Event::Message { text: text.clone(), overlay: false });
            }
        }
    }

    /// `setGameRuleValue`: an unreadable value is passed over (false); operators hear of the
    /// others, only Java's if it was changed on Bedrock.
    fn set_rule_from_menu(&mut self, rule: u16, value: &str, bedrock: bool) -> bool {
        let Some(&(name, is_bool, _)) = RULES.get(rule as usize) else { return false };
        let Some(v) = read_rule(name, is_bool, value) else { return false };
        if enabled(name, self.s.features) {
            if !self.set_rule(name, v) {
                // (The screens show what they were set to.)
                self.rule_changed(name, self.rules.get(name));
                return true;
            }
        } else {
            log::warn!("Tried to set invalid game rule 'minecraft:{name}' to value '{}'", show_rule(is_bool, v));
        }
        let text = Arc::new(Text::tr("commands.gamerule.set", vec![t(name), t(show_rule(is_bool, v))]));
        for p in self.players.all() {
            if (!bedrock || p.snap.edition == Edition::Java) && self.cmd.admin.is_op(p.snap.uuid, &p.snap.name) {
                p.send(Event::Message { text: text.clone(), overlay: false });
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::interact_tests::drain;
    use crate::game::sim::redstone_tests::sim;

    fn asks(s: &mut Sim, id: i32, ask: ClientAsk) {
        s.handle(ToGame::Ask { id, ask });
    }

    fn make_op(s: &mut Sim, id: i32) {
        let name = s.players[&id].snap.name.to_string();
        s.console_command(&format!("op {name}"), false);
    }

    /// The command events somebody was sent.
    macro_rules! told {
        ($rx:expr, $p:pat => $v:expr) => {
            drain($rx).iter().filter_map(|e| if let Event::Cmd(c) = &**e { if let $p = &**c { Some($v) } else { None } } else { None }).collect::<Vec<_>>()
        };
    }

    #[test]
    fn only_operators_change_the_world_from_menus() {
        let mut s = sim("asks-menus");
        let (p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let (mode, difficulty) = (s.players[&p].gamemode, s.s.difficulty);
        let all = || {
            vec![
                ClientAsk::GameMode(1),
                ClientAsk::Difficulty(3),
                ClientAsk::LockDifficulty(true),
                ClientAsk::RuleValues,
                ClientAsk::SetRules(vec![(0, "false".into())]),
                ClientAsk::EntityData { query: 1, target: p },
                ClientAsk::BlockData { query: 2, pos: [0, -61, 0] },
            ]
        };
        drain(&mut rx);
        all().into_iter().for_each(|a| asks(&mut s, p, a));
        assert_eq!((s.players[&p].gamemode, s.s.difficulty, s.cmd.admin.settings.difficulty_locked, s.rules.bool("advance_time")), (mode, difficulty, false, true));
        s.warn_of_low_disk();
        // (What a newcomer is told anyway may come now.)
        let heard: Vec<_> = drain(&mut rx).into_iter().filter(|e| matches!(&**e, Event::Cmd(_) | Event::Message { .. } | Event::GameMode { .. })).collect();
        assert!(heard.is_empty(), "{heard:?}");
        make_op(&mut s, p);
        s.warn_of_low_disk();
        assert_eq!(told!(&mut rx, CmdEvent::LowDiskSpace => ()).len(), 1);
        asks(&mut s, p, ClientAsk::GameMode(1));
        assert_eq!(s.players[&p].gamemode, 1);
        asks(&mut s, p, ClientAsk::Difficulty(3));
        asks(&mut s, p, ClientAsk::LockDifficulty(true));
        // Locked: only the command changes it now.
        asks(&mut s, p, ClientAsk::Difficulty(1));
        assert_eq!(told!(&mut rx, CmdEvent::Difficulty { difficulty, locked } => (*difficulty, *locked)), [(3, false), (3, true)]);
        assert!(crate::world::level_difficulty_locked(&s.worlds.overworld.dir, None));
        asks(&mut s, p, ClientAsk::SetRules(vec![(0, "false".into()), (13, "-2".into()), (13, "x".into()), (13, "-1".into()), (1, "0".into())]));
        assert_eq!((s.rules.bool("advance_time"), s.rules.int(RULES[13].0), s.rules.bool("advance_weather")), (false, -1, true));
        asks(&mut s, p, ClientAsk::RuleValues);
        let values = told!(&mut rx, CmdEvent::RuleValues(v) => v.clone());
        assert!(values[0].contains(&("advance_time", "false".into())) && values[0].contains(&(RULES[13].0, "-1".into())));
        assert!(!values[0].iter().any(|v| v.0 == "max_minecart_speed"), "an experiment's rule");
    }

    /// Bedrock's settings screen: nothing is said in the chat of who changed it, whoever may not
    /// change something hears how it is, and all hear of what changed.
    #[test]
    fn bedrock_operators_use_the_settings_screen() {
        let mut s = sim("asks-settings");
        let (boss, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let (guest, mut rg) = join(&mut s, [4.5, -60.0, 0.5]);
        for id in [boss, guest] {
            s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
        }
        make_op(&mut s, boss);
        assert!(s.players[&boss].snap.op && !s.players[&guest].snap.op);
        assert_eq!(told!(&mut rg, CmdEvent::Rank { id, op } => (*id, *op)), [(boss, true)]);
        let rule = |name: &str, v: &str| ClientAsk::SetRules(vec![(crate::game::rules::find(name).unwrap() as u16, v.into())]);
        let (difficulty, mode) = (s.s.difficulty, s.s.gamemode);
        // The guest: nothing changes.
        asks(&mut s, guest, ClientAsk::Difficulty(3));
        asks(&mut s, guest, ClientAsk::DefaultGameMode(2));
        asks(&mut s, guest, ClientAsk::GameMode(1));
        asks(&mut s, guest, rule("keep_inventory", "true"));
        asks(&mut s, guest, ClientAsk::Operator { who: guest, op: true });
        assert_eq!((s.s.difficulty, s.s.gamemode, s.rules.bool("keep_inventory"), s.level_of(guest)), (difficulty, mode, false, 0));
        let got = drain(&mut rg);
        let cmds: Vec<String> = got.iter().filter_map(|e| if let Event::Cmd(c) = &**e { Some(format!("{c:?}")) } else { None }).collect();
        assert_eq!(cmds, [format!("Difficulty {{ difficulty: {difficulty}, locked: false }}"), format!("DefaultGameMode({mode})"), format!("Rank {{ id: {guest}, op: false }}")]);
        assert!(told!(&mut rx, CmdEvent::Difficulty { .. } => ()).is_empty());
        // The operator.
        asks(&mut s, boss, ClientAsk::Difficulty(3));
        asks(&mut s, boss, ClientAsk::DefaultGameMode(2));
        asks(&mut s, boss, ClientAsk::GameMode(1));
        asks(&mut s, boss, rule("keep_inventory", "true"));
        asks(&mut s, boss, rule("random_tick_speed", "x"));
        asks(&mut s, boss, ClientAsk::Operator { who: guest, op: true });
        assert_eq!((s.s.difficulty, s.s.gamemode, s.players[&boss].gamemode, s.rules.bool("keep_inventory")), (3, 2, 1, true));
        assert_eq!(s.cmd.control.gamemode.load(std::sync::atomic::Ordering::Relaxed), s.s.gamemode, "the server lists say so");
        assert!(s.level_of(guest) >= 2 && s.players[&guest].snap.op);
        let got = drain(&mut rx);
        assert!(!got.iter().any(|e| matches!(&**e, Event::Message { .. })), "{got:?}");
        let cmds: Vec<String> = got.iter().filter_map(|e| if let Event::Cmd(c) = &**e { Some(format!("{c:?}")) } else { None }).collect();
        for want in [
            "Difficulty { difficulty: 3, locked: false }".to_string(),
            "DefaultGameMode(2)".into(),
            "GameRule { rule: \"keep_inventory\", value: 1 }".into(),
            format!("GameRule {{ rule: \"random_tick_speed\", value: {} }}", s.rules.int("random_tick_speed")),
            format!("Rank {{ id: {guest}, op: true }}"),
        ] {
            assert!(cmds.contains(&want), "{want}: {cmds:?}");
        }
        assert_eq!(told!(&mut rg, CmdEvent::DefaultGameMode(g) => *g), [2]);
        asks(&mut s, boss, ClientAsk::Operator { who: guest, op: false });
        assert_eq!(s.level_of(guest), 0);
    }

    #[test]
    fn operators_copy_data() {
        let mut s = sim("asks-data");
        let (p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        make_op(&mut s, p);
        s.command_setblock([2, -60, 0], "chest");
        drain(&mut rx);
        asks(&mut s, p, ClientAsk::BlockData { query: 5, pos: [2, -60, 0] });
        asks(&mut s, p, ClientAsk::BlockData { query: 6, pos: [3, -60, 0] });
        asks(&mut s, p, ClientAsk::EntityData { query: 7, target: p });
        asks(&mut s, p, ClientAsk::EntityData { query: 8, target: 9999 });
        let got = told!(&mut rx, CmdEvent::QueriedData { query, data } => (*query, data.clone()));
        assert_eq!(got.iter().map(|g| (g.0, g.1.is_some())).collect::<Vec<_>>(), [(5, true), (6, false), (7, true)]);
        let chest = got[0].1.as_ref().unwrap();
        assert!(chest.get("Items").is_some() && chest.get("id").is_none() && chest.get("x").is_none());
        let player = got[2].1.as_ref().unwrap();
        assert!(player.get("foodLevel").is_some() && player.get("id").is_none());
    }

    #[test]
    fn spectators_look_through_others() {
        let mut s = sim("asks-spectator");
        let (p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let (q, _rq) = join(&mut s, [40.5, -60.0, 0.5]);
        let cow = s.summon("cow", [2.5, -60.0, 0.5]).unwrap();
        let far = s.summon("cow", [20.5, -60.0, 0.5]).unwrap();
        drain(&mut rx);
        asks(&mut s, p, ClientAsk::Spectate(Some(cow)));
        let uuid = s.players[&q].snap.uuid;
        asks(&mut s, p, ClientAsk::TeleportTo(uuid));
        assert!(s.cmd.cameras.is_empty() && s.players[&p].snap.pos.x < 1.0, "not a spectator");
        // Whoever becomes a spectator gets off, and keeps the screen it has open.
        let boat = s.summon("oak_boat", [1.5, -60.0, 3.5]).unwrap();
        assert!(s.start_riding(p, boat, true));
        s.players.get_mut(&p).unwrap().menu.kind = crate::game::menu::MenuKind::Crafting;
        s.set_gamemode(p, 3);
        assert!(s.players[&p].vehicle.is_none() && s.players[&p].menu.kind == crate::game::menu::MenuKind::Crafting);
        asks(&mut s, p, ClientAsk::Spectate(Some(far)));
        asks(&mut s, p, ClientAsk::Spectate(None));
        assert!(s.cmd.cameras.is_empty(), "out of reach, and nobody");
        s.track_mobs();
        drain(&mut rx);
        asks(&mut s, p, ClientAsk::Spectate(Some(cow)));
        assert_eq!(told!(&mut rx, CmdEvent::Camera(id) => *id), [cow]);
        // Going to somebody lets go of the cow.
        asks(&mut s, p, ClientAsk::TeleportTo(uuid));
        assert_eq!(told!(&mut rx, CmdEvent::Camera(id) => *id), [p]);
        assert_eq!(s.players[&p].snap.pos.x, 40.5);
        // One summoned just now is looked through once the client knows it (it would pass over
        // a camera it does not).
        let new = s.summon("item_display", [41.5, -60.0, 0.5]).unwrap();
        s.set_camera(p, Some(new));
        assert!(told!(&mut rx, CmdEvent::Camera(id) => *id).is_empty());
        s.track_mobs();
        assert_eq!(told!(&mut rx, CmdEvent::Camera(id) => *id), [new]);
        s.track_mobs();
        assert!(told!(&mut rx, CmdEvent::Camera(id) => *id).is_empty(), "once");
    }
}
