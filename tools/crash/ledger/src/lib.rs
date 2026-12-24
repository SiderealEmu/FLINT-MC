//! `/ledger <n>`: note n everywhere a plugin can keep something. `/ledger`: what is there.
use flint_plugin::prelude::*;
use flint_plugin::storage;
struct L;
impl Plugin for L {
    fn enable() -> Result<Self, String> {
        Command::new("ledger").description("x").usage("/ledger [n]").register()?;
        db::batch("CREATE TABLE IF NOT EXISTS a (id INTEGER PRIMARY KEY, n INTEGER); CREATE TABLE IF NOT EXISTS log (n INTEGER PRIMARY KEY, junk TEXT);")?;
        Ok(L)
    }
    fn on_command(&mut self, _s: CommandSender, _c: String, args: Vec<String>) -> Outcome {
        let r = (|| -> Result<String, String> {
            if let Some(n) = args.first().and_then(|a| a.parse::<i64>().ok()) {
                storage::set("n", n)?;
                for i in 0..200 { storage::set(&format!("pad{i}"), format!("{n} {}", "x".repeat(200)))?; }
                db::transaction(|| {
                    for id in 0..2i64 { db::execute("INSERT INTO a VALUES (?, ?) ON CONFLICT (id) DO UPDATE SET n = excluded.n", &[id.into(), n.into()])?; }
                    db::execute("INSERT OR REPLACE INTO log VALUES (?, ?)", &[n.into(), "y".repeat(500).as_str().into()])?;
                    Ok(())
                })?;
                let count = (n % 64 + 1) as u8;
                stash::set("vault", 0, Some(&ItemStack::new("minecraft:stone", count)))?;
                stash::set("vault", 53, Some(&ItemStack::new("minecraft:dirt", count)))?;
                return Ok("ok".into());
            }
            let s: i64 = storage::get_as("n").unwrap_or(0);
            let pads = (0..200).filter(|i| s > 0 && storage::get(&format!("pad{i}")).is_none_or(|p| !p.starts_with(&format!("{s} ")))).count();
            let v = |q: &str| db::query_value(q, &[]).map(|v| v.and_then(|v| v.as_i64()).unwrap_or(0));
            let st: Vec<u8> = stash::items("vault")?.iter().map(|i| i.item.count).collect();
            Ok(format!("storage {s} pads {pads} db {} {} log {} {} stash {:?}", v("SELECT n FROM a WHERE id = 0")?, v("SELECT n FROM a WHERE id = 1")?, v("SELECT max(n) FROM log")?, v("SELECT count(*) FROM log")?, st))
        })();
        server::reply(&r.unwrap_or_else(|e| format!("ERROR {e}")));
        Outcome::Allow
    }
}
flint_plugin::export!(L);
