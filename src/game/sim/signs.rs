//! Signs and hanging signs, ported from vanilla 26.4.1 (`SignBlock`, `SignBlockEntity`,
//! `SignText` and the `SignApplicator` items): writing on either side, dyes, ink sacs and
//! glow ink sacs, honeycomb wax, and click commands on signs that allow them.
//!
//! A sign's text lives in its block entity in vanilla's own form (`front_text`,
//! `back_text`, `is_waxed`), so signs written by vanilla are read as they are and vanilla
//! reads Flint's. Who is editing a sign is not saved (vanilla does not either). Vanilla
//! ticks every sign to forget an editor who walked away; here that check runs only when
//! someone else touches the sign or the text arrives, so idle signs cost nothing.

use super::commands::{Origin, Source};
use super::interact::{Ib, Use};
use super::textfilter::Writing;
use super::update::P;
use super::*;
use crate::game::blockfx::{Fx, sign_line_width, sign_lines};
use crate::nbt::{Compound, Tag};
use crate::text::Text;
use crate::textfilter::Mask;

/// One side of a sign (vanilla `SignText`).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SignText {
    /// Four text components.
    pub messages: [Tag; 4],
    /// What players with text filtering see, when it differs.
    pub filtered: Option<[Tag; 4]>,
    /// A dye colour name.
    pub color: String,
    pub glowing: bool,
}

impl Default for SignText {
    fn default() -> Self {
        let empty = || Tag::String(String::new());
        SignText { messages: [empty(), empty(), empty(), empty()], filtered: None, color: "black".into(), glowing: false }
    }
}

fn four(list: Option<&[Tag]>) -> Option<[Tag; 4]> {
    let l = list?;
    l.to_vec().try_into().ok()
}

impl SignText {
    /// A side as saved (`SignText.CODEC`); anything invalid reads as an empty side.
    pub(super) fn read(be: &Compound, front: bool) -> SignText {
        be.compound(key(front)).map_or_else(SignText::default, SignText::of)
    }

    /// One side from its saved form, also the form of the `sign_text_front` and
    /// `sign_text_back` item components.
    pub(super) fn of(c: &Compound) -> SignText {
        let Some(messages) = four(c.list("messages")) else { return SignText::default() };
        let color = c.str("color").filter(|n| crate::game::banner::DYES.contains(n)).unwrap_or("black").to_string();
        SignText { messages, filtered: four(c.list("filtered_messages")), color, glowing: c.flag("has_glowing_text") }
    }

    pub(super) fn to_nbt(&self) -> Compound {
        let list = |m: &[Tag; 4]| {
            let id = if m.iter().all(|t| matches!(t, Tag::String(_))) { 8 } else { 10 };
            Tag::List(id, m.to_vec())
        };
        let mut c = Compound::new();
        c.insert("messages", list(&self.messages));
        if let Some(f) = self.filtered.as_ref().filter(|f| **f != self.messages) {
            c.insert("filtered_messages", list(f));
        }
        c.insert("color", Tag::String(self.color.clone()));
        c.insert("has_glowing_text", Tag::Byte(self.glowing as i8));
        c
    }

    /// The lines a player sees, with text filtering on or off (`getMessages`).
    fn seen(&self, filter: bool) -> &[Tag; 4] {
        self.filtered.as_ref().filter(|_| filter).unwrap_or(&self.messages)
    }

    /// `hasMessage`: some line shows text.
    pub(super) fn has_message(&self, filter: bool) -> bool {
        self.seen(filter).iter().any(|m| !Text(m.clone()).to_plain().is_empty())
    }

    /// `hasEditableText`: every line is plain text (styled or not), so the editor can show it.
    pub(super) fn editable(&self, filter: bool) -> bool {
        self.seen(filter).iter().all(|m| match m {
            Tag::String(_) => true,
            Tag::Compound(c) => c.get("text").is_some() || c.0.is_empty(),
            _ => false,
        })
    }

    /// The click events on this side's lines, by their actions.
    fn click_events(&self, filter: bool) -> impl Iterator<Item = (&str, &Compound)> {
        self.seen(filter).iter().filter_map(|m| {
            let e = m.as_compound()?.compound("click_event")?;
            Some((e.str("action")?, e))
        })
    }

    /// `hasAnyClickCommands`.
    fn has_click_commands(&self, filter: bool) -> bool {
        self.click_events(filter).any(|(a, _)| a == "run_command")
    }
}

