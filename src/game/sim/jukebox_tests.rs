//! Jukeboxes on the flat test world (grass top at y = -61).

use super::interact_tests::*;
use super::redstone_tests::sim;
use super::update::*;
use super::*;
use crate::game::blockfx::Fx;
use crate::game::blockfx::tables::{song, song_by_name};
use crate::game::machine::Machine;

const CHEST: P = [0, -59, 0];

fn song_id(name: &str) -> i32 {
    song_by_name(name).unwrap() as i32
}

/// Ticks of the song playing in the jukebox at `B`, if one is.
fn playing(s: &Sim) -> Option<(u16, i64)> {
    match s.containers.get(&B).and_then(|c| c.machine.as_ref()) {
        Some(Machine::Jukebox(j)) => j.song.map(|id| (id, j.ticks)),
        _ => None,
    }
}

fn disc(s: &Sim) -> &'static str {
    s.containers.get(&B).map_or("air", |c| if c.items[0].is_empty() { "air" } else { c.items[0].info().name })
}

/// Skip to the song's last tick: the next tick of the jukebox ends it.
fn fast_forward(s: &mut Sim) {
    let c = s.containers.get_mut(&B).unwrap();
    let Some(Machine::Jukebox(j)) = &mut c.machine else { panic!("not a jukebox") };
    j.ticks = song(j.song.unwrap()).unwrap().ticks + 20;
}

fn chest_slot(s: &Sim, slot: usize) -> &'static str {
    let c = &s.containers[&CHEST];
    if c.items[slot].is_empty() { "air" } else { c.items[slot].info().name }
}

