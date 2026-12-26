//! What Java's game writes about an item by itself and Bedrock's does not (`ItemStack.addDetailsToTooltip`): what a potion with
//! effects of its own does and how it is called, trims, and the attributes a stack changes. Data packs and plugins make such things.

use super::{potion_of, strip};
use crate::game::ItemStack;
use crate::game::effect::{self, Effect};
use crate::game::mob::decor::mannequin::read_profile;
use crate::nbt::{Compound, Tag};
use crate::plugin::item_looks;
use crate::text::Text;

/// Bottles and arrows, which are called after what is in them.
const FILLED: [&str; 4] = ["potion", "splash_potion", "lingering_potion", "tipped_arrow"];

/// Attributes of which it is no luck to have more, and those where it is neither.
const BAD: [&str; 2] = ["burning_time", "fall_damage_multiplier"];
const NEITHER: [&str; 4] = ["gravity", "scale", "waypoint_transmit_range", "waypoint_receive_range"];

/// Where a stack has to be to change something, in the order Java names them.
const PLACES: [&str; 11] = ["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body", "saddle"];

/// Whether a stack says anything of one of its components.
pub fn shows(s: &ItemStack, component: &str) -> bool {
    let Some(Tag::Compound(display)) = s.component("tooltip_display") else { return true };
    let hidden = display.list("hidden_components").unwrap_or(&[]);
    !display.flag("hide_tooltip") && !hidden.iter().any(|c| c.as_str().is_some_and(|c| strip(c) == component))
}

/// Whether it is sent as a potion of the game's, of which that says name and effects by itself.
fn is_known(s: &ItemStack) -> bool {
    potion_of(s).is_some() && item_looks::of(s).is_none()
}

/// The name of a potion or an arrow that Bedrock would call something else (`PotionItem.getName`), and of a head that is known
/// to be somebody's (`PlayerHeadItem.getName`).
pub fn name(s: &ItemStack) -> Option<Text> {
    if s.info().name == "player_head" {
        let owner = read_profile(s.component("profile")?)?;
        let owner = owner.as_compound().and_then(|c| c.str("name"))?;
        return Some(Text::tr("block.minecraft.player_head.named", vec![Text(Tag::String(owner.into()))]));
    }
    let item = FILLED.into_iter().find(|n| *n == s.info().name)?;
    let contents = s.component("potion_contents");
    let own = contents.and_then(Tag::as_compound).and_then(|c| c.str("custom_name"));
    if own.is_none() && is_known(s) {
        return None;
    }
    let what = own.or_else(|| effect::potion_in(contents)).unwrap_or("empty");
    Some(Text::key(&format!("item.minecraft.{item}.effect.{what}")))
}

/// The lines that stand above the stack's own (`lore`).
pub fn before(s: &ItemStack) -> Vec<String> {
    let mut out = Vec::new();
    if FILLED.contains(&s.info().name) && shows(s, "potion_contents") {
        effects(s, &mut out);
    }
    if let Some(Tag::Compound(trim)) = s.component("trim").filter(|_| shows(s, "trim") && super::games_trim(s).is_none()) {
        upgrade(trim, crate::data::items::datapack_json, &mut out);
    }
    out
}

/// Those that stand below them.
pub fn after(s: &ItemStack) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(Tag::List(_, all)) = s.component("attribute_modifiers").filter(|_| shows(s, "attribute_modifiers")) {
        attributes(all, &mut out);
    }
    out
}

/// A line in a colour of its own: not leaning and purple, as Bedrock writes what stands there.
fn line(code: char, text: Text) -> String {
    format!("§r§{code}{}", text.to_bedrock())
}

/// The effects of a potion (`PotionContents.addPotionTooltip`), but for those Bedrock's game writes there itself.
fn effects(s: &ItemStack, out: &mut Vec<String>) {
    let contents = s.component("potion_contents");
    let mut all = effect::potion_effects(contents, 1.0);
    if is_known(s) {
        let own = contents.and_then(Tag::as_compound).and_then(|c| c.list("custom_effects")).map_or(0, <[Tag]>::len);
        if own == 0 || contents.and_then(|c| c.as_compound()?.str("potion")).is_none() {
            return;
        }
        all.drain(..all.len().saturating_sub(own));
    }
    if all.is_empty() {
        out.push(line('7', Text::key("effect.none")));
        return;
    }
    let scale = s.whole("potion_duration_scale").and_then(|t| t.as_f64()).unwrap_or(1.0);
    for e in &all {
        out.push(line(if effect::category(e.id) < 0 { 'c' } else { '9' }, described(e, scale)));
    }
    let changed: Vec<_> = all.iter().filter_map(|e| Some((e, effect::modifier(e.id)?))).collect();
    if !changed.is_empty() {
        out.extend(["§r".to_string(), line('5', Text::key("potion.whenDrank"))]);
    }
    for (e, (attribute, _, amount, operation)) in changed {
        let amount = amount * (f64::from(e.amplifier) + 1.0);
        let shown = if operation == 0 { amount } else { amount * 100.0 };
        out.extend(change(shown, operation, attribute).map(|text| line(if amount > 0.0 { '9' } else { 'c' }, text)));
    }
}

