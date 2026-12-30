//! Plugins that have a say in what players hear (`shape-sounds`, `on-sounds`).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::explosion::Interaction;
use super::*;
use crate::game::command_out::CmdEvent;
use crate::plugin::{Host as _, runtime_tests};
use tokio::sync::mpsc::UnboundedReceiver;

const HERE: [f64; 3] = [8.5, -60.0, 8.5];

type Rx = UnboundedReceiver<Arc<Event>>;

/// A world with `misbehave`, somebody on Java and somebody on Bedrock.
fn world(name: &str) -> Option<(TestSim, (i32, Rx), (i32, Rx))> {
    let mut s = sim(name);
    s.plugins.replace(Some(runtime_tests::load(name, &["misbehave"])?));
    s.plugins.enabled = true;
    s.with_plugins(|rt, h| rt.enable_all(h));
    let java = join(&mut s, HERE);
    let bedrock = join(&mut s, HERE);
    s.players.get_mut(&bedrock.0).unwrap().snap.edition = Edition::Bedrock;
    Some((s, java, bedrock))
}

fn console(s: &mut Sim, line: &str) -> String {
    s.console_command(line, false).join("\n")
}

/// What came of it that can be heard.
fn heard(rx: &mut Rx) -> Vec<String> {
    let mut all = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        all.extend(match &*ev {
            Event::Sound { java, bedrock, volume, .. } | Event::MobSound { java, bedrock, volume, .. } => Some(format!("{java}|{bedrock} {volume}")),
            Event::LevelSound { name, .. } | Event::PlayerSound { name, .. } => Some(format!("level {name}")),
            Event::Cmd(c) => match &**c {
                CmdEvent::Sound { id, category, volume, pitch, .. } => Some(format!("cmd {id} {category} {volume} {pitch}")),
                CmdEvent::StopSound { .. } => Some("stop".into()),
                _ => None,
            },
            _ => None,
        });
    }
    all
}

/// The same on Java, whose connections pass over what is said in Bedrock's words.
fn heard_on_java(rx: &mut Rx) -> Vec<String> {
    heard(rx).into_iter().filter(|h| !h.starts_with("level ")).collect()
}

/// A door closes (Bedrock is told in its own words), a cow is hurt (both in one), and a mob walks.
fn noise(s: &mut Sim) {
    s.play_block([8, -60, 8], "block.wooden_door.close", "door.close", st("oak_door", &[]), 1.0, 1.0);
    let cow = Event::MobSound { java: "entity.cow.hurt", bedrock: "hurt", pos: HERE, volume: 0.4, pitch: 1.0, source: 6, entity: "minecraft:cow", baby: false, block: 0 };
    s.broadcast_near(HERE, 16.0, cow);
}

const AS_EVER: [&str; 3] = ["block.wooden_door.close| 1", "level door.close", "entity.cow.hurt|hurt 0.4"];
const ON_JAVA: [&str; 2] = [AS_EVER[0], AS_EVER[2]];

#[test]
fn whoever_is_not_named_hears_at_once() {
    let Some((mut s, (_, mut java), (_, mut bedrock))) = world("sounds-plain") else { return };
    noise(&mut s);
    assert_eq!(heard_on_java(&mut java), ON_JAVA);
    assert_eq!(heard(&mut bedrock), AS_EVER);
    s.plugin_sounds();
    assert_eq!(console(&mut s, "told"), "");
}

#[test]
fn a_plugin_changes_what_is_heard() {
    let Some((mut s, (j, mut java), (b, mut bedrock))) = world("sounds-soft") else { return };
    assert_eq!(console(&mut s, &format!("ears {j} soft")), "Ok(())");
    assert_eq!(console(&mut s, &format!("ears {b} soft")), "Ok(())");
    assert!(console(&mut s, "ears 77 soft").starts_with("Err"));
    s.plugin_sounds();
    noise(&mut s);
    assert_eq!((heard_on_java(&mut java), heard(&mut bedrock)), (vec![], vec![]), "nobody hears it before the end of the tick");
    s.plugin_sounds();
    let soft = ["cmd minecraft:block.wooden_door.close 4 0.5 1", "cmd minecraft:entity.cow.hurt 6 0.2 1"];
    assert_eq!(heard_on_java(&mut java), soft);
    assert_eq!(heard(&mut bedrock), soft);
    // It was asked once, about each sound once.
    let told = |s: &mut Sim| console(s, "told");
    assert_eq!(
        told(&mut s),
        format!(
            "minecraft:block.wooden_door.close SoundCategory::Block from None carries 16 for [{j}, {b}] of 2, \
             minecraft:entity.cow.hurt SoundCategory::Neutral from None carries 16 for [{j}, {b}] of 2"
        )
    );
    // A tick without a sound: it is not asked. What plugins play for one player is as they want it.
    s.plugin_sounds();
    let at = plugins::api_loc(s.players[&j].snap.pos, s.players[&j].snap.dim);
    s.play_sound(None, "minecraft:entity.pig.ambient", at, 1.0, 1.0, Some(&[j]));
    s.play_sound(Some(crate::plugin::SoundCategory::Block), "minecraft:entity.pig.ambient", at, 0.5, 1.0, Some(&[j]));
    assert_eq!(heard_on_java(&mut java), ["cmd minecraft:entity.pig.ambient 0 1 1", "cmd minecraft:entity.pig.ambient 4 0.5 1"]);
    s.plugin_sounds();
    assert_eq!(told(&mut s), "");
    // One that a plugin plays for all is one, too.
    s.play_sound(Some(crate::plugin::SoundCategory::Block), "minecraft:entity.pig.ambient", at, 1.0, 1.0, None);
    s.plugin_sounds();
    assert_eq!(told(&mut s), format!("minecraft:entity.pig.ambient SoundCategory::Block from None carries 16 for [{j}, {b}] of 2"));
    assert_eq!((heard_on_java(&mut java).len(), heard(&mut bedrock).len()), (1, 1));
    // Silence, for one of them.
    console(&mut s, &format!("ears {b} off"));
    console(&mut s, &format!("ears {j} none"));
    s.plugin_sounds();
    noise(&mut s);
    assert_eq!(heard(&mut bedrock), AS_EVER);
    s.plugin_sounds();
    assert_eq!(heard_on_java(&mut java), [""; 0]);
}

