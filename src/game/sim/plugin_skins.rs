//! Skins that plugins give players (plugin API 0.91). A player's snapshot holds the skin as both
//! editions' games take it, so putting one on is changing the snapshot and telling everybody; what
//! they came with is kept until it is taken off again.
//!
//! Two things take longer. A skin may have to be fetched or signed first (`Errand`). And a Java game
//! reads what its own player wears just once for each body, so it is given a new one (`Skins::anew`).

use super::*;
use crate::bedrock::skin::SkinData;
use crate::game::disguise::Costume;
use crate::game::menu::MenuKind;
use crate::java::auth::Property;
use crate::plugin::{self as pl, News, NpcSkin};
use crate::skin::flatten::JavaSkin;
use crate::skin::image::{self, Image};
use crate::skin::{self, Look};
use std::collections::{BTreeMap, BTreeSet};

/// The profile properties that show a skin to Java games.
type ForJava = Arc<[Property]>;
/// The same skin for Bedrock games (None: the one a Bedrock player joined with, or the built-in).
type ForBedrock = Option<SkinData>;

/// What plugins have players wear.
#[derive(Default)]
pub struct Skins {
    worn: BTreeMap<i32, Worn>,
    coming: BTreeMap<i32, Coming>,
    /// Java players whose own games draw them as they were.
    anew: BTreeSet<i32>,
    stamp: u64,
    /// Errands that are done.
    done: Arc<parking_lot::Mutex<Vec<Done>>>,
}

struct Worn {
    plugin: String,
    skin: NpcSkin,
    /// Their own, for afterwards.
    own: (ForJava, ForBedrock),
    /// Java games would not take this skin from a player, so they are shown a person who has it.
    faced: bool,
}

/// A skin, or a part of it, that is still on its way.
struct Coming {
    stamp: u64,
    plugin: String,
    skin: NpcSkin,
    /// The parts of it that the player showed when it was sent for.
    layers: u8,
    /// The plugin is told when it is there.
    told: bool,
}

/// What may take seconds, so it is done beside the game.
enum Errand {
    /// The skin of the Mojang account with this name.
    Named(String, Uuid, u8),
    /// A plugin's own picture, and its id.
    Sign(JavaSkin, String),
    /// What Bedrock games are sent for a Java skin.
    Bedrock(Look),
}

struct Done {
    id: i32,
    stamp: u64,
    got: Result<Parts, String>,
}

/// As much of a skin as is at hand.
#[derive(Default)]
struct Parts {
    java: Option<ForJava>,
    bedrock: Option<ForBedrock>,
}

impl Errand {
    fn run(self) -> Result<Parts, String> {
        let service = skin::service();
        match self {
            Errand::Named(name, uuid, parts) => {
                let java = service.map(|s| s.offline_properties(&name)).filter(|p| !p.is_empty());
                let java = java.ok_or_else(|| format!("Mojang knows no player {name}, or could not be asked"))?;
                let bedrock = service.and_then(|s| s.bedrock_skin(&Look::new(&java, uuid, parts)));
                Ok(Parts { java: Some(java), bedrock: Some(bedrock) })
            }
            Errand::Sign(skin, whose) => Ok(Parts { java: service.and_then(|s| s.sign(&skin, "", &whose)).map(|p| [p].into()), bedrock: None }),
            Errand::Bedrock(look) => Ok(Parts { java: None, bedrock: Some(service.and_then(|s| s.bedrock_skin(&look))) }),
        }
    }
}

/// Bedrock's form of a Java skin, or how to get it.
fn for_bedrock(look: Look) -> (Option<ForBedrock>, Option<Errand>) {
    match skin::service().map_or(Some(None), |s| s.bedrock_skin_cached(&look)) {
        Some(known) => (Some(known), None),
        None => (None, Some(Errand::Bedrock(look))),
    }
}

/// A plugin's own skin as it has to be for signing.
fn picture(own: &pl::mobs::Skin) -> Option<JavaSkin> {
    let image = image::java_skin(&Image::decode_png(&own.png).ok()?)?;
    Some(JavaSkin { image, slim: own.slim })
}

