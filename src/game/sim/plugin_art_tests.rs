//! Songs, goat horns and paintings of plugins' own (`plugin::arts`), from the plugin to what
//! players hear and see: with the example `gallery`. The game reads all three once, so the test is
//! a process of its own.

use super::commands::start_packs::{self, own_process};
use super::decor_tests::{items, step, there};
use super::environment_tests::join;
use super::interact_tests::{B, block, click, drain, held, sounds, survival};
use super::redstone_tests::sim;
use super::*;
use crate::game::blockfx::Fx;
use crate::game::blockfx::tables;
use crate::game::mob::decor;
use crate::nbt::Tag;
use crate::net::buf::Reader;
use crate::plugin::{self as pl, content, runtime_tests::settings_with};

fn hold(s: &mut Sim, id: i32, what: ItemStack) {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, what);
}

fn lines(s: &ItemStack) -> Vec<String> {
    pl::arts::bedrock_lines(s)
}

#[test]
fn plugins_bring_songs_horns_and_paintings() {
    let Some(dir) = own_process(module_path!(), "plugins_bring_songs_horns_and_paintings") else { return };
    let Some(settings) = settings_with("arts", &["gallery"]) else { return };
    // As main does it.
    let collected = pl::collect(&settings);
    let notes = start_packs::read(&dir, None).unwrap();
    collected.install(&settings, notes);
    start_packs::check().unwrap();
    let mut s = sim("arts");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    let c = content::get().unwrap();

    // The disc: a jukebox plays it for as long as its recording is.
    let disc = c.stack(c.item("gallery:waltz_disc").unwrap(), 1);
    let number = tables::song_of(&disc).unwrap();
    let song = tables::song(number).unwrap();
    assert_eq!((song.name, song.sound, song.bedrock, song.ticks, song.comparator), ("gallery:waltz", "gallery:waltz", None, 374, 9));
    assert_eq!(song.bedrock_name(), "Flint - Waltz for Sparks");
    assert_eq!(lines(&disc), ["§r§7Flint - Waltz for Sparks"]);
    s.command_setblock(B, "jukebox");
    hold(&mut s, id, disc.clone());
    drain(&mut rx);
    click(&mut s, id, B);
    assert_eq!((block(&s, B).as_str(), held(&s, id)), ("jukebox[has_record=true,playlist_mode=false]", ("air", 0)));
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(&**e, Event::LevelEvent { java: 1010, data, .. } if *data == number as i32)));
    assert!(evs.iter().any(|e| matches!(&**e, Event::Fx(Fx::Record { pos: B, song }) if *song == number)));
    assert!(!evs.iter().any(|e| matches!(&**e, Event::LevelSound { name, .. } if name.starts_with("record"))), "Bedrock has no such record");
    assert_eq!((s.jukebox_signal(B), s.jukebox_comparator(B)), (15, 9));
    click(&mut s, id, B);
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(&**e, Event::Fx(Fx::RecordEnds { pos: B, song: Some(n) }) if *n == number)));
    let out = s.entities.values().find_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.clone()) } else { None }).unwrap();
    assert!(out.same_item(&disc) && c.of(&out).is_some_and(|it| it.id == "gallery:waltz_disc"));
    // Java clients are told that it is a disc.
    let mut wire = Vec::new();
    disc.write_java(&mut wire);
    let shown = ItemStack::read_java(&mut Reader::new(&wire)).unwrap();
    assert_eq!(shown.component("jukebox_playable").and_then(Tag::as_str), Some("gallery:waltz"));
    assert_eq!(disc.component("jukebox_playable"), None, "that is the item's to say, not the stack's");

    // The horn: heard as far as the plugin said, for as long.
    let horn = |name: &str| {
        let mut st = ItemStack::new(items::item_id("goat_horn").unwrap(), 1);
        st.set_component("instrument", Tag::String(name.into()));
        st
    };
    let (_, mut near) = join(&mut s, [100.5, -60.0, 0.5]);
    let (_, mut far) = join(&mut s, [140.5, -60.0, 0.5]);
    hold(&mut s, id, horn("gallery:muster"));
    drain(&mut rx);
    (drain(&mut near), drain(&mut far));
    s.handle(ToGame::UseItem { id, hand: 0, seq: 1 });
    let call = |l: &[Arc<Event>]| l.iter().any(|e| matches!(&**e, Event::Fx(Fx::Call { sound: "gallery:muster", range, .. }) if *range == 128.0));
    let (own, near, far) = (drain(&mut rx), drain(&mut near), drain(&mut far));
    assert!(call(&own) && call(&near) && !call(&far));
    assert!(sounds(&near).contains(&"gallery:muster") && !sounds(&far).contains(&"gallery:muster"));
    assert!(!sounds(&own).contains(&"gallery:muster"), "the player's Java client plays it itself");
    assert!(own.iter().any(|e| matches!(&**e, Event::Cooldown { ticks: 60, .. })));
    let wait = |s: &mut Sim, n: u32| {
        for _ in 0..n {
            s.tick += 1;
            s.tick_level();
            s.tick_player(id);
        }
    };
    wait(&mut s, 59);
    assert!(s.players[&id].using.is_some());
    wait(&mut s, 2);
    assert!(s.players[&id].using.is_none(), "held up for three seconds");
    assert_eq!(lines(&horn("gallery:muster")), ["§r§7Muster"]);
    assert!(lines(&horn("minecraft:ponder_goat_horn")).is_empty());

    // The paintings: one only for who has its item, the other by chance as well.
    let [dawn, spark] = ["gallery:dawn", "gallery:spark"].map(|n| (decor::variant_id(n).unwrap(), c.painting(n).unwrap()));
    assert_eq!((decor::painting_size(dawn.0), decor::painting_size(spark.0)), ((4, 2), (1, 1)));
    let by_chance = decor::placeable_variants();
    assert!(by_chance.contains(&spark.0) && !by_chance.contains(&dawn.0) && by_chance.len() > 20);
    assert_eq!(lines(&dawn.1.stack()), ["§r§r§eDawn over the Hills§r", "§r§r§7Flint§r", "§r4x2"]);
    s.rules.set("spawn_mobs", 0);
    for (name, own) in [("gallery:dawn", true), ("gallery:spark", false)] {
        let before = items(&s, "painting");
        let at = s.summon_nbt("painting", [6.0, -58.0, 2.0], &super::decor_tests::nbt(&format!("{{facing:0b,variant:\"{name}\"}}"))).unwrap();
        assert!(there(&s, at));
        let picked = decor::pick_item(&s.mobs.list[&at]);
        assert_eq!(picked.component("painting/variant").and_then(Tag::as_str), own.then_some(name));
        // (Nothing is behind it: it comes off the wall by itself.)
        step(&mut s, 120);
        assert!(!there(&s, at) && items(&s, "painting") == before + 1);
    }
    let dropped: Vec<_> = s
        .entities
        .values()
        .filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.clone()) } else { None })
        .filter(|i| i.info().name == "painting")
        .collect();
    assert_eq!(dropped.iter().filter(|i| i.component("painting/variant").is_some()).count(), 1);
}
