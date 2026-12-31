//! `/attribute` on players and mobs (vanilla `AttributeCommand`).

use super::*;
use crate::game::attribute::{self, Modifier, OPERATIONS};
use crate::game::mob::types_gen::attr::INFO;
use crate::game::mob::MobType;

/// What one attribute looks like on an entity.
pub(super) struct View {
    value: f64,
    base: f64,
}

/// The attribute with a name, with or without `minecraft:` in front.
pub(super) fn attr_named(name: &str) -> Option<u8> {
    let short = crate::command::reader::short_id(name);
    INFO.iter().position(|i| i.0 == short).map(|i| i as u8)
}

impl Sim {
    /// The attribute on a living entity: Err(no attribute) or Err(not living).
    pub(super) fn attr_view(&self, id: i32, a: u8) -> Result<Option<View>, ()> {
        if let Some(p) = self.players.get(&id) {
            if !attribute::player_has(a) {
                return Ok(None);
            }
            let at = p.attrs.iter().find(|x| x.id == a);
            return Ok(Some(View { value: p.attr(a), base: at.map_or(attribute::player_default(a), |x| x.base) }));
        }
        match self.mob(id) {
            Some(m) if m.t.has(MobType::LIVING) => {
                if !m.attrs.has(a) {
                    return Ok(None);
                }
                Ok(Some(View { value: m.attrs.get(a), base: m.attrs.base(a) }))
            }
            _ => Err(()),
        }
    }

    /// The modifiers of an attribute on an entity: names and amounts.
    pub(super) fn attr_modifiers(&self, id: i32, a: u8) -> impl Iterator<Item = (&str, f64)> {
        let player = self.players.get(&id).and_then(|p| p.attrs.iter().find(|x| x.id == a));
        let of_player = player.into_iter().flat_map(|x| x.mods.iter().map(|m| (m.id.as_str(), m.amount)));
        let of_mob = self.mob(id).into_iter().flat_map(move |m| m.attrs.modifiers().iter().filter(move |x| x.attr == a).map(|x| (&*x.id, x.amount)));
        of_player.chain(of_mob)
    }

    /// What an attribute comes to, for a plugin.
    pub(in crate::game::sim) fn attr_value(&self, id: i32, name: &str) -> Option<f64> {
        let at = attr_named(name)?;
        self.attr_view(id, at).ok().flatten().map(|v| v.value)
    }

    /// An attribute that a plugin names, if this player or mob has it.
    pub(in crate::game::sim) fn attr_of(&self, id: i32, name: &str) -> Result<u8, String> {
        let at = attr_named(name).ok_or_else(|| crate::plugin::near::attribute(name))?;
        match self.attr_view(id, at) {
            Err(()) => Err(format!("entity {id} is not alive, so it has no attributes")),
            Ok(None) => Err(format!("entity {id} has no attribute {name}")),
            Ok(Some(_)) => Ok(at),
        }
    }

    /// Set an attribute's base value for a plugin.
    pub(in crate::game::sim) fn set_attr_base(&mut self, id: i32, name: &str, base: f64) -> Result<(), String> {
        let at = self.attr_of(id, name)?;
        if self.is_player(id) {
            self.edit_player_attr(id, at, |b, _| *b = base);
        } else {
            self.edit_mob_attr(id, |m, _| m.set_base(at, base));
            // A plugin that asks for less health sees it at once.
            if let Some(m) = self.mob_mut(id).filter(|m| m.health > m.max_health()) {
                m.set_health(m.max_health());
            }
        }
        Ok(())
    }

    /// A modifier of Flint's own (which adds): this much, or none any more.
    pub(in crate::game::sim) fn own_modifier(&mut self, id: i32, at: u8, name: &'static str, amount: Option<f64>) {
        if self.is_player(id) {
            self.edit_player_attr(id, at, |_, mods| {
                mods.retain(|m| m.id != name);
                mods.extend(amount.map(|amount| Modifier { id: name.into(), amount, op: 0 }));
            });
        } else {
            self.edit_mob_attr(id, |m, _| match amount {
                Some(amount) => m.set_modifier(at, name, amount, 0),
                None => m.remove_modifier(at, name),
            });
        }
    }