/// What armour is trimmed with, in the words of the data pack that brings it: its look Bedrock's game does not have.
/// (`ArmorTrim.addToTooltip`)
fn upgrade(trim: &Compound, file: impl Fn(&str) -> Option<serde_json::Value>, out: &mut Vec<String>) {
    let described = |what: &str| {
        let of = trim.str(what).map(strip)?;
        file(&format!("trim_{what}/{of}"))?.get("description").map(crate::game::predicate::json_tag)
    };
    let (Some(material), Some(pattern)) = (described("material"), described("pattern")) else { return };
    let colour = material.as_compound().and_then(|m| m.str("color")).unwrap_or("gray").to_string();
    out.push(line('7', Text::key("item.minecraft.smithing_template.upgrade")));
    out.extend([Text(pattern).color(&colour), Text(material)].map(|text| format!(" {}", text.to_bedrock())));
}

/// `Levitation II (00:30)`
fn described(e: &Effect, scale: f64) -> Text {
    let mut text = Text::key(&format!("effect.minecraft.{}", effect::name(e.id)));
    if e.amplifier > 0 {
        // (Java has words for up to VI, and shows the name of the word that is missing beyond.)
        let strong =
            if e.amplifier <= 5 { Text::key(&format!("potion.potency.{}", e.amplifier)) } else { Text::plain((u32::from(e.amplifier) + 1).to_string()) };
        text = Text::tr("potion.withAmplifier", vec![text, strong]);
    }
    if !e.infinite() && e.duration <= 20 {
        return text;
    }
    let long = if e.infinite() { Text::key("effect.duration.infinite") } else { Text::plain(clock((f64::from(e.duration) * scale) as i64 / 20)) };
    Text::tr("potion.withDuration", vec![text, long])
}

/// `StringUtil.formatTickDuration`
fn clock(seconds: i64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours:02}:{minutes:02}:{seconds:02}") } else { format!("{minutes:02}:{seconds:02}") }
}

/// `+20% Speed`. Nothing for what changes nothing.
fn change(amount: f64, operation: u8, attribute: &str) -> Option<Text> {
    let way = if amount > 0.0 { "plus" } else { "take" };
    let words = || vec![Text::plain(number(amount.abs())), Text::key(&format!("attribute.name.{attribute}"))];
    (amount != 0.0).then(|| Text::tr(&format!("attribute.modifier.{way}.{operation}"), words()))
}