/// What Bedrock players are told of the music, and what its block actor says.
fn bedrock_music(evs: &[Arc<Event>]) -> Vec<String> {
    let title = |id: &u16| song(*id).unwrap().name;
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Fx(Fx::Record { song, .. }) => Some(format!("starts {}", title(song))),
            Event::Fx(Fx::RecordGoes { song, ticks, .. }) => Some(format!("{} at {ticks}", title(song))),
            Event::Fx(Fx::NowPlaying { song }) => Some(format!("named {}", title(song))),
            Event::Fx(Fx::RecordEnds { .. }) => Some("ends".into()),
            Event::Fx(Fx::BlockActor { pos, state, data }) => {
                let a = crate::world::encode::bedrock_block_actor(pos[0], pos[1], pos[2], *state, Some(data)).unwrap();
                let disc = a.compound("RecordItem").and_then(|i| i.str("Name")).unwrap_or("nothing").to_string();
                Some(format!("shows {disc} {} {}", a.int("TicksPlaying").unwrap(), a.int("FinishedRecording").unwrap()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_disc_goes_in_plays_and_pops_out() {
    let (mut s, id, mut rx) = with_player("juke_use", "jukebox");
    assert_eq!(block(&s, B), "jukebox[has_record=false,playlist_mode=false]");
    // An empty hand, or anything that is not a disc, passes.
    click(&mut s, id, B);
    assert_eq!((s.jukebox_signal(B), s.jukebox_comparator(B)), (0, 0));
    give(&mut s, id, "music_disc_cat", 1);
    drain(&mut rx);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "jukebox[has_record=true,playlist_mode=false]");
    assert_eq!(held(&s, id), ("air", 0));
    let evs = drain(&mut rx);
    assert_eq!(level_events(&evs), [(1010, song_id("cat"))]);
    let shows = "shows minecraft:music_disc_cat 1 0";
    assert_eq!(bedrock_music(&evs)[..3], ["starts cat", shows, "named cat"]);
    let state = s.bs(B);
    assert!(crate::world::encode::bedrock_block_actor(B[0], B[1], B[2], state, None).is_none(), "the block sent again by itself does not silence it");
    // It powers the blocks around it while it plays; a comparator reads the disc.
    assert_eq!(s.jukebox_signal(B), 15);
    assert_eq!(s.jukebox_comparator(B), song(song_by_name("cat").unwrap()).unwrap().comparator as i32);
    let state = s.bs(B);
    assert_eq!((s.own_signal(state, B), s.analog_signal(state, B)), (15, 2));
    // The song runs on.
    drain(&mut rx);
    for _ in 0..45 {
        tick_block_entities(&mut s);
    }
    assert_eq!(playing(&s), Some((song_by_name("cat").unwrap(), 45)));
    // Who comes later on Bedrock hears it from where it is.
    assert_eq!(bedrock_music(&drain(&mut rx)), ["cat at 0", "cat at 20", "cat at 40"]);
    // Any click on a full jukebox pops the disc out, whatever the hand holds.
    give(&mut s, id, "music_disc_13", 1);
    drain(&mut rx);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "jukebox[has_record=false,playlist_mode=false]");
    assert_eq!(held(&s, id), ("music_disc_13", 1));
    assert_eq!(items_on_ground(&s), [("music_disc_cat", 1)]);
    let evs = drain(&mut rx);
    assert_eq!(level_events(&evs), [(1011, 0)]);
    assert_eq!(bedrock_music(&evs)[..2], ["ends", "shows nothing 0 1"]);
    assert_eq!((s.jukebox_signal(B), s.jukebox_comparator(B)), (0, 0));
    assert_eq!(playing(&s), None);
}

#[test]
fn a_creative_player_keeps_the_disc() {
    let (mut s, id, _rx) = with_player("juke_creative", "jukebox");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    give(&mut s, id, "music_disc_13", 1);
    click(&mut s, id, B);
    assert_eq!(disc(&s), "music_disc_13");
    assert_eq!(held(&s, id), ("music_disc_13", 1));
}

#[test]
fn anything_made_playable_plays() {
    let (mut s, id, mut rx) = with_player("juke_stick", "jukebox");
    let mut stick = ItemStack::new(items::item_id("stick").unwrap(), 5);
    stick.set_component("jukebox_playable", crate::nbt::Tag::String("minecraft:stal".into()));
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, stick);
    drain(&mut rx);
    click(&mut s, id, B);
    // One of the five goes in.
    assert_eq!(level_events(&drain(&mut rx)), [(1010, song_id("stal"))]);
    assert_eq!(held(&s, id), ("stick", 4));
    assert_eq!(s.containers[&B].items[0].count, 1);
}

#[test]
fn the_song_ends_and_the_disc_stays() {
    let (mut s, id, mut rx) = with_player("juke_end", "jukebox");
    give(&mut s, id, "music_disc_13", 1);
    click(&mut s, id, B);
    let len = song(song_by_name("13").unwrap()).unwrap().ticks;
    // A second after the last note it is still playing; the tick after, it is not.
    {
        let c = s.containers.get_mut(&B).unwrap();
        let Some(Machine::Jukebox(j)) = &mut c.machine else { panic!() };
        j.ticks = len + 19;
    }
    tick_block_entities(&mut s);
    assert_eq!(playing(&s), Some((song_by_name("13").unwrap(), len + 20)));
    drain(&mut rx);
    tick_block_entities(&mut s);
    assert_eq!(playing(&s), None);
    assert_eq!(level_events(&drain(&mut rx)), [(1011, 0)]);
    assert_eq!(block(&s, B), "jukebox[has_record=true,playlist_mode=false]");
    assert_eq!((s.jukebox_signal(B), s.jukebox_comparator(B)), (0, 1));
    // Nothing more happens to a silent disc.
    for _ in 0..40 {
        tick_block_entities(&mut s);
    }
    assert!(level_events(&drain(&mut rx)).is_empty());
    assert_eq!(disc(&s), "music_disc_13");
}

#[test]
fn the_song_time_is_saved() {
    let (mut s, id, _rx) = with_player("juke_save", "jukebox");
    give(&mut s, id, "music_disc_far", 1);
    click(&mut s, id, B);
    for _ in 0..30 {
        tick_block_entities(&mut s);
    }
    // Written back and let go, as when everyone walks away.
    s.store_container(B, true);
    let be = s.world.block_entity(B[0], B[1], B[2]).unwrap();
    assert_eq!(be.compound("RecordItem").and_then(|c| c.str("id")), Some("minecraft:music_disc_far"));
    assert_eq!(be.int("ticks_since_song_started"), Some(30));
    assert_eq!(be.get("playlist_position"), None);
    // Still powered while nobody is near, and it carries on where it was.
    assert_eq!((s.jukebox_signal(B), s.jukebox_comparator(B)), (15, 5));
    tick_block_entities(&mut s);
    assert_eq!(playing(&s), Some((song_by_name("far").unwrap(), 31)));
    // A finished song saves no time.
    fast_forward(&mut s);
    tick_block_entities(&mut s);
    s.store_container(B, true);
    let be = s.world.block_entity(B[0], B[1], B[2]).unwrap();
    assert!(be.get("ticks_since_song_started").is_none() && be.compound("RecordItem").is_some());
    assert_eq!(s.jukebox_signal(B), 0);
}

#[test]
fn a_hopper_below_waits_for_the_song_to_end() {
    let mut s = sim("juke_hopper");
    s.command_setblock([0, -58, 0], "hopper[facing=down]");
    s.command_setblock([0, -59, 0], "jukebox");
    s.command_setblock([0, -60, 0], "hopper[facing=north]");
    let juke: P = [0, -59, 0];
    let top = s.hopper_inv([0, -58, 0]).unwrap();
    // A stick never goes in; the disc behind it does.
    s.inv_put(&top, 0, ItemStack::new(items::item_id("stick").unwrap(), 1));
    s.inv_put(&top, 1, ItemStack::new(items::item_id("music_disc_wait").unwrap(), 1));
    for _ in 0..20 {
        s.run_tick();
        tick_block_entities(&mut s);
    }
    assert_eq!(block(&s, juke), "jukebox[has_record=true,playlist_mode=false]");
    assert!(s.inv_get(&top, 1).is_empty());
    assert_eq!(s.inv_get(&top, 0).info().name, "stick");
    // The playing jukebox powers the hopper below, which so cannot take the disc.
    assert_eq!(s.prop([0, -60, 0], "enabled"), "false");
    for _ in 0..40 {
        s.run_tick();
        tick_block_entities(&mut s);
    }
    assert_eq!(block(&s, juke), "jukebox[has_record=true,playlist_mode=false]");
    // The song over, the hopper wakes up and takes it.
    {
        let c = s.containers.get_mut(&juke).unwrap();
        let Some(Machine::Jukebox(j)) = &mut c.machine else { panic!() };
        j.ticks = song(j.song.unwrap()).unwrap().ticks + 20;
    }
    for _ in 0..20 {
        s.run_tick();
        tick_block_entities(&mut s);
    }
    assert_eq!(s.prop([0, -60, 0], "enabled"), "true");
    assert_eq!(block(&s, juke), "jukebox[has_record=false,playlist_mode=false]");
    let bottom = s.hopper_inv([0, -60, 0]).unwrap();
    assert_eq!(s.inv_get(&bottom, 0).info().name, "music_disc_wait");
}

#[test]
fn a_chest_on_top_makes_a_playlist() {
    let (mut s, id, mut rx) = with_player("juke_playlist", "jukebox");
    // The state follows the block on top: a single chest counts, half a double chest does not.
    s.command_setblock(CHEST, "chest[type=left]");
    assert_eq!(block(&s, B), "jukebox[has_record=false,playlist_mode=false]");
    s.command_setblock(CHEST, "air");
    s.command_setblock(CHEST, "chest{Items:[{Slot:2b,id:\"minecraft:music_disc_13\",count:1},{Slot:4b,id:\"minecraft:stone\",count:3},{Slot:9b,id:\"minecraft:music_disc_cat\",count:1}]}");
    assert_eq!(block(&s, B), "jukebox[has_record=false,playlist_mode=true]");
    drain(&mut rx);
    // The first disc comes down and plays.
    tick_block_entities(&mut s);
    assert_eq!(block(&s, B), "jukebox[has_record=true,playlist_mode=true]");
    assert_eq!((disc(&s), chest_slot(&s, 2), chest_slot(&s, 9)), ("music_disc_13", "air", "music_disc_cat"));
    assert_eq!(level_events(&drain(&mut rx)), [(1010, song_id("13"))]);
    // When it ends the next one takes over, and the first lies where that one was.
    fast_forward(&mut s);
    tick_block_entities(&mut s);
    assert_eq!((disc(&s), chest_slot(&s, 2), chest_slot(&s, 9)), ("music_disc_cat", "air", "music_disc_13"));
    assert_eq!(level_events(&drain(&mut rx)), [(1011, 0), (1010, song_id("cat"))]);
    assert_eq!(s.containers[&B].machine.as_ref().map(|m| m.data()[0]), Some(9));
    fast_forward(&mut s);
    tick_block_entities(&mut s);
    assert_eq!((disc(&s), chest_slot(&s, 9)), ("music_disc_13", "music_disc_cat"));
    assert_eq!(chest_slot(&s, 4), "stone");
    drain(&mut rx);
    // A click still takes the disc out: it lands on the chest, and the next one comes down.
    click(&mut s, id, B);
    assert_eq!(items_on_ground(&s), [("music_disc_13", 1)]);
    let at = s.entities.values().find_map(|e| matches!(e.body, Body::Item { .. }).then_some(e.pos)).unwrap();
    assert_eq!(at, [0.5, -60.0 + 2.2f32 as f64, 0.5]);
    assert_eq!(block(&s, B), "jukebox[has_record=false,playlist_mode=true]");
    tick_block_entities(&mut s);
    assert_eq!((disc(&s), chest_slot(&s, 9)), ("music_disc_cat", "air"));
    // The only disc left plays over and over.
    drain(&mut rx);
    fast_forward(&mut s);
    tick_block_entities(&mut s);
    assert_eq!(level_events(&drain(&mut rx)), [(1011, 0), (1010, song_id("cat"))]);
    assert_eq!(disc(&s), "music_disc_cat");
    // Without the chest the jukebox is an ordinary one again: the song plays out and stops.
    s.command_setblock(CHEST, "air");
    assert_eq!(block(&s, B), "jukebox[has_record=true,playlist_mode=false]");
    fast_forward(&mut s);
    tick_block_entities(&mut s);
    tick_block_entities(&mut s);
    assert_eq!(playing(&s), None);
    // A chest put back on a silent disc starts it again.
    s.command_setblock(CHEST, "chest");
    drain(&mut rx);
    tick_block_entities(&mut s);
    assert_eq!(level_events(&drain(&mut rx)), [(1010, song_id("cat"))]);
}

#[test]
fn a_broken_jukebox_drops_its_disc_and_falls_silent() {
    let (mut s, id, mut rx) = with_player("juke_break", "jukebox");
    give(&mut s, id, "music_disc_13", 1);
    click(&mut s, id, B);
    tick_block_entities(&mut s);
    drain(&mut rx);
    // Replaced by a command: the disc is gone with it, the music stops.
    s.console_command("setblock 0 -60 0 stone", false);
    assert_eq!(level_events(&drain(&mut rx)), [(1011, 0)]);
    assert!(items_on_ground(&s).is_empty());
    assert!(!s.containers.contains_key(&B));
    // Destroyed: the song stops, the disc pops out, and the block entity goes.
    s.console_command("setblock 0 -60 0 jukebox", false);
    give(&mut s, id, "music_disc_cat", 1);
    click(&mut s, id, B);
    tick_block_entities(&mut s);
    drain(&mut rx);
    s.console_command("setblock 0 -60 0 air destroy", false);
    assert_eq!(level_events(&drain(&mut rx)).iter().filter(|e| **e == (1011, 0)).count(), 2);
    assert!(items_on_ground(&s).contains(&("music_disc_cat", 1)));
    // Broken by a player, far from done playing.
    s.console_command("kill @e[type=item]", false);
    s.console_command("setblock 0 -60 0 jukebox", false);
    give(&mut s, id, "music_disc_far", 1);
    click(&mut s, id, B);
    tick_block_entities(&mut s);
    drain(&mut rx);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    s.dig(id, Dig::Start, B[0], B[1], B[2]);
    assert_eq!(block(&s, B), "air");
    assert_eq!(level_events(&drain(&mut rx)).iter().filter(|e| **e == (1011, 0)).count(), 2);
    assert_eq!(items_on_ground(&s), [("music_disc_far", 1)]);
}

#[test]
fn a_jukebox_is_placed_in_the_right_state() {
    let (mut s, id, _rx) = with_player("juke_place", "stone");
    // Under a chest it starts in playlist mode.
    s.command_setblock([0, -58, 0], "chest");
    give(&mut s, id, "jukebox", 2);
    click(&mut s, id, B);
    assert_eq!(block(&s, CHEST), "jukebox[has_record=false,playlist_mode=true]");
    // One that carries a disc in its data is placed holding it, silent.
    let mut item = ItemStack::new(items::item_id("jukebox").unwrap(), 1);
    let mut data = crate::nbt::Compound::new();
    data.insert("id", crate::nbt::Tag::String("minecraft:jukebox".into()));
    data.insert("RecordItem", crate::nbt::Tag::Compound(ItemStack::new(items::item_id("music_disc_5").unwrap(), 1).to_nbt()));
    item.set_component("block_entity_data", crate::nbt::Tag::Compound(data));
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, item);
    s.command_setblock([2, -60, 0], "stone");
    click(&mut s, id, [2, -60, 0]);
    assert_eq!(block(&s, [2, -59, 0]), "jukebox[has_record=true,playlist_mode=false]");
    assert_eq!(s.jukebox_comparator([2, -59, 0]), 15);
    assert_eq!(s.jukebox_signal([2, -59, 0]), 0);
}

