//! Signs on the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::interact::{Ib, ib};
use super::redstone_tests::sim;
use super::signs::{SignText, facing_front, strip_formatting};
use super::update::*;
use super::*;
use crate::game::blockfx::Fx;
use crate::nbt::{Compound, Tag};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn give(s: &mut Sim, id: i32, item: &str, n: u8) {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, ItemStack::new(items::item_id(item).unwrap(), n));
}

fn held(s: &Sim, id: i32) -> (&'static str, u8) {
    let st = s.players[&id].inv.held();
    (st.info().name, st.count)
}

fn survival(s: &mut Sim, id: i32) {
    s.players.get_mut(&id).unwrap().gamemode = 0;
}

fn be(s: &Sim, p: P) -> Compound {
    s.world.block_entity(p[0], p[1], p[2]).unwrap_or_default()
}

fn lines(s: &Sim, p: P, front: bool) -> Vec<String> {
    SignText::read(&be(s, p), front).messages.iter().map(|m| crate::text::Text(m.clone()).to_plain()).collect()
}

fn four(a: &str, b: &str, c: &str, d: &str) -> [String; 4] {
    [a.to_string(), b.to_string(), c.to_string(), d.to_string()]
}

/// Right-click the block at `p` on its top face with the main hand.
fn click(s: &mut Sim, id: i32, p: P) {
    s.use_item_on(id, 0, p[0], p[1], p[2], 1, [0.5, 0.5, 0.5], false);
}

fn opened(evs: &[Arc<Event>]) -> Option<(P, bool)> {
    evs.iter().find_map(|e| match &**e {
        Event::Fx(Fx::OpenSign { pos, front, .. }) => Some((*pos, *front)),
        _ => None,
    })
}

fn sounds(evs: &[Arc<Event>]) -> Vec<&'static str> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Sound { java, .. } => Some(*java),
            _ => None,
        })
        .collect()
}

const SIGN: P = [0, -60, 0];

/// A sign facing south at `SIGN` with a player two blocks south of it (in front).
fn sign_and_player(name: &str) -> (super::redstone_tests::TestSim, i32, Rx) {
    let mut s = sim(name);
    s.command_setblock(SIGN, "oak_sign[rotation=0]");
    let (id, rx) = join(&mut s, [0.5, -60.0, 2.5]);
    (s, id, rx)
}

/// Open the editor and write four lines on the side the player faces.
fn write(s: &mut Sim, id: i32, rx: &mut Rx, text: [String; 4]) {
    click(s, id, SIGN);
    let (pos, front) = opened(&drain(rx)).expect("the editor opens");
    s.sign_update(id, pos, front, text);
}

#[test]
fn formatting_codes_are_stripped() {
    assert_eq!(strip_formatting("\u{a7}cRed \u{a7}lbold\u{a7}r"), "Red bold");
    assert_eq!(strip_formatting("5\u{a7} off \u{a7}z"), "5\u{a7} off \u{a7}z");
}

#[test]
fn the_side_faced_follows_the_sign_rotation() {
    let s = sim("sign_sides");
    let standing = |rot: &str| registry().state("oak_sign", |k| (k == "rotation").then_some(rot)).unwrap();
    // Rotation 0 faces south: a player to the south reads the front.
    assert!(facing_front(standing("0"), Ib::StandingSign, SIGN, 0.5, 3.5));
    assert!(!facing_front(standing("0"), Ib::StandingSign, SIGN, 0.5, -3.5));
    // Rotation 4 faces west.
    assert!(facing_front(standing("4"), Ib::StandingSign, SIGN, -3.5, 0.5));
    assert!(!facing_front(standing("4"), Ib::StandingSign, SIGN, 3.5, 0.5));
    // A wall sign facing north hangs on the south edge of its block: a player inside the
    // block's northern part still stands in front of it.
    let wall = registry().state("oak_wall_sign", |k| (k == "facing").then_some("north")).unwrap();
    assert_eq!(ib(wall), Ib::WallSign);
    assert!(facing_front(wall, Ib::WallSign, SIGN, 0.5, 0.2));
    assert!(!facing_front(wall, Ib::WallSign, SIGN, 0.5, 0.99));
    drop(s);
}

