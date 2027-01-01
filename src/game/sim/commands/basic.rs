//! Chat and server commands: help, list, say, me, msg, teammsg, tellraw, title, playsound,
//! stopsound, seed, version, stop, save-*, setidletimeout, random, transfer.

use super::command_out::{CmdEvent, TitleKind};
use super::*;
use crate::game::chat;
use crate::command::dispatch::{parse_prefix, smart_usage};
use crate::command::tree::ROOT;
use crate::nbt::{Tag, Want};

/// Sound categories in Java `SoundSource` order.
pub(in crate::game::sim) const SOUND_SOURCES: [&str; 11] = ["master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient", "voice", "ui"];

impl Sim {
    pub(super) fn cmd_help(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let own = self.reading_tree(src);
        let tree = own.as_deref().unwrap_or_else(|| tree());
        match a.str("command") {
            None => {
                let lines = smart_usage(tree, ROOT, src.level);
                for l in &lines {
                    ok!(self, src, Text::plain(format!("/{l}")), false);
                }
                Ok(lines.len() as i32)
            }
            Some(cmd) => {
                let nodes = parse_prefix(tree, cmd, &ParseCtx::new(src.level));
                let Some(&last) = nodes.last() else { return Err(CmdError::key("commands.help.failed")) };
                let lines = smart_usage(tree, last, src.level);
                for l in &lines {
                    ok!(self, src, Text::plain(format!("/{cmd} {l}")), false);
                }
                Ok(lines.len() as i32)
            }
        }
    }

    pub(super) fn cmd_list(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let uuids = a.has("uuids");
        let ids: Vec<i32> = self.players.online().iter().map(|p| p.snap.id).filter(|&id| !self.out_of_reach(src, id)).collect();
        let names: Vec<Text> = ids
            .iter()
            .map(|&id| {
                if uuids {
                    let p = &self.players[&id];
                    Text::tr("commands.list.nameAndId", vec![Text::plain(p.snap.name.to_string()), t(p.snap.uuid)])
                } else {
                    self.display_name(id)
                }
            })
            .collect();
        let mut names: Vec<Text> = names;
        names.extend(self.others().map(|p| match uuids {
            true => Text::tr("commands.list.nameAndId", vec![Text::plain(p.name.to_string()), t(p.uuid)]),
            false => Text::plain(p.name.to_string()),
        }));
        let n = names.len();
        ok!(self, src, Text::tr("commands.list.players", vec![t(n), t(self.s.max_players), Text::list(names)]), false);
        Ok(n as i32)
    }

    pub(super) fn cmd_say(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let (msg, signed) = self.arg_chat(a, "message", src)?;
        let name = self.source_name(src);
        self.say(src, vec![(None, chat::Line::new(chat::Kind::Say, name, None, msg).signed(signed))]);
        Ok(1)
    }

    pub(super) fn cmd_me(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let (msg, signed) = self.arg_chat(a, "action", src)?;
        let name = self.source_name(src);
        self.say(src, vec![(None, chat::Line::new(chat::Kind::Emote, name, None, msg).signed(signed))]);
        Ok(1)
    }

    pub(super) fn cmd_msg(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_players(a, "targets", src)?;
        let (msg, signed) = self.arg_chat(a, "message", src)?;
        let from = self.source_name(src);
        // `MsgCommand.sendMessage`: what the sender sees, then the target, for each target.
        let player = src.entity.filter(|e| self.players.get(e).is_some());
        let mut lines = Vec::with_capacity(targets.len() * 2);
        for &id in &targets {
            let to = self.display_name(id);
            let out = chat::Line::new(chat::Kind::MsgOutgoing, from.clone(), Some(to), msg.clone()).signed(signed.clone());
            match player {
                // (In a function they are not told, `CommandSourceStack.sendChatMessage`.)
                Some(p) if !src.silent => lines.push((Some(p), out)),
                Some(_) => {}
                None => self.tell(src, out.text()),
            }
            lines.push((Some(id), chat::Line::new(chat::Kind::MsgIncoming, from.clone(), None, msg.clone()).signed(signed.clone())));
        }
        self.say(src, lines);
        Ok(targets.len() as i32)
    }