fn same(a: &NpcSkin, b: &NpcSkin) -> bool {
    match (a, b) {
        (NpcSkin::Default, NpcSkin::Default) => true,
        (NpcSkin::Player(a), NpcSkin::Player(b)) | (NpcSkin::Custom(a), NpcSkin::Custom(b)) => a == b,
        (NpcSkin::Textures(a), NpcSkin::Textures(b)) => a == b,
        _ => false,
    }
}

impl Skins {
    /// They left the game.
    pub(super) fn forget(&mut self, id: i32) {
        self.worn.remove(&id);
        self.coming.remove(&id);
        self.anew.remove(&id);
    }

    /// Their client has a new body anyway.
    pub(super) fn has_new_body(&mut self, id: i32) {
        self.anew.remove(&id);
    }

    /// Their own skin came or changed while they wear a plugin's: it is for later.
    pub(super) fn keep_own(&mut self, id: i32, java: &Option<ForJava>, bedrock: &ForBedrock) -> bool {
        let Some(w) = self.worn.get_mut(&id) else { return false };
        if let Some(java) = java {
            w.own.0 = java.clone();
        }
        if bedrock.is_some() {
            w.own.1 = bedrock.clone();
        }
        true
    }
}

impl Sim {
    /// The skin that a player with this name brought, if they are here, and how to get the rest of it.
    fn skin_of_player(&self, name: &str) -> Option<(Parts, Option<Errand>)> {
        let p = self.players.all().find(|p| p.snap.name.eq_ignore_ascii_case(name))?;
        let (java, mut bedrock) = match self.plugins.skins.worn.get(&p.snap.id) {
            Some(w) => w.own.clone(),
            None => (p.snap.properties.clone(), p.snap.skin.clone()),
        };
        if bedrock.is_none() {
            bedrock = p.snap.bedrock.as_ref().map(|b| b.skin.clone());
        }
        let (bedrock, errand) = match bedrock {
            Some(b) => (Some(Some(b)), None),
            None => for_bedrock(Look::new(&java, p.snap.uuid, p.skin_parts)),
        };
        Some((Parts { java: Some(java), bedrock }, errand))
    }

    pub(super) fn plug_set_skin(&mut self, plugin: &str, id: i32, skin: Option<&NpcSkin>) -> Result<(), String> {
        let Some(p) = self.players.get(&id) else { return Err("no such player".into()) };
        let Some(skin) = skin else {
            self.undress(id);
            return Ok(());
        };
        let (uuid, layers) = (p.snap.uuid, p.skin_parts);
        let skin = match skin {
            NpcSkin::Custom(name) if !name.contains(':') => NpcSkin::Custom(format!("{plugin}:{name}")),
            _ => skin.clone(),
        };
        let mut faced = false;
        let (parts, errand) = match &skin {
            NpcSkin::Default => {
                let (bedrock, errand) = for_bedrock(Look::new(&[], uuid, layers));
                (Parts { java: Some([].into()), bedrock }, errand)
            }
            NpcSkin::Player(name) => match self.skin_of_player(name) {
                Some(found) => found,
                None => {
                    super::plugin_npcs::profile(plugin, &skin, None, uuid)?;
                    (Parts::default(), Some(Errand::Named(name.clone(), uuid, layers)))
                }
            },
            NpcSkin::Custom(name) => {
                let own = pl::content::get().and_then(|c| c.skin(name)).ok_or_else(|| format!("no plugin has a skin {name}"))?;
                let picture = picture(&own.skin);
                let signed = picture.as_ref().and_then(|j| skin::service()?.signed_cached(&skin::java_key(j)));
                faced = signed.is_none();
                let errand = picture.filter(|_| faced && skin::service().is_some_and(|s| s.can_sign())).map(|j| Errand::Sign(j, name.clone()));
                let java = signed.map_or_else(|| self.own_java(id), |p| [p].into());
                (Parts { java: Some(java), bedrock: Some(Some(own.skin.bedrock.clone())) }, errand)
            }
            NpcSkin::Textures((value, signature)) => {
                let java = [Property { name: "textures".into(), value: value.clone(), signature: signature.clone() }];
                if skin::textures(&java).is_none_or(|t| t.skin.is_none()) {
                    return Err("those textures have no skin".into());
                }
                super::plugin_npcs::profile(plugin, &skin, None, uuid)?;
                faced = signature.is_none();
                let (bedrock, errand) = for_bedrock(Look::new(&java, uuid, layers));
                (Parts { java: Some(java.into()), bedrock }, errand)
            }
        };
        self.plugins.skins.coming.remove(&id);
        if parts.java.is_some() {
            self.wear(id, plugin, &skin, parts, faced);
        }
        match errand {
            Some(errand) => self.send_for_skin(id, plugin.to_string(), skin, true, errand),
            None => self.skin_news(id, plugin.to_string(), skin, None),
        }
        Ok(())
    }

