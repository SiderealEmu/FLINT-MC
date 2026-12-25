//! Bedrock's `/event entity <target> <event>` (`bedrock_own`): mobs are told of something by the
//! name Mojang's behaviour files give it, and do what they do there: a creeper lights its fuse, a
//! calf grows up, a pig becomes a zombified piglin. `data/bedrock_events.txt` has every name of
//! every mob (made by tools/gen_bedrock_events.py, which says how to read it) with what it changes
//! that players see. Held to Mojang's server (1.26.71; tools/bedrock_diff, script `stirred`).

use super::data::DataTarget;
use super::*;
use crate::data::items::item_id;
use crate::game::effect::{self, Effect};
use crate::game::item::ItemStack;
use crate::game::mob::kinds::{camel, copper_golem, creaking, hoglin, horse, mooshroom, piglin_base, raider, skeleton, sniffer, sulfur_cube, tame, villager, zombie, zombie_villager};
use crate::game::mob::types_gen::{base, id as ty};
use crate::game::mob::{self, Action, Cx, Mob, combat, convert, gear, slot};
use crate::nbt::Tag;

const EVENTS: &str = include_str!("../../../data/bedrock_events.txt");

/// What an event does to a mob, both by Bedrock's names. None if the mob knows no such event.
fn deeds_of(mob: &str, event: &str) -> Option<&'static str> {
    let mob = mob.strip_prefix("minecraft:").unwrap_or(mob);
    let mut lines = EVENTS.lines().skip_while(|l| l.strip_prefix('#') != Some(mob)).skip(1).take_while(|l| !l.starts_with('#'));
    lines.find_map(|l| {
        let (name, deeds) = l.split_once(' ').unwrap_or((l, ""));
        (name == event).then_some(deeds)
    })
}

/// The pieces of a text between the `at`s that stand outside brackets.
fn split(text: &str, at: char) -> Vec<&str> {
    let (mut depth, mut from, mut out) = (0, 0, Vec::new());
    for (i, c) in text.char_indices() {
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' => depth -= 1,
            c if c == at && depth == 0 => {
                out.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[from..]);
    out
}

/// The deeds of a line, one by one; `roll(n)` says which of n chances it is.
fn settle<'a>(deeds: &'a str, roll: &mut dyn FnMut(u32) -> u32, out: &mut Vec<&'a str>) {
    for deed in split(deeds, ' ').into_iter().filter(|d| !d.is_empty()) {
        let Some(ways) = deed.strip_prefix('(').and_then(|d| d.strip_suffix(')')) else {
            out.push(deed);
            continue;
        };
        let ways: Vec<(u32, &str)> = split(ways, '|')
            .into_iter()
            .map(|w| {
                let (n, does) = w.split_once(' ').unwrap_or((w, ""));
                (n.parse().unwrap_or(0), does)
            })
            .collect();
        let mut n = roll(ways.iter().map(|w| w.0).sum::<u32>().max(1));
        for (weight, does) in ways {
            if n < weight {
                settle(does, roll, out);
                break;
            }
            n -= weight;
        }
    }
}

