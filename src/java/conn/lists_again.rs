//! The registries for who is online while a live update brings others.
//!
//! A client learns which number means which enchantment, biome or kind of dimension before it
//! plays, and never while it does. But a server can send it back there (`start_configuration`):
//! the game drops the world, shows for a moment that it is being set up, hears everything as if it
//! had just logged in, and is let into the world again. The connection, the account, the chat and the
//! packs the game has loaded all stay. So a player whose lists are others now (`upgrade::told`)
//! sees a short loading screen and is back where they were.
//!
//! The game of the others hears nothing of it (game/sim/returning.rs).

use super::*;

/// How long a client may take to answer that it is out of the world.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long a player's place is kept. (They may be asked about a resource pack; when their
/// connection ends they are gone at once.)
const KEPT_FOR: Duration = Duration::from_secs(3600);

/// What is another matter in the configuration when it is not the first one.
pub(super) struct Again {
    /// What the client said before and does not say again.
    pub said: Setup,
    /// The words that take back what the companion mod was told of things that are gone.
    pub taken_back: Vec<Vec<u8>>,
    /// It has to load the pack of the plugins' looks again, and drops this one then.
    pub new_pack: bool,
    pub old_pack: Option<Uuid>,
}

impl Setup {
    /// What the previous process knew of the client.
    fn known(rec: &Record) -> Setup {
        Setup {
            asked: (rec.asked > 0).then_some(rec.asked),
            particles: rec.particles,
            chat_mode: rec.chat_mode,
            sim_view: rec.sim_view,
            allows_listing: rec.allows_listing,
            worn: rec.skin,
            text_filter: rec.text_filter,
            locale: rec.language.clone(),
            companion: 0,
            animates: false,
            has_pack: rec.has_pack,
            brand: rec.brand.clone(),
            menu: Default::default(),
        }
    }
}

/// Tell a client that a live update brought here everything again, and let it into the game.
pub(super) async fn tell(mut c: Conn, rec: Record, uuid: Uuid, peer: SocketAddr, cfg: Arc<Config>, game: GameHandle) -> io::Result<()> {
    game.send(ToGame::ExpectBack { uuid, name: rec.name.as_str().into(), patience: KEPT_FOR });
    // (Another live update waits until the client is through.)
    let logging_in = crate::upgrade::login();
    let shared = crate::java::shared(&cfg);
    let mut pack = rec.pack.clone().unwrap_or_default();
    let result = match configured(&mut c, &rec, uuid, &mut pack, peer, &cfg, &shared, &game).await {
        Ok(setup) => {
            let properties = rec.properties.iter().map(|(n, v, s)| crate::java::auth::Property { name: n.clone(), value: v.clone(), signature: s.clone() }).collect();
            let who = Account { name: rec.name, uuid, properties };
            let resume = crate::game::Resume { id: rec.entity_id, anew: true, sprinting: false, sneaking: false, from: None, busy: Default::default(), mail: Vec::new() };
            let arrival = Arrival { listed: false, pack, mod_channels: rec.mod_channels, resume: Some(resume) };
            enter(c, peer, cfg, game.clone(), shared, logging_in, who, setup, arrival).await
        }
        Err(e) => {
            log::debug!("{} ({peer}) was not told of the new registries: {e}", rec.name);
            c.ended(&e).await;
            Err(e)
        }
    };
    // (Unless they came into the game, where leaving it has been seen to.)
    game.send(ToGame::NotBack { uuid });
    result
}

#[allow(clippy::too_many_arguments)]
async fn configured(c: &mut Conn, rec: &Record, uuid: Uuid, pack: &mut pack_again::PackTold, peer: SocketAddr, cfg: &Config, shared: &Shared, game: &GameHandle) -> io::Result<Setup> {
    c.send(cb::START_CONFIGURATION, |_| {});
    c.stage = Stage::Between(Listens::Play);
    c.flush().await?;
    // What it still says of the world it was in is about nothing now.
    let out = async {
        while c.read_packet().await?.0 != sb::CONFIGURATION_ACKNOWLEDGED {}
        Ok::<_, io::Error>(())
    };
    tokio::time::timeout(PATIENCE, out).await.map_err(|_| farewell::key("disconnect.timeout"))??;
    c.stage = Stage::Configuration;
    let (new_pack, old_pack) = pack.again(rec.has_pack);
    let said = Setup { has_pack: rec.has_pack && !new_pack, ..Setup::known(rec) };
    let again = Again { said, taken_back: rec.mod_told.as_ref().map(mod_told::taken_back).unwrap_or_default(), new_pack, old_pack };
    let at = pack.at().clone();
    configure(c, peer, cfg, shared, game, &at, &rec.name, uuid, Some(again)).await
}
