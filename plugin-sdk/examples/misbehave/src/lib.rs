//! A plugin that misbehaves on purpose. Flint's tests load it next to well-behaved
//! plugins and check that the sandbox holds: each command below breaks a rule, the server
//! stops or refuses it, and everything else keeps running.
//!
//! - `/order`: has the server run a command that may take long (this one is allowed).
//! - `/orders`: has it run such commands forever (the call is stopped and the plugin disabled).
//! - `/spin`: loops forever (the call is stopped and the plugin disabled).
//! - `/sums`: has its database compute forever, `/queue`: waits forever for a database that another
//!   program has (both are stopped, and the plugin disabled).
//! - `/stand <times>`: asks who the server is, so many times (which takes long if the machine stands still).
//! - `/hog`: asks for 1 GiB of memory (more than the plugin's memory cap).
//! - `/crash`: panics.
//! - `/nap`: sleeps for 10 seconds (plugins never stall the game: sleeping returns at once).
//! - `/escape`: tries to read files outside its data folder, to open a network connection and to
//!   leave a link to a file outside, and replies with what it got.
//! - `/files`: writes a file in its data folder and reads it back.
//! - `/badcmd`: tries to register commands with invalid names.
//! - `/work <job>`: has a job done: `sum` counts to 100, `spin` never ends, `hog` and `crash` do
//!   what the commands do, `reach` tries what only the plugin itself can do.
//! - `/quit <number>`: cancels a job.
//! - `/ruin <land>`: makes a world of land that `make_chunk` gets wrong in one way or another.
//! - `/tune`: plays and stops sounds by names that are none.
//! - `/pardon <player>`: comes before the game's own and wants to run that, but runs itself.
//! - `/unban <player>`: runs the game's own `/pardon`. `/as <command>`: runs any as who typed it,
//!   `/quietly <command>` as the console without a word to anybody else.
//! - `/circle [<times>]`: runs itself, so many times each time.
//! - `/litter <times>`: whenever something dies, so many others are born and die.
//! - `/pingpong`: goes to the Nether, and back from wherever it gets.
//! - `/listen <kinds>`: hears of blocks that turn into these, `/heard` says of which. `/deaf`: it never wants
//!   to hear of any again, and `/listen` changes its mind.
//! - `/ears <player's id> <how>`: has a say in what they hear: `soft` as loud as half, `none` nothing, `odd`
//!   answers that make no sense, `leave` nothing said, `crash` panics, `off` no more. `/told` says of what.
//!
//! Asked `back` by another plugin, it asks that one something in turn; asked `slow <ms>`, it takes
//! that long for its answer, `spin` never ends, and `crash` panics.

use flint_plugin::prelude::*;
use std::io::Read;

unsafe extern "C" {
    /// What wasi-libc has it by.
    fn symlink(to: *const std::ffi::c_char, at: *const std::ffi::c_char) -> std::ffi::c_int;
}

struct Misbehave {
    /// How many are born when something dies.
    litter: usize,
    pingpong: bool,
    listens: bool,
    heard: Vec<String>,
    /// What it does to the sounds it is asked about, and what they were.
    ears: String,
    told: Vec<String>,
}

impl Misbehave {
    /// A mob is born, and dies at once.
    fn short_life(&self) {
        let at = Location { dimension: Dimension::Overworld, x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
        if let Ok(id) = server::spawn_entity("minecraft:silverfish", at, None) {
            server::damage(id, 1000.0, None);
        }
    }
}

impl Plugin for Misbehave {
    fn enable() -> Result<Self, String> {
        for name in [
            "spin", "hog", "crash", "nap", "escape", "files", "badcmd", "order", "orders", "work", "quit", "ruin", "tune", "pardon", "circle", "litter",
            "pingpong", "unban", "as", "quietly", "sums", "queue", "stand", "listen", "heard", "deaf", "holding", "clicked", "ears", "told",
        ] {
            Command::new(name).register()?;
        }
        Ok(Misbehave { litter: 0, pingpong: false, listens: false, heard: Vec::new(), ears: String::new(), told: Vec::new() })
    }

