//! What goes over a link, in both directions.

use crate::cluster::Carried;
use crate::cluster::owners::Machine;
use crate::game::features::{self, Features};
use crate::game::FrozenPlayer;
use crate::game::links::Link;
use crate::game::{Control, Event, GameHandle, JoinInfo, Listed, Listing, Refusal, ToGame};
use crate::plugin::server_menu::Menu;
use crate::text::Text;
use crate::world::dimgen::Listed as Dimension;
use crate::world::mirror::{Ask, Facts, News};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use uuid::Uuid;

/// A door speaks.
#[derive(Serialize, Deserialize)]
pub enum Up {
    /// What a player does.
    Say(ToGame),
    /// The same with an answer, which has this number.
    Ask(u64, ToGame),
    Land(Ask),
    /// Whether a player is named in the server's list.
    Listed(i32, bool),
    /// What is not meant any more (`End::outlived`).
    Forget(Vec<u32>),
    /// All of this door's players stand still (`Down::Pause`).
    Parked,
    /// To a helper: whether the lead is gone for this door, too.
    Leadless(bool),
}

/// Where the machines of a world let doors in.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Ways {
    pub helpers: BTreeMap<Machine, SocketAddr>,
    /// Who goes on with the world when the lead is gone.
    pub twin: Option<SocketAddr>,
}

/// A machine speaks.
#[derive(Serialize, Deserialize)]
pub enum Down {
    /// The first thing it says.
    Home(Box<Home>, Box<Facts>),
    State(Box<State>),
    Land(News),
    Answer(u64, Answer),
    /// Something that players are told next (`To`).
    Event(#[serde(with = "one")] Arc<Event>),
    /// Each of these players is told these events of those since the last time, in this order.
    To(Vec<(i32, Vec<u32>)>),
    /// The game has nothing more to say to this player.
    Gone(i32),
    /// What is not meant any more (`End::outlived`).
    Forget(Vec<u32>),
    /// The server is about to be replaced: the players' connections are to stand still, and then `Parked`.
    Pause,
    /// What the game that stands still now knew of them, by their entity ids.
    Frozen(BTreeMap<i32, FrozenPlayer>),
    /// All helpers of this world, and where they let doors in (`link::machines`).
    Machines(Ways),
    /// These players, whose connections stand still, are on this machine from now on.
    Moved(Vec<Carried>, Machine),
    /// It goes on after all.
    GoOn,
    /// This machine goes. Another may soon be where it was.
    Leave,
}

#[derive(Serialize, Deserialize)]
pub enum Answer {
    Join(Box<Result<JoinInfo, Refusal>>),
    Admit(Option<Text>),
    Menu(Menu),
    /// The game is not there any more.
    None,
}

impl Down {
    /// What it is, for the log.
    pub fn name(&self) -> String {
        match self {
            Down::Home(..) => "the world".into(),
            Down::Event(e) => format!("{e:?}").chars().take(70).collect(),
            Down::Land(_) => "land".into(),
            Down::Answer(..) => "an answer".into(),
            _ => "the rest".into(),
        }
    }
}

/// What the door cannot know of the world by itself, as nothing is in its own folder.
#[derive(Clone, Serialize, Deserialize)]
pub struct Home {
    dims: Vec<Dimension>,
    features: Features,
    pub hardcore: bool,
    /// Whether this is the machine with the world. (Else it only helps.)
    pub leads: bool,
    /// The tags of Java's games, if data packs have changed them (`data::java_tags`).
    tags: Option<Vec<u8>>,
}

impl Home {
    pub fn of(cfg: &crate::config::Config) -> std::io::Result<Home> {
        let gen_settings = crate::world::gen_settings_of(std::path::Path::new(&cfg.world));
        let dims = crate::world::dimgen::list(gen_settings.as_ref()).map_err(std::io::Error::other)?;
        Ok(Home { dims, features: features::world(), hardcore: cfg.hardcore, leads: true, tags: None })
    }

    /// The same as it is now.
    pub fn now(&self) -> Home {
        Home { tags: crate::data::java_tags().map(|t| t.to_vec()), ..self.clone() }
    }

    /// Whether it is a world with the same dimensions: then a door can go on with what it has.
    pub fn like(&self, other: &Home) -> bool {
        let of = |h: &Home| h.dims.iter().map(|d| (d.key.clone(), d.type_id.clone(), d.ty.clone(), d.there)).collect::<Vec<_>>();
        of(self) == of(other) && self.features == other.features && self.hardcore == other.hardcore
    }

    /// What may be another after the machine was replaced.
    pub fn settle_again(&self) {
        crate::data::set_java_tags(self.tags.clone().map(Arc::new));
    }

    /// Before anything else is made of the world: this program is one for it now.
    pub fn settle(&self) -> std::io::Result<()> {
        crate::world::dim::install(&self.dims).map_err(std::io::Error::other)?;
        features::set_world(self.features);
        crate::data::set_java_tags(self.tags.clone().map(Arc::new));
        Ok(())
    }
}

/// An event is shared by all who are told it.
pub mod one {
    use super::*;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(e: &Arc<Event>, s: S) -> Result<S::Ok, S::Error> {
        (**e).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Event>, D::Error> {
        Event::deserialize(d).map(Arc::new)
    }
}

/// What connections read of the server as a whole.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct State {
    online: usize,
    listing: Vec<(i32, Uuid, Arc<str>, bool)>,
    motd: Arc<str>,
    said: Option<Listing>,
    max_players: i32,
    gamemode: u8,
    /// `enable_status`, `hide_online_players`, `accepts_transfers`, `plugins`, `menu`, whether accounts are linked.
    flags: [bool; 6],
    links: Vec<Link>,
}

impl State {
    pub fn of(game: &GameHandle) -> State {
        let c = &game.control;
        State {
            online: game.online(),
            listing: game.listing.lock().iter().map(|l| (l.id, l.uuid, l.name.clone(), l.allows)).collect(),
            motd: c.motd.read().clone(),
            said: c.listing.read().as_deref().cloned(),
            max_players: c.max_players.load(Relaxed),
            gamemode: c.gamemode.load(Relaxed),
            flags: [c.enable_status.load(Relaxed), c.hide_online_players.load(Relaxed), c.accepts_transfers.load(Relaxed), c.plugins.load(Relaxed), c.menu.load(Relaxed), c.links.on()],
            links: c.links.all(),
        }
    }

    pub fn put(self, game: &GameHandle) {
        let c: &Control = &game.control;
        game.online.store(self.online, Relaxed);
        *game.listing.lock() = self.listing.into_iter().map(|(id, uuid, name, allows)| Listed { id, uuid, name, allows }).collect();
        *c.motd.write() = self.motd;
        *c.listing.write() = self.said.map(Arc::new);
        c.max_players.store(self.max_players, Relaxed);
        c.gamemode.store(self.gamemode, Relaxed);
        for (flag, on) in [&c.enable_status, &c.hide_online_players, &c.accepts_transfers, &c.plugins, &c.menu].into_iter().zip(self.flags) {
            flag.store(on, Relaxed);
        }
        c.links.know(self.links, self.flags[5]);
    }
}
