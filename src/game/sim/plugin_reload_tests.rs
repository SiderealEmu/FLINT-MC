//! One plugin starts anew, or only those that changed: the others go on with what they have in
//! their memory, and with what they did to players.

use super::commands::start_packs::{self, own_process};
use super::environment_tests::join;
use super::plugin_host_tests::asked;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::plugin::deeds::Deed;
use crate::plugin::{self as pl, PluginEnd};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// These example plugins run, and an operator is there.
fn world(name: &str, plugins: &[&str]) -> Option<(TestSim, pl::Settings, i32, Rx)> {
    let settings = pl::runtime_tests::settings_with(name, plugins)?;
    let mut s = sim(name);
    s.start_plugins(&settings);
    let (id, rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (uuid, name) = (s.players[&id].snap.uuid, s.players[&id].snap.name.clone());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: name.to_string(), level: 4, bypasses_limit: false });
    Some((s, settings, id, rx))
}

fn done(mut s: TestSim, settings: pl::Settings) {
    // (Windows does not delete what is in use.)
    s.stop_plugins(&[]);
    s.plugins.replace(None);
    let _ = std::fs::remove_dir_all(settings.folder);
}

/// Until the player has heard all of these.
fn hears(s: &mut Sim, rx: &mut Rx, mut words: Vec<&str>) {
    let mut heard = Vec::new();
    for _ in 0..6000 {
        s.plugin_tick();
        while let Ok(e) = rx.try_recv() {
            if let Event::Message { text, .. } = &*e {
                let text = text.to_plain();
                words.retain(|w| !text.contains(w));
                heard.push(text);
            }
        }
        if words.is_empty() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("never heard: {words:?}, but {heard:?}");
}

/// A plugin that crashed starts again by itself a little later. Nothing else changes with it, whatever is in the
/// folder by now.
#[test]
fn who_crashes_is_back_a_little_later() {
    let Some((mut s, settings, id, mut rx)) = world("reload-crash", &["bakery", "bank", "misbehave", "showcase"]) else { return };
    let rx = &mut rx;
    s.plugin_settings.restarts = 2;
    let runs = |s: &Sim, name: &str| s.plugins.list().iter().any(|(n, _, runs)| n.eq_ignore_ascii_case(name) && *runs);
    let hold = format!("ask economy hold {} 30 a_cake", s.players[&id].snap.uuid);
    assert_eq!(asked(&mut s, rx, id, &hold), ["economy: 70"]);
    let coins = "You have 70 coins, and 30 are set aside";
    // The bakery is new in the folder: somebody means to use it later on.
    let (file, away) = (settings.folder.join("bakery.wasm"), settings.folder.join("bakery.txt"));
    std::fs::rename(&file, &away).unwrap();
    assert_eq!(asked(&mut s, rx, id, "plugins reload changed"), ["Stopped bakery. 3 others went on"]);
    std::fs::rename(&away, &file).unwrap();

    for again in ["starts again in 5 seconds", "starts again in 30 seconds"] {
        s.player_command(id, "crash");
        assert!(!runs(&s, "misbehave"));
        hears(&mut s, rx, vec![again]);
        assert!(s.plugins.reloading.is_none(), "it waits a while");
        s.tick += 600;
        hears(&mut s, rx, vec!["After it had stopped by itself: Started misbehave. 2 others went on"]);
        assert!(runs(&s, "misbehave") && !runs(&s, "bakery"));
        assert_eq!(asked(&mut s, rx, id, "bank"), [coins]);
    }
    s.player_command(id, "crash");
    hears(&mut s, rx, vec!["stopped 3 times within ten minutes and stays off now"]);
    s.tick += 6000;
    s.plugin_tick();
    assert!(s.plugins.reloading.is_none());
    // By hand it comes back, with what is new, and all is forgiven.
    assert_eq!(asked(&mut s, rx, id, "plugins reload misbehave"), ["Started bakery and misbehave. 2 others went on"]);

    // It does not come back on its own where that would take away another one.
    s.player_command(id, "crash");
    hears(&mut s, rx, vec!["starts again in 5 seconds"]);
    std::fs::rename(&file, &away).unwrap();
    s.tick += 100;
    hears(&mut s, rx, vec!["misbehave does not start again by itself: bakery, which runs, is not in the plugins folder any more"]);
    assert!(!runs(&s, "misbehave") && runs(&s, "bakery"));
    done(s, settings);
}

#[test]
fn one_starts_anew_and_the_others_keep_what_they_know() {
    let Some((mut s, settings, id, mut rx)) = world("reload-one", &["bakery", "bank", "showcase"]) else { return };
    let rx = &mut rx;
    // The bank keeps in its memory what is set aside for whom.
    let hold = format!("ask economy hold {} 30 a_cake", s.players[&id].snap.uuid);
    assert_eq!(asked(&mut s, rx, id, &hold), ["economy: 70"]);
    let coins = "You have 70 coins, and 30 are set aside";
    assert_eq!(asked(&mut s, rx, id, "bank"), [coins]);
    assert_eq!(asked(&mut s, rx, id, "plugins reload bakery"), ["Restarted bakery. 2 others went on"]);
    assert_eq!(asked(&mut s, rx, id, "bank"), [coins]);
    assert_eq!(asked(&mut s, rx, id, "plugins reload changed"), ["Nothing has changed: all 3 plugins go on"]);
    assert_eq!(asked(&mut s, rx, id, "plugins check"), ["Nothing would change: the plugins that run are the ones in the folder, and they go together"]);

    // The one it was for is gone: the bank hears of it and gives the coins back.
    std::fs::rename(settings.folder.join("showcase.wasm"), settings.folder.join("showcase.txt")).unwrap();
    let would = asked(&mut s, rx, id, "plugins check");
    assert_eq!(would.last().unwrap(), "That starts all plugins anew. What /plugins reload changed would do: stop showcase; 2 others would go on");
    assert_eq!(asked(&mut s, rx, id, "bank"), [coins], "a look changes nothing");
    assert_eq!(asked(&mut s, rx, id, "plugins reload changed"), ["Stopped showcase. 2 others went on"]);
    assert_eq!(asked(&mut s, rx, id, "bank"), ["You have 100 coins"]);
    assert!(!s.plugins.list().iter().any(|(n, ..)| n == "showcase"));
    std::fs::rename(settings.folder.join("showcase.txt"), settings.folder.join("showcase.wasm")).unwrap();
    assert_eq!(asked(&mut s, rx, id, "plugins reload changed"), ["Started showcase. 2 others went on"]);

    // The bakery's timer for the bread runs on meanwhile.
    s.player_command(id, "bread order 10");
    s.player_command(id, "plugins reload showcase");
    hears(&mut s, rx, vec!["10 bread are in the oven", "Restarted showcase", "Your order is ready: 10 bread for 30 coins, 70 are left"]);

    // One that others need takes them along.
    assert_eq!(asked(&mut s, rx, id, "plugins reload bank"), ["Restarted bank and bakery (it uses bank). 1 other went on"]);
    assert_eq!(asked(&mut s, rx, id, "bread"), ["1 bread for 3 coins, 67 are left. Enjoy!"]);
    assert_eq!(asked(&mut s, rx, id, "plugins reload"), ["Reloaded 3 plugin(s)"]);

    // What cannot be started anew.
    assert!(asked(&mut s, rx, id, "plugins reload shop")[0].starts_with("There is no plugin shop"));
    asked(&mut s, rx, id, "plugins off showcase");
    assert_eq!(asked(&mut s, rx, id, "plugins reload showcase"), ["showcase is switched off. /plugins on showcase starts it"]);
    let words = s.plugins_words(id, &["reload".into(), "".into()]);
    assert!(["bakery", "bank", "changed"].iter().all(|w| words.iter().any(|x| x == w)) && !words.iter().any(|w| w == "showcase"), "{words:?}");
    done(s, settings);
}

/// Data packs in the plugins folder: what of them can be another thing while the server runs is, after `/reload` (as
/// with those in the world's folder) and when plugins come, go and start anew.
#[test]
fn data_packs_among_the_plugins_change_without_a_restart() {
    if !pl::scripts_run_here() {
        return;
    }
    let Some(dir) = own_process(module_path!(), "data_packs_among_the_plugins_change_without_a_restart") else { return };
    let Some(settings) = pl::runtime_tests::settings_with("reload-packs", &["bank"]) else { return };
    let write = |path: &str, text: &str| {
        let file = settings.folder.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    let meta = r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}}"#;
    let snow = r#"{"type": "minecraft:crafting_shapeless", "ingredients": ["minecraft:snow_block"], "result": {"id": "minecraft:ice"}}"#;
    write("cold.zip/pack.mcmeta", meta);
    write("cold.zip/data/cold/function/hail.mcfunction", "tellraw @a \"hail one\"");
    write("cold.zip/data/cold/recipe/ice.json", snow);
    let collected = pl::collect(&settings);
    let notes = start_packs::read(&dir, None);
    collected.install(&settings, notes);
    start_packs::check().unwrap();
    let mut s = sim("reload-packs");
    s.start_plugins(&settings);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let rx = &mut rx;
    let (uuid, name) = (s.players[&id].snap.uuid, s.players[&id].snap.name.clone());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: name.to_string(), level: 4, bypasses_limit: false });
    let recipe = || crate::game::recipe::recipes().by_key.contains_key("cold:ice");
    let mut says = |s: &mut Sim, line: &str| asked(s, rx, id, line).join("; ");
    macro_rules! is_told {
        ($function:literal, $words:literal, $there:literal) => {
            let told = says(&mut s, concat!("function ", $function));
            assert_eq!(told.contains($words), $there, "{} in {told}", $words);
        };
    }

    is_told!("cold:hail", "hail one", true);
    assert!(recipe());
    write("cold.zip/data/cold/function/hail.mcfunction", "tellraw @a \"hail and two\"");
    is_told!("cold:hail", "hail one", true);
    says(&mut s, "reload");
    is_told!("cold:hail", "hail and two", true);
    // Something cannot be read: all of it stays as it was, until that is mended.
    write("cold.zip/data/cold/function/hail.mcfunction", "tellraw @a \"three of them\"");
    write("cold.zip/data/cold/recipe/ice.json", r#"{"type": "minecraft:crafting_shapeless", "ingredients": 5}"#);
    assert!(says(&mut s, "reload").contains("Reload failed"));
    is_told!("cold:hail", "hail and two", true);
    assert!(recipe());
    write("cold.zip/data/cold/recipe/ice.json", snow);
    says(&mut s, "reload");
    is_told!("cold:hail", "three of them", true);
    assert!(recipe());

    // The plugin starts anew with what its files say now, and nobody is told to restart the server.
    write("cold.zip/data/cold/function/hail.mcfunction", "tellraw @a \"the fourth hail\"");
    assert_eq!(says(&mut s, "plugins check").matches("change at once").count(), 1);
    assert_eq!(says(&mut s, "plugins reload changed"), "Restarted cold. 1 other went on");
    is_told!("cold:hail", "the fourth hail", true);
    // A new one counts at once too; one that cannot be read is left out by itself, until it can.
    write("wind.zip/pack.mcmeta", meta);
    write("wind.zip/data/wind/function/blow.mcfunction", "tellraw @a \"a breeze\"");
    write("mist.zip/pack.mcmeta", meta);
    write("mist.zip/data/mist/function/rise.mcfunction", "tellraw @a \"a fog\"");
    write("mist.zip/data/mist/predicate/p.json", "[7]");
    let told = says(&mut s, "plugins reload changed");
    assert!(told.starts_with("Started mist and wind. 2 others went on; mist has data pack files that"), "{told}");
    is_told!("wind:blow", "a breeze", true);
    is_told!("mist:rise", "a fog", false);
    says(&mut s, "reload");
    is_told!("mist:rise", "a fog", false);
    assert_eq!(s.plugins.troubles().len(), 1);
    write("mist.zip/data/mist/predicate/p.json", r#"{"type": "minecraft:weather_check", "raining": true}"#);
    says(&mut s, "reload");
    is_told!("mist:rise", "a fog", true);
    assert_eq!(s.plugins.troubles(), Vec::<String>::new());
    // One that is switched off or gone takes its files with it.
    says(&mut s, "plugins off cold");
    is_told!("cold:hail", "the fourth", false);
    assert!(!recipe());
    says(&mut s, "plugins on cold");
    is_told!("cold:hail", "the fourth hail", true);
    assert!(recipe());
    std::fs::remove_dir_all(settings.folder.join("wind.zip")).unwrap();
    assert_eq!(says(&mut s, "plugins reload changed"), "Stopped wind. 3 others went on");
    is_told!("wind:blow", "a breeze", false);

    // What only counts at the start waits for that, with all else in the pack, and the owner is told.
    write("cold.zip/data/cold/dimension_type/ice.json", "{}");
    write("cold.zip/data/cold/function/hail.mcfunction", "tellraw @a \"hail of another world\"");
    write("fire.zip/pack.mcmeta", meta);
    write("fire.zip/data/fire/function/burn.mcfunction", "tellraw @a \"a flame\"");
    write("fire.zip/data/minecraft/tags/enchantment/on_random_loot.json", r#"{"values": ["fire:flame"]}"#);
    write("fire.zip/data/fire/enchantment/flame.json", "{}");
    write("wind.zip/pack.mcmeta", meta);
    write("wind.zip/data/wind/function/blow.mcfunction", "tellraw @a \"a storm\"");
    let told = says(&mut s, "plugins reload changed");
    for want in [
        "restart the server to apply that",
        "Started fire and wind. Restarted cold",
        "on, for they have files that are only read then: cold (dimension_type), fire (enchantment)",
    ] {
        assert!(told.contains(want), "{want} is not in {told}");
    }
    is_told!("wind:blow", "a storm", true);
    is_told!("cold:hail", "the fourth hail", true);
    is_told!("fire:burn", "a flame", false);
    says(&mut s, "reload");
    is_told!("cold:hail", "the fourth hail", true);
    // (Who writes a pack may want the rest of it at once, as with one in the world's folder.)
    write("cold.zip/data/cold/function/hail.mcfunction", "tellraw @a \"hail that is written now\"");
    says(&mut s, "reload");
    is_told!("cold:hail", "hail that is written now", true);
    done(s, settings);
}

#[test]
fn what_one_did_to_players_ends_with_it_alone() {
    let Some((mut s, settings, id, mut rx)) = world("reload-deeds", &["bank", "showcase"]) else { return };
    let (other, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    let act = |s: &mut Sim, by: &str, id: i32| {
        s.plug_set_flight(id, pl::Flight { allowed: true, flying: false, speed: 2.0 });
        s.plug_player_time(id, Some(pl::PlayerTime { ticks: 18_000, moving: false }));
        s.plug_player_weather(id, Some(pl::Weather::Thunder));
        s.plug_hide(id, Some(SeenBy::Nobody));
        s.plug_keep_out_of_view(id, vec![uuid::Uuid::nil().to_string()]).unwrap();
        s.plug_list_name(id, Some("Somebody"));
        s.plug_unnoticed(id, pl::Onlookers::MOBS);
        for deed in [Deed::Flight(id), Deed::Time(id), Deed::Weather(id), Deed::Hidden(id), Deed::OutOfView(id), Deed::ListName(id), Deed::Unnoticed(id)] {
            s.plugin_did(by, deed, true);
        }
    };
    let state = |s: &Sim, id: i32| {
        let p = &s.players[&id];
        [
            p.fly_allowed,
            p.fly_speed != 1.0,
            p.own_time.is_some(),
            p.own_weather.is_some(),
            p.hidden.is_some(),
            !p.out_of_view_of.is_empty(),
            p.snap.list_name.is_some(),
            p.unnoticed_by != pl::Onlookers::empty(),
        ]
    };
    act(&mut s, "showcase", id);
    act(&mut s, "bank", other);
    // The last one to do something owns it.
    act(&mut s, "showcase", other);
    act(&mut s, "bank", other);
    assert_eq!((state(&s, id), state(&s, other)), ([true; 8], [true; 8]));
    asked(&mut s, &mut rx, id, "plugins reload showcase");
    assert_eq!((state(&s, id), state(&s, other)), ([false; 8], [true; 8]));
    asked(&mut s, &mut rx, id, "plugins reload bank");
    assert_eq!(state(&s, other), [false; 8]);

    // One that is switched off, and one that stops by a mistake.
    act(&mut s, "showcase", id);
    act(&mut s, "bank", other);
    asked(&mut s, &mut rx, id, "plugins off showcase");
    assert_eq!((state(&s, id), state(&s, other)), ([false; 8], [true; 8]));
    s.plugins.fallen.push("bank".into());
    s.plugins_fell();
    assert_eq!(state(&s, other), [false; 8]);
    // All of them at once.
    act(&mut s, "bank", id);
    asked(&mut s, &mut rx, id, "plugins reload");
    assert_eq!(state(&s, id), [false; 8]);
    done(s, settings);
}

/// Blocks that only one player sees, chunks that are kept in play and entities that are there
/// for the moment go with the plugin that has them.
#[test]
fn its_blocks_chunks_and_entities_go_with_it() {
    let Some((mut s, settings, id, mut rx)) = world("reload-things", &["bank", "showcase"]) else { return };
    let glass = |pos: [i32; 3]| pl::ShownBlock {
        pos: pl::BlockPos { dimension: pl::Dimension::Overworld, x: pos[0], y: pos[1], z: pos[2] },
        block: Some("minecraft:glass".into()),
    };
    let (hers, his) = ([3, -58, 3], [4, -58, 3]);
    s.plug_show_blocks(id, &[glass(hers), glass(his)], false).unwrap();
    let dim = s.dim();
    s.plugin_did("showcase", Deed::Block(id, dim, hers), true);
    s.plugin_did("bank", Deed::Block(id, dim, his), true);
    let sea = pl::ShownSea { chunk: pl::ChunkPos { dimension: pl::Dimension::Overworld, x: 0, z: 0 }, y: -58, heights: vec![8; 256] };
    s.plug_show_sea(id, &[sea]).unwrap();
    s.plugin_did("showcase", Deed::Sea(id), true);
    for by in ["showcase", "bank"] {
        pl::Host::hold_chunks(&mut *s, by, &[pl::ChunkPos { dimension: pl::Dimension::Overworld, x: 9, z: 9 }]).unwrap();
    }
    let stand = |s: &mut Sim, by: &str| {
        let e = pl::Host::spawn_entity(
            s,
            "minecraft:armor_stand",
            pl::Location { dimension: pl::Dimension::Overworld, x: 2.5, y: -59.0, z: 2.5, yaw: 0.0, pitch: 0.0 },
            None,
        )
        .unwrap();
        pl::Host::set_saved(s, e, false).unwrap();
        s.plugin_did(by, Deed::Entity(e), true);
        e
    };
    let (hers_e, his_e) = (stand(&mut s, "showcase"), stand(&mut s, "bank"));
    asked(&mut s, &mut rx, id, "plugins reload showcase");
    assert_eq!(s.players[&id].mirages.keys().map(|k| k.1).collect::<Vec<_>>(), [his]);
    assert!(s.players[&id].seas.is_empty());
    let there = |s: &Sim, e: i32| s.mobs.list.get(&e).is_some_and(|m| !m.removed);
    assert_eq!((there(&s, hers_e), there(&s, his_e)), (false, true));
    let held = |by: &str| s.forced.by_dim.iter().map(|f| f.held_by(by)).sum::<usize>();
    assert_eq!((held("showcase"), held("bank")), (0, 1));
    done(s, settings);
}

/// Everybody who goes on hears of the ones that stop, with the reason.
#[test]
fn who_stops_and_why() {
    let Some((s, settings, ..)) = world("reload-why", &["bakery", "bank", "showcase"]) else { return };
    let rt = s.plugins.runtime().unwrap();
    let again = |change: &dyn Fn(), again: pl::Again| {
        change();
        let made = pl::Fresh::make(&settings, rt.engine());
        let r = rt.renewal(&made.unwrap().rt, &again);
        (r.stops.into_iter().collect::<Vec<_>>(), r.starts, r.stay.into_iter().collect::<Vec<_>>())
    };
    let none = || {};
    let id = |s: &str| s.to_string();
    use PluginEnd::{Gone, Restarts};
    assert_eq!(again(&none, pl::Again::Changed), (vec![], vec![], vec![id("bakery"), id("bank"), id("showcase")]));
    let (stops, starts, stay) = again(&none, pl::Again::One("bank".into()));
    assert_eq!((stops, starts, stay), (vec![(id("bakery"), Restarts), (id("bank"), Restarts)], vec![id("bank"), id("bakery")], vec![id("showcase")]));
    let (stops, _, stay) = again(&none, pl::Again::All);
    assert_eq!((stops.len(), stay.len()), (3, 0));
    let (stops, starts, _) = again(&|| std::fs::rename(settings.folder.join("bank.wasm"), settings.folder.join("bank.off")).unwrap(), pl::Again::Changed);
    assert_eq!((stops, starts), (vec![(id("bakery"), Gone), (id("bank"), Gone)], vec![]));
    done(s, settings);
}