fn key(front: bool) -> &'static str {
    if front { "front_text" } else { "back_text" }
}

/// The style of a text component: every key but its content.
fn style_of(t: &Tag) -> Compound {
    const STYLE: [&str; 11] = ["color", "font", "bold", "italic", "underlined", "strikethrough", "obfuscated", "shadow_color", "click_event", "hover_event", "insertion"];
    let mut out = Compound::new();
    if let Tag::Compound(c) = t {
        for (k, v) in &c.0 {
            if STYLE.contains(&k.as_str()) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

/// Vanilla `ChatFormatting.stripFormatting`: drop `§` codes.
pub(super) fn strip_formatting(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{a7}' && it.peek().is_some_and(|n| matches!(n.to_ascii_lowercase(), '0'..='9' | 'a'..='f' | 'k'..='o' | 'r')) {
            it.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// What a plugin has for a line of a sign, as long as one may be.
pub(super) fn one_line(line: &str) -> String {
    line.chars().take(384).map(|c| if c == '\n' { ' ' } else { c }).collect()
}

/// `SignBlock.getYRotationDegrees`.
fn sign_yrot(state: u16, kind: Ib) -> f32 {
    match kind {
        Ib::StandingSign | Ib::CeilingHangingSign => kind::get_int(state, "rotation") as f32 * 22.5,
        _ => match kind::value(state, "facing") {
            Some("west") => 90.0,
            Some("north") => 180.0,
            Some("east") => 270.0,
            _ => 0.0,
        },
    }
}

/// `SignBlock.getSignHitboxCenterPosition` (x and z): a wall sign's board hangs on its block.
fn sign_center(state: u16, kind: Ib) -> (f64, f64) {
    if kind != Ib::WallSign {
        return (0.5, 0.5);
    }
    match kind::value(state, "facing") {
        Some("north") => (0.5, 0.9375),
        Some("south") => (0.5, 0.0625),
        Some("west") => (0.9375, 0.5),
        _ => (0.0625, 0.5),
    }
}

fn wrap_degrees(d: f32) -> f32 {
    let mut d = d % 360.0;
    if d >= 180.0 {
        d -= 360.0;
    }
    if d < -180.0 {
        d += 360.0;
    }
    d
}

/// `SignBlockEntity.getSlotPlayerIsFacing`: true for the front.
pub(super) fn facing_front(state: u16, kind: Ib, pos: P, px: f64, pz: f64) -> bool {
    let (cx, cz) = sign_center(state, kind);
    let xd = px - (pos[0] as f64 + cx);
    let zd = pz - (pos[2] as f64 + cz);
    let player_yrot = crate::game::mob::angle_of(zd, xd) - 90.0;
    wrap_degrees(player_yrot - sign_yrot(state, kind)).abs() <= 90.0
}

/// What an item does to a sign (vanilla `SignApplicator`).
enum Applicator {
    Dye(&'static str),
    Ink,
    GlowInk,
    Honeycomb,
}

fn applicator(stack: &ItemStack) -> Option<Applicator> {
    match stack.info().class {
        "DyeItem" => {
            // The `dye` component carries the colour (the item's own unless it was changed).
            let name = match stack.component("dye") {
                Some(t) => t.as_str()?,
                None => stack.info().name.strip_suffix("_dye")?,
            };
            crate::game::banner::DYES.iter().find(|d| **d == name).map(|d| Applicator::Dye(d))
        }
        "InkSacItem" => Some(Applicator::Ink),
        "GlowInkSacItem" => Some(Applicator::GlowInk),
        "HoneycombItem" => Some(Applicator::Honeycomb),
        _ => None,
    }
}

impl Sim {
    /// The sign's block entity type and saved data, if `pos` holds a sign.
    fn sign_entity(&self, pos: P) -> Option<(&'static str, Compound)> {
        let ty = crate::data::block_entities::of(registry().block_index(self.bs(pos)))?;
        matches!(ty, "sign" | "hanging_sign").then(|| (ty, self.world.block_entity(pos[0], pos[1], pos[2]).unwrap_or_default()))
    }

    /// The four lines of one side of a sign as plugins read them, or None where no sign is.
    pub(super) fn sign_says(&self, pos: P, front: bool) -> Option<Vec<String>> {
        let (_, be) = self.sign_entity(pos)?;
        let said = |line| match line {
            // (As it was written, to the letter.)
            Tag::String(said) => said,
            line => Text(line).to_legacy().trim_start_matches("\u{a7}r").trim_end_matches("\u{a7}r").to_string(),
        };
        Some(SignText::read(&be, front).messages.map(said).into())
    }

    /// A plugin writes on a sign. Its dye and its glow stay, and what a click on it did is gone.
    pub(super) fn write_sign(&mut self, pos: P, front: bool, lines: &[String]) -> Result<(), String> {
        let (ty, mut be) = self.sign_entity(pos).ok_or("no sign is there")?;
        if lines.len() > 4 {
            return Err(format!("a side of a sign has four lines, not {}", lines.len()));
        }
        let mut text = SignText::read(&be, front);
        text.filtered = None;
        text.messages = std::array::from_fn(|i| Text::plain(lines.get(i).map_or_else(String::new, |l| one_line(l))).0);
        sign_fields(&mut be, Some((front, &text)), false);
        self.world.set_block_entity(pos[0], pos[1], pos[2], ty, be);
        self.mark_changed(pos);
        Ok(())
    }

    /// A sign in the world reads its data (`SignBlockEntity.resolveLines`): where it has an
    /// operator's rights, the selectors, scores and data in its lines are filled in there and
    /// then. (Data packs get the names of players that way.)
    pub(super) fn sign_loaded(&mut self, pos: P, be: &mut Compound) {
        use crate::game::mob::decor::display::needs_resolving;
        if !be.flag("allow_op_features") {
            return;
        }
        let src = Source {
            origin: Origin::Quiet,
            level: 2,
            entity: None,
            pos: [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5],
            rot: [0.0; 2],
            eyes: false,
            silent: true,
            told: Default::default(),
            dim: self.world.dim(),
        };
        for front in [true, false] {
            let mut text = SignText::read(be, front);
            let mut changed = false;
            for line in text.messages.iter_mut().chain(text.filtered.iter_mut().flatten()).filter(|l| needs_resolving(l)) {
                // (One that cannot be filled in stays as it was written.)
                if let Ok(t) = self.resolve_text(&Text(line.clone()), &src, None, 0) {
                    (*line, changed) = (t.0, true);
                }
            }
            if changed {
                be.insert(key(front), Tag::Compound(text.to_nbt()));
            }
        }
    }

    /// Save a sign and tell everyone who sees it (vanilla `markUpdated`: the block is sent
    /// again, and its block entity follows it).
    fn sign_store(&mut self, pos: P, ty: &'static str, be: Compound) {
        self.world.set_block_entity(pos[0], pos[1], pos[2], ty, be);
        self.mark_changed(pos);
        self.send_block_changes();
    }

    /// Vanilla sends a changed block's block entity right after the block
    /// (`ChunkHolder.broadcastBlockEntityIfNeeded`). Signs do the same, so their text follows
    /// every change of the block (a sign going under water keeps its text on Bedrock, whose
    /// clients take a block update as a blank sign).
    pub(super) fn sign_block_event(&self, pos: P, state: u16) -> Option<Event> {
        let (ty, be) = self.sign_entity(pos)?;
        Some(Event::BlockEntityData { x: pos[0], y: pos[1], z: pos[2], state, ty, data: Arc::new(be) })
    }

    /// Whether someone else holds the sign's editor (`otherPlayerIsEditingSign`). An editor
    /// who left or walked out of reach no longer counts (`clearInvalidPlayerWhoMayEdit`).
    fn sign_other_editor(&mut self, id: i32, pos: P) -> bool {
        let k = pos;
        let Some(&(editor, _)) = self.bx.sign_editors.get(&k) else { return false };
        if self.sign_editor_gone(editor, pos) {
            self.bx.sign_editors.remove(&k);
            return false;
        }
        editor != id
    }

    /// `playerIsTooFarAwayToEdit`: offline, in another dimension, or the sign is beyond the
    /// player's block reach plus four blocks.
    fn sign_editor_gone(&self, editor: i32, pos: P) -> bool {
        let Some(p) = self.players.get(&editor).filter(|p| p.snap.dim == self.players.dim) else { return true };
        !p.reaches_block(pos, 4.0)
    }

    /// `SignBlock.openTextEdit`.
    fn sign_open(&mut self, id: i32, pos: P, front: bool) {
        self.bx.sign_editors.insert(pos, (id, front));
        // The client needs the sign itself before the editor opens on it.
        self.send_block_changes();
        let state = self.bs(pos);
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Fx(Fx::OpenSign { pos, front, state }));
        }
    }

    /// A sign was placed. `applyImplicitComponents`: its text and wax are the item's
    /// `sign_text_front`, `sign_text_back` and `waxed` components (blank and unwaxed on a
    /// plain sign), whatever block entity data the item also had. Then `setPlacedBy`: the
    /// editor opens on the front.
    pub(super) fn sign_placed(&mut self, by: Option<i32>, pos: P, stack: &ItemStack) {
        let Some((ty, mut be)) = self.sign_entity(pos) else { return };
        for (front, component) in [(true, "sign_text_front"), (false, "sign_text_back")] {
            let text = match stack.component(component) {
                Some(Tag::Compound(c)) => SignText::of(c),
                _ => SignText::default(),
            };
            be.insert(key(front), Tag::Compound(text.to_nbt()));
        }
        be.insert("is_waxed", Tag::Byte(stack.component("waxed").is_some() as i8));
        self.sign_store(pos, ty, be.clone());
        if let Some(id) = by
            && be.int("is_waxed").unwrap_or(0) == 0
            && SignText::read(&be, true).editable(self.filters(id))
        {
            self.sign_open(id, pos, true);
        }
    }

    /// `executeClickCommandsIfPresent`: run the commands on the side's lines if the sign
    /// allows them, else tell the player they are off. Returns whether a line had one.
    fn sign_click_commands(&mut self, id: i32, pos: P, be: &Compound, front: bool) -> bool {
        let text = SignText::read(be, front);
        enum Click {
            Command(String),
            Dialog(Tag),
        }
        let allowed = be.flag("allow_op_features");
        let mut any = false;
        let mut commands = Vec::new();
        for (action, event) in text.click_events(self.filters(id)) {
            match action {
                "run_command" => {
                    any = true;
                    commands.extend(event.str("command").filter(|_| allowed).map(|c| Click::Command(c.to_string())));
                }
                "show_dialog" => {
                    any = true;
                    commands.extend(event.get("dialog").filter(|_| allowed).map(|d| Click::Dialog(d.clone())));
                }
                "custom" => any = true,
                _ => {}
            }
        }
        for c in commands {
            match c {
                Click::Command(c) => self.sign_run_command(id, pos, &c),
                Click::Dialog(d) => self.show_dialog(id, &d),
            }
        }
        if !allowed && any {
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Message { text: Arc::new(Text::key("sign.click_actions_disabled").color("red")), overlay: true });
            }
        }
        any
    }

    /// A sign's command runs as the player, from the middle of the sign, with game master
    /// rights and no feedback (vanilla `createCommandSourceStack`).
    fn sign_run_command(&mut self, id: i32, pos: P, line: &str) {
        let Some(mut src) = self.player_source(id) else { return };
        src.level = 2;
        src.pos = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        src.rot = [0.0, 0.0];
        src.silent = true;
        self.run_command(src, line);
    }

    /// `SignBlock.useItemOn` and `useWithoutItem` (and the hanging signs' own `useItemOn`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn sign_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16, kind: Ib, face: u8) -> Use {
        let Some((ty, be)) = self.sign_entity(pos) else { return Use::Pass };
        let Some(p) = self.players.get(&id) else { return Use::Pass };
        let stack = p.inv.slots[slot].clone();
        let (may_build, filter) = (p.gamemode != 2, p.text_filter);
        let front = facing_front(state, kind, pos, p.snap.pos.x, p.snap.pos.z);
        let waxed = be.flag("is_waxed");
        let text = SignText::read(&be, front);
        // A hanging sign held against the underside (or the narrow side of a wall hanging
        // sign) hangs below it instead (`shouldTryToChainAnotherHangingSign`).
        if stack.info().class == "HangingSignItem" && !(waxed && text.has_click_commands(filter)) {
            let chain = match kind {
                Ib::CeilingHangingSign => face == 0,
                Ib::WallHangingSign => {
                    let facing_x = matches!(kind::value(state, "facing"), Some("east" | "west"));
                    let hit_x = face >= 4;
                    face < 2 || facing_x != hit_x
                }
                _ => false,
            };
            if chain {
                return Use::Pass;
            }
        }
        if let Some(a) = applicator(&stack).filter(|_| may_build && !waxed) {
            if !self.sign_other_editor(id, pos) && (matches!(a, Applicator::Honeycomb) || text.has_message(filter)) && self.sign_apply(pos, ty, &be, front, text.clone(), a) {
                let be = self.world.block_entity(pos[0], pos[1], pos[2]).unwrap_or_default();
                self.sign_click_commands(id, pos, &be, front);
                self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
                self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by_block(Some(id), state));
                self.consume_one(id, slot);
                self.swing(id);
                return Use::Done;
            }
        }
        // `TRY_WITH_EMPTY_HAND`: only the main hand goes on to the block itself.
        if hand != 0 {
            return Use::Pass;
        }
        let executed = self.sign_click_commands(id, pos, &be, front);
        if waxed {
            let java = if registry().block_of(state).name.ends_with("_hanging_sign") { "block.hanging_sign.waxed_interact_fail" } else { "block.sign.waxed_interact_fail" };
            self.play(pos, java, "block.sign.waxed_interact_fail", 1.0, 1.0);
            self.swing_server(id);
            return Use::Bare;
        }
        if executed {
            self.swing_server(id);
            return Use::Bare;
        }
        if may_build && text.editable(filter) && !self.sign_other_editor(id, pos) {
            self.sign_open(id, pos, front);
            self.swing_server(id);
            return Use::Bare;
        }
        Use::Pass
    }

    /// `SignApplicator.tryApplyToSign`: true when the sign changed.
    fn sign_apply(&mut self, pos: P, ty: &'static str, be: &Compound, front: bool, mut text: SignText, a: Applicator) -> bool {
        let mut be = be.clone();
        let (java, bedrock) = match a {
            Applicator::Dye(color) => {
                if text.color == color {
                    return false;
                }
                text.color = color.to_string();
                ("item.dye.use", 1065)
            }
            Applicator::Ink | Applicator::GlowInk => {
                let glow = matches!(a, Applicator::GlowInk);
                if text.glowing == glow {
                    return false;
                }
                text.glowing = glow;
                (if glow { "item.glow_ink_sac.use" } else { "item.ink_sac.use" }, 1066)
            }
            Applicator::Honeycomb => {
                if be.flag("is_waxed") {
                    return false;
                }
                ("item.honeycomb.wax_on", 2030)
            }
        };
        if matches!(a, Applicator::Honeycomb) {
            sign_fields(&mut be, None, true);
        } else {
            sign_fields(&mut be, Some((front, &text)), false);
        }
        self.sign_store(pos, ty, be);
        // Bedrock's clients play the sounds of their events by themselves.
        self.play(pos, java, "", 1.0, 1.0);
        let java = if matches!(a, Applicator::Honeycomb) { 3003 } else { 0 };
        self.broadcast(Event::LevelEvent { x: pos[0], y: pos[1], z: pos[2], java, bedrock, data: 0 });
        true
    }

    /// The sign editor closed (vanilla `handleSignUpdate`).
    pub(super) fn sign_update(&mut self, id: i32, pos: P, front: bool, lines: [String; 4]) {
        let lines = lines.map(|l| strip_formatting(&l));
        if let Some(Writing::Sign { lines, .. }) = self.hold_writing(id, Writing::Sign { pos, front, lines }) {
            self.sign_written(id, pos, front, lines, &[]);
        }
    }

    /// `updateSignText`: the text is there, with what the chat filter takes out of each line (no
    /// masks without a filter).
    pub(super) fn sign_written(&mut self, id: i32, pos: P, front: bool, lines: [String; 4], masks: &[Mask]) {
        if !self.world.is_loaded(ChunkPos::of_block(pos[0], pos[2])) {
            return;
        }
        let Some((ty, mut be)) = self.sign_entity(pos) else { return };
        let k = pos;
        let editor = self.bx.sign_editors.get(&k).map(|e| e.0);
        if be.flag("is_waxed") || editor != Some(id) || self.sign_editor_gone(id, pos) {
            if editor.is_some_and(|e| self.sign_editor_gone(e, pos)) {
                self.bx.sign_editors.remove(&k);
            }
            if let Some(p) = self.players.get(&id) {
                log::warn!("Player {} just tried to change non-editable sign", p.snap.name);
            }
            self.sign_as_it_is(id, pos);
            return;
        }
        // A plugin may keep the old text or write other lines (`on-sign-change`).
        let typed = lines.clone();
        let Some(lines) = self.plugin_sign_change(id, pos, front, lines) else {
            self.bx.sign_editors.remove(&k);
            self.sign_store(pos, ty, be);
            return;
        };
        let mut text = SignText::read(&be, front);
        // Who has text filtering on writes the filtered lines for everybody.
        let filter = self.filters(id);
        let shown = text.seen(filter).clone();
        let mut filtered = shown.clone();
        let bedrock = self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock);
        let width = sign_line_width(ty == "hanging_sign");
        for (i, line) in lines.iter().enumerate() {
            // Each line keeps the style it had (`updateMessages`).
            let mut style = style_of(&shown[i]);
            let line = if bedrock {
                // Bedrock's players write colours as `§` codes, and get those of a line back
                // with it: what they left alone stays, else their codes stand for its colours.
                if *line == sign_lines(&Text(shown[i].clone()).to_bedrock(), width)[0] {
                    continue;
                }
                style.0.retain(|(k, _)| !matches!(k.as_str(), "color" | "bold" | "italic" | "obfuscated"));
                line.clone()
            } else if *line != typed[i] {
                // (A plugin's own words, in the colours that it gives them.)
                if line.contains('\u{a7}') {
                    style.0.retain(|(k, _)| !matches!(k.as_str(), "color" | "bold" | "italic" | "obfuscated"));
                }
                line.clone()
            } else {
                strip_formatting(line)
            };
            let styled = |line: String| {
                let line = Text::plain(line);
                if style.0.is_empty() {
                    return line.0;
                }
                let mut c = line.into_compound();
                c.0.extend(style.0.iter().cloned());
                Tag::Compound(c)
            };
            let hidden = masks.get(i).filter(|_| line == typed[i]).map_or_else(|| line.clone(), |m| m.or_empty(&line));
            text.messages[i] = styled(if filter { hidden.clone() } else { line });
            filtered[i] = styled(hidden);
        }
        text.filtered = (filtered != text.messages).then_some(filtered);
        sign_fields(&mut be, Some((front, &text)), false);
        self.bx.sign_editors.remove(&k);
        let before = if self.log.is_some() { self.block_entity_data(pos) } else { None };
        self.sign_store(pos, ty, be);
        self.sign_noted(id, pos, before);
    }
}

