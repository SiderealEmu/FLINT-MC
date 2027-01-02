//! Live updates: a Bedrock connection leaves its task as it stands, and carries on in the
//! next server process (or in this one, if the update is called off) without a new login.
//!
//! The transport (RakNet, or NetherNet's WebRTC state) cannot move between processes, so
//! the process that accepted a connection keeps it and passes whole game batches to and
//! from the process that runs the game now. Everything above the transport does move: the
//! encryption state, who the player is, and what the client was shown and must forget.

use super::*;
use crate::bedrock::skin::SkinData;
use crate::game::Resume;
use crate::game::command_out::{CameraWord, ForBedrock};
use crate::upgrade::relay::Mux;
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use std::net::SocketAddr;

/// One direction of Minecraft's encryption (see `BatchCipher::state`).
#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
#[serde(default)]
struct Cipher {
    key: String,
    pos: u64,
    counter: u64,
}

impl Cipher {
    fn of(c: &Option<crate::bedrock::auth::BatchCipher>) -> Option<Cipher> {
        let (key, pos, counter) = c.as_ref()?.state();
        Some(Cipher { key: STANDARD_NO_PAD.encode(key), pos, counter })
    }

    fn restore(c: &Option<Cipher>) -> Result<Option<crate::bedrock::auth::BatchCipher>, ()> {
        let Some(c) = c else { return Ok(None) };
        let key: [u8; 32] = STANDARD_NO_PAD.decode(&c.key).map_err(|_| ())?.try_into().map_err(|_| ())?;
        Ok(Some(crate::bedrock::auth::BatchCipher::resume(&key, c.pos, c.counter)))
    }
}

/// What the next server process needs to carry a Bedrock connection on.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
#[serde(default)]
pub struct Record {
    peer: String,
    /// The player's own address, where a proxy told it.
    address: Option<std::net::IpAddr>,
    /// The address its player joined at (come_back.rs).
    came_by: String,
    uuid: String,
    name: String,
    /// The UUID its client knows itself by, when that is another (its accounts are linked).
    own_id: Option<String>,
    /// The player's Bedrock profile (the skin in base64), if it has one.
    profile: Option<Profile>,
    entity_id: i32,
    /// The client finished loading in (SetLocalPlayerAsInitialised); else it is spawning.
    playing: bool,
    spawn_sent: bool,
    #[serde(default)]
    recipes_due: bool,
    /// The client asked for chunks (it has a view radius).
    chunks_asked: bool,
    radius: i32,
    dim: String,
    /// Bedrock's number of the dimension it is in (None: a record from before the client was
    /// told of data packs' own dimensions).
    dim_shown: Option<i32>,
    gamemode: u8,
    sneaking: bool,
    loading_screen: u32,
    next_stack_id: i32,
    /// Every actor the client was shown.
    actors: Vec<i64>,
    /// Who is on the client's locator bar.
    dots: Vec<String>,
    /// Player list entries besides its own.
    list: Vec<String>,
    /// Objectives on display, and whether a boss bar shows.
    objectives: Vec<String>,
    boss: bool,
    /// The open container screen: window id and container type.
    screen: Option<(u8, u8)>,
    /// The player does not want to see their own body (`own_body.rs`).
    own_body_off: bool,
    /// How many expressions its client got for that body and for its helmets.
    #[serde(default)]
    told_of_itself: [u32; 2],
    day_cycle: bool,
    rain: f32,
    thunder: f32,
    /// The transport is NetherNet (else RakNet).
    nethernet: bool,
    seal: Option<Cipher>,
    open: Option<Cipher>,
    /// Split screen: which player of the connection this is (0: the one who connected),
    /// the PlayFab id its sub-clients' logins must name, and the console's other players,
    /// who share the connection and are carried on with it.
    sub: u8,
    playfab_id: String,
    subs: Vec<Record>,
    /// A sub-client was sprinting (the first player's comes with the session).
    sprinting: bool,
    /// What a sub-client's hands were at (likewise).
    busy: crate::game::Busy,
    /// Where it was, if the world is another one now.
    from: Option<crate::upgrade::At>,
    /// Device-aware tuning: what the client said it runs on (None: a record from before
    /// tuning), the view distance it asked for and the most it can take.
    device: Option<crate::net::tune::Device>,
    view_asked: i32,
    view_max: i32,
    /// The client has the pack that gives it Java's look.
    java_look: bool,
    /// What is in that pack (versions before 0.9 did not say).
    look_parts: Option<crate::looks::bedrock::Parts>,
    /// Which hand for displays the client has in its packs (`hand::mark`), 0 for none.
    own_hand: u64,
    /// The same of whole pieces of moving structures (`hull::mark`).
    own_hull: u64,
    /// The pack that draws pictures, if the client has it: its id (another server may have
    /// another one, which this client does not).
    pictures: String,
    /// A plugin held the player still: the client leaves its walking keys alone until it is told.
    held_still: bool,
    /// The player was in bed: the game woke it, but the client could not be told any more.
    abed: bool,
    /// How big the client knows its player to be, if not as big as any.
    scale: Option<f32>,
    /// A plugin had the camera.
    in_scene: bool,
    /// It sat on something, and the client was told to show no hearts of a mount.
    on_seat: bool,
    other_angle: bool,
    /// The client keeps land (`keep.rs`).
    keeps_land: bool,
    /// The jukeboxes that play for it: where, the song, the number of the sound.
    records: Vec<([i32; 3], u16, u64)>,
}