    pub(super) fn plug_skin(&self, id: i32) -> Option<NpcSkin> {
        self.plugins.skins.worn.get(&id).map(|w| w.skin.clone())
    }

    pub(super) fn plug_skin_textures(&self, id: i32) -> Option<(String, Option<String>)> {
        let p = self.players.get(&id)?;
        p.snap.properties.iter().find(|p| p.name == "textures").map(|p| (p.value.clone(), p.signature.clone()))
    }

    /// What Java games drew them with when they came.
    fn own_java(&self, id: i32) -> ForJava {
        match self.plugins.skins.worn.get(&id) {
            Some(w) => w.own.0.clone(),
            None => self.players.get(&id).map_or_else(|| [].into(), |p| p.snap.properties.clone()),
        }
    }

    fn send_for_skin(&mut self, id: i32, plugin: String, skin: NpcSkin, told: bool, errand: Errand) {
        let layers = self.players.get(&id).map_or(0, |p| p.skin_parts);
        let skins = &mut self.plugins.skins;
        skins.stamp += 1;
        let (stamp, done) = (skins.stamp, skins.done.clone());
        skins.coming.insert(id, Coming { stamp, plugin, skin, layers, told });
        let run = move || {
            let got = errand.run();
            done.lock().push(Done { id, stamp, got });
        };
        if skin::service().is_some() {
            tokio::task::spawn_blocking(run);
        } else {
            run();
        }
    }

    /// The plugin that gave somebody a skin hears what became of it.
    fn skin_news(&mut self, id: i32, plugin: String, skin: NpcSkin, problem: Option<String>) {
        if let Some(p) = self.api_player(id) {
            self.plugins.news.push(News::Skin(p, plugin, skin, problem));
        }
    }

    /// They have this skin on from now on, as far as it is there.
    fn wear(&mut self, id: i32, plugin: &str, skin: &NpcSkin, parts: Parts, faced: bool) {
        let Some(p) = self.players.get(&id) else { return };
        let was = self.plugins.skins.worn.remove(&id);
        let keeps_face = was.as_ref().is_some_and(|w| w.faced && faced && same(&w.skin, skin));
        let own = was.map_or_else(|| (p.snap.properties.clone(), p.snap.skin.clone()), |w| w.own);
        self.plugins.skins.worn.insert(id, Worn { plugin: plugin.to_string(), skin: skin.clone(), own, faced });
        self.change_clothes(id, parts);
        if !keeps_face {
            self.change_face(id);
        }
    }

    /// Their own skin again.
    fn undress(&mut self, id: i32) {
        self.plugins.skins.coming.remove(&id);
        if let Some(Worn { own: (java, bedrock), .. }) = self.plugins.skins.worn.remove(&id) {
            self.change_clothes(id, Parts { java: Some(java), bedrock: Some(bedrock) });
            self.change_face(id);
        }
    }

    /// The plugins stop: everybody has their own skin.
    pub(super) fn plugin_skins_clear(&mut self) {
        self.plugins.skins.coming.clear();
        let ids: Vec<i32> = self.plugins.skins.worn.keys().copied().collect();
        ids.into_iter().for_each(|id| self.undress(id));
    }