#[test]
fn placing_a_sign_opens_its_editor_and_the_text_is_saved() {
    let mut s = sim("sign_place");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 2.5]);
    give(&mut s, id, "oak_sign", 1);
    // On top of the grass block.
    s.use_item_on(id, 0, 0, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(registry().block_of(s.bs(SIGN)).name, "oak_sign");
    let evs = drain(&mut rx);
    assert_eq!(opened(&evs), Some((SIGN, true)), "the front opens for the placer");
    s.sign_update(id, SIGN, true, four("Hello", "\u{a7}4world", "", "!"));
    assert_eq!(lines(&s, SIGN, true), ["Hello", "world", "", "!"]);
    let saved = be(&s, SIGN);
    assert_eq!(saved.int("is_waxed"), Some(0), "vanilla always saves the wax flag");
    assert!(saved.compound("back_text").is_some(), "and both sides");
    let front = saved.compound("front_text").unwrap();
    assert_eq!((front.str("color"), front.int("has_glowing_text")), (Some("black"), Some(0)));
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::BlockEntityData { ty: "sign", .. })), "viewers get the new text");
    // The editor is closed: a second text is refused.
    s.sign_update(id, SIGN, true, four("again", "", "", ""));
    assert_eq!(lines(&s, SIGN, true)[0], "Hello");
}

/// Plugins read and write both sides, with colours; dye, glow and wax stay as they are.
#[test]
fn plugins_write_on_signs() {
    use crate::plugin::{self as pl, Host};
    let mut s = sim("sign_plugins");
    let at = |[x, y, z]: P| pl::BlockPos { dimension: pl::Dimension::Overworld, x, y, z };
    let pos = at(SIGN);
    assert_eq!(s.sign_lines(pos, false), None);
    assert!(s.set_sign_lines(pos, &["a".into()], false).unwrap_err().contains("no sign"));
    s.set_block_flags(SIGN, registry().state("oak_sign", |_| None).unwrap(), fl::ALL);
    assert_eq!(s.sign_lines(pos, false).unwrap(), ["", "", "", ""]);
    s.merge_block_data(pos, "{front_text:{color:\"red\",has_glowing_text:1b,messages:[{text:\"Old\",color:\"gold\"},\"\",\"\",\"\"]},is_waxed:1b}").unwrap();
    assert_eq!(s.sign_lines(pos, false).unwrap()[0], "\u{a7}6Old");
    s.set_sign_lines(pos, &["\u{a7}1[Buy]".into(), "16\nbread".into()], false).unwrap();
    s.set_sign_lines(pos, &four("1", "2", "3", "4"), true).unwrap();
    assert_eq!(s.sign_lines(pos, false).unwrap(), ["\u{a7}1[Buy]", "16 bread", "", ""]);
    assert_eq!(s.sign_lines(pos, true).unwrap(), ["1", "2", "3", "4"]);
    let saved = be(&s, SIGN);
    let front = saved.compound("front_text").unwrap();
    assert_eq!((front.str("color"), front.int("has_glowing_text"), saved.int("is_waxed")), (Some("red"), Some(1), Some(1)));
    assert!(s.set_sign_lines(pos, &["".into(), "".into(), "".into(), "".into(), "".into()], false).unwrap_err().contains("four lines, not 5"));
}

#[test]
fn clicking_a_sign_edits_the_side_faced() {
    let (mut s, id, mut rx) = sign_and_player("sign_click");
    click(&mut s, id, SIGN);
    let evs = drain(&mut rx);
    assert_eq!(opened(&evs), Some((SIGN, true)));
    assert!(evs.iter().any(|e| matches!(&**e, Event::Swing { id: i, offhand: false, own: true, .. } if *i == id)), "the server swings the arm");
    s.sign_update(id, SIGN, true, four("front", "", "", ""));
    // From behind, the back opens.
    s.players.get_mut(&id).unwrap().snap.pos.z = -1.5;
    click(&mut s, id, SIGN);
    assert_eq!(opened(&drain(&mut rx)), Some((SIGN, false)));
    s.sign_update(id, SIGN, false, four("back", "", "", ""));
    assert_eq!((lines(&s, SIGN, true)[0].as_str(), lines(&s, SIGN, false)[0].as_str()), ("front", "back"));
}

