//! A database of a plugin's own: SQLite, one file per plugin, opened when the plugin
//! first uses it.
//!
//! Statements run on the game thread, so everything here keeps them short and contained:
//! a statement that outlasts the plugin timeout is interrupted, results and the file have
//! a size limit, and the statements that reach other files (`ATTACH`, `VACUUM INTO`) or
//! change how this one is kept are refused. The file lives outside the plugin's data
//! folder: the plugin can write any bytes it likes there, and SQLite should only ever
//! read a file SQLite wrote.

use super::db_log;
pub use super::db_log::settle;
use super::db_log::whole_file;
use rusqlite::config::DbConfig;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The rows of one query may be this big together (they are copied into the plugin).
pub const ROWS_MAX: usize = 4 << 20;
/// One statement's text, and one text or blob value.
const SQL_MAX: i32 = 1 << 20;
const VALUE_MAX: i32 = 8 << 20;
/// The folder inside the plugins folder that holds the databases. Its name is not one a
/// plugin's data folder can have.
pub const FOLDER: &str = "sqlite.databases";

/// Where the database of a plugin is.
pub fn file(plugins: &Path, id: &str) -> PathBuf {
    plugins.join(FOLDER).join(format!("{id}.sqlite"))
}

/// Put the logs that databases of these plugins left into their files. Nobody uses them now.
pub fn whole(plugins: &Path) {
    settle();
    for f in std::fs::read_dir(plugins.join(FOLDER)).into_iter().flatten().flatten() {
        if let Some(name) = f.file_name().to_str().and_then(|n| n.strip_suffix("-wal")) {
            whole_file(&f.path().with_file_name(name));
        }
    }
}

/// A value in a row or for a `?`.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

