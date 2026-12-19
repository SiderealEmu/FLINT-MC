//! The game actor: owns the authoritative player list and fans events out to
//! connections. It wakes only when something happens (or 20×/s while players are
//! online, to coalesce movement), so an idle server uses no CPU at all.
//!
//! Movement is batched: instead of N×N per-move messages, each tick produces a single
//! shared `Arc<Event::Moves>` that every connection receives once and encodes into one
//! write. Connections are edition-specific and translate events to their own protocol.

use crate::world::World;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Java,
    Bedrock,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}

#[derive(Clone, Debug)]
#[allow(dead_code)] // edition is used by front ends that render the other edition differently
pub struct PlayerSnapshot {
    pub id: i32,
    pub uuid: Uuid,
    pub name: Arc<str>,
    pub edition: Edition,
    pub pos: Pos,
    /// Profile properties (the signed skin texture in online mode).
    pub properties: Arc<[crate::java::auth::Property]>,
    /// What Bedrock viewers need to draw a Bedrock player (None for Java players).
    pub bedrock: Option<Arc<BedrockProfile>>,
}

/// A Bedrock player's details as other Bedrock clients see them.
#[derive(Debug)]
pub struct BedrockProfile {
    pub xuid: String,
    /// The skin, already encoded in the PlayerList wire format.
    pub skin: Box<[u8]>,
    /// BuildPlatform (DeviceOS), -1 when unknown.
    pub platform: i32,
    pub device_id: String,
}

#[derive(Clone, Copy, Debug)]
pub struct MoveUpdate {
    pub id: i32,
    pub pos: Pos,
}

#[derive(Debug)]
pub enum Event {
    PlayerJoined(PlayerSnapshot),
    PlayerLeft { id: i32, uuid: Uuid },
    Moves(Vec<MoveUpdate>),
    /// A chat line, already formatted as plain text.
    Chat(Arc<str>),
    BlockChanged { x: i32, y: i32, z: i32, state: u16 },
    Swing { id: i32 },
}

pub type EventTx = mpsc::UnboundedSender<Arc<Event>>;
pub type EventRx = mpsc::UnboundedReceiver<Arc<Event>>;

pub struct JoinInfo {
    pub id: i32,
    pub spawn: Pos,
    pub others: Vec<PlayerSnapshot>,
}

pub enum ToGame {
    Join { uuid: Uuid, name: Arc<str>, edition: Edition, properties: Arc<[crate::java::auth::Property]>, bedrock: Option<Arc<BedrockProfile>>, tx: EventTx, reply: oneshot::Sender<Result<JoinInfo, String>> },
    Leave { id: i32 },
    Move { id: i32, pos: Pos },
    Chat { id: i32, msg: String },
    SetBlock { x: i32, y: i32, z: i32, state: u16 },
    Swing { id: i32 },
}

#[derive(Clone)]
#[allow(dead_code)]
pub struct GameHandle {
    tx: mpsc::UnboundedSender<ToGame>,
    pub world: Arc<World>,
    pub online: Arc<AtomicUsize>,
    pub max_players: usize,
}

impl GameHandle {
    #[inline]
    pub fn send(&self, m: ToGame) {
        let _ = self.tx.send(m);
    }
    pub fn online(&self) -> usize {
        self.online.load(Ordering::Relaxed)
    }
    pub async fn join(&self, uuid: Uuid, name: Arc<str>, edition: Edition, properties: Arc<[crate::java::auth::Property]>, bedrock: Option<Arc<BedrockProfile>>, tx: EventTx) -> Result<JoinInfo, String> {
        let (reply, rx) = oneshot::channel();
        self.send(ToGame::Join { uuid, name, edition, properties, bedrock, tx, reply });
        rx.await.map_err(|_| "server shutting down".to_string())?
    }
}

struct Player {
    snap: PlayerSnapshot,
    tx: EventTx,
    dirty: bool,
}

pub fn spawn(world: Arc<World>, max_players: usize, view_distance: i32) -> GameHandle {
    let (tx, rx) = mpsc::unbounded_channel();
    let online = Arc::new(AtomicUsize::new(0));
    let handle = GameHandle { tx, world: world.clone(), online: online.clone(), max_players };
    tokio::spawn(run(rx, world, online, max_players, view_distance));
    handle
}