/// One of the deeds that are no data, done by the mob itself.
fn act(m: &mut Mob, cx: &mut Cx, deed: &str) {
    let (deed, what) = deed.split_once(':').unwrap_or((deed, ""));
    match deed {
        "tame" if m.t.is_a(base::ABSTRACTHORSE) => horse::set_tamed(m, true),
        // (It belongs to nobody that there is.)
        "tame" if m.owner.is_none() => tame::tame(m, uuid::Uuid::nil()),
        "saddle" | "nosaddle" => {
            let saddle = item_id("saddle").filter(|_| deed == "saddle").map_or(ItemStack::EMPTY, |i| ItemStack::new(i, 1));
            gear::set(m, cx, slot::SADDLE, saddle);
            m.drop_chances[slot::SADDLE] = 2.0;
        }
        "angry" => tame::start_anger_timer(m, cx),
        "calm" => tame::stop_being_angry(m),
        "captain" => raider::wear_leader_banner(m),
        "roar" => combat::mob_sound(m, cx, "entity.ravager.roar", "roar", 1.0, 1.0),
        "cheer" => raider::set_celebrating(m, true),
        "nocheer" => raider::set_celebrating(m, false),
        // (Zombies turn after 15 seconds of shaking, as there.)
        "drown" => zombie::told_to_turn(m, false),
        "freeze" => zombie::told_to_turn(m, true),
        "job" => {
            let job = villager::PROFESSIONS.iter().position(|p| *p == what).unwrap_or(0) as i32;
            if m.ty == ty::VILLAGER {
                villager::employ(m, job);
            } else {
                let now = villager::get(m);
                villager::set(m, villager::Data { profession: job, ..now });
            }
        }
        "ate" => mooshroom::ate(m, what),
        "into" => into(m, cx, what),
        "zombify" => _ = zombie_villager::zombify(m, cx, None),
        "crumble" => creaking::tear_down(m, cx),
        "sit" => camel::sit_down(m, cx),
        "stand" => camel::stand_up(m, cx),
        "flower" => copper_golem::take_flower(m),
        "noflower" => m.set_item(slot::SADDLE, ItemStack::EMPTY),
        "oxidize" => copper_golem::set_weather(m, (copper_golem::weather(m) + 1).min(3)),
        "scrape" => copper_golem::set_weather(m, (copper_golem::weather(m) - 1).max(0)),
        "egg" => sniffer::lay_egg(m, cx),
        "prime" => _ = sulfur_cube::prime(m, cx, false),
        "eject" if sulfur_cube::shearable(m) => sulfur_cube::shear(m, cx),
        "effect" => {
            let (name, seconds) = what.split_once(':').unwrap_or((what, "0"));
            let which = if name == "wither" { effect::WITHER } else { effect::POISON };
            combat::add_effect(m, Effect::new(which, seconds.parse::<i32>().unwrap_or(0) * 20, 0));
        }
        "explode" if m.ty == ty::END_CRYSTAL => mob::crystal::go(m, cx, None, true),
        "explode" => {
            cx.push(Action::Explode { pos: m.pos, power: 1.0, fire: m.ty == ty::FIREBALL, griefing: true, by: Some(m.id) });
            m.removed = true;
        }
        _ => {}
    }
}

/// It turns into another at once.
fn into(m: &mut Mob, cx: &mut Cx, what: &str) {
    match (m.ty, what) {
        // (What lightning makes of them.)
        (ty::PIG, _) | (ty::VILLAGER, "witch") => {
            let b = m.b;
            b.thunder_hit(m, cx, 0);
        }
        (ty::PIGLIN, _) => piglin_base::finish_conversion(m, cx, ("entity.piglin.converted_to_zombified", "converted_to_zombified")),
        (ty::PIGLIN_BRUTE, _) => piglin_base::finish_conversion(m, cx, ("entity.piglin_brute.converted_to_zombified", "converted_to_zombified")),
        (ty::HOGLIN, _) => hoglin::finish_conversion(m, cx),
        (ty::SKELETON, _) => skeleton::becomes_stray(m, cx),
        (_, what) => {
            let Some(to) = mob::types::by_name(what) else { return };
            let new = convert::single(m, to, convert::Params { keep_equipment: to != ty::COW, preserve_loot: true });
            convert::finish(m, cx, new);
        }
    }
}

impl Sim {
    pub(super) fn cmd_event(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_entities(a, "target", src)?;
        let event = a.str("eventName").unwrap_or("").to_string();
        let (mut done, mut not) = (Vec::new(), Vec::new());
        for id in targets {
            let kind = self.bedrock_kind(id);
            let Some(deeds) = deeds_of(kind, &event) else {
                not.push(kind);
                continue;
            };
            let mut now = Vec::new();
            settle(deeds, &mut |n| fastrand::u32(0..n), &mut now);
            for deed in now {
                self.stir(id, deed);
            }
            done.push(kind);
        }
        if !not.is_empty() {
            self.fail(src, Text::plain(format!("{event} could not be executed on: {}", not.join(", "))));
        }
        if done.is_empty() {
            return Ok(0);
        }
        ok!(self, src, Text::plain(format!("{event} successfully executed on: {}", done.join(", "))), true);
        Ok(done.len() as i32)
    }

