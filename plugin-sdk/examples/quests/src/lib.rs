//! Quests: something to do, one thing at a time, and something for it.
//!
//! - `/quests` lists them; whoever picks one is on it, and a bar at the top of the screen says how far
//!   they are.
//! - Most of them count what a player does: blocks they mine, mobs they strike down, things they
//!   make, the way they walk. The game counts all of that by itself (`/scoreboard` knows it as
//!   statistics), and `on_statistics` tells of what was counted, after `server::hear_statistics` has
//!   said which of it a plugin needs.
//! - Others want something brought: `on_inventory_change` tells of whatever comes and goes, however
//!   it came, so the bar knows how much of it somebody has with them. Once it is enough it is taken.
//!
//! Quests of your own are lines in the list below.

use flint_plugin::color;
use flint_plugin::prelude::*;
use flint_plugin::storage;
use std::collections::{BTreeSet, HashMap};

enum Goal {
    /// So much of what the game counts: which kind of statistic, and how the name of what is counted
    /// ends.
    Count(&'static str, &'static str),
    /// So many metres on foot.
    Way,
    /// So many of this item, to be handed over.
    Bring(&'static str),
}

struct Quest {
    title: &'static str,
    about: &'static str,
    icon: &'static str,
    goal: Goal,
    number: u32,
    reward: (&'static str, u8),
}

const QUESTS: [Quest; 5] = [
    Quest {
        title: "A roof over your head",
        about: "Fell 12 logs, of whatever tree",
        icon: "minecraft:oak_log",
        goal: Goal::Count("mined", "_log"),
        number: 12,
        reward: ("minecraft:iron_axe", 1),
    },
    Quest {
        title: "The night watch",
        about: "Strike down 5 zombies",
        icon: "minecraft:iron_sword",
        goal: Goal::Count("killed", ":zombie"),
        number: 5,
        reward: ("minecraft:golden_apple", 2),
    },
    Quest {
        title: "A baker's dozen",
        about: "Make 13 loaves of bread",
        icon: "minecraft:bread",
        goal: Goal::Count("crafted", ":bread"),
        number: 13,
        reward: ("minecraft:emerald", 4),
    },
    Quest {
        title: "Long legs",
        about: "Go 500 metres on foot",
        icon: "minecraft:leather_boots",
        goal: Goal::Way,
        number: 500,
        reward: ("minecraft:cooked_beef", 8),
    },
    Quest {
        title: "The smith waits",
        about: "Bring 8 iron ingots",
        icon: "minecraft:iron_ingot",
        goal: Goal::Bring("minecraft:iron_ingot"),
        number: 8,
        reward: ("minecraft:iron_pickaxe", 1),
    },
];

/// The statistics those need: nothing else is told.
const STATISTICS: [&str; 5] = ["mined", "killed", "crafted", "custom:walk_one_cm", "custom:sprint_one_cm"];

/// What a player is at, and what they are through with, as places in the list.
#[derive(Default)]
struct Log {
    now: Option<usize>,
    /// How much of it is done; ways in centimetres.
    done: u32,
    past: BTreeSet<usize>,
}

impl Log {
    /// `4 1250 0,2`: at the fifth, so far, and through with two.
    fn read(uuid: &str) -> Log {
        let kept = storage::get(uuid).unwrap_or_default();
        let mut words = kept.split(' ');
        let mut number = || words.next().and_then(|w| w.parse().ok());
        let (now, done) = (number().filter(|&n| n < QUESTS.len()), number().unwrap_or(0) as u32);
        Log { now, done, past: words.next().unwrap_or("").split(',').filter_map(|n| n.parse().ok()).collect() }
    }

    fn keep(&self, uuid: &str) {
        let past: Vec<String> = self.past.iter().map(usize::to_string).collect();
        let now = self.now.map_or("-".to_string(), |n| n.to_string());
        if let Err(e) = storage::set(uuid, format!("{now} {} {}", self.done, past.join(","))) {
            flint_plugin::warn!("{e}");
        }
    }
}

#[derive(Default)]
struct Quests {
    logs: HashMap<i32, Log>,
    /// The lists that are open, by the number of the form.
    lists: HashMap<u32, i32>,
}

/// How many of an item somebody has with them.
fn carried(p: &Player, item: &str) -> u32 {
    server::inventory(p.id).iter().flatten().filter(|i| i.id == item).map(|i| i.count as u32).sum()
}

impl Quests {
    /// A player is here, or the plugin starts while they are.
    fn begins(&mut self, p: &Player) {
        self.logs.insert(p.id, Log::read(&p.uuid));
        self.look(p);
    }

