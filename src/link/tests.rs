//! A whole game with a player of its own and one behind a door.

use super::frames::pipe;
use super::wire::End;
use super::words::{Down, Home};
use super::door::{Line, Sign};
use super::machine;
use crate::bedrock::skin::SkinData;
use crate::game::post::{Rx, post};
use crate::game::{Edition, Event, FrozenPlayer, GameHandle, JoinInfo, Settings, ToGame};
use crate::world::mirror::Packs;
use crate::world::view::Viewer;
use crate::world::{ChunkPos, GenOptions, World, Worlds};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

struct Player {
    game: GameHandle,
    info: JoinInfo,
    rx: Rx<Arc<Event>>,
    told: Vec<Arc<Event>>,
    _view: Viewer,
}

async fn join(game: &GameHandle, name: &str, n: u128) -> Player {
    assert!(game.admit(Uuid::from_u128(n), name.into(), [127, 0, 0, 1].into()).await.unwrap().is_none());
    let (tx, rx) = post();
    let info = game.join(Uuid::from_u128(n), name.into(), Edition::Java, Arc::new([]), None, None, tx).await.unwrap();
    let mut view = Viewer::default();
    view.look(&info.world, ChunkPos { x: 0, z: 0 }, 4);
    // (A connection asks for the land it sends.)
    let till = Instant::now() + Duration::from_secs(20);
    for i in 0..81 {
        let p = ChunkPos { x: i % 9 - 4, z: i / 9 - 4 };
        while info.world.java_chunk_ready(p).is_none() {
            assert!(Instant::now() < till, "the land never came");
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
    game.send(ToGame::Loaded { id: info.id });
    Player { game: game.clone(), info, rx, told: Vec::new(), _view: view }
}

impl Player {
    /// Listens until somebody says `word`. `each`: what to look at with every event.
    async fn until(&mut self, word: &str, mut each: impl FnMut(&Event)) {
        let till = Instant::now() + Duration::from_secs(20);
        loop {
            let e = tokio::time::timeout_at(till.into(), self.rx.recv()).await.unwrap_or_else(|_| panic!("{word} was never heard")).expect("the game goes on");
            each(&e);
            let last = format!("{e:?}").contains(word);
            self.told.push(e);
            if last {
                return;
            }
        }
    }

    /// What everybody near is told, as it is written.
    fn of_all(&self) -> Vec<Vec<u8>> {
        let mut end = End::new(None);
        let all = self.told.iter().filter(|e| matches!(***e, Event::Chat(_) | Event::BlockChanged { .. } | Event::BlocksChanged(_) | Event::ManyBlocks(_) | Event::BlockEntityData { .. } | Event::LevelEvent { .. }));
        all.map(|e| end.write(&Down::Event(e.clone())).unwrap()).collect()
    }
}

/// The next thing a door is told of its server as a whole. (Which machines there are it hears from every world that
/// is tested at the same time.)
async fn sign(line: &mut Line) -> Option<Sign> {
    loop {
        match line.signs.recv().await {
            Some(Sign::Machines(_)) => {}
            s => return s,
        }
    }
}

#[test]
fn a_player_behind_a_door_is_in_the_same_game() {
    let dir = std::env::temp_dir().join(format!("flint-door-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        let worlds = Worlds::new(World::open_with(&dir, 4, 256, &GenOptions::flat()).unwrap());
        let game = crate::game::spawn(worlds, Settings::default());
        let (a, b) = tokio::io::duplex(1 << 16);
        let cfg = crate::config::Config { world: dir.to_string_lossy().into_owned(), ..Default::default() };
        machine::serve(pipe(a), game.clone(), &Home::of(&cfg).unwrap(), "a test".into()).unwrap();
        let packs = Packs { compression_level: 4, java_threshold: 256 };
        let mut line = Line::open(pipe(b), packs, Default::default(), |_| Ok(())).await.unwrap();
        let beyond = line.game.clone();
        let mut near = join(&game, "near", 1).await;
        let mut far = join(&beyond, "far", 2).await;
        assert!(near.info.id != far.info.id && !Arc::ptr_eq(&near.info.world, &far.info.world));
        for c in ["gamemode creative @a", "tp @a 8 -50 8", "say begin"] {
            game.server_command(c.into(), false).await;
        }
        near.until("begin", |_| {}).await;
        far.until("begin", |_| {}).await;
        (near.told.clear(), far.told.clear());

        // One place changes again and again. The land is never older than what is told of it.
        let colours = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];
        let states: Vec<u16> = colours.iter().map(|c| crate::data::blocks::registry().state(&format!("{c}_wool"), |_| None).unwrap()).collect();
        // (What changes in one tick is told together.)
        let tick = || tokio::time::sleep(Duration::from_millis(110));
        for (i, c) in colours.iter().enumerate() {
            game.server_command(format!("setblock 3 -58 3 {c}_wool"), false).await;
            tick().await;
            if i % 3 == 0 {
                game.server_command(format!("fill {i} -57 1 {i} -50 9 {c}_concrete"), false).await;
                game.server_command(format!("setblock 5 -58 {i} oak_sign{{front_text:{{messages:[\"{c}\",\"\",\"\",\"\"]}}}}"), false).await;
                tick().await;
            }
        }
        // And somebody behind the door has a say.
        beyond.send(ToGame::Chat { id: far.info.id, msg: "hello from afar".into(), signed: None });
        let (world, mut seen) = (far.info.world.clone(), 0);
        far.until("hello from afar", |e| {
            if let Event::BlockChanged { x: 3, y: -58, z: 3, state, .. } = e {
                let told = states.iter().position(|s| s == state).unwrap();
                let there = world.get_block(3, -58, 3);
                assert!(states.iter().position(|&s| s == there).is_some_and(|i| i >= told), "told of {told}, and there is {there}");
                seen += 1;
            }
        })
        .await;
        near.until("hello from afar", |_| {}).await;
        assert_eq!(seen, colours.len());
        let (a, b) = (near.of_all(), far.of_all());
        assert!(a.len() > 20, "{}", a.len());
        assert!(a == b, "{:#?}\nagainst\n{:#?}", near.told, far.told);
        // A skin is large, and goes over once however often its owner is spoken of.
        let skin = SkinData::new(&(0..200_000u64).map(|i| (i * i / 7) as u8).collect::<Vec<u8>>());
        let (tx, _rx) = post();
        let dressed = beyond.join_as(Uuid::from_u128(3), "dressed".into(), Edition::Java, Arc::new([]), None, Some(skin.clone()), None, None, tx).await.unwrap();
        let (tx, _rx) = post();
        let seer = game.join(Uuid::from_u128(4), "seer".into(), Edition::Java, Arc::new([]), None, None, tx).await.unwrap();
        let here = seer.others.iter().find(|p| p.id == dressed.id).unwrap().skin.clone().unwrap();
        assert!(here == skin && here.encoded() == skin.encoded());
        let (mut out, mut into) = (End::new(None), End::new(None));
        let mut over = |p: &SkinData| {
            let b = out.write(p).unwrap();
            (b.len(), into.read::<SkinData>(&b).unwrap())
        };
        let ((first, one), (again, other)) = (over(&skin), over(&skin));
        assert!(first > 1000 && again < 20 && one == skin && other == skin, "{first} {again}");
        let _ = [(&beyond, dressed.id), (&game, seer.id)].map(|(g, id)| g.send(ToGame::Leave { id }));
        // What a door's server says of itself.
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!((game.online(), beyond.online()), (2, 2));
        game.server_command("ban-ip 10.1.2.3".into(), false).await;
        assert!(beyond.admit(Uuid::from_u128(9), "nobody".into(), [10, 1, 2, 3].into()).await.unwrap().is_some());
        // The same one comes in again, and the first of them goes.
        let again = join(&beyond, "far", 2).await;
        far.until("duplicate_login", |_| {}).await;
        // The door closes: whoever came through it is gone.
        drop(far);
        line.shut();
        assert!(matches!(sign(&mut line).await, Some(Sign::Gone(_))));
        let till = Instant::now() + Duration::from_secs(10);
        while game.online() > 1 {
            assert!(Instant::now() < till, "they are still there");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let mut again = again;
        while let Ok(Some(_)) = tokio::time::timeout(Duration::from_secs(5), again.rx.recv()).await {}
        assert!(again.game.join(Uuid::from_u128(5), "late".into(), Edition::Java, Arc::new([]), None, None, post().0).await.is_err());
        near.until("player.left", |_| {}).await;
        // The land goes on meanwhile. Over another link the door has it as it is now.
        game.server_command("setblock 3 -58 3 stone".into(), false).await;
        let (a, b) = tokio::io::duplex(1 << 16);
        machine::serve(pipe(a), game.clone(), &Home::of(&cfg).unwrap(), "a test".into()).unwrap();
        line.again(pipe(b)).await.unwrap();
        let later = join(&beyond, "later", 6).await;
        assert_eq!(later.info.world.get_block(3, -58, 3), crate::data::blocks::registry().state("stone", |_| None).unwrap());
        // The server is to be replaced, and then is not.
        let parks = async {
            assert!(matches!(sign(&mut line).await, Some(Sign::Pause)));
            line.parked();
        };
        tokio::join!(machine::pause(), parks);
        machine::frozen(&[(later.info.id, FrozenPlayer { sneaking: true, ..Default::default() })].into());
        machine::go_on();
        assert!(matches!(sign(&mut line).await, Some(Sign::Frozen(all)) if all[&later.info.id].sneaking));
        assert!(matches!(sign(&mut line).await, Some(Sign::GoOn)));
        assert!(beyond.admit(Uuid::from_u128(8), "somebody".into(), [127, 0, 0, 1].into()).await.unwrap().is_none());
        // And then goes.
        let begun = Instant::now();
        machine::leave().await;
        assert!(begun.elapsed() < Duration::from_millis(900), "nobody hung up");
        assert!(matches!(sign(&mut line).await, Some(Sign::Gone(_))));
        game.stop().await;
    });
    let _ = std::fs::remove_dir_all(&dir);
}