#[test]
fn one_editor_at_a_time_until_they_walk_away() {
    let (mut s, a, mut rxa) = sign_and_player("sign_editors");
    let (b, mut rxb) = join(&mut s, [1.5, -60.0, 2.5]);
    click(&mut s, a, SIGN);
    assert!(opened(&drain(&mut rxa)).is_some());
    click(&mut s, b, SIGN);
    assert!(opened(&drain(&mut rxb)).is_none(), "someone else is editing");
    s.sign_update(b, SIGN, true, four("not mine", "", "", ""));
    assert_eq!(lines(&s, SIGN, true)[0], "", "only the editor's text counts");
    // Reach 4.5 plus 4 blocks: ten blocks away the editor is forgotten.
    s.players.get_mut(&a).unwrap().snap.pos.z = 12.5;
    click(&mut s, b, SIGN);
    assert!(opened(&drain(&mut rxb)).is_some(), "the first editor left");
    s.sign_update(a, SIGN, true, four("too late", "", "", ""));
    assert_eq!(lines(&s, SIGN, true)[0], "");
    // Another sign in its place knows nothing of them.
    let sign = s.bs(SIGN);
    s.set_block(SIGN[0], SIGN[1], SIGN[2], 0, true);
    s.set_block(SIGN[0], SIGN[1], SIGN[2], sign, true);
    s.sign_update(b, SIGN, true, four("the old one", "", "", ""));
    assert_eq!(lines(&s, SIGN, true)[0], "");
    click(&mut s, b, SIGN);
    // An editor who leaves the game frees the sign too.
    s.block_player_left(b);
    assert!(s.bx.sign_editors.is_empty());
}

#[test]
fn dyes_and_ink_change_written_text_only() {
    let (mut s, id, mut rx) = sign_and_player("sign_dye");
    survival(&mut s, id);
    give(&mut s, id, "red_dye", 3);
    click(&mut s, id, SIGN);
    // A blank sign takes no dye: the click opens the editor instead.
    assert_eq!(held(&s, id), ("red_dye", 3));
    let (pos, front) = opened(&drain(&mut rx)).unwrap();
    s.sign_update(id, pos, front, four("text", "", "", ""));
    drain(&mut rx);
    click(&mut s, id, SIGN);
    assert_eq!(SignText::read(&be(&s, SIGN), true).color, "red");
    assert_eq!(held(&s, id), ("red_dye", 2));
    assert_eq!(sounds(&drain(&mut rx)), ["item.dye.use"]);
    // The same colour again changes nothing (and the editor opens).
    click(&mut s, id, SIGN);
    assert_eq!(held(&s, id), ("red_dye", 2));
    assert!(opened(&drain(&mut rx)).is_some());
    s.sign_update(id, SIGN, true, four("text", "", "", ""));
    give(&mut s, id, "glow_ink_sac", 1);
    click(&mut s, id, SIGN);
    assert!(SignText::read(&be(&s, SIGN), true).glowing);
    assert_eq!(held(&s, id).1, 0, "the sac is used up");
    give(&mut s, id, "ink_sac", 1);
    click(&mut s, id, SIGN);
    let text = SignText::read(&be(&s, SIGN), true);
    assert!(!text.glowing);
    assert_eq!(text.color, "red", "ink keeps the colour");
    assert_eq!(SignText::read(&be(&s, SIGN), false).color, "black", "the back is untouched");
}

#[test]
fn creative_players_keep_their_dye() {
    let (mut s, id, mut rx) = sign_and_player("sign_dye_creative");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    write(&mut s, id, &mut rx, four("text", "", "", ""));
    give(&mut s, id, "blue_dye", 1);
    click(&mut s, id, SIGN);
    assert_eq!(SignText::read(&be(&s, SIGN), true).color, "blue");
    assert_eq!(held(&s, id), ("blue_dye", 1));
}

#[test]
fn wax_seals_a_sign() {
    let (mut s, id, mut rx) = sign_and_player("sign_wax");
    survival(&mut s, id);
    give(&mut s, id, "honeycomb", 2);
    // Wax goes on blank signs too.
    click(&mut s, id, SIGN);
    assert_eq!(be(&s, SIGN).int("is_waxed"), Some(1));
    assert_eq!(held(&s, id), ("honeycomb", 1));
    let evs = drain(&mut rx);
    assert_eq!(sounds(&evs), ["item.honeycomb.wax_on"]);
    assert!(evs.iter().any(|e| matches!(&**e, Event::LevelEvent { java: 3003, .. })), "wax particles");
    // Waxed: no more wax, dye or editing, only the dull thud.
    click(&mut s, id, SIGN);
    assert_eq!(held(&s, id), ("honeycomb", 1));
    let evs = drain(&mut rx);
    assert_eq!(sounds(&evs), ["block.sign.waxed_interact_fail"]);
    assert!(opened(&evs).is_none());
    give(&mut s, id, "red_dye", 1);
    click(&mut s, id, SIGN);
    assert_eq!(held(&s, id), ("red_dye", 1));
}