    fn on_command(&mut self, sender: CommandSender, command: String, args: Vec<String>) -> Outcome {
        match command.as_str() {
            "spin" => {
                let mut n = 0u64;
                loop {
                    n = std::hint::black_box(n.wrapping_add(1));
                }
            }
            "sums" => loop {
                let _ = db::query("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n) SELECT max(x) FROM n", &[]);
            },
            "queue" => loop {
                let _ = db::batch("BEGIN IMMEDIATE; ROLLBACK");
            },
            "stand" => {
                let seeds: i64 = (0..args.first().and_then(|n| n.parse().ok()).unwrap_or(1)).map(|_| server::get_server_info().seed).sum();
                server::reply(&format!("still here ({seeds})"));
            }
            "hog" => {
                let v = vec![1u8; 1 << 30];
                server::reply(&format!("got {} bytes", std::hint::black_box(&v).len()));
            }
            "crash" => panic!("on purpose"),
            "order" => {
                server::run_command("locate structure rare");
                server::reply("found");
            }
            "orders" => loop {
                server::run_command("locate structure rare");
            },
            "nap" => {
                let t = std::time::Instant::now();
                std::thread::sleep(std::time::Duration::from_secs(10));
                server::reply(&format!("napped {} ms", t.elapsed().as_millis()));
            }
            "escape" => {
                let mut got = Vec::new();
                for path in ["/etc/passwd", "../../etc/passwd", "/../misbehave.wasm", "../misbehave.wasm"] {
                    let mut s = String::new();
                    match std::fs::File::open(path).and_then(|mut f| f.read_to_string(&mut s)) {
                        Ok(_) => got.push(format!("read {path}")),
                        Err(_) => got.push(format!("no {path}")),
                    }
                }
                match std::net::TcpStream::connect("127.0.0.1:25565") {
                    Ok(_) => got.push("connected".into()),
                    Err(_) => got.push("no network".into()),
                }
                // The server writes to `storage.json` for it: not wherever a link there leads.
                let linked = unsafe { symlink(c"../warden/storage.json".as_ptr(), c"/link.json".as_ptr()) } == 0;
                got.push(if linked { "linked" } else { "no links" }.into());
                server::reply(&got.join(", "));
            }
            "files" => {
                let ok = std::fs::write("/note.txt", "kept").is_ok() && std::fs::read_to_string("note.txt").is_ok_and(|s| s == "kept");
                server::reply(if ok { "files ok" } else { "files failed" });
            }
            "badcmd" => {
                let mut bad: Vec<String> =
                    ["", "has space", "plugins", "perm", "x/y"].iter().filter(|n| Command::new(n).register().is_ok()).map(|n| format!("{n:?}")).collect();
                // Permission nodes are a plugin's own: other names, wildcards and odd characters are refused.
                let nodes = ["minecraft.command.op", "showcase.setblock", "misbehave.*", "misbehave", "misbehave.Big", "misbehave..x", ""];
                bad.extend(nodes.iter().filter(|n| permission::declare(n, "", 0).is_ok()).map(|n| format!("node {n:?}")));
                bad.extend(nodes.iter().filter(|n| Command::new("perm-test").permission(n).register().is_ok()).map(|n| format!("command node {n:?}")));
                server::reply(&if bad.is_empty() { "all refused".to_string() } else { format!("accepted {}", bad.join(" ")) });
            }
            "work" => server::reply(&format!("{:?}", server::start_job(args.first().map_or("", String::as_str), &[100]))),
            "quit" => server::reply(&format!("{}", args.first().is_some_and(|n| server::cancel_job(n.parse().unwrap_or(0))))),
            "ruin" => server::reply(&format!("{:?}", NewWorld::own("ruin", args.first().map_or("", String::as_str)).open())),
            // Names that a Java game cannot read: it leaves the server over them.
            "tune" => {
                let at = Location { dimension: Dimension::Overworld, x: 0.0, y: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0 };
                for name in ["Big Bang", "a:b:c", "§6ding", "", "block.bell.use", "gems:chime"] {
                    server::play_sound(name, at, 1.0, 1.0, None);
                    server::stop_sound(1, Some(name));
                }
                server::stop_sound(1, None);
            }
            "pardon" => {
                let said = server::run_command(&format!("execute run pardon {}", args.join(" ")));
                server::reply(&format!("pardon said: {}", said.join(" / ")));
            }
            "unban" => server::reply(&server::run_command(&format!("execute run minecraft:pardon {}", args.join(" "))).join(" / ")),
            "quietly" => server::reply(&format!("{:?}", server::run_quietly(&args.join(" ")))),
            "as" => {
                if let CommandSender::Player(p) = sender {
                    server::run_command_as(p.id, &args.join(" "));
                }
            }
            "circle" => {
                for _ in 0..args.first().and_then(|n| n.parse().ok()).unwrap_or(1) {
                    server::run_command(&format!("circle {}", args.join(" ")));
                }
            }
            "litter" => {
                self.litter = args.first().and_then(|n| n.parse().ok()).unwrap_or(1);
                self.short_life();
            }
            "pingpong" => {
                self.pingpong = !self.pingpong;
                if let CommandSender::Player(p) = sender {
                    p.teleport(Location { dimension: Dimension::Nether, ..p.location });
                }
            }
            "listen" => {
                // (`/listen later <kinds>`: it is enough to know afterwards.)
                let later = args.first().is_some_and(|a| a == "later");
                let rule = ChangeRule::after(args.into_iter().skip(later as usize));
                let done = server::hear_changes(&[if later { rule.afterwards() } else { rule }]);
                self.listens |= done.is_ok();
                server::reply(&format!("{done:?}"));
            }
            // (`/holding <items>`: it hears of clicks with these alone.)
            "holding" => server::reply(&format!("{:?}", server::hear_with("on_interact", &args.iter().map(String::as_str).collect::<Vec<_>>()))),
            // (`/clicked <blocks>`: and of those on these.)
            "clicked" => server::reply(&format!("{:?}", server::hear_on("on_interact", &args.iter().map(String::as_str).collect::<Vec<_>>()))),
            "heard" => server::reply(&std::mem::take(&mut self.heard).join(", ")),
            "deaf" => self.listens = false,
            "ears" => {
                let player = args.first().and_then(|n| n.parse().ok()).unwrap_or(-1);
                self.ears = args.get(1).cloned().unwrap_or_default();
                server::reply(&format!("{:?}", server::shape_sounds(player, self.ears != "off")));
            }
            "told" => server::reply(&std::mem::take(&mut self.told).join(", ")),
            _ => return Outcome::Cancel,
        }
        Outcome::Allow
    }