    /// What Bedrock calls a kind of entity.
    fn bedrock_kind(&self, id: i32) -> &'static str {
        match self.mobs.list.get(&id) {
            Some(m) => m.t.bedrock,
            None if self.players.contains_key(&id) => "minecraft:player",
            None => "minecraft:item",
        }
    }

    /// One deed.
    fn stir(&mut self, id: i32, deed: &str) {
        if let Some(p) = self.players.get(&id) {
            let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z].map(|v| v.floor() as i32);
            match deed {
                "omen" => {
                    self.remove_effect(id, effect::BAD_OMEN);
                    self.add_effect(id, Effect::new(effect::RAID_OMEN, 600, 0));
                }
                "raid" => _ = self.create_or_extend_raid(id, at, 0),
                _ => {}
            }
            return;
        }
        if !deed.starts_with('{') {
            self.with_mob(id, |m, cx| act(m, cx, deed));
            return;
        }
        let (Some(mut root), Ok(Tag::Compound(more))) = (self.ent_nbt(id), crate::command::snbt::parse_str(deed)) else { return };
        super::data::merge(&mut root, &more);
        _ = self.data_put_root(&DataTarget::Entity(id), root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::sim::redstone_tests::sim;
    use crate::nbt::Compound;

    /// Every event is carried out on a mob of its kind: the data it names is the mob's afterwards,
    /// the deeds are known, and the chances add up.
    #[test]
    fn all_events_do_what_they_say() {
        let mut s = sim("event-all");
        s.console_command("difficulty hard", false);
        let (mut kind, mut events, mut wrong) = ("", 0, Vec::new());
        for line in EVENTS.lines() {
            if let Some(k) = line.strip_prefix('#') {
                kind = k;
                continue;
            }
            events += 1;
            let (name, deeds) = line.split_once(' ').unwrap_or((line, ""));
            assert_eq!(deeds_of(kind, name), Some(deeds), "{kind} {name}");
            // (The first and the last of every choice.)
            for last in [false, true] {
                let mut now = Vec::new();
                settle(deeds, &mut |n| if last { n - 1 } else { 0 }, &mut now);
                // (A giant is a zombie to Bedrock.)
                let of_kind = |&t: &u16| t != ty::GIANT && t != ty::PLAYER && mob::types::get(t).bedrock.strip_prefix("minecraft:") == Some(kind);
                let Some(t) = (0..mob::types::get_count()).find(of_kind) else {
                    if !now.is_empty() && !matches!(kind, "player" | "villager" | "zombie_villager" | "wither_skull_dangerous") {
                        wrong.push(format!("{kind}: no such mob"));
                    }
                    continue;
                };
                if now.is_empty() || kind == "player" {
                    continue;
                }
                let id = s.add_mob(Mob::new(t, 0, [8.5, -60.0, 8.5], mob::SpawnReason::Command));
                for deed in now {
                    s.stir(id, deed);
                    if !deed.starts_with('{') {
                        let known = "tame saddle nosaddle angry calm captain job ate into zombify crumble sit stand flower noflower oxidize scrape egg prime eject effect explode cheer nocheer drown freeze roar";
                        if !known.split(' ').any(|k| k == deed.split(':').next().unwrap()) {
                            wrong.push(format!("{kind} {name}: {deed}"));
                        }
                        continue;
                    }
                    let Ok(Tag::Compound(want)) = crate::command::snbt::parse_str(deed) else { panic!("{deed}") };
                    let is: Compound = s.ent_nbt(id).unwrap();
                    for (k, v) in want.0.iter() {
                        if is.get(k).unwrap_or(&Tag::Byte(0)) != v {
                            wrong.push(format!("{kind} {name}: {k} is {:?}, not {v:?}", is.get(k)));
                        }
                    }
                }
                s.mobs.list.remove(&id);
            }
        }
        assert_eq!(events, 873);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// As typed: the names must be the whole ones, and it is said of whom it was done.
    #[test]
    fn mobs_are_stirred_by_a_line() {
        let mut s = sim("event-line");
        let mut summon = |s: &mut Sim, name: &str| s.add_mob(Mob::new(mob::types::by_name(name).unwrap(), 0, [8.5, -60.0, 8.5], mob::SpawnReason::Command));
        let (creeper, pig) = (summon(&mut s, "creeper"), summon(&mut s, "pig"));
        let say = |s: &mut Sim, line: &str| s.console_command(line, false);
        assert_eq!(
            say(&mut s, "event entity @e[type=creeper] minecraft:become_charged"),
            ["minecraft:become_charged successfully executed on: minecraft:creeper"]
        );
        assert!(s.ent_nbt(creeper).unwrap().flag("powered"));
        assert_eq!(say(&mut s, "event entity @e[type=pig] minecraft:become_zombie"), ["minecraft:become_zombie could not be executed on: minecraft:pig"]);
        assert!(s.mobs.list.contains_key(&pig));
        say(&mut s, "event entity @e[type=pig] become_zombie");
        assert!(s.mobs.list.get(&pig).is_none_or(|m| m.removed));
        assert_eq!(s.mobs.list.values().filter(|m| m.ty == ty::ZOMBIFIED_PIGLIN).count(), 1);
        // One that belongs to nobody is tame all the same, and stays so when it is saved.
        let wolf = summon(&mut s, "wolf");
        say(&mut s, "event entity @e[type=wolf] minecraft:on_tame");
        assert!(s.mobs.list[&wolf].tame());
        assert!(s.ent_nbt(wolf).unwrap().get("Owner").is_some());
    }

    /// A zombie told to turn does so on dry land after 15 seconds; Bedrock is shown a raid's captain,
    /// and a ravager that is stunned and then roars.
    #[test]
    fn bedrock_sees_what_was_stirred() {
        use crate::game::mob::data::stance;
        let mut s = sim("event-seen");
        let tick = |s: &mut Sim| {
            s.tick += 1;
            s.tick_entities();
        };
        s.console_command("difficulty normal", false);
        s.console_command("time set midnight", false);
        let (_, mut p) = crate::game::sim::environment_tests::join(&mut s, [8.5, -60.0, 14.5]);
        s.console_command("gamemode creative @a", false);
        let mut summon = |s: &mut Sim, name: &str| s.add_mob(Mob::new(mob::types::by_name(name).unwrap(), 0, [8.5, -60.0, 8.5], mob::SpawnReason::Command));
        summon(&mut s, "zombie");
        s.console_command("event entity @e[type=zombie] minecraft:convert_to_drowned", false);
        let there = |s: &Sim| s.mobs.list.values().filter(|m| !m.removed).map(|m| m.t.name).collect::<Vec<_>>();
        let turned = (0..400).find(|_| {
            tick(&mut s);
            there(&s) != ["zombie"]
        });
        assert!(turned.is_some_and(|n| (295..320).contains(&n)), "{turned:?} {:?}", there(&s));
        assert_eq!(there(&s), ["drowned"]);

        let (ravager, pillager) = (summon(&mut s, "ravager"), summon(&mut s, "pillager"));
        s.console_command("event entity @e[type=ravager] minecraft:become_stunned", false);
        s.console_command("event entity @e[type=pillager] minecraft:promote_to_illager_captain", false);
        tick(&mut s);
        let of = |s: &Sim, id| s.mobs.list[&id].data.snapshot().stance;
        assert_eq!((of(&s, ravager), of(&s, pillager)), (stance::STUNNED, stance::CAPTAIN));
        while p.try_recv().is_ok() {}
        for _ in 0..45 {
            tick(&mut s);
        }
        assert_eq!(of(&s, ravager), stance::ROARING);
        for _ in 0..20 {
            tick(&mut s);
        }
        assert_eq!(of(&s, ravager), 0);
        let mut clouds = 0;
        while let Ok(ev) = p.try_recv() {
            clouds += matches!(&*ev, Event::BedrockLevelEvent { id: 2022, .. }) as i32;
        }
        assert_eq!(clouds, 1);
    }

    #[test]
    fn chances_are_taken_by_weight() {
        let of = |deeds, rolls: &[u32]| {
            let (mut out, mut rolls) = (Vec::new(), rolls.iter());
            settle(deeds, &mut |_| *rolls.next().unwrap(), &mut out);
            out.join(" ")
        };
        assert_eq!(of("a (95|5 b c) d", &[94]), "a d");
        assert_eq!(of("a (95|5 b c) d", &[95]), "a b c d");
        assert_eq!(of("(3 (1 x|1 {a:1,b:\"c d\"})|1 y)", &[2, 1]), "{a:1,b:\"c d\"}");
    }
}