#[test]
fn waxed_hanging_signs_have_a_thud_of_their_own() {
    let (mut s, id, mut rx) = sign_and_player("sign_wax_hanging");
    let hanging = registry().block("oak_hanging_sign").unwrap().default;
    s.set_block(SIGN[0], SIGN[1], SIGN[2], hanging, true);
    give(&mut s, id, "honeycomb", 1);
    click(&mut s, id, SIGN);
    assert_eq!(be(&s, SIGN).int("is_waxed"), Some(1));
    drain(&mut rx);
    click(&mut s, id, SIGN);
    assert_eq!(sounds(&drain(&mut rx)), ["block.hanging_sign.waxed_interact_fail"]);
}

#[test]
fn edited_lines_keep_their_style() {
    let (mut s, id, mut rx) = sign_and_player("sign_style");
    let mut styled = Compound::new();
    styled.insert("text", Tag::String("old".into()));
    styled.insert("color", Tag::String("gold".into()));
    styled.insert("bold", Tag::Byte(1));
    let mut side = Compound::new();
    side.insert("messages", Tag::List(10, vec![Tag::Compound(styled), Tag::String("plain".into()), Tag::String(String::new()), Tag::String(String::new())]));
    let mut data = Compound::new();
    data.insert("front_text", Tag::Compound(side));
    s.world.set_block_entity(SIGN[0], SIGN[1], SIGN[2], "sign", data);
    assert_eq!(lines(&s, SIGN, true)[..2], ["old", "plain"]);
    write(&mut s, id, &mut rx, four("new", "words", "", ""));
    let text = SignText::read(&be(&s, SIGN), true);
    let first = text.messages[0].as_compound().expect("still a styled line");
    assert_eq!((first.str("text"), first.str("color"), first.int("bold")), (Some("new"), Some("gold"), Some(1)));
    assert_eq!(text.messages[1], Tag::String("words".into()));
}

#[test]
fn signs_with_special_text_cannot_be_edited() {
    let (mut s, id, mut rx) = sign_and_player("sign_translate");
    let mut tr = Compound::new();
    tr.insert("translate", Tag::String("block.minecraft.stone".into()));
    let mut side = Compound::new();
    side.insert("messages", Tag::List(10, vec![Tag::Compound(tr), Tag::String(String::new()), Tag::String(String::new()), Tag::String(String::new())]));
    let mut data = Compound::new();
    data.insert("front_text", Tag::Compound(side));
    s.world.set_block_entity(SIGN[0], SIGN[1], SIGN[2], "sign", data);
    click(&mut s, id, SIGN);
    assert!(opened(&drain(&mut rx)).is_none());
}

#[test]
fn click_commands_need_the_op_flag() {
    let (mut s, id, mut rx) = sign_and_player("sign_commands");
    let mut click_event = Compound::new();
    click_event.insert("action", Tag::String("run_command".into()));
    click_event.insert("command", Tag::String("setblock ~ ~2 ~ stone".into()));
    let mut line = Compound::new();
    line.insert("text", Tag::String("Press".into()));
    line.insert("click_event", Tag::Compound(click_event));
    let mut side = Compound::new();
    side.insert("messages", Tag::List(10, vec![Tag::Compound(line), Tag::String(String::new()), Tag::String(String::new()), Tag::String(String::new())]));
    let mut data = Compound::new();
    data.insert("front_text", Tag::Compound(side));
    s.world.set_block_entity(SIGN[0], SIGN[1], SIGN[2], "sign", data.clone());
    click(&mut s, id, SIGN);
    let evs = drain(&mut rx);
    assert!(opened(&evs).is_none(), "a sign with a command does not open");
    let said: Vec<String> = evs
        .iter()
        .filter_map(|e| match &**e {
            Event::Message { text, overlay: true } => Some(text.to_plain()),
            _ => None,
        })
        .collect();
    assert_eq!(said, [crate::text::Text::key("sign.click_actions_disabled").to_plain()]);
    assert_eq!(registry().block_of(s.bs([0, -58, 0])).name, "air", "the command did not run");
    // With the flag (only operators' tools set it) the command runs from the sign.
    data.insert("allow_op_features", Tag::Byte(1));
    s.world.set_block_entity(SIGN[0], SIGN[1], SIGN[2], "sign", data);
    click(&mut s, id, SIGN);
    assert_eq!(registry().block_of(s.bs([0, -58, 0])).name, "stone");
    assert!(!drain(&mut rx).iter().any(|e| matches!(&**e, Event::Message { overlay: true, .. })));
}

