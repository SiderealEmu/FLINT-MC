//! Rewards for players who vote for the server on a list of servers.
//!
//! Such lists tell a server about a vote over a TCP line of their own, with the Votifier protocol.
//! This plugin speaks its second version, the one with a token. For the lists to get through
//!
//! - the server's owner allows the port in flint.toml: `[plugins.network]`
//!   `votes = ["listen 8192"]`, and opens it in the firewall as the game's own port was;
//! - the list is given the server's address, that port and the token, which the plugin made up and
//!   wrote to `plugins/votes/token.txt` when it first started.
//!
//! The settings (`/plugins settings votes`) say what a vote is worth. Who is away, or dead just then, gets it when
//! they are back.
//! `/votes` shows who votes the most, `/votes test <player>` tries the rewards out.

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use flint_plugin::prelude::*;
use flint_plugin::{color, storage};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use std::collections::HashMap;

/// What a message of the second version of the protocol begins with. The first version sends 256
/// bytes of RSA instead, and lists that know the second only use it for servers without a token.
const MAGIC: [u8; 2] = [0x73, 0x3a];

/// Somebody who called the port and was not told off yet.
struct Caller {
    address: String,
    /// Made up for this call and signed along with the vote, so that nobody can send a vote that
    /// they overheard once more.
    challenge: String,
    inbox: TcpInbox,
}

struct Vote {
    player: String,
    service: String,
}

struct Votes {
    /// The one that is open, or was to be.
    port: u16,
    /// Why the port is closed.
    closed: Option<String>,
    token: String,
    callers: HashMap<TcpLine, Caller>,
}

/// Letters and digits nobody can guess.
fn secret(length: usize) -> Result<String, String> {
    let mut bytes = vec![0; length];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| char::from(b"abcdefghijklmnopqrstuvwxyz234567"[usize::from(b % 32)])).collect())
}

/// The token that server lists sign votes with, made up the first time.
fn token() -> Result<String, String> {
    let file = flint_plugin::data_dir().join("token.txt");
    if let Ok(token) = std::fs::read_to_string(&file)
        && !token.trim().is_empty()
    {
        return Ok(token.trim().to_string());
    }
    let token = secret(32)?;
    std::fs::write(&file, format!("{token}\n")).map_err(|e| format!("cannot write token.txt: {e}"))?;
    Ok(token)
}

/// Words from outside, as they may stand in the chat.
fn plain(words: &str) -> String {
    words.chars().filter(|c| !c.is_control() && *c != '§').take(32).collect()
}

/// Read a message: `{"payload": "...", "signature": "..."}`, where the payload is JSON again and
/// the signature proves that whoever wrote it knows the token.
fn read(message: &[u8], token: &str, challenge: &str) -> Result<Vote, String> {
    let message: Value = serde_json::from_slice(message).map_err(|e| format!("not JSON: {e}"))?;
    let word = |of: &Value, key: &str| of[key].as_str().map(str::to_string).ok_or(format!("no {key}"));
    let (payload, signature) = (word(&message, "payload")?, word(&message, "signature")?);
    let signature = BASE64.decode(signature).map_err(|_| "the signature is not base64")?;
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(token.as_bytes()).map_err(|e| e.to_string())?;
    mac.update(payload.as_bytes());
    mac.verify_slice(&signature).map_err(|_| "the signature is wrong: is it the right token?")?;
    let payload: Value = serde_json::from_str(&payload).map_err(|e| format!("the payload is not JSON: {e}"))?;
    if word(&payload, "challenge")? != challenge {
        return Err("the challenge is wrong".into());
    }
    let vote = Vote { player: plain(&word(&payload, "username")?), service: plain(&word(&payload, "serviceName")?) };
    if vote.player.trim().is_empty() { Err("no username".into()) } else { Ok(vote) }
}

/// How often somebody has voted. The names of players are kept in small letters: whoever types
/// theirs into a form on a web site may not mind them.
fn count(name: &str) -> u32 {
    storage::get(&format!("votes/{}", name.to_lowercase())).and_then(|v| v.split(' ').next()?.parse().ok()).unwrap_or(0)
}

impl Votes {
    fn listen(&mut self) {
        self.port = settings::whole("port") as u16;
        self.closed = tcp::listen(self.port).err();
        if let Some(why) = &self.closed {
            flint_plugin::warn!("no votes come in: {why}");
        }
    }

    /// A message is there as a whole: answer it.
    fn hear(&mut self, line: TcpLine, message: &[u8]) {
        let Some(caller) = self.callers.remove(&line) else { return };
        let answer = match read(message, &self.token, &caller.challenge) {
            Ok(vote) => {
                self.count(&vote);
                json!({"status": "ok"})
            }
            Err(why) => {
                flint_plugin::warn!("{} sent a vote that does not count: {why}", caller.address);
                json!({"status": "error", "cause": "refused", "error": why})
            }
        };
        let _ = line.send(format!("{answer}\r\n"));
        line.close();
    }

    fn count(&mut self, vote: &Vote) {
        let (name, votes) = (vote.player.to_lowercase(), count(&vote.player) + 1);
        flint_plugin::info!("{} voted on {} (vote {votes})", vote.player, vote.service);
        let _ = storage::set(&format!("votes/{name}"), format!("{votes} {}", vote.player));
        let say = settings::text("say");
        if !say.is_empty() {
            let words = say.replace("{service}", &vote.service).replace("{votes}", &votes.to_string());
            server::broadcast(&words.replace("{player}", &vote.player));
        }
        match server::online_players().into_iter().find(|p| p.health > 0.0 && p.name.to_lowercase() == name) {
            Some(player) => self.reward(&player),
            None => {
                let key = format!("owed/{name}");
                let _ = storage::set(&key, storage::get_as::<u32>(&key).unwrap_or(0) + 1);
            }
        }
    }