#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
#[serde(default)]
struct Profile {
    xuid: String,
    skin: String,
    platform: i32,
    device_id: String,
    sub: u8,
}

/// A Bedrock connection taken out of its task for a live update.
pub struct Parked {
    conn: Conn,
    rx: mpsc::Receiver<Datagram>,
    rec: Record,
}

impl Parked {
    pub(super) fn new(conn: Conn, rx: mpsc::Receiver<Datagram>) -> Parked {
        let rec = conn.record();
        Parked { conn, rx, rec }
    }

    pub(super) fn into_conn(self) -> Conn {
        self.conn
    }

    /// Where its (first) player is.
    pub fn at(&self) -> crate::game::Whereabouts {
        let (c, p) = (&self.conn, self.conn.pos);
        crate::game::Whereabouts { dim: c.dim, pos: [p.x, p.y, p.z], yaw: p.yaw, pitch: p.pitch, dead: c.dead }
    }

    pub fn entity_id(&self) -> i32 {
        self.rec.entity_id
    }

    pub fn record(&self) -> serde_json::Value {
        serde_json::to_value(&self.rec).unwrap_or_default()
    }

    /// How many players the connection carries (split screen: several on one console).
    pub fn players(&self) -> usize {
        1 + self.rec.subs.len()
    }

    /// What the frozen game knew of its players that connections do not: by entity id,
    /// (sprinting, sneaking). The first player's goes with the session; the others' here.
    pub fn note_transient(&mut self, transient: &std::collections::BTreeMap<i32, crate::game::FrozenPlayer>, rewound: bool) {
        for sub in &mut self.rec.subs {
            if let Some(p) = transient.get(&sub.entity_id) {
                (sub.sprinting, sub.sneaking) = (p.sprinting, p.sneaking);
                sub.busy = if rewound { p.busy.in_another_day() } else { p.busy };
                sub.from = rewound.then(|| p.at.into());
            }
        }
    }

    /// The next process took over: this one keeps the transport and passes batches along.
    /// `udp` sends for transports that own datagrams (a send-only copy of the socket the
    /// next process reads now).
    pub fn pump(self, mux: Arc<Mux>, sid: u32, mut from_new: mpsc::UnboundedReceiver<Vec<u8>>, udp: Option<Arc<std::net::UdpSocket>>) {
        let Parked { conn, mut rx, .. } = self;
        let Conn { mut link, sock, cleanup, .. } = conn;
        tokio::spawn(async move {
            let _cleanup = cleanup;
            let put = |link: &mut Link| {
                if link.has_output() || link.next_deadline().is_some_and(|d| d <= Instant::now()) {
                    for (to, d) in link.flush() {
                        // A full send buffer drops the datagram; the transports resend.
                        match (&udp, &sock) {
                            (Some(u), _) => drop(u.send_to(&d, to)),
                            (None, Some(s)) => drop(s.try_send_to(&d, to)),
                            (None, None) => {}
                        }
                    }
                }
            };
            let mut msgs = Vec::new();
            let mut idle = tokio::time::interval(Duration::from_secs(5));
            idle.tick().await;
            loop {
                let deadline = link.next_deadline();
                tokio::select! {
                    d = rx.recv() => {
                        let Some(d) = d else { break };
                        let mut ok = link.receive(d, &mut msgs).is_ok();
                        while ok {
                            let Ok(d) = rx.try_recv() else { break };
                            ok = link.receive(d, &mut msgs).is_ok();
                        }
                        for m in msgs.drain(..) {
                            mux.data(sid, &m);
                        }
                        if !ok {
                            break;
                        }
                    }
                    b = from_new.recv() => {
                        match b {
                            Some(b) => {
                                link.send(b);
                                while let Ok(b) = from_new.try_recv() {
                                    link.send(b);
                                }
                            }
                            // The game closed the connection (or its process is gone).
                            None => {
                                link.unthrottle();
                                link.disconnect();
                                put(&mut link);
                                break;
                            }
                        }
                    }
                    _ = async { match deadline { Some(d) => tokio::time::sleep_until(d.into()).await, None => std::future::pending().await } } => {}
                    _ = idle.tick() => {
                        if link.last_recv().elapsed() > Duration::from_secs(20) {
                            break;
                        }
                    }
                }
                if link.closed() {
                    break;
                }
                put(&mut link);
            }
            mux.close(sid);
        });
    }