#[test]
fn adventure_players_cannot_write() {
    let (mut s, id, mut rx) = sign_and_player("sign_adventure");
    s.players.get_mut(&id).unwrap().gamemode = 2;
    click(&mut s, id, SIGN);
    assert!(opened(&drain(&mut rx)).is_none());
}

#[test]
fn a_hanging_sign_held_under_another_hangs_below_it() {
    let mut s = sim("sign_chain");
    s.command_setblock([0, -57, 0], "stone");
    s.command_setblock([0, -58, 0], "oak_hanging_sign[attached=false,rotation=0]");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 1.5]);
    give(&mut s, id, "oak_hanging_sign", 2);
    // The underside: the held sign is placed, the editor of the upper one stays shut.
    s.use_item_on(id, 0, 0, -58, 0, 0, [0.5, 0.0, 0.5], false);
    let r = registry();
    let below = s.bs([0, -59, 0]);
    assert_eq!(r.block_of(below).name, "oak_hanging_sign", "chained below, not on a wall bracket");
    // In line with the sign above (both on the z axis) it hangs squared, on two chains.
    assert_eq!((r.prop(below, "attached"), r.prop(below, "rotation")), (Some("false"), Some("8")));
    assert_eq!(opened(&drain(&mut rx)).map(|o| o.0), Some([0, -59, 0]), "the new sign's editor opens");
    s.sign_update(id, [0, -59, 0], true, four("low", "", "", ""));
    assert_eq!(be(&s, [0, -59, 0]).str("id"), Some("minecraft:hanging_sign"));
    // A side face edits the sign clicked.
    s.use_item_on(id, 0, 0, -58, 0, 3, [0.5, 0.5, 1.0], false);
    assert_eq!(opened(&drain(&mut rx)).map(|o| o.0), Some([0, -58, 0]));
}