#[test]
fn the_playable_component_travels() {
    use crate::game::blockfx::components::{decode, encode};
    let mut b = Vec::new();
    assert!(encode("jukebox_playable", &crate::nbt::Tag::String("minecraft:cat".into()), &mut b));
    assert_eq!(b, [song_id("cat") as u8 + 1]);
    let mut r = crate::net::buf::Reader::new(&b);
    assert_eq!(decode("jukebox_playable", &mut r).unwrap().as_str(), Some("minecraft:cat"));
    assert!(!encode("jukebox_playable", &crate::nbt::Tag::String("minecraft:nothing".into()), &mut Vec::new()));
    assert!(decode("jukebox_playable", &mut crate::net::buf::Reader::new(&[0])).is_err());
}

#[test]
fn a_chest_on_a_jukebox_opens_the_playlist_screen() {
    use crate::game::menu::MenuKind;
    let (mut s, id, mut rx) = with_player("juke_screen", "jukebox");
    s.command_setblock(CHEST, "chest{Items:[{Slot:7b,id:\"minecraft:music_disc_13\",count:1}]}");
    let opened = |evs: &[Arc<Event>]| {
        evs.iter().find_map(|e| match &**e {
            Event::OpenScreen { kind, .. } => Some(*kind),
            _ => None,
        })
    };
    let data = |evs: &[Arc<Event>]| {
        evs.iter().find_map(|e| match &**e {
            Event::ScreenData { data, changed, .. } => Some((data[0], *changed)),
            _ => None,
        })
    };
    drain(&mut rx);
    click(&mut s, id, CHEST);
    s.flush();
    let evs = drain(&mut rx);
    assert_eq!(opened(&evs), Some(MenuKind::Playlist));
    assert_eq!((MenuKind::Playlist.java_type(), MenuKind::Playlist.java_data(), MenuKind::Playlist.own_count()), (Some(8), 1, 27));
    // No disc has come down yet.
    assert_eq!(data(&evs), Some((-1, 1)));
    // The jukebox takes the disc of slot 7: the screen is told, and shows the empty slot.
    tick_block_entities(&mut s);
    s.flush();
    let evs = drain(&mut rx);
    assert_eq!(data(&evs), Some((7, 1)));
    assert!(evs.iter().any(|e| matches!(&**e, Event::ScreenSlots { slots, .. } if slots.iter().any(|(i, st)| *i == 7 && st.is_empty()))));
    // The screen stays open while the chest stands (it is still a chest's screen).
    s.check_screens();
    assert_eq!(s.players[&id].menu.kind, MenuKind::Playlist);
    // A double chest, or a chest on anything else, opens as a chest.
    s.close_screen(id, true);
    s.command_setblock([3, -60, 0], "chest");
    drain(&mut rx);
    click(&mut s, id, [3, -60, 0]);
    assert_eq!(opened(&drain(&mut rx)), Some(MenuKind::Chest(3)));
}

