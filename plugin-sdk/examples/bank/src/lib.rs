//! Coins, kept in the plugin's own database, and payments told to a web service.
//!
//! - `/bank` shows your coins (a new account starts with `start` coins);
//! - `/bank pay <player> <coins>` moves coins to someone else, both sides in one
//!   transaction, so a payment never half happens;
//! - `/bank top` lists the five richest players, `/bank history` your last five payments.
//!
//! When `webhook` in `plugins/bank/config.toml` holds a web address, every payment is also
//! posted there as JSON (`{"content": "Alex paid Steve 10 coins"}`, which a Discord
//! webhook shows as a message). The server's owner has to allow that host for this plugin
//! in flint.toml, `[plugins.network]` `bank = ["discord.com"]`: plugins reach nothing else.
//!
//! Texts of any plugin can show `{bank.balance}`, a player's coins, and `{bank.richest:1}`, who has
//! the most (`:2`: the second, and so on); see the board example.
//!
//! Other plugins can charge for things: the bank offers `economy`, which they can need, and
//! answers their `economy/take` messages (see the bakery example).

use flint_plugin::prelude::*;
use flint_plugin::{color, config_text};
use std::collections::HashMap;

const CONFIG: &str = r#"# Coins a new account starts with.
start = 100
# A web address told about every payment (a Discord webhook works). The server's owner
# must also allow its host for this plugin in flint.toml:
#   [plugins.network]
#   bank = ["discord.com"]
webhook = ""
"#;

/// The tables, made the first time. `user_version` says which shape the file has, so a
/// later version of the plugin knows what to change.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS accounts (uuid TEXT PRIMARY KEY, name TEXT NOT NULL, coins INTEGER NOT NULL CHECK (coins >= 0));
CREATE TABLE IF NOT EXISTS payments (id INTEGER PRIMARY KEY, payer TEXT NOT NULL, payee TEXT NOT NULL, coins INTEGER NOT NULL, tick INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS payments_by_payer ON payments (payer, id);
CREATE INDEX IF NOT EXISTS payments_by_payee ON payments (payee, id);
CREATE INDEX IF NOT EXISTS accounts_by_coins ON accounts (coins);
PRAGMA user_version = 1;
";

struct Bank {
    start: i64,
    webhook: String,
    /// Posts under way: who paid, to tell them when the post is done.
    posts: HashMap<u32, i32>,
}

/// `key = value` from the config (value without quotes).
fn setting(text: &str, key: &str) -> Option<String> {
    text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().trim_matches('"').to_string())
}

/// JSON text for a string.
fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Bank {
    /// The player's coins, opening an account first if they have none.
    fn coins(&self, p: &Player) -> Result<i64, String> {
        db::execute(
            "INSERT INTO accounts (uuid, name, coins) VALUES (?, ?, ?) ON CONFLICT (uuid) DO UPDATE SET name = excluded.name",
            &[p.uuid.as_str().into(), p.name.as_str().into(), self.start.into()],
        )?;
        Ok(db::query_value("SELECT coins FROM accounts WHERE uuid = ?", &[p.uuid.as_str().into()])?.and_then(|v| v.as_i64()).unwrap_or(0))
    }

    fn pay(&mut self, p: &Player, to: &str, amount: &str) -> Result<String, String> {
        let coins: i64 = amount.parse().ok().filter(|n| *n > 0).ok_or_else(|| format!("\"{amount}\" is not a number of coins"))?;
        let payee = server::find_player(to).ok_or_else(|| format!("{to} is not online"))?;
        if payee.uuid == p.uuid {
            return Err("You cannot pay yourself".into());
        }
        self.coins(p)?;
        self.coins(&payee)?;
        db::transaction(|| {
            let taken =
                db::execute("UPDATE accounts SET coins = coins - ? WHERE uuid = ? AND coins >= ?", &[coins.into(), p.uuid.as_str().into(), coins.into()])?;
            if taken == 0 {
                return Err(format!("You do not have {coins} coins"));
            }
            db::execute("UPDATE accounts SET coins = coins + ? WHERE uuid = ?", &[coins.into(), payee.uuid.as_str().into()])?;
            db::execute(
                "INSERT INTO payments (payer, payee, coins, tick) VALUES (?, ?, ?, ?)",
                &[p.uuid.as_str().into(), payee.uuid.as_str().into(), coins.into(), (server::current_tick() as i64).into()],
            )?;
            Ok(())
        })?;
        let line = format!("{} paid {} {coins} coins", p.name, payee.name);
        payee.send_message(&format!("{}{} paid you {coins} coins", color::GREEN, p.name));
        if !self.webhook.is_empty() {
            let post = HttpRequest::post(&self.webhook).json(&format!("{{\"content\": {}}}", json_string(&line))).timeout_ms(10_000);
            match post.send() {
                Ok(number) => {
                    self.posts.insert(number, p.id);
                }
                Err(e) => flint_plugin::warn!("cannot post the payment: {e}"),
            }
        }
        Ok(format!("{}You paid {} {coins} coins (payment #{})", color::GREEN, payee.name, db::last_insert_id()))
    }

    /// What other plugins ask of an economy (the guide's "Ask another plugin"). `details` is
    /// `<player's uuid> <coins> <what for>`, or as much of it as the question takes.
    fn answer(&self, question: &str, details: &str) -> Result<String, String> {
        let mut words = details.splitn(3, ' ');
        let mut word = || words.next().unwrap_or_default();
        if question == "show" {
            return Ok(format!("{} coins", word()));
        }
        let player = server::player_by_uuid(word()).ok_or("That player is not online")?;
        let had = self.coins(&player)?;
        let coins = match question {
            "balance" => return Ok(had.to_string()),
            _ => word().parse::<i64>().ok().filter(|n| *n >= 0).ok_or("That is not a number of coins")?,
        };
        let now = if question == "give" { had.saturating_add(coins) } else { had - coins };
        if now < 0 {
            let what_for = Some(word()).filter(|w| !w.is_empty()).unwrap_or("that");
            return Err(format!("You do not have {coins} coins for {what_for}"));
        }
        db::execute("UPDATE accounts SET coins = ? WHERE uuid = ?", &[now.into(), player.uuid.as_str().into()])?;
        Ok(now.to_string())
    }

    fn top(&self) -> Result<Vec<String>, String> {
        let rows = db::query("SELECT name, coins FROM accounts ORDER BY coins DESC, name LIMIT 5", &[])?;
        Ok(rows
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| format!("{}{}. {}{} §f{}", color::GOLD, i + 1, color::YELLOW, r[0].as_str().unwrap_or("?"), r[1].as_i64().unwrap_or(0)))
            .collect())
    }

    fn history(&self, p: &Player) -> Result<Vec<String>, String> {
        let rows = db::query(
            "SELECT p.coins, a.name, b.name, p.payer = ?1 FROM payments p JOIN accounts a ON a.uuid = p.payer JOIN accounts b ON b.uuid = p.payee
             WHERE p.payer = ?1 OR p.payee = ?1 ORDER BY p.id DESC LIMIT 5",
            &[p.uuid.as_str().into()],
        )?;
        Ok(rows
            .rows
            .iter()
            .map(|r| {
                let coins = r[0].as_i64().unwrap_or(0);
                if r[3].as_i64() == Some(1) {
                    format!("§c-{coins} §7to {}", r[2].as_str().unwrap_or("?"))
                } else {
                    format!("§a+{coins} §7from {}", r[1].as_str().unwrap_or("?"))
                }
            })
            .collect())
    }
}