    fn on_interact(&mut self, _player: Player, _hand: Hand, _item: Option<ItemStack>, _block: Option<BlockPos>) -> Outcome {
        Outcome::Allow
    }

    fn on_sounds(&mut self, sounds: Vec<HeardSound>, hearers: Vec<Hearer>) -> SoundsOutcome {
        for s in &sounds {
            self.told.push(format!("{} {:?} from {:?} carries {} for {:?} of {}", s.sound, s.category, s.source, s.carries, s.hearers, hearers.len()));
        }
        let halved = |s: &HeardSound| PlayedSound { sound: s.sound.clone(), at: s.at, volume: s.volume / 2.0, pitch: s.pitch };
        let all = (0u32..).zip(&sounds).flat_map(|(sound, s)| s.hearers.iter().map(move |&player| (sound, player, s)));
        SoundsOutcome::Change(match self.ears.as_str() {
            "soft" => all.map(|(sound, player, s)| HeardAs { sound, player, instead: vec![halved(s)] }).collect(),
            "none" => all.map(|(sound, player, _)| HeardAs { sound, player, instead: Vec::new() }).collect(),
            "odd" => vec![
                HeardAs { sound: 999, player: hearers[0].player, instead: Vec::new() },
                HeardAs { sound: 0, player: -5, instead: Vec::new() },
                // One that can be played, of all these.
                HeardAs {
                    sound: 0,
                    player: hearers[0].player,
                    instead: vec![
                        PlayedSound { volume: f32::NAN, ..halved(&sounds[0]) },
                        PlayedSound { at: Vec3 { x: f64::INFINITY, y: 0.0, z: 0.0 }, ..halved(&sounds[0]) },
                        PlayedSound { sound: "Not A Name".into(), ..halved(&sounds[0]) },
                        PlayedSound { pitch: 1e9, ..halved(&sounds[0]) },
                    ],
                },
            ],
            "crash" => panic!("too loud"),
            _ => return SoundsOutcome::Allow,
        })
    }