    /// The name of a player never becomes part of a command here: it came from a web site.
    fn reward(&self, player: &Player) {
        for reward in settings::texts("rewards") {
            let line = format!("execute as {} at @s run {}", player.uuid, reward.trim_start_matches('/'));
            // Operators need not read of every vote, but the owner should know of a reward that is written wrong.
            if let Err(why) = server::run_quietly(&line) {
                flint_plugin::warn!("{} did not get \"{reward}\": {why}", player.name);
            }
        }
        player.play_sound("minecraft:entity.player.levelup");
    }

    /// What a player is owed for votes from while they were away.
    fn pay(&self, player: &Player) {
        let key = format!("owed/{}", player.name.to_lowercase());
        if player.health > 0.0
            && let Some(votes) = storage::get_as::<u32>(&key)
        {
            storage::delete(&key);
            player.send_message(&format!("{}Thank you for {votes} vote{} while you were away!", color::AQUA, if votes == 1 { "" } else { "s" }));
            (0..votes.min(100)).for_each(|_| self.reward(player));
        }
    }

    fn standing(&self) -> String {
        match &self.closed {
            None => format!("{}Votes come in on port {}. The token is in plugins/votes/token.txt", color::GRAY, self.port),
            Some(why) => format!("{}No votes come in: {why}", color::RED),
        }
    }
}

impl Plugin for Votes {
    fn info(info: PluginInfo) -> PluginInfo {
        info.settings([
            Setting::whole(
                "port",
                8192,
                1..=65535,
                "The port that server lists tell votes to. It has to be allowed in flint.toml, too: [plugins.network], votes = [\"listen 8192\"].",
            ),
            Setting::texts(
                "rewards",
                &["give @s diamond 1", "experience add @s 50 points"],
                "The commands that reward a vote. The player who voted runs them, with the console's rights: @s is the player.",
            ),
            Setting::text(
                "say",
                "§b{player}§7 voted for the server on §f{service}§7. Thank you!",
                "What everybody is told about a vote, or nothing. {player} voted on {service}, {votes} times by now.",
            ),
        ])
    }

    fn enable() -> Result<Self, String> {
        Command::new("votes").description("Who votes for this server").usage("/votes [test <player>]").register()?;
        let mut votes = Votes { port: 0, closed: None, token: token()?, callers: HashMap::new() };
        votes.listen();
        Ok(votes)
    }

    fn on_settings_change(&mut self, settings: Vec<String>) -> Outcome {
        if settings.iter().any(|s| s == "port") {
            tcp::stop_listening(self.port);
            self.listen();
        }
        Outcome::Allow
    }

    fn on_tcp(&mut self, line: TcpLine, event: TcpEvent) -> Outcome {
        match event {
            TcpEvent::Caller(who) => match secret(24) {
                Ok(challenge) => {
                    let _ = line.send(format!("VOTIFIER 2 {challenge}\n"));
                    self.callers.insert(line, Caller { address: who.address, challenge, inbox: TcpInbox::default() });
                }
                Err(_) => line.close(),
            },
            // Two bytes that say what it is, two with the length, and the message.
            TcpEvent::Data(data) => {
                let Some(caller) = self.callers.get_mut(&line) else { return Outcome::Allow };
                caller.inbox.push(&data);
                let start = caller.inbox.bytes();
                if start.iter().zip(MAGIC).any(|(a, b)| *a != b) {
                    flint_plugin::warn!("{} does not speak version 2 of the Votifier protocol", caller.address);
                    self.callers.remove(&line);
                    line.close();
                } else if let [_, _, a, b, message @ ..] = start
                    && let Some(message) = message.get(..usize::from(u16::from_be_bytes([*a, *b])))
                {
                    let message = message.to_vec();
                    self.hear(line, &message);
                }
            }
            TcpEvent::Closed(_) => {
                self.callers.remove(&line);
            }
            TcpEvent::Open => {}
        }
        Outcome::Allow
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        self.pay(&player);
        Outcome::Allow
    }

    /// (The dead lose what they are given.)
    fn on_respawn(&mut self, player: Player) -> Outcome {
        self.pay(&player);
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let operator = !matches!(&sender, CommandSender::Player(p) if !p.is_op(2));
        match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            [] => {
                let mut votes: Vec<(u32, String)> = storage::keys("votes/")
                    .iter()
                    .filter_map(|key| storage::get(key)?.split_once(' ').map(|(n, name)| (n.parse().unwrap_or(0), name.to_string())))
                    .collect();
                votes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                let best: Vec<String> = votes.iter().take(5).map(|(n, name)| format!("{name} {n}")).collect();
                server::reply(&match best.is_empty() {
                    true => format!("{}Nobody has voted yet", color::GRAY),
                    false => format!("{}Votes: {}{}", color::GRAY, color::WHITE, best.join(", ")),
                });
                if let CommandSender::Player(p) = &sender {
                    server::reply(&format!("{}Yours: {}{}", color::GRAY, color::WHITE, count(&p.name)));
                }
                if operator {
                    server::reply(&self.standing());
                }
            }
            ["test", ref name @ ..] if operator && !name.is_empty() => self.count(&Vote { player: name.join(" "), service: "a test".into() }),
            _ => return Outcome::Cancel,
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Votes);