impl Plugin for Bank {
    fn info(info: PluginInfo) -> PluginInfo {
        info.offers("economy")
    }

    fn enable() -> Result<Self, String> {
        let config = config_text(CONFIG);
        let start = setting(&config, "start").and_then(|s| s.parse().ok()).unwrap_or(100);
        let webhook = setting(&config, "webhook").unwrap_or_default();
        db::batch(SCHEMA)?;
        if !webhook.is_empty() && !http::allowed(&webhook) {
            flint_plugin::warn!(
                "the server's owner has not allowed this plugin to reach {webhook}: payments are not posted until [plugins.network] in flint.toml lists its host"
            );
        }
        words::register("bank.balance", "how many coins the player has")?;
        words::register("bank.richest", "who has the most coins, and how many; {bank.richest:2} is the second")?;
        Command::new("bank").description("Your coins, payments and the richest players").usage("/bank [pay <player> <coins> | top | history]").register()?;
        Ok(Bank { start, webhook, posts: HashMap::new() })
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let answer: Result<Vec<String>, String> = match (sender.player(), words.as_slice()) {
            (_, ["top"]) => self.top(),
            (None, _) => Err("Only players have coins".into()),
            (Some(p), []) => self.coins(p).map(|c| vec![format!("{}You have {c} coins", color::GOLD)]),
            (Some(p), ["pay", to, amount]) => self.pay(p, to, amount).map(|l| vec![l]),
            (Some(p), ["history"]) => self.history(p).map(|l| if l.is_empty() { vec!["§7No payments yet".into()] } else { l }),
            _ => return Outcome::Cancel,
        };
        match answer {
            Ok(lines) => lines.iter().for_each(|l| server::reply(l)),
            Err(e) => server::reply(&format!("{}{e}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_ask(&mut self, _from: String, question: String, details: String) -> Reply {
        match question.as_str() {
            "balance" | "take" | "give" | "show" => self.answer(&question, &details).into(),
            _ => Reply::Pass,
        }
    }

    fn on_word(&mut self, word: String, detail: String, about: Option<Player>) -> Option<String> {
        if word == "bank.balance" {
            return self.coins(&about?).ok().map(|c| c.to_string());
        }
        let place = if detail.is_empty() { 1 } else { detail.parse::<i64>().ok().filter(|n| *n > 0)? };
        let found = db::query("SELECT name, coins FROM accounts ORDER BY coins DESC, name LIMIT 1 OFFSET ?", &[(place - 1).into()]).ok()?;
        let row = found.rows.first()?;
        Some(format!("{} ({})", row[0].as_str()?, row[1].as_i64()?))
    }

    fn on_http_response(&mut self, request: u32, response: Result<HttpResponse, String>) -> Outcome {
        let Some(payer) = self.posts.remove(&request) else { return Outcome::Allow };
        let note = match response {
            Ok(r) if r.ok() => format!("§7(The payment was posted: {})", r.status),
            Ok(r) => format!("§7(The web service refused the payment's post: {} {})", r.status, r.text().chars().take(80).collect::<String>()),
            Err(e) => format!("§7(The payment could not be posted: {e})"),
        };
        if let Some(p) = server::get_player(payer) {
            p.send_message(&note);
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Bank);