#[test]
fn hanging_signs_hang_the_way_vanilla_hangs_them() {
    let mut s = sim("sign_hang");
    let r = registry();
    let (id, _rx) = join(&mut s, [0.5, -60.0, 1.5]);
    s.players.get_mut(&id).unwrap().snap.pos.yaw = 45.0;
    give(&mut s, id, "oak_hanging_sign", 16);
    // Under a full block: squared to the player (south-west rounds to west, the sign faces east).
    s.command_setblock([0, -57, 0], "stone");
    s.use_item_on(id, 0, 0, -57, 0, 0, [0.5, 0.0, 0.5], false);
    let st = s.bs([0, -58, 0]);
    assert_eq!((r.block_of(st).name, r.prop(st, "attached"), r.prop(st, "rotation")), ("oak_hanging_sign", Some("false"), Some("12")));
    // Sneaking: from the middle, at the player's own angle.
    s.command_setblock([2, -57, 0], "stone");
    s.use_item_on(id, 0, 2, -57, 0, 0, [0.5, 0.0, 0.5], true);
    let st = s.bs([2, -58, 0]);
    assert_eq!((r.prop(st, "attached"), r.prop(st, "rotation")), (Some("true"), Some("10")));
    // Against the side of a block: a wall bracket across the face clicked, held by that block.
    s.command_setblock([-2, -59, 0], "stone");
    s.use_item_on(id, 0, -2, -59, 0, 5, [1.0, 0.5, 0.5], false);
    let st = s.bs([-1, -59, 0]);
    assert_eq!(r.block_of(st).name, "oak_wall_hanging_sign");
    assert!(matches!(r.prop(st, "facing"), Some("north" | "south")), "across the x axis: {:?}", r.prop(st, "facing"));
    // A second bracket in line with the first holds on to it.
    s.use_item_on(id, 0, -1, -59, 0, 5, [1.0, 0.5, 0.5], false);
    assert_eq!(r.block_of(s.bs([0, -59, 0])).name, "oak_wall_hanging_sign");
    // With nothing above and nothing beside, there is nowhere to hang.
    s.use_item_on(id, 0, 6, -61, 6, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(r.block_of(s.bs([6, -60, 6])).name, "air");
}

#[test]
fn a_placed_sign_takes_its_text_from_the_item_components() {
    use crate::nbt::Tag;
    let side = |text: &str| {
        let mut front = Compound::default();
        front.insert("messages", Tag::List(8, vec![Tag::String(text.into()), Tag::String("".into()), Tag::String("".into()), Tag::String("".into())]));
        front.insert("color", Tag::String("blue".into()));
        Tag::Compound(front)
    };
    let mut s = sim("sign_item_data");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 1.5]);
    let p = s.players.get_mut(&id).unwrap();
    p.gamemode = 1;
    p.dress();
    let slot = s.players[&id].inv.selected;
    // `sign_text_front` and `waxed` (what picking a sign with its data gives): anyone's
    // sign takes them, and a waxed sign opens no editor.
    give(&mut s, id, "oak_sign", 1);
    s.players.get_mut(&id).unwrap().inv.slots[slot].set_component("sign_text_front", side("copied"));
    s.players.get_mut(&id).unwrap().inv.slots[slot].set_component("waxed", Tag::Compound(Compound::default()));
    drain(&mut rx);
    s.use_item_on(id, 0, 0, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(lines(&s, [0, -60, 0], true), ["copied", "", "", ""]);
    assert_eq!(SignText::read(&be(&s, [0, -60, 0]), true).color, "blue");
    assert_eq!(be(&s, [0, -60, 0]).int("is_waxed"), Some(1));
    assert_eq!(opened(&drain(&mut rx)), None);
    // Raw block entity data only counts for operators in creative, and even theirs gives no
    // text: the sign's text is the component's, blank on a plain sign.
    let data = {
        let mut c = Compound::default();
        c.insert("id", Tag::String("minecraft:sign".into()));
        c.insert("front_text", side("free commands"));
        c.insert("allow_op_features", Tag::Byte(1));
        Tag::Compound(c)
    };
    give(&mut s, id, "oak_sign", 1);
    s.players.get_mut(&id).unwrap().inv.slots[slot].set_component("block_entity_data", data.clone());
    s.use_item_on(id, 0, 3, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(lines(&s, [3, -60, 0], true), ["", "", "", ""]);
    assert_eq!(be(&s, [3, -60, 0]).int("allow_op_features"), None, "no operator flag for a player who is not one");
    let name = s.players[&id].snap.name.to_string();
    s.console_command(&format!("op {name}"), false);
    assert!(s.level_of(id) >= 2);
    give(&mut s, id, "oak_sign", 1);
    s.players.get_mut(&id).unwrap().inv.slots[slot].set_component("block_entity_data", data);
    s.use_item_on(id, 0, 6, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(be(&s, [6, -60, 0]).int("allow_op_features"), Some(1), "an operator in creative keeps the flag");
    assert_eq!(lines(&s, [6, -60, 0], true), ["", "", "", ""]);
}

#[test]
fn bedrock_text_goes_to_the_side_that_was_open() {
    let (mut s, id, mut rx) = sign_and_player("sign_bedrock");
    click(&mut s, id, SIGN);
    assert_eq!(opened(&drain(&mut rx)), Some((SIGN, true)));
    s.sign_update_bedrock(id, SIGN, "Hello\nBedrock", "ignored");
    assert_eq!(lines(&s, SIGN, true), ["Hello", "Bedrock", "", ""]);
    assert_eq!(lines(&s, SIGN, false), ["", "", "", ""]);
    // Without an open editor nothing is written.
    s.sign_update_bedrock(id, SIGN, "more", "");
    assert_eq!(lines(&s, SIGN, true)[0], "Hello");
}

/// A Bedrock client that loads the chunk later reads the sign's text from the chunk itself.
/// Bedrock's players colour what they write with `§` codes; what is refused is taken back on
/// their screen.
#[test]
fn bedrock_players_write_in_colours() {
    let (mut s, id, mut rx) = sign_and_player("sign_bedrock_codes");
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    let raw = |s: &Sim| SignText::read(&be(s, SIGN), true).messages;
    let text = |t: &str| Tag::String(t.into());
    let told = |evs: &[Arc<Event>]| evs.iter().filter(|e| matches!(&***e, Event::BlockEntityData { .. })).count();
    // Nobody opened the editor.
    s.sign_update_bedrock(id, SIGN, "Sneaky", "");
    assert_eq!(raw(&s), ["", "", "", ""].map(text));
    assert_eq!(told(&drain(&mut rx)), 1);
    click(&mut s, id, SIGN);
    s.sign_update_bedrock(id, SIGN, "\u{a7}cred\nand red\n\u{a7}rplain", "");
    assert_eq!(raw(&s), ["\u{a7}cred", "\u{a7}cand red", "plain", ""].map(text));
    // A line with a style of its own stays as it is while nobody changes it; then the codes
    // written stand for its colour, and what it does when clicked stays.
    let mut styled = Compound::new();
    styled.insert("text", text("Go"));
    styled.insert("color", text("blue"));
    styled.insert("insertion", text("x"));
    let mut sign = be(&s, SIGN);
    let mut front = SignText::read(&sign, true);
    front.messages[0] = Tag::Compound(styled.clone());
    sign.insert("front_text", Tag::Compound(front.to_nbt()));
    s.world.set_block_entity(SIGN[0], SIGN[1], SIGN[2], "sign", sign);
    click(&mut s, id, SIGN);
    s.sign_update_bedrock(id, SIGN, "\u{a7}9Go\n\u{a7}rplain", "");
    assert_eq!(raw(&s), [Tag::Compound(styled), text("plain"), text(""), text("")]);
    click(&mut s, id, SIGN);
    s.sign_update_bedrock(id, SIGN, "\u{a7}9Go on", "");
    let Tag::Compound(line) = &raw(&s)[0] else { panic!("the insertion is gone") };
    assert_eq!((line.str("text"), line.str("color"), line.str("insertion")), (Some("\u{a7}9Go on"), None, Some("x")));
}

#[test]
fn bedrock_chunks_carry_sign_text() {
    let (mut s, id, mut rx) = sign_and_player("sign_bedrock_chunk");
    write(&mut s, id, &mut rx, four("Chunked", "text", "", ""));
    let pos = crate::world::ChunkPos { x: 0, z: 0 };
    let chunk = s.world.chunk_if_loaded(pos).expect("the chunk is loaded");
    let (_, tail) = crate::world::encode::bedrock_tail(&chunk, pos);
    let has = |needle: &[u8]| tail.windows(needle.len()).any(|w| w == needle);
    assert!(has(b"FrontText"), "the sign's block actor is in the chunk");
    assert!(has(b"Chunked\ntext"), "with its text");
}

/// Data packs read a player's name out of a sign: with an operator's rights it fills in its
/// lines when it reads its data, as vanilla's does.
#[test]
fn a_sign_with_rights_fills_in_its_lines() {
    let (mut s, id, _rx) = sign_and_player("sign_resolves");
    let name = s.players[&id].snap.name.to_string();
    let text = r#"front_text:{messages:[{selector:"@p"},{score:{name:"@p",objective:"n"}},"plain",{selector:"@e[type=pig]"}]}"#;
    for c in ["scoreboard objectives add n dummy", &format!("scoreboard players set {name} n 7"), &format!("setblock 5 -60 5 oak_sign{{{text},allow_op_features:1b}}"), &format!("setblock 6 -60 5 oak_sign{{{text}}}")] {
        s.console_command(c, false);
    }
    assert_eq!(lines(&s, [5, -60, 5], true), four(&name, "7", "plain", ""));
    assert!(s.console_command("data get block 5 -60 5 front_text.messages[0].insertion", false).concat().contains(&format!("\"{name}\"")));
    // Without them they stay as they were written, until it gets them.
    let written = SignText::read(&be(&s, [6, -60, 5]), true).messages[0].clone();
    assert_eq!(written.as_compound().and_then(|c| c.str("selector")), Some("@p"));
    s.console_command("data merge block 6 -60 5 {allow_op_features:1b}", false);
    assert_eq!(lines(&s, [6, -60, 5], true), four(&name, "7", "plain", ""));
}