/// With two digits behind the point at most (`#.##`).
fn number(n: f64) -> String {
    let s = format!("{n:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// What a stack changes by being worn or held (`ItemStack.addAttributeTooltips`).
fn attributes(all: &[Tag], out: &mut Vec<String>) {
    let all: Vec<&Compound> = all.iter().filter_map(Tag::as_compound).collect();
    for place in PLACES {
        let here = all.iter().filter(|m| m.str("slot").unwrap_or("any") == place).filter_map(|m| told(m));
        let here: Vec<String> = here.collect();
        if !here.is_empty() {
            out.extend(["§r".to_string(), line('7', Text::key(&format!("item.modifiers.{place}")))]);
            out.extend(here);
        }
    }
}

/// One of them (`ItemAttributeModifiers.Display`). None for one that is hidden or does nothing.
fn told(m: &Compound) -> Option<String> {
    let display = m.compound("display");
    match display.and_then(|d| d.str("type")).map(strip) {
        Some("hidden") => return None,
        Some("override") => return Some(format!("§r{}", Text(display?.get("value")?.clone()).to_bedrock())),
        _ => {}
    }
    let attribute = strip(m.str("type")?);
    let operation = ["add_value", "add_multiplied_base", "add_multiplied_total"].iter().position(|o| m.str("operation") == Some(o))? as u8;
    let amount = m.get("amount")?.as_f64()?;
    // (Those that every weapon has are told with what a player has without it.)
    let base = match strip(m.str("id").unwrap_or("")) {
        "base_attack_damage" => Some(1.0),
        "base_attack_speed" => Some(4.0),
        _ => None,
    };
    let amount = amount + base.unwrap_or(0.0);
    let amount = match (operation, attribute) {
        (1 | 2, _) => amount * 100.0,
        (_, "knockback_resistance") => amount * 10.0,
        _ => amount,
    };
    if base.is_some() {
        let words = vec![Text::plain(number(amount)), Text::key(&format!("attribute.name.{attribute}"))];
        return Some(format!("§r §2{}", Text::tr(&format!("attribute.modifier.equals.{operation}"), words).to_bedrock()));
    }
    let code = match (amount > 0.0) != BAD.contains(&attribute) {
        _ if NEITHER.contains(&attribute) => '7',
        true => '9',
        false => 'c',
    };
    change(amount, operation, attribute).map(|text| line(code, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bedrock::item::user_nbt;
    use serde_json::json;

    /// The name and the lines a Bedrock player reads of `/give @s <item>`, without the codes for grey, not leaning and so on.
    fn read(item: &str) -> (String, Vec<String>) {
        let s = crate::command::args::item_stack(item).ok().unwrap();
        let nbt = user_nbt(&s).unwrap_or_default();
        let display = nbt.compound("display").cloned().unwrap_or_default();
        let lines = display.list("Lore").unwrap_or(&[]).iter().map(|t| t.as_str().unwrap().replace("§r", ""));
        (display.str("Name").unwrap_or("").replace("§r", ""), lines.collect())
    }

    #[test]
    fn potions_say_what_they_do() {
        let nothing = (String::new(), Vec::new());
        // Those of the game speak for themselves.
        assert_eq!(read("potion[potion_contents=swiftness]"), nothing);
        assert_eq!(read("splash_potion[potion_contents={potion:water}]"), nothing);
        assert_eq!(read("diamond_sword"), nothing);
        let own = "potion[potion_contents={custom_name:'dnt_levitation',custom_effects:[{id:levitation,duration:600,amplifier:1},{id:speed,duration:-1},{id:instant_health,duration:1}]}]";
        let (name, lines) = read(own);
        // (The word comes from a pack.)
        assert_eq!(name, "item.minecraft.potion.effect.dnt_levitation");
        assert_eq!(lines, ["§cLevitation II (00:30)", "§9Speed (∞)", "§9Instant Health", "", "§5When Applied:", "§9+20% Speed"]);
        assert_eq!(read("potion"), ("Uncraftable Potion".into(), vec!["§7No Effects".into()]));
        // The game's own says the first two lines itself; and a cloud and an arrow last less long.
        assert_eq!(
            read("potion[potion_contents={potion:swiftness,custom_effects:[{id:luck,duration:100}]}]").1,
            ["§9Luck (00:05)", "", "§5When Applied:", "§9+1 Luck"]
        );
        assert_eq!(read("tipped_arrow[potion_contents={custom_effects:[{id:weakness,duration:80000}]}]").1[0], "§cWeakness (08:20)");
        assert_eq!(read("lingering_potion[potion_contents={custom_effects:[{id:weakness,duration:400000}]}]").1[0], "§cWeakness (01:23:20)");
        assert_eq!(read("potion[potion_contents={custom_effects:[{id:luck,duration:9,amplifier:9}]}]").1[0], "§9Luck 10");
        assert_eq!(read("potion[potion_contents={custom_effects:[{id:luck,duration:9}]},tooltip_display={hide_tooltip:true}]").1, [""; 0]);
    }

    #[test]
    fn trims_of_data_packs_are_told() {
        let file = |path: &str| match path {
            "trim_material/cool:moon" => Some(json!({ "asset_name": "moon", "description": { "text": "Moonstone", "color": "gold" } })),
            "trim_pattern/cool:waves" => Some(json!({ "asset_id": "cool:waves", "description": "Waves" })),
            _ => crate::data::items::datapack_json(path),
        };
        let told = |material: &str, pattern: &str| {
            let mut lines = Vec::new();
            let trim = [("material", material), ("pattern", pattern)].map(|(k, id)| (k.to_string(), Tag::String(id.into())));
            upgrade(&Compound::of(trim.into()), file, &mut lines);
            lines
        };
        assert_eq!(told("cool:moon", "cool:waves"), ["§r§7Upgrade: ", " §r§6Waves§r", " §r§6Moonstone§r"]);
        assert!(told("minecraft:emerald", "cool:waves")[2].contains("Emerald Material"));
        assert_eq!(told("cool:gone", "minecraft:coast"), [""; 0]);
        // Those of the game need no words.
        assert_eq!(read("iron_boots[trim={material:gold,pattern:coast}]").1, [""; 0]);
    }

    #[test]
    fn stacks_say_what_they_change() {
        let own = "stick[lore=['A'],attribute_modifiers=[\
            {type:attack_damage,id:base_attack_damage,amount:6,operation:add_value,slot:mainhand},\
            {type:max_health,id:'x:a',amount:-0.255,operation:add_multiplied_base,slot:head},\
            {type:scale,id:'x:b',amount:1,operation:add_value,slot:mainhand},\
            {type:burning_time,id:'x:c',amount:1.5,operation:add_value},\
            {type:luck,id:'x:d',amount:1,operation:add_value,slot:feet,display:{type:hidden}},\
            {type:luck,id:'x:e',amount:1,operation:add_value,slot:head,display:{type:override,value:{text:'Quiet',color:gold}}}]]";
        let lines = [
            "A",
            "",
            "§7When equipped:",
            "§c+1.5 Burning Time",
            "",
            "§7When in Main Hand:",
            " §27 Attack Damage",
            "§7+1 Scale",
            "",
            "§7When on Head:",
            "§c-25.5% Max Health",
            "§6Quiet",
        ];
        assert_eq!(read(own).1, lines);
        assert_eq!(read("iron_boots[attribute_modifiers=[]]").1, [""; 0]);
    }
}