    pub(super) fn cmd_teammsg(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let Some(me) = src.entity else { return Err(CmdError::key("permissions.requires.entity")) };
        let Some(team) = self.team_of(me) else { return Err(CmdError::key("commands.teammsg.failed.noteam")) };
        let (msg, signed) = self.arg_chat(a, "message", src)?;
        let team_name = self.cmd.scores.team(&team).map_or_else(Text::empty, Self::team_text);
        let team_name = team_name.hover(Text::key("chat.type.team.hover")).suggest("/teammsg ");
        let from = self.source_name(src);
        let receivers: Vec<i32> = self.players.all_ids().copied().filter(|&id| id == me || self.team_of(id).as_deref() == Some(team.as_str())).collect();
        let n = receivers.len() as i32;
        let line = |id| {
            let kind = if id == me { chat::Kind::TeamOutgoing } else { chat::Kind::TeamIncoming };
            (Some(id), chat::Line::new(kind, from.clone(), Some(team_name.clone()), msg.clone()).signed(signed.clone()))
        };
        self.say(src, receivers.into_iter().map(line).collect());
        Ok(n)
    }

    pub(super) fn cmd_tellraw(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_players(a, "targets", src)?;
        let msg = a.text("message").cloned().unwrap_or_default();
        let mut n = 0;
        for id in targets {
            let text = self.resolve_text(&msg, src, Some(id), 0)?;
            if let Some(p) = self.players.get(&id) {
                let text = Arc::new(text);
                p.send(Event::Message { text: text.clone(), overlay: false });
                self.chat_line(id, &text, false);
                n += 1;
            }
        }
        Ok(n)
    }

    /// `ComponentUtils.resolve`: fill in `selector`, `score` and `nbt` parts. `target` is whom
    /// a score's `*` means (who reads the text, where it is shown to somebody).
    pub(in crate::game::sim) fn resolve_text(&mut self, text: &Text, src: &Source, target: Option<i32>, depth: u32) -> CResult<Text> {
        if depth > 100 {
            return Ok(text.clone());
        }
        if depth == 0 {
            self.cmd.nbt_parts = 0;
        }
        let Tag::Compound(c) = &text.0 else {
            if let Tag::List(_, items) = &text.0 {
                return self.resolve_all(items, src, target, depth).map(Text);
            }
            return Ok(text.clone());
        };
        let mut c = c.clone();
        // A note shown under the mouse pointer.
        if let Some(note) = c.compound("hover_event").filter(|h| h.str("action") == Some("show_text")).and_then(|h| h.get("value")).cloned() {
            let note = self.resolve_text(&Text(note), src, target, depth + 1)?;
            if let Some(Tag::Compound(h)) = c.get_mut("hover_event") {
                h.insert("value", note.0);
            }
        }
        let mut body: Option<Text> = None;
        if let Some(sel) = c.str("selector").map(str::to_string) {
            let mut r = crate::command::reader::Reader::new(&sel);
            let s = crate::command::selector::parse(&mut r, true)?;
            let ids = self.select(&s, src)?;
            let sep = match c.get("separator").cloned() {
                Some(s) => self.resolve_text(&Text(s), src, target, depth + 1)?,
                None => Text::plain(", ").color("gray"),
            };
            let names = ids.iter().map(|&id| self.in_ent_level(id, |s| s.display_name(id))).collect();
            body = Some(Text::join_with(names, sep));
            c.remove("selector");
            c.remove("separator");
        } else if let Some(score) = c.compound("score").cloned() {
            let name = score.str("name").unwrap_or("");
            let obj = score.str("objective").unwrap_or("");
            // `ScoreContents`: an entity (selectors, names and UUIDs), or just a name.
            let mut r = crate::command::reader::Reader::new(name);
            let selector = crate::command::selector::parse(&mut r, true).ok().filter(|_| !r.can_read());
            let ids = selector.map_or(Ok(Vec::new()), |s| self.select(&s, src))?;
            let whose = match (&ids[..], target) {
                ([], Some(id)) if name == "*" => Some(id),
                ([], _) => None,
                (&[id], _) => Some(id),
                _ => return Err(CmdError::key("argument.entity.toomany")),
            };
            let holder = whose.map_or_else(|| Holder::of(name), |id| self.in_ent_level(id, |s| s.score_name(id)));
            body = Some(self.cmd.scores.shown(&holder, obj));
            c.remove("score");
        } else if let Some(path) = c.str("nbt").map(str::to_string) {
            body = Some(self.nbt_contents(&c, &path, src, target, depth)?);
        } else if let Some(f) = c.get("fallback").filter(|_| c.str("translate").is_none()).cloned() {
            // What a picture is where it cannot be drawn.
            let f = self.resolve_text(&Text(f), src, target, depth + 1)?;
            c.insert("fallback", f.0);
        }
        // Children: translation arguments and siblings.
        if let Some(Tag::List(_, with)) = c.get("with").cloned() {
            c.insert("with", self.resolve_all(&with, src, target, depth)?);
        }
        let extra = match c.remove("extra") {
            Some(Tag::List(_, e)) => Some(self.resolve_all(&e, src, target, depth)?),
            _ => None,
        };
        if let Some(b) = body {
            // `ComponentUtils.resolve`: what the contents resolved to is the component
            // itself; this component's siblings follow its own, and this component's style
            // goes on top of it.
            let mut r = b.into_compound();
            if let Some(Tag::List(ty, e)) = extra.filter(|e| e.as_list().is_some_and(|e| !e.is_empty())) {
                match r.get_mut("extra") {
                    Some(Tag::List(_, own)) => own.extend(e),
                    _ => r.insert("extra", Tag::List(ty, e)),
                }
            }
            for k in ["color", "font", "bold", "italic", "underlined", "strikethrough", "obfuscated", "shadow_color", "insertion", "click_event", "hover_event"] {
                if let Some(v) = c.remove(k) {
                    r.insert(k, v);
                }
            }
            return Ok(Text(Tag::Compound(r)).stored());
        } else if let Some(e) = extra {
            c.insert("extra", e);
        }
        Ok(Text(Tag::Compound(c)))
    }

