//! What only one player sees (`plugin_mirages.rs`): blocks that are not there, and entities that
//! only some are shown.

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::plugin as pl;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn at(x: i32, y: i32, z: i32) -> pl::BlockPos {
    pl::BlockPos { dimension: pl::Dimension::Overworld, x, y, z }
}

fn shown(pos: pl::BlockPos, block: Option<&str>) -> pl::ShownBlock {
    pl::ShownBlock { pos, block: block.map(Into::into) }
}

/// What a client is told of blocks: what it is shown (`~`), and the real ones.
fn blocks(rx: &mut Rx) -> Vec<String> {
    let name = |s: u16| registry().block_of(s).name;
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::Mirages(list) => out.extend(list.iter().map(|(p, s)| format!("~{p:?} {}", s.map_or("-", name)))),
            Event::BlockChanged { x, y, z, state, .. } => out.push(format!("{:?} {}", [x, y, z], name(*state))),
            _ => {}
        }
    }
    out
}

#[test]
fn one_player_is_shown_other_blocks() {
    let mut s = sim("mirage-blocks");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    s.set_block(3, -60, 3, st("oak_sign", &[]), false);
    blocks(&mut ra);
    blocks(&mut rb);
    let gold = |x, z| shown(at(x, -60, z), Some("gold_block"));
    s.plug_show_blocks(a, &[gold(2, 3), gold(3, 3)]).unwrap();
    assert_eq!(blocks(&mut ra), ["~[2, -60, 3] gold_block", "~[3, -60, 3] gold_block"]);
    // The same again is no news, and nothing of it is in the world or on another's screen.
    s.plug_show_blocks(a, &[gold(2, 3)]).unwrap();
    assert!(blocks(&mut ra).is_empty() && blocks(&mut rb).is_empty());
    assert!(registry().info(s.bs([2, -60, 3])).has(flag::AIR));
    // Something wrong with one of them: none is shown.
    let bad = [gold(5, 5), shown(at(6, -60, 5), Some("gold_blok"))];
    assert!(s.plug_show_blocks(a, &bad).is_err() && s.plug_show_blocks(a, &[shown(at(0, 5000, 0), Some("stone"))]).is_err());
    let many: Vec<_> = (0..16385).map(|i| gold(i % 128, i / 128)).collect();
    assert!(s.plug_show_blocks(a, &many).unwrap_err().contains("16384"));
    assert!(blocks(&mut ra).is_empty());

    // The real ones come back with what they hold.
    s.plug_show_blocks(a, &[shown(at(2, -60, 3), None), shown(at(9, -60, 9), None)]).unwrap();
    assert_eq!(blocks(&mut ra), ["~[2, -60, 3] -", "[2, -60, 3] air"]);
    s.plug_show_real(a);
    assert_eq!(blocks(&mut ra), ["~[3, -60, 3] -", "[3, -60, 3] oak_sign"]);
    s.plug_show_real(a);
    assert!(blocks(&mut ra).is_empty());

    // Those of another dimension are told when the player is there.
    let there = pl::BlockPos { dimension: pl::Dimension::Nether, ..at(1, 60, 1) };
    s.plug_show_blocks(a, &[shown(there, Some("ice")), gold(2, 3)]).unwrap();
    assert_eq!(blocks(&mut ra), ["~[2, -60, 3] gold_block"]);
    s.change_dimension(a, Dim::Nether, Pos { x: 0.5, y: 60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    assert!(blocks(&mut ra).contains(&"~[1, 60, 1] ice".to_string()));
    s.change_dimension(a, Dim::Overworld, Pos { x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    assert!(blocks(&mut ra).contains(&"~[2, -60, 3] gold_block".to_string()));
    // The plugins stop.
    s.plugin_screens_clear();
    assert_eq!(blocks(&mut ra), ["~[2, -60, 3] -", "[2, -60, 3] air"]);
    assert!(s.players[&a].mirages.is_empty());
}

/// Clicks on what is not there reach the plugins and nothing else.
#[test]
fn clicks_on_blocks_only_one_player_sees() {
    let mut s = sim("mirage-clicks");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let Some(rt) = pl::runtime_tests::load("mirage-clicks", &["hunt"]) else { return };
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let command = |s: &mut Sim, line: &str| s.handle(ToGame::Command { id, line: line.into(), signed: None });
    command(&mut s, "hunt");
    let gold = blocks(&mut rx);
    assert_eq!(gold.len(), 5, "{gold:?}");
    // The words are shown to nobody else.
    let words = |s: &Sim| s.mobs.list.values().filter(|m| m.t.name == "text_display").map(|m| m.id).collect::<Vec<_>>();
    let w = words(&s);
    assert_eq!((w.len(), s.plug_seen_by(w[0])), (1, Some(vec![s.players[&id].snap.uuid.to_string()])));

    // Hit in creative mode, one is found; the ground under it is whole.
    let ground = s.bs([0, -61, 4]);
    s.handle(ToGame::Dig { id, action: Dig::Start, x: 0, y: -60, z: 4, face: 2, seq: 1 });
    assert_eq!(blocks(&mut rx), ["[0, -60, 4] air", "~[0, -60, 4] -", "[0, -60, 4] air"]);
    assert_eq!((s.players[&id].mirages.len(), s.bs([0, -61, 4])), (4, ground));
    // Used with a block in the hand: nothing is put against it.
    s.players.get_mut(&id).unwrap().inv.set(0, ItemStack::new(items::item_id("stone").unwrap(), 5));
    for hand in [0, 1] {
        s.handle(ToGame::UseItemOn { id, hand, x: 4, y: -60, z: 1, face: 4, cursor: [0.0, 0.5, 0.5], sneaking: false, seq: 2 });
    }
    assert_eq!((s.players[&id].mirages.len(), registry().block_of(s.bs([3, -60, 1])).name), (3, "air"));
    // A real block there changes nothing, and one that is too far away cannot be clicked.
    s.set_block(3, -60, -4, st("stone", &[]), false);
    s.players.get_mut(&id).unwrap().snap.pos.x = 40.5;
    s.handle(ToGame::Dig { id, action: Dig::Start, x: 3, y: -60, z: -4, face: 2, seq: 3 });
    s.players.get_mut(&id).unwrap().snap.pos.x = 0.5;
    assert_eq!((s.players[&id].mirages.len(), registry().block_of(s.bs([3, -60, -4])).name), (3, "stone"));
    for (x, z) in [(3, -4), (-3, -4), (-4, 1)] {
        s.handle(ToGame::Dig { id, action: Dig::Start, x, y: -60, z, face: 2, seq: 4 });
    }
    assert!(s.players[&id].mirages.is_empty() && words(&s).iter().all(|w| s.mobs.list[w].removed));
    assert_eq!(registry().block_of(s.bs([3, -60, -4])).name, "stone");
    // Now the real block is one again.
    s.handle(ToGame::Dig { id, action: Dig::Start, x: 3, y: -60, z: -4, face: 2, seq: 5 });
    assert_eq!(registry().block_of(s.bs([3, -60, -4])).name, "air");
}

/// A mob and an item that one player only is shown; both are saved so.
#[test]
fn entities_only_some_players_see() {
    let mut s = sim("mirage-entities");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    let uuid = |s: &Sim, id: i32| s.players[&id].snap.uuid.to_string();
    // Which come and go for a client.
    let seen = |s: &mut Sim, rx: &mut Rx| -> Vec<String> {
        s.track_mobs();
        s.track_entities();
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::MobsShown(l) => out.extend(l.iter().map(|m| format!("+{}", m.id))),
                Event::MobsHidden(l) => out.extend(l.iter().map(|id| format!("-{id}"))),
                Event::EntitySpawned(e) => out.push(format!("+{}", e.id)),
                Event::EntitiesRemoved(l) => out.extend(l.iter().map(|id| format!("-{id}"))),
                _ => {}
            }
        }
        out
    };
    let cow = s.summon_nbt("cow", [4.5, -60.0, 0.5], &crate::nbt::Compound::new()).unwrap();
    let mine = uuid(&s, a);
    s.plug_set_seen_by(cow, Some(vec![mine.clone()])).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![format!("+{cow}")], vec![]));
    assert_eq!(s.plug_seen_by(cow), Some(vec![mine.clone()]));
    // The other one instead, then nobody, then everybody.
    let other = uuid(&s, b);
    s.plug_set_seen_by(cow, Some(vec![other.clone(), other.clone()])).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![format!("-{cow}")], vec![format!("+{cow}")]));
    s.plug_set_seen_by(cow, Some(vec![])).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![], vec![format!("-{cow}")]));
    // Saved and read again it is as private, and so is the item.
    s.plug_set_seen_by(cow, Some(vec![mine.clone()])).unwrap();
    let back = mob::save::read(&mob::save::save(&s.mobs.list[&cow]), 900_000).unwrap();
    assert_eq!(back.seen_by, s.mobs.list[&cow].seen_by);
    s.plug_set_seen_by(cow, None).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![format!("+{cow}")], vec![format!("+{cow}")]));
    assert_eq!(s.plug_seen_by(cow), None);
    let plain = mob::save::save(&s.mobs.list[&cow]);
    assert!(plain.list("flint:seen_by").is_none(), "vanilla's data stays vanilla's");

    let drop = |s: &mut Sim| {
        s.spawn_entity([4.5, -60.0, 3.5], [0.0; 3], Body::Item { stack: ItemStack::new(items::item_id("diamond").unwrap(), 1), pickup_delay: 40 })
    };
    let (one, two) = (drop(&mut s), drop(&mut s));
    seen(&mut s, &mut ra);
    seen(&mut s, &mut rb);
    s.plug_set_seen_by(one, Some(vec![mine.clone()])).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![], vec![format!("-{one}")]));
    assert_eq!((s.plug_seen_by(one), s.plug_seen_by(two)), (Some(vec![mine]), None));

    // Players are hidden in another way, and what is no UUID is said.
    assert!(s.plug_set_seen_by(a, None).is_err() && s.plug_set_seen_by(cow, Some(vec!["Steve".into()])).is_err() && s.plug_set_seen_by(-5, None).is_err());
}