async fn run(mut rx: mpsc::UnboundedReceiver<ToGame>, world: Arc<World>, online: Arc<AtomicUsize>, max_players: usize, view_distance: i32) {
    let mut players: HashMap<i32, Player> = HashMap::new();
    let mut next_id: i32 = 1;
    let mut any_dirty = false;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Keeps the chunks around players loaded (everything else unloads when idle).
    let mut keep = tokio::time::interval(Duration::from_secs(5));

    let broadcast = |players: &HashMap<i32, Player>, ev: Event| {
        let ev = Arc::new(ev);
        for p in players.values() {
            let _ = p.tx.send(ev.clone());
        }
    };

    loop {
        tokio::select! {
            msg = rx.recv() => {
                let Some(msg) = msg else { break };
                match msg {
                    ToGame::Join { uuid, name, edition, properties, bedrock, tx, reply } => {
                        // Same account again (reconnect after a crash): the new login wins, like vanilla.
                        let stale: Vec<i32> = players.values().filter(|p| p.snap.uuid == uuid || *p.snap.name == *name).map(|p| p.snap.id).collect();
                        for old in stale {
                            if let Some(p) = players.remove(&old) {
                                // Dropping its sender ends the old connection.
                                log::info!("{} logged in again; dropping the old connection", p.snap.name);
                                broadcast(&players, Event::PlayerLeft { id: old, uuid: p.snap.uuid });
                            }
                        }
                        if players.len() >= max_players {
                            let _ = reply.send(Err("The server is full".into()));
                            continue;
                        }
                        let id = next_id;
                        next_id = next_id.wrapping_add(1).max(1);
                        let (sx, sy, sz) = world.spawn;
                        let spawn = Pos { x: sx, y: sy, z: sz, yaw: 0.0, pitch: 0.0, on_ground: true };
                        let snap = PlayerSnapshot { id, uuid, name: name.clone(), edition, pos: spawn, properties, bedrock };
                        let others = players.values().map(|p| p.snap.clone()).collect();
                        broadcast(&players, Event::PlayerJoined(snap.clone()));
                        broadcast(&players, Event::Chat(format!("§e{name} joined the game").into()));
                        players.insert(id, Player { snap, tx, dirty: false });
                        online.store(players.len(), Ordering::Relaxed);
                        log::info!("{name} joined ({edition:?}, entity {id}); {} online", players.len());
                        let _ = reply.send(Ok(JoinInfo { id, spawn, others }));
                    }
                    ToGame::Leave { id } => {
                        if let Some(p) = players.remove(&id) {
                            online.store(players.len(), Ordering::Relaxed);
                            log::info!("{} left; {} online", p.snap.name, players.len());
                            broadcast(&players, Event::PlayerLeft { id, uuid: p.snap.uuid });
                            broadcast(&players, Event::Chat(format!("§e{} left the game", p.snap.name).into()));
                        }
                    }
                    ToGame::Move { id, pos } => {
                        if let Some(p) = players.get_mut(&id) {
                            if p.snap.pos != pos {
                                p.snap.pos = pos;
                                p.dirty = true;
                                any_dirty = true;
                            }
                        }
                    }
                    ToGame::Chat { id, msg } => {
                        if let Some(p) = players.get(&id) {
                            let line: Arc<str> = format!("<{}> {}", p.snap.name, msg).into();
                            log::info!("{line}");
                            broadcast(&players, Event::Chat(line));
                        }
                    }
                    ToGame::SetBlock { x, y, z, state } => {
                        if world.set_block(x, y, z, state).is_some() {
                            broadcast(&players, Event::BlockChanged { x, y, z, state });
                        }
                    }
                    ToGame::Swing { id } => broadcast(&players, Event::Swing { id }),
                }
            }
            _ = keep.tick(), if !players.is_empty() => {
                for p in players.values() {
                    let c = crate::world::ChunkPos::of_block(p.snap.pos.x.floor() as i32, p.snap.pos.z.floor() as i32);
                    world.keep_loaded(c, view_distance + 1);
                }
            }
            _ = tick.tick(), if any_dirty => {
                let moves: Vec<MoveUpdate> = players
                    .values_mut()
                    .filter_map(|p| std::mem::take(&mut p.dirty).then_some(MoveUpdate { id: p.snap.id, pos: p.snap.pos }))
                    .collect();
                any_dirty = false;
                if !moves.is_empty() {
                    broadcast(&players, Event::Moves(moves));
                }
            }
        }
    }
}