/// A Bedrock player who does something is told what it is called on Java, which their game must not
/// hear besides Bedrock's own sound.
#[test]
fn a_bedrock_player_hears_what_they_do() {
    let Some((mut s, _, (b, mut bedrock))) = world("sounds-own") else { return };
    let door = |s: &mut Sim| s.play_block_by(Some(b), [8, -60, 8], "block.wooden_door.close", "door.close", st("oak_door", &[]), 1.0, 1.0);
    door(&mut s);
    assert_eq!(heard(&mut bedrock), ["level door.close"]);
    console(&mut s, &format!("ears {b} soft"));
    door(&mut s);
    // (A chest's lid is heard later than on Java, and by itself.)
    s.broadcast_near(HERE, 16.0, Event::LevelSound { pos: HERE, name: "chest.closed", extra: -1, state: st("chest", &[]), entity: "" });
    // What has no name on Java is left alone.
    s.broadcast_near(HERE, 16.0, Event::PlayerSound { id: b, pos: HERE, name: "odd", extra: -1 });
    // What their own game makes by itself, they would hear twice.
    s.broadcast_near_except(Some(b), HERE, 16.0, Event::Sound { java: "block.anvil.use", bedrock: "random.anvil_use", pos: HERE, volume: 1.0, pitch: 1.0 });
    s.landing_sound(b, HERE, "block.stone.fall", 0.5, 0.75);
    s.broadcast_near_except(Some(b), HERE, 16.0, Event::PlayerBlockSound { id: b, pos: HERE, name: "fall", block: st("stone", &[]) });
    s.plugin_sounds();
    assert_eq!(heard(&mut bedrock), ["cmd minecraft:block.wooden_door.close 4 0.5 1", "cmd minecraft:block.chest.close 4 0.25 0.95", "level odd"]);
    console(&mut s, &format!("ears {b} leave"));
    door(&mut s);
    s.plugin_sounds();
    assert_eq!(heard(&mut bedrock), ["level door.close"]);
}

#[test]
fn nothing_is_lost_when_a_plugin_fails() {
    let Some((mut s, (j, mut java), (b, mut bedrock))) = world("sounds-crash") else { return };
    console(&mut s, &format!("ears {j} odd"));
    console(&mut s, &format!("ears {b} odd"));
    noise(&mut s);
    s.plugin_sounds();
    // (Of its answers one makes sense, and in that one sound of four; its pitch is as high as can be.)
    assert_eq!(heard_on_java(&mut java), ["cmd minecraft:block.wooden_door.close 4 0.5 2", "entity.cow.hurt|hurt 0.4"]);
    assert_eq!(heard(&mut bedrock), AS_EVER);
    console(&mut s, &format!("ears {j} crash"));
    noise(&mut s);
    // What was heard before it is stopped is heard before.
    s.stop_sound(j, None);
    noise(&mut s);
    s.plugin_sounds();
    assert_eq!(heard_on_java(&mut java), [&ON_JAVA[..], &["stop"], &ON_JAVA[..]].concat());
    assert_eq!(heard(&mut bedrock), [AS_EVER, AS_EVER].concat());
    // From now on they hear at once again.
    s.plugin_sounds();
    noise(&mut s);
    assert_eq!(heard_on_java(&mut java), ON_JAVA);
    assert!(!s.plugins.shaping && !s.players[&j].tx.is_sifted());
}

/// More than plugins are told of in a tick is heard as it is.
#[test]
fn there_is_an_end_to_what_plugins_hear() {
    let Some((mut s, (j, mut java), _)) = world("sounds-many") else { return };
    console(&mut s, &format!("ears {j} none"));
    for _ in 0..600 {
        s.broadcast_near(HERE, 16.0, Event::Sound { java: "block.lever.click", bedrock: "", pos: HERE, volume: 0.3, pitch: 0.5 });
    }
    s.plugin_sounds();
    assert_eq!(heard_on_java(&mut java).len(), 600 - 512);
}

/// Players' games make an explosion's sound by themselves: whoever has their sounds shaped is told of
/// the two apart.
#[test]
fn a_blast_and_its_bang_are_told_apart() {
    let Some((mut s, (j, mut java), (_, mut bedrock))) = world("sounds-blast") else { return };
    console(&mut s, &format!("ears {j} leave"));
    Sim::explode(&mut s, [30.5, -50.0, 8.5], 2.0, false, Interaction::None, None, None);
    s.plugin_sounds();
    let told = console(&mut s, "told");
    assert!(told.starts_with("minecraft:entity.generic.explode SoundCategory::Block from None carries 64 "), "{told}");
    let mut hear = |rx: &mut Rx| {
        let (mut blasts, mut bangs) = (Vec::new(), 0);
        while let Ok(ev) = rx.try_recv() {
            match &*ev {
                Event::Explosion { silent, .. } => blasts.push(*silent),
                Event::Cmd(c) if matches!(&**c, CmdEvent::Sound { volume: 4.0, .. }) => bangs += 1,
                _ => {}
            }
        }
        (blasts, bangs)
    };
    assert_eq!(hear(&mut java), (vec![true], 1));
    assert_eq!(hear(&mut bedrock), (vec![false], 0));
}