    /// The parts of a text (arguments, siblings), each filled in and as vanilla writes it back.
    fn resolve_all(&mut self, parts: &[Tag], src: &Source, target: Option<i32>, depth: u32) -> CResult<Tag> {
        let all: CResult<Vec<Tag>> = parts.iter().map(|t| Ok(self.resolve_text(&Text(t.clone()), src, target, depth + 1)?.stored().0)).collect();
        all.map(crate::text::parts)
    }

    /// `NbtContents.resolve`: the values a path finds in the data of entities, a block
    /// entity or a command storage. They are shown as NBT text (coloured as `/data get`
    /// shows it, or bare with `plain`), or read as text components with `interpret`,
    /// and joined by the separator.
    fn nbt_contents(&mut self, c: &crate::nbt::Compound, path: &str, src: &Source, target: Option<i32>, depth: u32) -> CResult<Text> {
        // (Data may name itself, twice over: a text has an end all the same.)
        if self.cmd.nbt_parts > 65536 {
            return Ok(Text::empty());
        }
        self.cmd.nbt_parts += 1;
        let on = |k: &str| c.flag(k);
        let mut roots: Vec<Tag> = Vec::new();
        let source = c.str("source").or_else(|| ["entity", "block", "storage"].into_iter().find(|k| c.get(k).is_some())).unwrap_or("");
        match (source, c.str(source)) {
            ("entity", Some(sel)) => {
                let s = crate::command::selector::parse(&mut crate::command::reader::Reader::new(sel), true)?;
                // Each entity is read in its own dimension.
                for id in self.select(&s, src)? {
                    roots.extend(self.in_ent_level(id, |s| s.ent_compare_nbt(id, Want::ALL)).map(Tag::Compound));
                }
            }
            ("block", Some(at)) => {
                let p = self.resolve_pos(&crate::command::args::coords(&mut crate::command::reader::Reader::new(at), false, true)?, src);
                let b = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
                if self.chunk_there(ChunkPos::of_block(b[0], b[2])) {
                    roots.extend(self.block_entity_view(b).map(Tag::Compound));
                }
            }
            ("storage", Some(id)) => roots.push(self.cmd.storage.get(id).clone()),
            _ => {}
        }
        let Ok(path) = crate::command::args::stored_path(&mut crate::command::reader::Reader::new(path)) else { return Ok(Text::empty()) };
        let found: Vec<Tag> = roots.iter().flat_map(|r| super::data::path_get(&path, r)).map(std::borrow::Cow::into_owned).collect();
        let sep = match c.get("separator") {
            Some(s) => self.resolve_text(&Text(s.clone()), src, target, depth + 1)?,
            None => Text::plain(", "),
        };
        let parts: Vec<Text> = if on("interpret") {
            // A value that is no text is left out, and so is one that cannot be filled in.
            let texts = found.iter().filter_map(|tag| crate::game::component_format::text(tag).result().ok());
            texts.filter_map(|text| self.resolve_text(&Text(text), src, target, depth + 1).ok()).collect()
        } else if on("plain") {
            found.iter().map(super::data::pretty_plain).collect()
        } else {
            found.iter().map(super::data::pretty).collect()
        };
        // The others follow the first as its own.
        let mut parts = crate::text::between(parts, sep);
        Ok(parts.next().map_or_else(Text::empty, |first| first.append_all(parts)))
    }