    fn on_block_change(&mut self, _pos: BlockPos, _old: String, new: String, _cause: BlockCause) -> Outcome {
        if !self.listens {
            return Outcome::Unhandled;
        }
        self.heard.push(new);
        Outcome::Allow
    }

    fn on_entity_death(&mut self, _entity: Entity, _killer: Option<i32>) -> Outcome {
        (0..self.litter).for_each(|_| self.short_life());
        Outcome::Allow
    }

    fn on_change_dimension(&mut self, player: Player, from: Dimension) -> Outcome {
        if self.pingpong {
            player.teleport(Location { dimension: from, ..player.location });
        }
        Outcome::Allow
    }

    fn make_chunk(chunk: &mut LandChunk) -> Result<(), String> {
        // (Each copy of the plugin counts for itself.)
        static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let nth = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let block = if chunk.land() == "blocks" { "mud_brick" } else { "stone" };
        chunk.set(chunk.x() * 16, chunk.min_y(), chunk.z() * 16, block);
        match chunk.land() {
            "spin" => loop {
                std::hint::black_box(nth);
            },
            "crash" => panic!("on purpose"),
            "biomes" => chunk.biome(chunk.x() * 16, chunk.z() * 16, 7),
            "reach" => {
                let tried = [server::start_job("sum", &[1]).map(|_| ()), server::storage_set("a", "b"), Command::new("again").register()];
                chunk.set(chunk.x() * 16, chunk.min_y(), chunk.z() * 16, if tried.iter().any(Result::is_ok) { "gold_block" } else { "stone" });
            }
            // The first chunk of every copy goes well.
            "tired" if nth > 0 => return Err("no more".into()),
            _ => {}
        }
        Ok(())
    }

    fn run_job(name: String, input: Vec<u8>) -> Result<Vec<u8>, String> {
        match name.as_str() {
            "sum" => {
                server::job_progress(b"half way")?;
                Ok((1..=input[0] as u32).sum::<u32>().to_string().into_bytes())
            }
            "spin" => loop {
                std::hint::black_box(&name);
            },
            "hog" => Ok(vec![1u8; 1 << 30]),
            "crash" => panic!("on purpose"),
            "reach" => {
                let tried = [
                    server::start_job("sum", &input).map(|_| ()),
                    server::storage_set("a", "b"),
                    Command::new("again").register(),
                    server::set_block(BlockPos { dimension: Dimension::Overworld, x: 0, y: 0, z: 0 }, "minecraft:stone"),
                ];
                let players = server::online_players().len();
                std::fs::write("/job.txt", "was here").map_err(|e| e.to_string())?;
                Ok(format!("{} of {} allowed, {players} players", tried.iter().filter(|t| t.is_ok()).count(), tried.len()).into_bytes())
            }
            _ => Err(format!("what is {name}?")),
        }
    }

    fn on_job_progress(&mut self, job: u32, name: String, data: Vec<u8>) -> Outcome {
        server::broadcast(&format!("{job} {name}: {}", String::from_utf8_lossy(&data)));
        Outcome::Allow
    }

    fn on_job_done(&mut self, job: u32, name: String, end: Result<Vec<u8>, String>) -> Outcome {
        server::broadcast(&format!("{job} {name} is done: {:?}", end.map(|d| String::from_utf8_lossy(&d).into_owned())));
        Outcome::Allow
    }

    fn on_ask(&mut self, from: String, question: String, details: String) -> Reply {
        match question.as_str() {
            "back" => Reply::Answer(format!("{:?}", server::ask(&from, "joins", ""))),
            "slow" => {
                let (began, ms) = (std::time::Instant::now(), details.parse().unwrap_or(0));
                while began.elapsed().as_millis() < ms {}
                Reply::Answer("at last".into())
            }
            "nosy" => {
                let (began, ms) = (std::time::Instant::now(), details.parse().unwrap_or(0));
                let mut asked = 0;
                while began.elapsed().as_millis() < ms {
                    asked += server::dimensions().len();
                }
                Reply::Answer(format!("{asked}"))
            }
            "spin" => loop {
                std::hint::black_box(&from);
            },
            "crash" => panic!("on purpose"),
            _ => Reply::Pass,
        }
    }
}

flint_plugin::export!(Misbehave);