    /// The update was called off: carry on in this process, on the same transport.
    pub fn resume_here(self, resume_game: Resume, game: GameHandle) {
        let Parked { conn, rx, rec } = self;
        let Conn { link, sock, cfg, shared, cleanup, .. } = conn;
        let c = Conn::new(sock, link, cfg, game, shared, cleanup);
        tokio::spawn(resume(c, rec, resume_game, rx));
    }
}

/// Carry on a connection whose transport the previous server process holds: `rx` brings
/// the client's batches, and ours go back through `mux`.
pub fn resume_relayed(mux: Arc<Mux>, sid: u32, mut rx: mpsc::UnboundedReceiver<Vec<u8>>, record: serde_json::Value, resume_game: Resume, cfg: Arc<Config>, game: GameHandle) {
    let Ok(rec) = serde_json::from_value::<Record>(record) else {
        log::warn!("A Bedrock connection's handoff record could not be read: it is dropped");
        mux.close(sid);
        return;
    };
    let peer: SocketAddr = rec.peer.parse().unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 0)));
    let link = Link::Relay(crate::bedrock::link::Relay { mux, sid, peer, closed: false, nethernet: rec.nethernet });
    let shared = crate::bedrock::shared(&cfg);
    let c = Conn::new(None, link, cfg, game, shared, Cleanup::new(|| {}));
    // The connection's task takes its input as it does from a socket; batches are never
    // dropped on the way (the stream is ordered and may be encrypted).
    let (tx, batches) = mpsc::channel(1024);
    tokio::spawn(async move {
        while let Some(data) = rx.recv().await {
            if tx.send(Datagram { from: peer, data }).await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(resume(c, rec, resume_game, batches));
}

/// Put a connection that was in the game back into it without a new login.
async fn resume(mut c: Conn, rec: Record, mut resume_game: Resume, rx: mpsc::Receiver<Datagram>) {
    let peer = c.link.peer();
    c.compression = true;
    c.stage = Stage::Spawning;
    let (Ok(uuid), Ok(seal), Ok(open)) = (Uuid::parse_str(&rec.uuid), Cipher::restore(&rec.seal), Cipher::restore(&rec.open)) else {
        // Without the stream's state nothing readable can be sent.
        log::warn!("bedrock {peer}: unusable handoff record, the connection is dropped");
        c.link.disconnect();
        let _ = c.flush_net().await;
        return;
    };
    (c.seal, c.open) = (seal, open);
    c.restore(&rec, uuid);
    if resume_game.anew {
        return c.send_out(rx).await;
    }
    resume_game.id = rec.entity_id;
    c.digging = cracks::Digging::going_on(&resume_game.busy);
    let (tx, events) = crate::game::post::post();
    let skin = c.java_skin();
    c.say_language();
    let join = c.game.join_as(c.uuid, c.name.clone(), Edition::Bedrock, skin, c.profile.clone(), None, Some(c.ip()), Some(resume_game), tx).await;
    let ok = match join {
        Ok(join) => c.resume_game(join, events, &rec),
        Err(reason) => {
            let _reader = crate::text::read_by(c.reads.as_ref());
            c.disconnect_msg(&reason.to_bedrock());
            false
        }
    };
    if ok {
        // Split screen: the console's other players come back the same way.
        for sub in &rec.subs {
            c.resume_sub(sub).await;
        }
        c.split_drain();
    }
    c.flush_batch();
    if c.flush_net().await.is_err() || !ok {
        if c.joined {
            c.game.send(ToGame::Leave { id: c.id });
        }
        c.split_close();
        c.link.unthrottle();
        c.link.disconnect();
        let _ = c.flush_net().await;
        return;
    }
    if let Err(e) = drive(c, rx).await {
        log::debug!("bedrock {peer}: {e}");
    }
}

impl Conn {
    /// Who the player is and what the client was last told, from the record.
    fn restore(&mut self, rec: &Record, uuid: Uuid) {
        self.uuid = uuid;
        self.own_id = rec.own_id.as_deref().and_then(|u| Uuid::parse_str(u).ok()).unwrap_or(uuid);
        self.name = rec.name.as_str().into();
        self.came_by = rec.came_by.clone();
        self.address = rec.address;
        self.tune.tuner.set_local(crate::net::tune::is_local(self.ip()));
        self.profile = rec.profile.as_ref().map(|p| {
            Arc::new(BedrockProfile { xuid: p.xuid.clone(), skin: SkinData::new(&STANDARD_NO_PAD.decode(&p.skin).unwrap_or_default()), platform: p.platform, device_id: p.device_id.clone(), sub: p.sub })
        });
        self.id = rec.entity_id;
        self.radius = rec.radius.clamp(2, (self.cfg.max_view() as i32).max(2));
        self.gamemode = rec.gamemode;
        self.sneaking = rec.sneaking;
        self.own_scale = rec.scale.unwrap_or(1.0);
        self.loading_screen = rec.loading_screen;
        self.next_stack_id = rec.next_stack_id;
        self.own_body.shown = !rec.own_body_off;
        [self.own_body.told.nth, self.helmet_view.told.nth] = rec.told_of_itself;
        self.records = rec.records.clone();
        self.record_handle = self.records.iter().map(|r| r.2).max().unwrap_or(0);
        (self.day_cycle, self.rain, self.thunder) = (rec.day_cycle, rec.rain, rec.thunder);
        self.split.sub = rec.sub;
        self.split.playfab_id = rec.playfab_id.clone();
        // What the device is and what it asked for come along; how it copes is measured
        // afresh.
        if let Some(d) = &rec.device {
            self.tune.tuner.set_device(d.clone());
            if rec.view_asked > 0 {
                self.tune.tuner.request(rec.view_asked, rec.view_max);
                self.tune.resumed = true;
            }
            self.tune.logged = true;
            self.level = self.tune.tuner.profile().compression;
        }
    }

    /// Split screen: put one of the console's other players back into the game. It is a
    /// player of its own on this connection, as before the update; one who cannot carry
    /// on is told why and leaves, and the connection goes on.
    async fn resume_sub(&mut self, rec: &Record) {
        let n = rec.sub as usize;
        let Ok(uuid) = Uuid::parse_str(&rec.uuid) else { return };
        if !(1..=split::MAX_SUBS).contains(&n) || self.split.subs[n - 1].is_some() {
            return;
        }
        let mut sub = Box::new(new_conn(self.sock.clone(), Link::Sub(crate::bedrock::link::SubLink::new(self.link.peer())), self.cfg.clone(), self.game.clone(), self.shared.clone()));
        sub.compression = true;
        sub.stage = Stage::Spawning;
        sub.restore(rec, uuid);
        sub.digging = cracks::Digging::going_on(&rec.busy);
        let resume_game = Resume { id: rec.entity_id, sprinting: rec.sprinting, sneaking: rec.sneaking, from: rec.from.as_ref().and_then(|a| a.there()), busy: rec.busy, anew: false, mail: Vec::new() };
        let (tx, events) = crate::game::post::post();
        let skin = sub.java_skin();
        sub.say_language();
        let join = sub.game.join_as(sub.uuid, sub.name.clone(), Edition::Bedrock, skin, sub.profile.clone(), None, Some(sub.link.peer().ip()), Some(resume_game), tx).await;
        let ok = match join {
            Ok(join) => sub.resume_game(join, events, rec),
            Err(reason) => {
                let _reader = crate::text::read_by(sub.reads.as_ref());
                sub.disconnect_msg(&reason.to_bedrock());
                false
            }
        };
        if !ok {
            // What it was told still goes out; then the connection drops the player.
            sub.link.set_closed();
        }
        self.split.subs[n - 1] = Some(sub);
    }

    /// Where this connection stands, for the process that carries it on.
    fn record(&self) -> Record {
        let playing = self.stage == Stage::Playing;
        let mut actors: Vec<i64> = self.entities.keys().map(|&i| i as i64).collect();
        actors.extend(self.decor.actors());
        for (i, m) in self.mobs.iter() {
            if m.form != super::Form::Hidden {
                actors.push(crate::bedrock::mobs::actor(i, m) as i64);
            }
            actors.extend(m.plate(i).map(|p| p as i64));
            if m.tag.is_some() {
                actors.push(crate::bedrock::mobs::tag_actor(i) as i64);
            }
            if m.ty == crate::game::mob::types_gen::id::ENDER_DRAGON {
                actors.extend((1..=8).map(|k| (i + k) as i64));
            }
        }
        actors.extend(self.steps.left().map(|i| i as i64));
        actors.extend(self.mirror_actors().map(|i| i as i64));
        actors.extend(self.heads.actors());
        actors.extend(self.menu_cart().map(i64::from));
        if playing {
            actors.extend(self.others.keys().map(|&id| id as i64));
        }
        actors.extend(self.on_bodies.values().flatten().map(|m| m.id as i64));
        actors.extend(self.shoulders.values().flatten().flatten().map(|s| s.actor as i64));
        actors.sort_unstable();
        actors.dedup();
        let mut list: Vec<String> = self.listed.values().map(|u| u.to_string()).collect();
        list.sort();
        let (objectives, boss) = self.shown_by_commands();
        Record {
            peer: self.link.peer().to_string(),
            address: self.address,
            came_by: self.came_by.clone(),
            uuid: self.uuid.to_string(),
            own_id: (self.own_id != self.uuid).then(|| self.own_id.to_string()),
            name: self.name.to_string(),
            profile: self.profile.as_ref().map(|p| Profile { xuid: p.xuid.clone(), skin: STANDARD_NO_PAD.encode(p.skin.encoded()), platform: p.platform, device_id: p.device_id.clone(), sub: p.sub }),
            entity_id: self.id,
            playing,
            spawn_sent: self.spawn_sent,
            recipes_due: self.recipes_due.is_some(),
            chunks_asked: self.center.is_some(),
            radius: self.radius,
            dim: self.dim.key().to_string(),
            dim_shown: Some(self.dim.bedrock_id()),
            gamemode: self.gamemode,
            sneaking: self.sneaking,
            loading_screen: self.loading_screen,
            next_stack_id: self.next_stack_id,
            actors,
            dots: self.locator.dots.keys().map(|u| u.to_string()).collect(),
            list,
            objectives,
            boss,
            screen: self.screen.map(|(w, kind)| (w, survival::container_type(kind))),
            own_body_off: !self.own_body.shown,
            told_of_itself: [self.own_body.told.nth, self.helmet_view.told.nth],
            records: self.records.clone(),
            day_cycle: self.day_cycle,
            rain: self.rain,
            thunder: self.thunder,
            nethernet: self.link.is_nethernet(),
            seal: Cipher::of(&self.seal),
            open: Cipher::of(&self.open),
            sub: self.split.sub,
            playfab_id: self.split.playfab_id.clone(),
            // The players in the game; one still logging in or on the way out is not.
            subs: self.split.subs.iter().flatten().filter(|s| s.joined && !s.link.closed() && !s.view.kicked).map(|s| s.record()).collect(),
            sprinting: false,
            busy: Default::default(),
            from: None,
            device: Some(self.tune.tuner.device.clone()),
            view_asked: self.tune.tuner.asked().0,
            view_max: self.tune.tuner.asked().1,
            java_look: self.java_look,
            look_parts: Some(self.look_parts),
            keeps_land: self.keep.on,
            own_hand: if self.own_hand { super::super::hand::mark() } else { 0 },
            own_hull: if self.own_hull { super::super::hull::mark() } else { 0 },
            pictures: if self.titles.on { pictures::pack().id.to_string() } else { String::new() },
            held_still: self.flight.still,
            abed: self.abed,
            scale: (self.own_scale != 1.0).then_some(self.own_scale),
            in_scene: self.in_scene,
            on_seat: self.on_seat,
            other_angle: self.other_angle,
        }
    }

    /// The player is back in a game (this process's, or the same one after a failed
    /// update): make the client forget what the old game showed it and show it this one,
    /// with no loading screen and no teleport. False: the client cannot carry on.
    fn resume_game(&mut self, join: crate::game::JoinInfo, events: crate::game::EventRx, rec: &Record) -> bool {
        self.plays_in(&join);
        let _reader = crate::text::read_by(self.reads.as_ref());
        self.joined = true;
        if self.split.sub == 0 {
            self.reg = Some(crate::upgrade::register(crate::upgrade::Who::Bedrock { returns: false }));
        }
        self.login = None;
        self.link.logged_in();
        self.id = join.id;
        self.sign_skin();
        self.pos = join.spawn;
        self.dim = join.dim;
        self.chunks_rx = Some(join.world.chunks_ready());
        self.world = join.world.clone();
        self.events = Some(events);
        self.java_look = rec.java_look;
        let (look, parts) = crate::looks::for_bedrock().unzip();
        self.look_pack = look;
        self.look_parts = rec.look_parts.or(parts).unwrap_or_default();
        self.own_hand = rec.own_hand == super::super::hand::mark();
        self.own_hull = rec.own_hull != 0 && rec.own_hull == super::super::hull::mark();
        self.tell_look();
        self.titles.on = !rec.pictures.is_empty() && rec.pictures == pictures::pack().id.to_string();
        if self.titles.on {
            self.titles.resumed();
        }
        self.tell_pictures();
        if rec.dim != join.dim.key() {
            // The save puts the player somewhere the client is not: only a fresh join
            // can show that.
            self.disconnect_msg("The server was updated. Please join again.");
            return false;
        }

        // Out with everything the old game showed.
        if let Some((window, ty)) = rec.screen {
            self.send(CONTAINER_CLOSE, |b| {
                b.u8(window);
                b.u8(ty);
                b.bool(true); // server initiated
            });
        }
        for uuid in rec.dots.iter().filter_map(|u| Uuid::parse_str(u).ok()) {
            self.forget_waypoint(&uuid);
        }
        for &id in &rec.actors {
            self.send(REMOVE_ACTOR, |b| b.zz64(id));
        }
        for uuid in rec.list.iter().filter_map(|u| Uuid::parse_str(u).ok()) {
            self.player_list_remove(&uuid);
        }
        self.forget_commands(&rec.objectives, rec.boss);

        // From before the client was told of data packs' own dimensions: it is in what one of
        // them looked like then.
        if rec.dim_shown.is_none() {
            self.own_dimensions();
            if self.dim.bedrock_custom().is_some() {
                self.show_dimension(self.dim.bedrock_id(), self.pos, false);
            }
        }

        // The player's own state, as after a join.
        self.flight = join.flight;
        self.game_mode_event(join.gamemode);
        self.in_scene = rec.in_scene;
        self.scene_over();
        // (Whoever still sits is seated anew.)
        self.on_seat = rec.on_seat;
        self.seat_hearts(false);
        if rec.other_angle {
            // (The plugin that brought nearer what it sees has forgotten that.)
            self.own_command(&ForBedrock::Camera(CameraWord::Angle { degrees: None, seconds: 0.0, ease: 0 }));
        }
        if rec.held_still {
            // (The plugins start anew, and hold whom they want to hold.)
            self.flight.still = true;
            self.flight_event(join.flight);
        }
        self.own_setup();
        self.event(&Event::Time(join.time.clone()));
        let (rain, thunder) = join.weather.unwrap_or((0.0, 0.0));
        if (rain, thunder) != (self.rain, self.thunder) {
            self.event(&Event::Weather(crate::game::time::WeatherUpdate { started: None, rain: Some(rain), thunder: Some(thunder) }));
        }
        self.player_list_add(join.others.iter());

        // The world again (the same blocks, from this game's chunks).
        self.loaded.clear();
        self.bared.clear();
        self.keep.on = rec.keeps_land;
        if rec.chunks_asked {
            // (It has them, and stands on them: they come as a whole.)
            self.keep.all_again(ChunkPos::of_block(self.pos.x.floor() as i32, self.pos.z.floor() as i32), self.radius);
        }
        self.border_resume();
        self.unveil.clear();
        self.far_asked.clear();
        // (The client keeps the last seat of its own player.)
        self.seats_sent.insert(self.id, super::super::mobs::Sent::default());
        self.center = None;
        if rec.chunks_asked {
            self.update_chunks();
        }
        // Other players, items, orbs and the like come as the game shows them again.
        if rec.playing {
            self.stage = Stage::Playing;
            self.spawn_sent = true;
            if rec.abed {
                // (Beside the bed, where the game saved it.)
                self.sleeping(self.id, None);
                self.put_again(self.pos);
            } else {
                // (Versions up to 0.9.0 left who had slept as small as in bed.)
                self.own_size(0.6, 1.8);
            }
        } else {
            // Still loading in: the client's own requests bring the rest, as on a join.
            self.stage = Stage::Spawning;
            self.spawn_sent = rec.spawn_sent;
            self.recipes_due = rec.recipes_due.then(Instant::now);
        }
        true
    }
}