    /// Tell everybody what is new about a player's skin.
    fn change_clothes(&mut self, id: i32, parts: Parts) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let java = parts.java.filter(|j| *j != p.snap.properties);
        let bedrock = parts.bedrock.filter(|b| *b != p.snap.skin);
        let (to_java, to_bedrock) = (java.is_some(), bedrock.is_some());
        if let Some(java) = java {
            p.snap.properties = java;
            if p.snap.edition == Edition::Java {
                self.plugins.skins.anew.insert(id);
            }
        }
        if let Some(bedrock) = bedrock {
            p.snap.skin = bedrock;
        }
        if to_java || to_bedrock {
            let (player, told) = (p.snap.clone(), p.told_at());
            self.broadcast(Event::PlayerSkin { player, told, java: to_java, bedrock: to_bedrock });
        }
    }

    /// The person that Java games are shown in a player's place, if their skin needs one.
    pub(super) fn face(&mut self, id: i32) -> Option<Costume> {
        let w = self.plugins.skins.worn.get(&id).filter(|w| w.faced)?;
        let (plugin, skin) = (w.plugin.clone(), Some(w.skin.clone()));
        let person = pl::Disguise { kind: "minecraft:mannequin".into(), data: String::new(), name: None, skin };
        let mut c = self.costume(&plugin, id, &person).ok()?;
        c.face = true;
        Some(c)
    }

    /// Show Java games that person, or the player again. (A disguise goes before either.)
    fn change_face(&mut self, id: i32) {
        let had = self.plugins.disguises.get(&id).map(|c| c.face);
        if had == Some(false) {
            return;
        }
        let new = self.face(id);
        if new.is_some() || had.is_some() {
            self.change_costume(id, new);
        }
    }

    /// A player shows other parts of their skin: Bedrock games are sent the one they wear without
    /// those that are hidden now.
    pub(super) fn skin_layers_changed(&mut self, id: i32) {
        let (Some(p), Some(w)) = (self.players.get(&id), self.plugins.skins.worn.get(&id)) else { return };
        if matches!(w.skin, NpcSkin::Custom(_)) || self.plugins.skins.coming.contains_key(&id) {
            return;
        }
        let (plugin, skin) = (w.plugin.clone(), w.skin.clone());
        match for_bedrock(Look::new(&p.snap.properties, p.snap.uuid, p.skin_parts)) {
            (_, Some(errand)) => self.send_for_skin(id, plugin, skin, false, errand),
            (bedrock, None) => self.change_clothes(id, Parts { java: None, bedrock }),
        }
    }

    /// Once a tick, after all levels.
    pub(super) fn tick_plugin_skins(&mut self) {
        if !(self.plugins.skins.coming.is_empty() && self.plugins.skins.anew.is_empty()) {
            self.whole_for_plugins();
        }
        if !self.plugins.skins.coming.is_empty() {
            let done = std::mem::take(&mut *self.plugins.skins.done.lock());
            done.into_iter().for_each(|d| self.skin_came(d));
        }
        for id in self.plugins.skins.anew.clone() {
            if self.players.get(&id).is_some_and(|p| self.can_have_new_body(p)) {
                self.plugins.skins.anew.remove(&id);
                self.in_ent_level(id, |s| s.new_body(id));
            }
        }
    }

    fn skin_came(&mut self, Done { id, stamp, got }: Done) {
        if self.plugins.skins.coming.get(&id).is_none_or(|c| c.stamp != stamp) {
            return; // They wear something else since, or are gone.
        }
        let Some(Coming { plugin, skin, layers, told, .. }) = self.plugins.skins.coming.remove(&id) else { return };
        let problem = match got {
            Ok(parts) => {
                let faced = parts.java.is_none() && self.plugins.skins.worn.get(&id).is_some_and(|w| w.faced);
                self.wear(id, &plugin, &skin, parts, faced);
                if self.players.get(&id).is_some_and(|p| p.skin_parts != layers) {
                    self.skin_layers_changed(id);
                }
                None
            }
            Err(problem) => Some(problem),
        };
        if told {
            self.skin_news(id, plugin, skin, problem);
        }
    }

    /// Whether nothing is lost when a player's client starts over with a new body.
    fn can_have_new_body(&self, p: &Player) -> bool {
        let busy = p.dead || p.vehicle.is_some() || p.sleep.bed.is_some() || p.using.is_some() || p.in_scene;
        !busy && p.menu.kind == MenuKind::Inventory && !self.cmd.cameras.contains_key(&p.snap.id)
    }

    /// Have a Java player's client make its player's body anew where it is.
    fn new_body(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        // Nothing may hurt them in the blink in which they see nothing; their game says when it is over.
        p.spawn_protection = p.spawn_protection.max(20);
        p.send(Event::NewBody);
        self.tell_all_about_them(id);
        self.send_post_effects(id);
        self.flush();
    }
}