impl Sim {
    /// Bedrock's sign editor closed: its client sends both sides' whole text, and the side
    /// that was open is the one that changes.
    pub(super) fn sign_update_bedrock(&mut self, id: i32, pos: P, front_text: &str, back_text: &str) {
        let Some(&(_, front)) = self.bx.sign_editors.get(&pos).filter(|e| e.0 == id) else { return self.sign_as_it_is(id, pos) };
        let hanging = self.sign_entity(pos).is_some_and(|(ty, _)| ty == "hanging_sign");
        let lines = sign_lines(if front { front_text } else { back_text }, sign_line_width(hanging));
        if let Some(Writing::Sign { lines, .. }) = self.hold_writing(id, Writing::Sign { pos, front, lines }) {
            self.sign_written(id, pos, front, lines, &[]);
        }
    }

    /// A Bedrock client has already put down what it wrote: where that was refused it is told
    /// what the sign says, as Mojang's server does.
    fn sign_as_it_is(&self, id: i32, pos: P) {
        if let Some(p) = self.players.get(&id).filter(|p| p.snap.edition == Edition::Bedrock && p.reaches_block(pos, 4.0))
            && let Some(sign) = self.sign_block_event(pos, self.bs(pos))
        {
            p.send(sign);
        }
    }
}

/// Write a sign's fields the way vanilla saves them (`saveAdditional`): both sides and the
/// wax flag are always there.
fn sign_fields(be: &mut Compound, side: Option<(bool, &SignText)>, wax: bool) {
    for front in [true, false] {
        match side {
            Some((f, text)) if f == front => be.insert(key(front), Tag::Compound(text.to_nbt())),
            _ => {
                if be.compound(key(front)).is_none() {
                    be.insert(key(front), Tag::Compound(SignText::default().to_nbt()));
                }
            }
        }
    }
    if wax || be.get("is_waxed").is_none() {
        be.insert("is_waxed", Tag::Byte(wax as i8));
    }
}