    /// Change a player's saved attribute entry (vanilla keeps base values and permanent
    /// modifiers in the player's `attributes` list), then work the values out again.
    pub(in crate::game::sim) fn edit_player_attr(&mut self, id: i32, a: u8, f: impl FnOnce(&mut f64, &mut Vec<Modifier>)) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let saved = attribute::saved(p);
        let (mut base, mut mods) = saved.iter().find(|s| s.0 == a).map_or((attribute::player_default(a), Vec::new()), |s| (s.1, s.2.clone()));
        f(&mut base, &mut mods);
        attribute::save(&mut p.extra, a, base, &mods);
        p.refresh_attrs();
    }

    fn edit_mob_attr(&mut self, id: i32, f: impl FnOnce(&mut crate::game::mob::attrs::Attrs, &'static MobType)) {
        let Some(m) = self.mob_mut(id) else { return };
        let t = m.t;
        // (A lower maximum takes health away at the end of its tick: `refreshDirtyAttributes`.)
        f(&mut m.attrs, t);
    }

    pub(super) fn cmd_attribute(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let target = self.arg_entity(a, "target", src)?;
        // Everything below is about the target, in its own level.
        self.enter_ent(target);
        let name = match a.get("attribute") {
            Some(Arg::Id(id)) => id,
            _ => return Err(CmdError::key("argument.id.invalid")),
        };
        let short = crate::command::reader::short_id(name);
        let Some(at) = attr_named(name) else {
            return Err(CmdError::tr("argument.resource.not_found", vec![t(name), t("minecraft:attribute")]));
        };
        let quiet = self.unheard(src);
        let desc = if quiet { Text::empty() } else { Text::key(&format!("attribute.name.{short}")) };
        let who = self.name_told(target, src);
        let view = match self.attr_view(target, at) {
            Err(()) => return Err(CmdError::tr("commands.attribute.failed.entity", vec![who])),
            Ok(None) => return Err(CmdError::tr("commands.attribute.failed.no_attribute", vec![who, desc])),
            Ok(Some(v)) => v,
        };
        let player = self.is_player(target);
        let path = a.path();
        let scale = a.double("scale").unwrap_or(1.0);
        let modifier_id = match a.get("id") {
            Some(Arg::Id(id)) => &**id,
            _ => "",
        };
        let there = self.attr_modifiers(target, at).find(|m| m.0 == modifier_id).map(|m| m.1);
        // (Packs take away what may be there from everybody, tick after tick.)
        let failed = |key, args: fn(Text, Text, Text) -> Vec<Text>, desc, who| if quiet { CmdError::key(key) } else { CmdError::tr(key, args(t(modifier_id), desc, who)) };
        match (path.get(3).copied(), path.get(4).copied()) {
            (Some("get"), _) => {
                ok!(self, src, Text::tr("commands.attribute.value.get.success", vec![desc, who, jd(view.value)]), false);
                Ok((view.value * scale) as i32)
            }
            (Some("base"), Some("get")) => {
                ok!(self, src, Text::tr("commands.attribute.base_value.get.success", vec![desc, who, jd(view.base)]), false);
                Ok((view.base * scale) as i32)
            }
            (Some("base"), Some("set")) => {
                let v = a.double("value").unwrap_or(0.0);
                if player {
                    self.edit_player_attr(target, at, |b, _| *b = v);
                } else {
                    self.edit_mob_attr(target, |m, _| m.set_base(at, v));
                }
                ok!(self, src, Text::tr("commands.attribute.base_value.set.success", vec![desc, who, jd(v)]), false);
                Ok(1)
            }
            (Some("base"), Some("reset")) => {
                // (`AttributeMap.resetBaseValue`: one that nobody changed is not saved for that.)
                let v = if player {
                    let d = attribute::player_default(at);
                    if view.base != d {
                        self.edit_player_attr(target, at, |b, _| *b = d);
                    }
                    d
                } else {
                    let d = self.mob(target).map(|m| m.usual_attr(at).unwrap_or(INFO[at as usize].1)).unwrap_or(0.0);
                    if view.base != d {
                        self.edit_mob_attr(target, |m, _| m.set_base(at, d));
                    }
                    d
                };
                ok!(self, src, Text::tr("commands.attribute.base_value.reset.success", vec![desc, who, jd(v)]), false);
                Ok(1)
            }
            (Some("modifier"), Some("add")) => {
                if there.is_some() {
                    return Err(failed("commands.attribute.failed.modifier_already_present", |id, desc, who| vec![id, desc, who], desc, who));
                }
                let amount = a.double("value").unwrap_or(0.0);
                let op = OPERATIONS.iter().position(|o| path.contains(o)).unwrap_or(0) as u8;
                let mid = modifier_id.to_string();
                if player {
                    self.edit_player_attr(target, at, |_, mods| mods.push(Modifier { id: mid, amount, op }));
                } else {
                    self.edit_mob_attr(target, |m, _| m.set_modifier(at, mid, amount, op));
                }
                ok!(self, src, Text::tr("commands.attribute.modifier.add.success", vec![t(modifier_id), desc, who]), false);
                Ok(1)
            }
            (Some("modifier"), Some("remove")) => {
                let removed = if player {
                    let saved = self.players.get(&target).map(attribute::saved).unwrap_or_default();
                    // (`getAttributeInstance` makes it one of their own.)
                    if let Some(p) = self.players.get_mut(&target) {
                        p.attrs_used |= 1 << at;
                    }
                    let has = saved.iter().any(|s| s.0 == at && s.2.iter().any(|m| m.id == modifier_id));
                    if has {
                        self.edit_player_attr(target, at, |_, mods| mods.retain(|m| m.id != modifier_id));
                    }
                    has
                } else {
                    if there.is_some() {
                        self.edit_mob_attr(target, |m, _| m.remove_modifier(at, modifier_id));
                    } else if self.mob(target).is_some_and(|m| !m.attrs.is_touched(at)) {
                        self.edit_mob_attr(target, |m, _| m.touch(at));
                    }
                    there.is_some()
                };
                if !removed {
                    return Err(failed("commands.attribute.failed.no_modifier", |id, desc, who| vec![desc, who, id], desc, who));
                }
                ok!(self, src, Text::tr("commands.attribute.modifier.remove.success", vec![t(modifier_id), desc, who]), false);
                Ok(1)
            }
            (Some("modifier"), Some("value")) => {
                let Some(v) = there else {
                    return Err(failed("commands.attribute.failed.no_modifier", |id, desc, who| vec![desc, who, id], desc, who));
                };
                ok!(self, src, Text::tr("commands.attribute.modifier.value.get.success", vec![t(modifier_id), desc, who, jd(v)]), false);
                Ok((v * scale) as i32)
            }
            _ => Err(CmdError::key("command.unknown.command")),
        }
    }
}