    pub(super) fn cmd_title(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_players(a, "targets", src)?;
        let path = a.path();
        let op = path.get(2).copied().unwrap_or("");
        let mut events: Vec<(i32, CmdEvent)> = Vec::new();
        let key = match op {
            "clear" => {
                for &id in &targets {
                    events.push((id, CmdEvent::ClearTitle { reset: false }));
                }
                "commands.title.cleared"
            }
            "reset" => {
                for &id in &targets {
                    events.push((id, CmdEvent::ClearTitle { reset: true }));
                }
                "commands.title.reset"
            }
            "times" => {
                let (fade_in, stay, fade_out) = (a.int("fadeIn").unwrap_or(10), a.int("stay").unwrap_or(70), a.int("fadeOut").unwrap_or(20));
                for &id in &targets {
                    events.push((id, CmdEvent::TitleTimes { fade_in, stay, fade_out }));
                }
                "commands.title.times"
            }
            "title" | "subtitle" | "actionbar" => {
                let kind = match op {
                    "title" => TitleKind::Title,
                    "subtitle" => TitleKind::Subtitle,
                    _ => TitleKind::ActionBar,
                };
                let msg = a.text("title").cloned().unwrap_or_default();
                for &id in &targets {
                    let text = self.resolve_text(&msg, src, Some(id), 0)?;
                    events.push((id, CmdEvent::Title { kind, text }));
                }
                match kind {
                    TitleKind::Title => "commands.title.show.title",
                    TitleKind::Subtitle => "commands.title.show.subtitle",
                    TitleKind::ActionBar => "commands.title.show.actionbar",
                }
            }
            _ => return Err(CmdError::key("command.unknown.argument")),
        };
        for (id, ev) in events {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Cmd(Arc::new(ev)));
            }
        }
        self.feedback_many(src, &targets, key, Vec::new(), true);
        Ok(targets.len() as i32)
    }

    /// Feedback for a command applied to players: `<key>.single` naming the one player,
    /// or `<key>.multiple` with the count. `args` follow the player in both.
    pub(in crate::game::sim) fn feedback_many(&mut self, src: &Source, ids: &[i32], key: &str, args: Vec<Text>, broadcast: bool) {
        let first = if ids.len() == 1 { self.display_name(ids[0]) } else { t(ids.len()) };
        let mut all = vec![first];
        all.extend(args);
        let key = format!("{key}.{}", if ids.len() == 1 { "single" } else { "multiple" });
        ok!(self, src, Text::tr(&key, all), broadcast);
    }

    pub(super) fn cmd_playsound(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let sound = a.str("sound").unwrap_or("minecraft:empty").to_string();
        let path = a.path();
        let category = path.get(2).and_then(|c| SOUND_SOURCES.iter().position(|s| s == c)).unwrap_or(0) as u8;
        let targets = if a.has("targets") { self.arg_players(a, "targets", src)? } else { src.entity.filter(|id| self.is_player(*id)).into_iter().collect() };
        let pos = if a.has("pos") { self.arg_pos(a, "pos", src)? } else { src.pos };
        let volume = a.float("volume").unwrap_or(1.0);
        let pitch = a.float("pitch").unwrap_or(1.0);
        let min_volume = a.float("minVolume").unwrap_or(0.0);
        let range = if volume > 1.0 { 16.0 * volume as f64 } else { 16.0 };
        let seed = fastrand::i64(..);
        let mut played = Vec::new();
        for id in targets {
            let Some(p) = self.players.get(&id).filter(|p| p.snap.dim == src.dim) else { continue };
            let (dx, dy, dz) = (pos[0] - p.snap.pos.x, pos[1] - p.snap.pos.y, pos[2] - p.snap.pos.z);
            let d2 = dx * dx + dy * dy + dz * dz;
            let (mut at, mut vol) = (pos, volume);
            if d2 > range * range {
                if min_volume <= 0.0 {
                    continue;
                }
                let d = d2.sqrt();
                at = [p.snap.pos.x + dx / d * 2.0, p.snap.pos.y + dy / d * 2.0, p.snap.pos.z + dz / d * 2.0];
                vol = min_volume;
            }
            p.send(Event::Cmd(Arc::new(CmdEvent::Sound { id: sound.clone(), range: None, category, pos: at, volume: vol, pitch, seed })));
            played.push(id);
        }
        if played.is_empty() {
            return Err(CmdError::key("commands.playsound.failed"));
        }
        let who = if played.len() == 1 { self.display_name(played[0]) } else { t(played.len()) };
        let key = if played.len() == 1 { "commands.playsound.success.single" } else { "commands.playsound.success.multiple" };
        ok!(self, src, Text::tr(key, vec![t(&sound), who]), true);
        Ok(played.len() as i32)
    }

    pub(super) fn cmd_stopsound(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_players(a, "targets", src)?;
        let path = a.path();
        let category = path.get(2).and_then(|c| SOUND_SOURCES.iter().position(|s| s == c)).map(|c| c as u8);
        let sound = a.str("sound").map(str::to_string);
        for &id in &targets {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Cmd(Arc::new(CmdEvent::StopSound { category, id: sound.clone() })));
            }
        }
        let msg = match (category, &sound) {
            (Some(c), Some(s)) => Text::tr("commands.stopsound.success.source.sound", vec![t(s), t(SOUND_SOURCES[c as usize])]),
            (Some(c), None) => Text::tr("commands.stopsound.success.source.any", vec![t(SOUND_SOURCES[c as usize])]),
            (None, Some(s)) => Text::tr("commands.stopsound.success.sourceless.sound", vec![t(s)]),
            (None, None) => Text::key("commands.stopsound.success.sourceless.any"),
        };
        ok!(self, src, msg, true);
        Ok(targets.len() as i32)
    }

    pub(super) fn cmd_seed(&mut self, src: &Source) -> CResult<i32> {
        // (Worlds plugins make can have one of their own.)
        let seed = if self.dim().is_spare() { self.world.seed() } else { self.cmd.seed };
        let text = Text::tr("chat.square_brackets", vec![Text::plain(seed.to_string()).color("green").copy_on_click(&seed.to_string()).hover(Text::key("chat.copy.click")).insertion(&seed.to_string())]);
        ok!(self, src, Text::tr("commands.seed.success", vec![text]), false);
        Ok(seed as i32)
    }

    pub(super) fn cmd_version(&mut self, src: &Source) -> CResult<i32> {
        let p = crate::java::PROTOCOL;
        for line in [
            Text::key("commands.version.header"),
            Text::tr("commands.version.id", vec![t("26.4.1")]),
            Text::tr("commands.version.name", vec![t("26.4.1")]),
            Text::tr("commands.version.data", vec![t(crate::data::generated::DATA_VERSION)]),
            Text::tr("commands.version.series", vec![t("main")]),
            Text::tr("commands.version.protocol", vec![t(p), t(format!("0x{p:x}"))]),
            Text::tr("commands.version.build_time", vec![t(concat!("Flint ", env!("CARGO_PKG_VERSION")))]),
            Text::tr("commands.version.pack.resource", vec![t(format!("{}.0", crate::java::RESOURCE_PACK_FORMAT))]),
            Text::tr("commands.version.pack.data", vec![t(format!("{}.{}", super::packmeta::DATA_FORMAT.0, super::packmeta::DATA_FORMAT.1))]),
            Text::key("commands.version.stable.yes"),
        ] {
            self.tell(src, line);
        }
        Ok(1)
    }

    pub(super) fn cmd_stop(&mut self, src: &Source) -> CResult<i32> {
        ok!(self, src, Text::key("commands.stop.stopping"), true);
        self.cmd.control.stop.notify_one();
        Ok(1)
    }

    pub(super) fn cmd_save_all(&mut self, _a: &Args, src: &Source) -> CResult<i32> {
        ok!(self, src, Text::key("commands.save.saving"), false);
        if let Some(s) = &self.s.seat {
            s.all_save();
        }
        self.save_all_blocking();
        self.save_cmd();
        // `saveAllChunks` tells management connections.
        self.cmd.control.notify().send_bare("server/saving");
        let saved: usize = self.worlds.open().iter().map(|w| w.save_all()).sum();
        self.cmd.control.notify().send_bare("server/saved");
        crate::files::settle(true);
        log::info!("Saved {saved} chunk(s)");
        if crate::world::disk::low(&self.world.dir) {
            self.warn_of_low_disk();
        }
        ok!(self, src, Text::key("commands.save.success"), true);
        Ok(1)
    }

    pub(super) fn cmd_save_toggle(&mut self, src: &Source, on: bool) -> CResult<i32> {
        use std::sync::atomic::Ordering::Relaxed;
        let was_off = self.cmd.control.no_autosave.load(Relaxed);
        if on {
            if !was_off {
                return Err(CmdError::key("commands.save.alreadyOn"));
            }
            self.cmd.control.no_autosave.store(false, Relaxed);
            ok!(self, src, Text::key("commands.save.enabled"), true);
        } else {
            if was_off {
                return Err(CmdError::key("commands.save.alreadyOff"));
            }
            self.cmd.control.no_autosave.store(true, Relaxed);
            ok!(self, src, Text::key("commands.save.disabled"), true);
        }
        Ok(1)
    }

    pub(super) fn cmd_setidletimeout(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let m = a.int("minutes").unwrap_or(0);
        self.cmd.admin.settings.player_idle_timeout = m;
        crate::config::save_setting("player_idle_timeout", &m.to_string());
        if m > 0 {
            ok!(self, src, Text::tr("commands.setidletimeout.success", vec![t(m)]), true);
        } else {
            ok!(self, src, Text::key("commands.setidletimeout.success.disabled"), true);
        }
        Ok(m)
    }

    pub(super) fn cmd_random(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        match path.get(1).copied().unwrap_or("") {
            "value" | "roll" => {
                let Some(Arg::IntRange((lo, hi))) = a.get("range") else { return Err(CmdError::key("commands.random.error.range_too_small")) };
                let lo = lo.unwrap_or(i32::MIN as i64);
                let hi = hi.unwrap_or(i32::MAX as i64);
                let span = hi - lo;
                if span <= 0 {
                    return Err(CmdError::key("commands.random.error.range_too_small"));
                }
                if span >= i32::MAX as i64 {
                    return Err(CmdError::key("commands.random.error.range_too_large"));
                }
                // `Mth.randomBetweenInclusive`, from the sequence named if there is one.
                let v = match a.str("sequence") {
                    Some(id) => lo + self.sequences.get(id).lock().next_int_bound(span as i32 + 1) as i64,
                    None => lo + fastrand::i64(0..=span),
                };
                if path[1] == "roll" {
                    let name = self.source_name(src);
                    self.broadcast_message(Text::tr("commands.random.roll", vec![name, t(v), t(lo), t(hi)]));
                } else {
                    ok!(self, src, Text::tr("commands.random.sample.success", vec![t(v)]), false);
                }
                Ok(v as i32)
            }
            "reset" => {
                let on = |k: &str| !matches!(a.get(k), Some(Arg::Bool(false)));
                let how = a.int("seed").map(|salt| crate::game::sequences::How { salt, world_seed: on("includeWorldSeed"), sequence_id: on("includeSequenceId") });
                if let Some(id) = a.str("sequence").map(str::to_string) {
                    self.sequences.reset(&id, how);
                    ok!(self, src, Text::tr("commands.random.reset.success", vec![t(id)]), false);
                    return Ok(1);
                }
                let n = self.sequences.clear(how) as i32;
                ok!(self, src, Text::tr("commands.random.reset.all.success", vec![t(n)]), false);
                Ok(n)
            }
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    pub(super) fn cmd_transfer(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let host = a.str("hostname").unwrap_or("").to_string();
        let said = a.int("port");
        let targets = if a.has("players") { self.arg_players(a, "players", src)? } else { src.entity.filter(|id| self.is_player(*id)).into_iter().collect() };
        if targets.is_empty() {
            return Err(CmdError::key("commands.transfer.error.no_players"));
        }
        // (Where nobody says, Bedrock's servers listen elsewhere.)
        let port_of = |p: &Player| said.unwrap_or(if p.snap.edition == Edition::Bedrock { 19132 } else { 25565 });
        let port = self.players.get(&targets[0]).map_or(25565, port_of);
        for &id in &targets {
            if let Some(p) = self.players.get(&id) {
                let port = port_of(p);
                p.send(Event::Cmd(Arc::new(CmdEvent::Transfer { host: host.clone(), port })));
            }
        }
        self.feedback_many(src, &targets, "commands.transfer.success", vec![t(&host), t(port)], true);
        Ok(targets.len() as i32)
    }
}