    fn list(&mut self, p: &Player) -> Result<(), String> {
        let log = self.logs.entry(p.id).or_default();
        let body = log.now.map_or("What will it be?".to_string(), |n| format!("You are at: {}", QUESTS[n].title));
        let form = QUESTS.iter().enumerate().fold(Form::menu("Quests", &body), |form, (i, q)| {
            let mark = if log.past.contains(&i) { " (done)" } else { "" };
            form.button(&format!("{}{mark}\n{}", q.title, q.about)).with_item(q.icon)
        });
        let number = p.show_form(&form.button("Something else\nGive up what you are at"))?;
        self.lists.insert(number, p.id);
        Ok(())
    }

    /// See how far somebody is, show it, and give them what they get once it is enough.
    fn look(&mut self, p: &Player) {
        let Some(log) = self.logs.get_mut(&p.id) else { return };
        let Some(n) = log.now else { return p.remove_boss_bar("quest") };
        let quest = &QUESTS[n];
        let done = match quest.goal {
            Goal::Count(..) => log.done,
            Goal::Way => log.done / 100,
            Goal::Bring(item) => carried(p, item),
        };
        if done < quest.number {
            let bar = BossBar::new(&format!("{}: {done}/{}", quest.title, quest.number), done as f32 / quest.number as f32);
            return p.set_boss_bar("quest", &bar.color(BarColor::Green));
        }
        if let Goal::Bring(item) = quest.goal {
            server::take_item(p.id, item, quest.number);
        }
        (log.now, log.done) = (None, 0);
        log.past.insert(n);
        log.keep(&p.uuid);
        p.remove_boss_bar("quest");
        let (item, count) = quest.reward;
        if let Err(e) = p.show_toast(&Toast::new(quest.title).message("Done!").icon(quest.icon)).and_then(|_| p.give(item, count)) {
            p.send_message(&format!("{}{e}", color::RED));
        }
        p.play_sound("minecraft:entity.player.levelup");
        server::broadcast(&format!("{}{} is through with \"{}\"", color::GOLD, p.name, quest.title));
    }
}

impl Plugin for Quests {
    fn enable() -> Result<Self, String> {
        server::hear_statistics(&STATISTICS)?;
        Command::new("quests").description("Something to do, and something for it").register()?;
        let mut quests = Quests::default();
        server::online_players().iter().for_each(|p| quests.begins(p));
        Ok(quests)
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        self.begins(&player);
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        match sender.player().map(|p| self.list(p)) {
            Some(Ok(())) => {}
            Some(Err(e)) => server::reply(&format!("{}{e}", color::RED)),
            None => server::reply("Only players have quests"),
        }
        Outcome::Allow
    }

    fn on_form_response(&mut self, player: Player, form: u32, response: FormResponse) -> Outcome {
        if self.lists.remove(&form).is_none() {
            return Outcome::Allow;
        }
        if let (FormResponse::Button(n), Some(log)) = (response, self.logs.get_mut(&player.id)) {
            let n = n as usize;
            if log.past.contains(&n) {
                player.send_message(&format!("{}You are through with that", color::GRAY));
            } else if log.now != Some(n) {
                (log.now, log.done) = (Some(n).filter(|&n| n < QUESTS.len()), 0);
                log.keep(&player.uuid);
            }
            self.look(&player);
        }
        Outcome::Allow
    }

    fn on_statistics(&mut self, player: Player, counted: Vec<Counted>) -> Outcome {
        let Some(log) = self.logs.get_mut(&player.id) else { return Outcome::Allow };
        let of_it = |c: &&Counted| match log.now.map(|n| &QUESTS[n].goal) {
            Some(Goal::Count(kind, end)) => c.kind == *kind && c.what.ends_with(end),
            Some(Goal::Way) => c.kind == "custom",
            _ => false,
        };
        let more: i32 = counted.iter().filter(of_it).map(|c| c.by).sum();
        if more > 0 {
            log.done += more as u32;
            self.look(&player);
        }
        Outcome::Allow
    }

    fn on_inventory_change(&mut self, player: Player, changes: Vec<InventoryChange>) -> Outcome {
        let now = self.logs.get(&player.id).and_then(|log| log.now);
        if let Some(Goal::Bring(item)) = now.map(|n| &QUESTS[n].goal) {
            let is = |i: &Option<ItemStack>| i.as_ref().is_some_and(|i| i.id == *item);
            if changes.iter().any(|c| is(&c.now) || is(&c.was)) {
                self.look(&player);
            }
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        if let Some(log) = self.logs.remove(&player.id) {
            log.keep(&player.uuid);
        }
        Outcome::Allow
    }

    fn disable(&mut self) {
        for (id, log) in &self.logs {
            if let Some(p) = server::get_player(*id) {
                log.keep(&p.uuid);
            }
        }
    }
}

flint_plugin::export!(Quests);