/// What a query found.
#[derive(Debug, Default, PartialEq)]
pub struct Rows {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

pub struct Database {
    conn: Connection,
    /// When the statement that is running has to be done (read by the progress handler).
    until: Arc<parking_lot::Mutex<Instant>>,
    budget: Duration,
    /// The plugin's call has to be over by then: a statement stops before it, so the
    /// plugin still has a moment to handle the error.
    call_end: Option<Instant>,
    max_mb: u32,
    /// A transaction was left open at the end of a call before: said once.
    warned: bool,
}

/// `PRAGMA`s a plugin may use whatever they are given: they look at the schema, check
/// the file, or set something that only matters to the plugin's own statements.
const PRAGMAS: &[&str] = &[
    "table_info",
    "table_xinfo",
    "table_list",
    "index_list",
    "index_info",
    "index_xinfo",
    "foreign_key_list",
    "foreign_key_check",
    "integrity_check",
    "quick_check",
    "user_version",
    "application_id",
    "foreign_keys",
    "defer_foreign_keys",
    "case_sensitive_like",
    "recursive_triggers",
    "optimize",
    "function_list",
    "collation_list",
    "compile_options",
];
/// `PRAGMA`s a plugin may read but not set.
const PRAGMAS_READ: &[&str] = &["page_count", "page_size", "freelist_count", "data_version", "encoding", "journal_mode", "synchronous", "auto_vacuum"];
/// Kinds of virtual table a plugin may make: text search and spatial indexes.
const MODULES: &[&str] = &["fts5", "fts4", "fts3", "rtree"];

fn guard(ctx: AuthContext<'_>) -> Authorization {
    let ok = match ctx.action {
        // Other files.
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => false,
        // Temporary tables live outside the file and its size limit.
        AuthAction::CreateTempTable { .. } | AuthAction::CreateTempIndex { .. } | AuthAction::CreateTempTrigger { .. } | AuthAction::CreateTempView { .. } => {
            false
        }
        AuthAction::Pragma { pragma_name, pragma_value } => {
            let name = pragma_name.to_ascii_lowercase();
            PRAGMAS.contains(&name.as_str()) || (pragma_value.is_none() && PRAGMAS_READ.contains(&name.as_str()))
        }
        AuthAction::CreateVtable { module_name, .. } | AuthAction::DropVtable { module_name, .. } => {
            MODULES.contains(&module_name.to_ascii_lowercase().as_str())
        }
        AuthAction::Function { function_name } => !function_name.eq_ignore_ascii_case("load_extension"),
        _ => true,
    };
    if ok { Authorization::Allow } else { Authorization::Deny }
}

impl Database {
    /// Open (or make) the database file. `max_mb`: how big it may grow; `budget`: how
    /// long one statement may run.
    pub fn open(file: &Path, max_mb: u32, budget: Duration) -> Result<Database, String> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot make the folder {}: {e}", dir.display()))?;
        }
        // No URI names (a name is a path and nothing else); one thread uses it at a time.
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let mut conn = Connection::open_with_flags(file, flags).map_err(|e| format!("cannot open the database {}: {e}", file.display()))?;
        let setup = |conn: &mut Connection| -> rusqlite::Result<Arc<parking_lot::Mutex<Instant>>> {
            // Only this server opens the file, but during a live update the next process
            // may start using it while the old one is finishing a statement: wait that
            // long at most, on the game thread.
            conn.busy_timeout(Duration::from_millis(100))?;
            // Write-ahead log: a commit appends to a file and is not flushed to the disk
            // one by one (the game thread never waits for a disk flush per write). A crash
            // of the server loses nothing; a power cut may lose the last commits, whole.
            conn.execute_batch(
                "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA cell_size_check=ON;",
            )?;
            // What is in the log goes into the file on a thread (`db_log`), not in the call that
            // happens to fill it, nor when it is closed: a plugin that starts anew goes on with it.
            conn.wal_hook(Some(db_log::watch(file.to_path_buf())))?;
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
            let page: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
            let pages = ((max_mb.max(1) as i64) << 20) / page.max(512);
            conn.execute_batch(&format!("PRAGMA max_page_count={pages};"))?;
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
            conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
            conn.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, SQL_MAX)?;
            conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, VALUE_MAX)?;
            conn.set_limit(Limit::SQLITE_LIMIT_WORKER_THREADS, 0)?;
            conn.set_prepared_statement_cache_capacity(64);
            conn.authorizer(Some(guard))?;
            let until = Arc::new(parking_lot::Mutex::new(Instant::now()));
            let seen = until.clone();
            conn.progress_handler(2000, Some(move || Instant::now() >= *seen.lock()))?;
            Ok(until)
        };
        let until = setup(&mut conn).map_err(|e| format!("cannot set up the database {}: {e}", file.display()))?;
        Ok(Database { conn, until, budget, call_end: None, max_mb, warned: false })
    }

    /// Make the file of a plugin that has none yet, and its log. Both are flushed to the disk
    /// several times for that.
    pub fn prepare(file: &Path, max_mb: u32) {
        // (When this does not go well, the plugin is told of it when it opens it.)
        if !file.exists()
            && let Ok(mut db) = Database::open(file, max_mb, Duration::from_secs(5))
        {
            // (A log begins with the first thing that is written.)
            let _ = db.batch("PRAGMA user_version=0");
        }
    }

    /// Close it with everything in the one file, however long that takes: the server stops.
    pub fn finish(self) {
        let _ = self.conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false);
    }

    /// What was written so far is to be on the disk soon: the world is being saved, and a power
    /// cut must not leave the one without the other.
    pub fn firm_up(&self) {
        if let Some(file) = self.conn.path() {
            crate::files::firm_up(Path::new(&format!("{file}-wal")));
        }
    }

    /// The game does not wait for this one: let it wait for the others that write.
    pub fn wait_longer(&self) {
        let _ = self.conn.busy_timeout(Duration::from_secs(5));
    }

    /// The statements from now on belong to a call that has to be over by `until`.
    pub fn set_call_end(&mut self, until: Instant) {
        self.call_end = Some(until);
    }

    /// The clock for the statement about to run.
    fn start(&self) {
        let mut until = Instant::now() + self.budget;
        if let Some(end) = self.call_end {
            until = until.min(end);
        }
        *self.until.lock() = until;
    }

    fn explain(&self, e: rusqlite::Error) -> String {
        let text = e.to_string();
        match &e {
            rusqlite::Error::SqliteFailure(f, _) => match f.code {
                rusqlite::ErrorCode::OperationInterrupted => {
                    format!("the statement ran too long and was stopped (a plugin's call may take {} ms in all)", self.budget.as_millis())
                }
                rusqlite::ErrorCode::DiskFull => format!("{text} (a plugin's database may hold {} MB here: database_max_mb in flint.toml)", self.max_mb),
                rusqlite::ErrorCode::AuthorizationForStatementDenied => {
                    format!("{text} (ATTACH, VACUUM, temporary tables and the PRAGMAs that change how the file is kept are not available to plugins)")
                }
                _ => text,
            },
            rusqlite::Error::SqlInputError { error, .. } if error.code == rusqlite::ErrorCode::AuthorizationForStatementDenied => {
                format!("{text} (ATTACH, VACUUM, temporary tables and the PRAGMAs that change how the file is kept are not available to plugins)")
            }
            _ => text,
        }
    }

    fn bind(stmt: &mut rusqlite::Statement<'_>, params: &[Value]) -> Result<(), String> {
        let want = stmt.parameter_count();
        if want != params.len() {
            return Err(format!("the statement has {want} placeholder(s) but {} value(s) were given", params.len()));
        }
        for (i, v) in params.iter().enumerate() {
            let r = match v {
                Value::Null => stmt.raw_bind_parameter(i + 1, rusqlite::types::Null),
                Value::Integer(n) => stmt.raw_bind_parameter(i + 1, n),
                Value::Real(f) => stmt.raw_bind_parameter(i + 1, f),
                Value::Text(s) => stmt.raw_bind_parameter(i + 1, s.as_str()),
                Value::Blob(b) => stmt.raw_bind_parameter(i + 1, b.as_slice()),
            };
            r.map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Run one statement; how many rows it changed. Rows it returns are dropped.
    pub fn execute(&mut self, sql: &str, params: &[Value]) -> Result<u64, String> {
        self.start();
        let before = self.conn.total_changes();
        let r = (|| -> Result<(), String> {
            let mut stmt = self.conn.prepare_cached(sql).map_err(|e| self.explain(e))?;
            Self::bind(&mut stmt, params)?;
            let mut rows = stmt.raw_query();
            while rows.next().map_err(|e| self.explain(e))?.is_some() {}
            Ok(())
        })();
        r.map(|_| self.conn.total_changes() - before)
    }

    /// Run one statement and collect its rows.
    pub fn query(&mut self, sql: &str, params: &[Value]) -> Result<Rows, String> {
        self.start();
        let mut stmt = self.conn.prepare_cached(sql).map_err(|e| self.explain(e))?;
        Self::bind(&mut stmt, params)?;
        let columns: Vec<String> = stmt.column_names().map(str::to_string).collect();
        let width = columns.len();
        let mut out = Rows { columns, rows: Vec::new() };
        let mut size = 0usize;
        let mut rows = stmt.raw_query();
        while let Some(row) = rows.next().map_err(|e| self.explain(e))? {
            let mut one = Vec::with_capacity(width);
            for i in 0..width {
                let v = match row.get_ref(i).map_err(|e| e.to_string())? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => Value::Integer(n),
                    ValueRef::Real(f) => Value::Real(f),
                    ValueRef::Text(t) => Value::Text(String::from_utf8_lossy(t).into_owned()),
                    ValueRef::Blob(b) => Value::Blob(b.to_vec()),
                };
                size += 16
                    + match &v {
                        Value::Text(t) => t.len(),
                        Value::Blob(b) => b.len(),
                        _ => 0,
                    };
                one.push(v);
            }
            if size > ROWS_MAX {
                return Err(format!("the result is bigger than {} MiB: ask for fewer rows (LIMIT) or columns", ROWS_MAX >> 20));
            }
            out.rows.push(one);
        }
        Ok(out)
    }

    /// Run several statements separated by `;`, without values.
    pub fn batch(&mut self, sql: &str) -> Result<(), String> {
        self.start();
        self.conn.execute_batch(sql).map_err(|e| self.explain(e))
    }

    pub fn last_insert_id(&self) -> i64 {
        self.conn.last_insert_rowid()
    }

    /// The plugin's call is over: a transaction it left open is undone (it would
    /// otherwise hold the file's write lock for good, and a plugin that stopped half-way
    /// would leave half its work). Returns whether there was one, the first time.
    pub fn end_call(&mut self) -> bool {
        if self.conn.is_autocommit() {
            return false;
        }
        self.start();
        if let Err(e) = self.conn.execute_batch("ROLLBACK") {
            log::warn!("plugin database: cannot roll back: {e}");
        }
        !std::mem::replace(&mut self.warned, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("flint-plugin-db-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// A 1 MB database in a folder of its own. Its time budget is one no test runs out of,
    /// even on a busy machine; the test of the budget sets its own.
    fn open(name: &str) -> (Database, std::path::PathBuf) {
        let dir = temp(name);
        let db = Database::open(&dir.join(FOLDER).join("shop.sqlite"), 1, Duration::from_secs(120)).expect("opens");
        (db, dir)
    }

    fn int(n: i64) -> Value {
        Value::Integer(n)
    }
    fn text(s: &str) -> Value {
        Value::Text(s.into())
    }

    #[test]
    fn tables_rows_and_values_of_every_kind() {
        let (mut db, dir) = open("basics");
        db.batch("CREATE TABLE accounts (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, coins INTEGER NOT NULL DEFAULT 0, rate REAL, skin BLOB); CREATE INDEX by_coins ON accounts (coins);").unwrap();
        assert_eq!(
            db.execute(
                "INSERT INTO accounts (name, coins, rate, skin) VALUES (?, ?, ?, ?)",
                &[text("Alex"), int(50), Value::Real(1.5), Value::Blob(vec![1, 2, 3])]
            ),
            Ok(1)
        );
        assert_eq!(db.last_insert_id(), 1);
        assert_eq!(db.execute("INSERT INTO accounts (name, coins) VALUES (?, ?), (?, ?)", &[text("Steve"), int(7), text("Zoé"), int(900)]), Ok(2));
        assert_eq!(db.last_insert_id(), 3);
        assert_eq!(db.execute("UPDATE accounts SET coins = coins + ? WHERE coins < ?", &[int(10), int(100)]), Ok(2));
        let rows = db.query("SELECT name, coins, rate, skin FROM accounts ORDER BY coins DESC", &[]).unwrap();
        assert_eq!(rows.columns, ["name", "coins", "rate", "skin"]);
        assert_eq!(
            rows.rows,
            vec![
                vec![text("Zoé"), int(900), Value::Null, Value::Null],
                vec![text("Alex"), int(60), Value::Real(1.5), Value::Blob(vec![1, 2, 3])],
                vec![text("Steve"), int(17), Value::Null, Value::Null],
            ]
        );
        // A change that hands rows back works through either call.
        let back = db.query("UPDATE accounts SET coins = 0 WHERE name = ? RETURNING id, coins", &[text("Steve")]).unwrap();
        assert_eq!(back.rows, vec![vec![int(2), int(0)]]);
        assert_eq!(db.execute("DELETE FROM accounts WHERE name = ? RETURNING id", &[text("Steve")]), Ok(1));
        // Mistakes come back as errors, and the database goes on.
        assert!(db.execute("INSERT INTO accounts (name) VALUES (?)", &[text("Alex")]).unwrap_err().contains("UNIQUE"));
        assert!(db.execute("INSERT INTO accounts (name) VALUES (?)", &[]).unwrap_err().contains("1 placeholder(s) but 0 value(s)"));
        let e = db.query("SELECT missing FROM nowhere", &[]).unwrap_err();
        assert!(e.contains("no such table"), "{e}");
        assert_eq!(db.query("SELECT count(*) FROM accounts", &[]).unwrap().rows, vec![vec![int(2)]]);
        drop(db);

        // It is all there when the plugin starts again.
        let mut db = Database::open(&dir.join(FOLDER).join("shop.sqlite"), 1, Duration::from_millis(300)).unwrap();
        assert_eq!(db.query("SELECT name FROM accounts ORDER BY id", &[]).unwrap().rows, vec![vec![text("Alex")], vec![text("Zoé")]]);
        assert_eq!(db.query("PRAGMA journal_mode", &[]).unwrap().rows, vec![vec![text("wal")]]);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_transaction_left_open_is_undone_when_the_call_ends() {
        let (mut db, dir) = open("txn");
        db.batch("CREATE TABLE t (n INTEGER)").unwrap();
        assert!(!db.end_call());
        // Begun and committed: stays.
        db.execute("BEGIN", &[]).unwrap();
        db.execute("INSERT INTO t VALUES (1)", &[]).unwrap();
        db.execute("COMMIT", &[]).unwrap();
        assert!(!db.end_call());
        // Begun and never finished: gone, and said once.
        db.execute("BEGIN", &[]).unwrap();
        db.execute("INSERT INTO t VALUES (2)", &[]).unwrap();
        assert!(db.end_call());
        db.execute("BEGIN", &[]).unwrap();
        db.execute("INSERT INTO t VALUES (3)", &[]).unwrap();
        assert!(!db.end_call(), "the warning is for the first time only");
        assert_eq!(db.query("SELECT n FROM t", &[]).unwrap().rows, vec![vec![int(1)]]);
        // Rolled back by the plugin itself.
        db.execute("BEGIN", &[]).unwrap();
        db.execute("DELETE FROM t", &[]).unwrap();
        db.execute("ROLLBACK", &[]).unwrap();
        assert_eq!(db.query("SELECT count(*) FROM t", &[]).unwrap().rows, vec![vec![int(1)]]);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nothing_reaches_another_file() {
        let (mut db, dir) = open("contained");
        db.batch("CREATE TABLE t (n INTEGER); INSERT INTO t VALUES (1);").unwrap();
        let other = dir.join("other.sqlite");
        let stolen = dir.join("copy.sqlite");
        for sql in [
            format!("ATTACH DATABASE '{}' AS other", other.display()),
            format!("VACUUM INTO '{}'", stolen.display()),
            "ATTACH DATABASE ':memory:' AS mem".to_string(),
            "CREATE TEMP TABLE scratch (n INTEGER)".to_string(),
            "PRAGMA max_page_count = 1000000".to_string(),
            "PRAGMA journal_mode = DELETE".to_string(),
            "PRAGMA writable_schema = ON".to_string(),
            "PRAGMA database_list".to_string(),
            "PRAGMA temp_store_directory = '/tmp'".to_string(),
            "SELECT load_extension('/tmp/evil.so')".to_string(),
            "CREATE VIRTUAL TABLE pages USING dbstat".to_string(),
        ] {
            let e = db.batch(&sql).expect_err(&sql);
            assert!(e.contains("not auth") || e.contains("authorization denied") || e.contains("too many attached") || e.contains("no such"), "{sql}: {e}");
            assert!(db.query(&sql, &[]).is_err(), "{sql}");
        }
        assert!(!other.exists() && !stolen.exists());
        // A plain VACUUM goes through a second database too (and would rewrite the whole
        // file on the game thread): refused as well.
        assert!(db.batch("VACUUM").unwrap_err().contains("authorization denied"));
        // What a plugin has a use for still works.
        db.batch("PRAGMA user_version = 3; PRAGMA foreign_keys = ON;").unwrap();
        assert_eq!(db.query("PRAGMA user_version", &[]).unwrap().rows, vec![vec![int(3)]]);
        assert_eq!(db.query("PRAGMA table_info(t)", &[]).unwrap().rows.len(), 1);
        assert_eq!(db.query("PRAGMA page_size", &[]).unwrap().rows.len(), 1);
        db.batch("CREATE VIRTUAL TABLE notes USING fts5(body); INSERT INTO notes VALUES ('the quick brown fox');").unwrap();
        assert_eq!(db.query("SELECT body FROM notes WHERE notes MATCH 'quick'", &[]).unwrap().rows.len(), 1);
        assert_eq!(db.query("SELECT json_extract('{\"a\": 5}', '$.a')", &[]).unwrap().rows, vec![vec![int(5)]]);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What is written goes into the file beside the game, while the database is in use too, and
    /// its log does not grow without end.
    #[test]
    fn the_log_goes_into_the_file_by_itself() {
        let dir = temp("log");
        let path = file(&dir, "shop");
        let size = |end: &str| std::fs::metadata(format!("{}{end}", path.display())).map_or(0, |m| m.len());
        Database::prepare(&path, 64);
        assert!(size("") > 0 && size("-wal") > 0, "there is a log to go on with");
        let mut db = Database::open(&path, 64, Duration::from_secs(120)).unwrap();
        db.batch("CREATE TABLE pictures (id INTEGER PRIMARY KEY, picture BLOB)").unwrap();
        let mut most = 0;
        for i in 0..160 {
            let picture = Value::Blob(vec![i as u8; 200_000]);
            assert_eq!(db.execute("INSERT INTO pictures (id, picture) VALUES (?, ?)", &[int(i), picture]), Ok(1));
            // (Now and then the thread is as fast as the disk.)
            if i % 10 == 9 {
                settle();
            }
            most = most.max(size("-wal"));
        }
        assert!(size("") > 24 << 20, "{}", size(""));
        assert!((4 << 20..16 << 20).contains(&most), "{most}");
        // Closed, it leaves its log to the next one.
        drop(db);
        assert!(size("-wal") > 0);
        let mut db = Database::open(&path, 64, Duration::from_secs(120)).unwrap();
        assert_eq!(db.execute("UPDATE pictures SET picture = NULL WHERE id = ?", &[int(3)]), Ok(1));
        assert_eq!(db.query("SELECT count(*), count(picture) FROM pictures", &[]).unwrap().rows, [[int(160), int(159)]]);
        drop(db);
        whole(&dir);
        assert_eq!(size("-wal"), 0, "all in one file");
        let mut db = Database::open(&path, 64, Duration::from_secs(120)).unwrap();
        db.batch("DELETE FROM pictures WHERE id > 10").unwrap();
        db.finish();
        assert_eq!(size("-wal"), 0, "and at once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_runaway_statement_is_stopped_and_sizes_are_limited() {
        let (db, dir) = open("limits");
        drop(db);
        // Counting for ever: stopped when the budget (300 ms here) is used up. (How long that
        // took is not checked: a test runner with every core busy may keep the thread
        // waiting far longer. The answer shows that the budget stopped it.)
        let file = dir.join(FOLDER).join("shop.sqlite");
        let mut db = Database::open(&file, 1, Duration::from_millis(300)).unwrap();
        let e = db.query("WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c) SELECT count(*) FROM c", &[]).unwrap_err();
        assert!(e.contains("ran too long") && e.contains("300 ms"), "{e}");
        // The size checks below are not about time: back to the generous budget.
        drop(db);
        let mut db = Database::open(&file, 1, Duration::from_secs(120)).unwrap();
        // A result too big to hand to a plugin.
        let e = db.query("WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c LIMIT 100000) SELECT n, printf('%0100d', n) FROM c", &[]).unwrap_err();
        assert!(e.contains("bigger than 4 MiB"), "{e}");
        // The file may grow to 1 MB in this test, then writes fail and what is there stays.
        db.batch("CREATE TABLE big (data BLOB)").unwrap();
        let mut full = None;
        for _ in 0..40 {
            if let Err(e) = db.execute("INSERT INTO big VALUES (zeroblob(100000))", &[]) {
                full = Some(e);
                break;
            }
        }
        let e = full.expect("the size limit is reached");
        assert!(e.contains("full") && e.contains("database_max_mb"), "{e}");
        let kept = db.query("SELECT count(*) FROM big", &[]).unwrap().rows[0][0].clone();
        assert!(matches!(kept, Value::Integer(n) if (5..=10).contains(&n)), "{kept:?}");
        // The database still works after all that.
        assert_eq!(db.execute("DELETE FROM big", &[]).map(|n| n > 0), Ok(true));
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }
}