#[test]
fn the_item_command_reaches_the_disc_slot() {
    let (mut s, _id, mut rx) = with_player("juke_item", "jukebox");
    drain(&mut rx);
    s.console_command("item replace block 0 -60 0 container.0 with minecraft:music_disc_strad", false);
    assert_eq!(block(&s, B), "jukebox[has_record=true,playlist_mode=false]");
    assert_eq!(level_events(&drain(&mut rx)), [(1010, song_id("strad"))]);
    assert_eq!(s.jukebox_signal(B), 15);
    // There is no second slot.
    s.console_command("item replace block 0 -60 0 container.1 with minecraft:music_disc_13", false);
    assert_eq!(s.jukebox_comparator(B), 9);
    s.console_command("item replace block 0 -60 0 container.0 with minecraft:air", false);
    assert_eq!(block(&s, B), "jukebox[has_record=false,playlist_mode=false]");
    assert_eq!(level_events(&drain(&mut rx)), [(1011, 0)]);
    // Something that plays nothing can be put in too: the jukebox then holds it, silent.
    s.console_command("item replace block 0 -60 0 container.0 with minecraft:stone", false);
    assert_eq!(block(&s, B), "jukebox[has_record=true,playlist_mode=false]");
    assert!(level_events(&drain(&mut rx)).is_empty());
    assert_eq!((s.jukebox_signal(B), s.jukebox_comparator(B)), (0, 0));
}
