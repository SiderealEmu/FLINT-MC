# Data, other plugins and the network

*A chapter of the [guide to Flint's plugins](../README.md).*

## A database

Every plugin has a SQL database of its own (SQLite), made the first time it is used:
tables, indexes, joins, transactions, full-text search (`fts5`) and JSON functions, for
data that is too big or too connected for the key-value store, such as an economy, land
claims or a log of who did what. Nothing is installed: SQLite is built into Flint.

<!-- code: let x: f64; let y: f64; let z: f64; let payer: &str; let payee: &str -->
```rust
use flint_plugin::prelude::*;

db::batch("CREATE TABLE IF NOT EXISTS homes (player TEXT PRIMARY KEY, x REAL, y REAL, z REAL)")?;
db::execute("INSERT OR REPLACE INTO homes VALUES (?, ?, ?, ?)", &[p.uuid.as_str().into(), x.into(), y.into(), z.into()])?;
let rows = db::query("SELECT x, y, z FROM homes WHERE player = ?", &[p.uuid.as_str().into()])?;
if let Some(row) = rows.rows.first() {
    let x = row[0].as_f64();
}
// Both changes or neither: an `Err` from the closure undoes them.
db::transaction(|| {
    db::execute("UPDATE accounts SET coins = coins - 10 WHERE uuid = ?", &[payer.into()])?;
    db::execute("UPDATE accounts SET coins = coins + 10 WHERE uuid = ?", &[payee.into()])?;
    Ok(())
})?;
```

- `db::execute` runs one statement that changes something and says how many rows it
  changed; `db::query` returns `DbRows` (`columns`, and `rows` of `DbValue`s:
  `Null`, `Integer`, `Real`, `Text`, `Blob`); `db::query_value` gives just the first
  value; `db::batch` runs several statements without values (a schema, a migration);
  `db::last_insert_id` gives the row id of the last insert. Values for `?` come from
  most Rust values with `.into()` (numbers, `&str`, `String`, `bool`, bytes, `Option`).
- Statements always take values through `?`: never paste player text into SQL.
- Statements run at once on the game thread, so keep them small and indexed. One that
  runs out of the plugin's `timeout_ms` is stopped with an error, a little before the
  plugin itself would be.
- A write is safe from a server crash as soon as the call returns; after a power cut the
  last few may be missing, but never half of one. A transaction the plugin leaves open
  when its event returns is rolled back. Flint moves what was written into the file beside the
  game, so a slow disk does not hold the game up.
- The database may grow to `database_max_mb` (256 MB unless the owner changes it). A query
  that returns more than 4 MiB of rows fails: ask for fewer with `LIMIT`.
- Flint keeps the file in `plugins/sqlite.databases/<id>.sqlite`, outside the plugin's
  own folder, and no other plugin can open it. `ATTACH`, `VACUUM`, temporary tables,
  loading extensions and the `PRAGMA`s that change how the file is kept are refused;
  `user_version`, `foreign_keys`, `table_info` and the other everyday `PRAGMA`s work.

## Asking another plugin

Plugins offer each other services without sharing code. One asks:

```rust
match server::ask("economy", "take", &format!("{} 30 a new sign", player.uuid))? {
    Some(left) => player.send_message(&format!("Paid. You have {left} coins left.")),
    None => { /* nobody here knows that question */ }
}
```

and the other one answers, while the first one waits:

<!-- code: impl Shown { fn balance(&self, who: &str) -> Result<String, String> { any() } } -->
```rust
fn on_ask(&mut self, from: String, question: String, details: String) -> Reply {
    match question.as_str() {
        "balance" => self.balance(&details).into(), // a Result<String, String> is an answer
        _ => Reply::Pass,                           // not mine
    }
}
```

- `who` is a plugin's id, or something it `offers` (above). If several offer it, they are asked in
  the order they started until one answers.
- `Ok(Some(answer))`: it was answered. `Ok(None)`: nobody by that name runs here or knows the
  question (say [`needs`](../README.md#plugins-that-go-together) if you cannot do without the other one).
  `Err(why)`: it refused (`Reply::Refuse`).
- Questions, details and answers are text, up to 1 MiB each: words, numbers or JSON, as the two
  agree. Say in your plugin's own guide which questions it answers.
- Nothing else happens in the game until the answer is there, so answer from what you know. The
  time an answer takes counts for the one who answers, not for the one who waits.
- The one who is asked may ask others, four deep. A plugin that is busy cannot be asked: if A asks
  B, B cannot ask A back meanwhile, and gets an error.
- `publish(topic, payload)` is for news that is nobody's in particular: every other plugin hears
  it in `on_message` a moment later, and nobody answers.

Plugins that offer the same thing should answer the same questions. For **`economy`** these are
the ones the [`bank`](../examples/bank/src/lib.rs) answers. Amounts are whole numbers:

| Question | Details | Answer |
| --- | --- | --- |
| `balance` | `<uuid>` | how much the player can spend |
| `take` | `<uuid> <amount> <what for>` | how much is left; refused if they have too little |
| `give` | `<uuid> <amount> <what for>` | how much they have now |
| `hold` | `<uuid> <amount> <what for>` | sets coins aside until you `take` them for good: how much the player can spend meanwhile |
| `release` | `<uuid>` | lets go of all that you had set aside for the player: how much they can spend now |
| `show` | `<amount>` | the amount in words for players, such as `30 coins` |

### When another plugin stops

A plugin can be started anew [while yours goes on](../README.md#one-plugin-starts-anew-the-others-go-on). If yours says
that it `needs` or `can_use` the other one, it is started anew with it, and there is nothing to do: do in
`enable` what you have to do with the other one. It is different the other way round, for a plugin that
others tell something it keeps, such as the jobs, shops or map marks they want there. It goes on, and
hears of it in time to let go of what is not so any more:

<!-- code: struct Shop { owner: String }; self.shops: Vec<Shop> -->
```rust
fn on_plugin_stop(&mut self, id: String, why: PluginEnd) -> Outcome {
    self.shops.retain(|shop| shop.owner != id);
    Outcome::Allow
}
```

`why` says whether it `Restarts` (then it can tell you all of it again, right after this), is `Gone`
(switched off, or its file was taken away), or `Failed` by a mistake of its own (then it may be back
[a little later](../README.md#limits-and-the-sandbox), and plugins that need it start again with it). The example
[`bank`](../examples/bank/src/lib.rs) gives players back what a plugin had set aside for something
that will not come now, such as bread that is still in the bakery's oven.

## Web requests

A plugin cannot open connections itself. It can ask Flint to make a web request (HTTP or
HTTPS) or to open a [web socket](#web-sockets) or a [TCP line](#tcp-lines), and only to hosts
the server's owner listed for that plugin in `flint.toml`:

```toml
[plugins.network]
bank = ["discord.com"]                  # this plugin id may reach discord.com (port 443/80)
stats = ["api.example.org:8443", "*.example.net"]
"*" = ["status.example.com"]            # every plugin
```

Without a line for it, every request a plugin makes is refused before it leaves, so a
plugin that needs the network should say in its description which hosts to allow. A
plain host allows the scheme's usual port only; `host:8080`, `host:*` and
`*.example.org` (the hosts under that name, not the name itself) work too. A pattern with
`*` never reaches the server's own machine or its local network, even through a name
that points there: to allow one of those, write the host out in full.

```rust
let number = HttpRequest::post("https://discord.com/api/webhooks/…")
    .json(r#"{"content": "The server is up"}"#)
    .timeout_ms(5000)
    .send()?;

fn on_http_response(&mut self, request: u32, response: Result<HttpResponse, String>) -> Outcome {
    match response {
        Ok(r) if r.ok() => info!("posted: {}", r.text()),
        Ok(r) => warn!("refused: {} {}", r.status, r.text()),
        Err(e) => warn!("no answer: {e}"),
    }
    Outcome::Allow
}
```

- A request travels in the background while the game goes on; its answer comes to
  `on_http_response` with the number `send` returned, also while nobody is online. In a
  [task](events.md#later-and-waiting-for-an-answer), `tasks::fetch(request).await?` is the answer.
  An error status (404, 500) is still an answer; `Err` means there is none (the host
  could not be reached, it took too long, the answer was too big).
- `GET`, `POST`, `PUT`, `PATCH`, `DELETE` and `HEAD`, any headers but the few Flint
  sets itself (`Host`, `Content-Length` and the like), a body of up to 1 MiB, a timeout
  of up to 60 seconds (10 unless set), at most 8 requests under way per plugin, answers
  of up to 4 MiB. Redirects are not followed: a redirect comes back as the answer it is,
  with its `location` header, and following it is a new request that is checked again.
- `http::allowed(url)` says whether the owner allowed an address, so a plugin can warn
  about a missing line when it starts instead of when it first needs the network.
- Requests leave with the user agent `Flint-plugin/<id>`, and through the proxy the
  server's environment names (`HTTPS_PROXY`), if any.

## A web site

A plugin can show web pages: a map of the world, a shop, statistics. The server answers
the browsers itself, away from the game, with pages the plugin set and files from its
folder; a visitor never makes the plugin run. It listens only where the owner says so:

```toml
[plugins.web]
atlas = "0.0.0.0:8123"        # this plugin's site, for everyone who can reach port 8123
```

<!-- code: let json: String -->
```rust
server::web_page("/", "text/html; charset=utf-8", Some(include_bytes!("index.html")))?;
server::web_folder("/tiles", "web/tiles")?;       // plugins/atlas/web/tiles/a.png is /tiles/a.png
server::web_page("/live.json", "application/json", Some(json.as_bytes()))?;      // again whenever it changes
if server::web_address().is_none() {
    warn!("give the site an address: [plugins.web] atlas = \"0.0.0.0:8123\" in flint.toml");
}
```

- A page comes before a file at the same path. `None` as its text takes it away, and all
  of it goes when the plugin stops. Pages hold 16 MiB in all (files as much as you like),
  and text is sent compressed.
- Paths have letters, digits and `-_.~+@,=` between slashes. Files whose name starts with
  a dot are not shown, nor anything outside the folder.
- Browsers ask again each time and are told when nothing changed, so changes show at once
  and cost little otherwise.
- `GET` and `HEAD` only: a page cannot send anything to the plugin. There is no
  encryption either; for `https` the owner puts a web server such as Caddy or nginx in
  front and gives the plugin `127.0.0.1:8123`.
- Everyone who can reach the address can read all of it, so leave out what is not theirs
  to know.

## Web sockets

A web socket is a line that stays open and carries messages both ways: what a chat bot
listens to, a panel that shows what happens as it happens, a link between two servers.

<!-- code: self.line: WebSocket -->
```rust
fn enable() -> Result<Self, String> {
    Ok(Link { line: WebSocket::open("wss://chat.example.org/room")? })
}

fn on_socket(&mut self, socket: WebSocket, event: SocketEvent) -> Outcome {
    match event {
        SocketEvent::Open => { let _ = socket.send("hello"); }
        SocketEvent::Message(SocketMessage::Text(words)) => server::broadcast(&words),
        SocketEvent::Message(SocketMessage::Data(bytes)) => info!("{} bytes", bytes.len()),
        SocketEvent::Closed(end) => {
            info!("closed: {} {}", end.code, end.reason);
            server::schedule(20 * 10, 0); // try again in ten seconds, in `on_timer`
        }
    }
    Outcome::Allow
}
```

- It may go where the plugin's web requests may go (`[plugins.network]`), to `wss://`
  addresses (port 443 unless given) and `ws://` ones (80, not encrypted). `open_with` sends
  headers of your own along, such as `Authorization`.
- `open` returns at once and the line is built in the background. `on_socket` tells when it is
  open and, as the last thing, when it is over: also if nobody answered, with code 1006 and
  why in `reason`. What you `send` before it is open goes out then.
- Messages are text or data, up to 1 MiB each out and 4 MiB in. Up to 256 may wait to go out;
  after that `send` fails. If your plugin is slower than the other side, the other side waits.
- `close` says goodbye once everything is out. A service's own codes (4000 and up) come in
  `end.code`; `server::socket_close` sends one.
- Flint keeps a quiet line alive and notices when it is dead (it asks for a sign of life every
  30 seconds). It does not open a line again by itself: wait a while first, and longer
  each time, or a service that is down is flooded when it comes back.
- A plugin has at most 4 sockets. They close when it stops, also for `/plugins reload` and a live
  update of the server; `enable` opens them again. Sockets do not go through `HTTPS_PROXY`.

The [`bridge`](../examples/bridge/src/lib.rs) example links the chat with any such service.

## TCP lines

For protocols that are neither: the database of a network, the console of another server, a
program of your own beside this one. A plugin calls services, and listens on ports for whoever
calls it. The server's owner allows both, host by host and port by port:

```toml
[plugins.network]
votes = ["listen 8192"]                       # it may listen on this port of the server's machine
panel = ["listen 127.0.0.1:9000"]             # the same for programs on this machine only
ranks = ["db.example.org:3306"]               # it may call this port of this host
```

<!-- code: self.db: TcpLine; self.inboxes: HashMap<TcpLine, TcpInbox> -->
```rust
fn enable() -> Result<Self, String> {
    tcp::listen(9000)?;                                   // `tcp::stop_listening(9000)`
    let db = TcpLine::connect("db.example.org", 3306)?;   // `connect_tls`: encrypted
    Ok(Panel { db, inboxes: HashMap::new() })
}

fn on_tcp(&mut self, line: TcpLine, event: TcpEvent) -> Outcome {
    match event {
        TcpEvent::Open => info!("the database is there"),
        TcpEvent::Caller(who) => {
            info!("{} calls port {}", who.address, who.port);
            self.inboxes.insert(line, TcpInbox::default());
            let _ = line.send("who is there?\n");
        }
        TcpEvent::Data(bytes) => {
            let inbox = self.inboxes.entry(line).or_default();
            inbox.push(&bytes);
            while let Some(words) = inbox.line() {
                let _ = line.send(format!("you said {words}\n"));
            }
        }
        TcpEvent::Closed(why) => { self.inboxes.remove(&line); }
    }
    Outcome::Allow
}
```

- TCP keeps the order of bytes, but knows no messages: one can come in two pieces, or two in
  one. A `TcpInbox` puts them together: `push` what comes, then ask it for a whole `line()` of
  text, or `take(n)` bytes once they are all there.
- `connect` returns at once. `on_tcp` tells when the line is through and, as the last thing,
  why it is over: also if nobody answered. What you `send` before it is through goes out then,
  and `close` hangs up once everything is out.
- **Whoever can reach the machine can call a port.** Believe nobody who does not prove who they
  are, put no name that came through a line into a command, and do not let an inbox grow for ever.
  A port on `127.0.0.1` can be called by programs on the same machine only; use it when that is
  enough.
- At most 4 ports and 64 lines a plugin, callers included. When they are all taken and somebody
  else calls, the caller who was quiet for the longest is hung up on. At most 1 MiB goes out at a
  time, and up to 256 pieces may wait. If your plugin is slower than the other side, the other
  side waits.
- `tcp::allowed(host, port)` says whether the owner allowed a host. `listen` fails when the port
  is not allowed or something else has it, and says so in words for the owner.
- Lines and ports close when the plugin stops, also for `/plugins reload` and a live update of the
  server; `enable` opens them again.

The [`votes`](../examples/votes/src/lib.rs) example listens for the lists of servers that tell of
players' votes, and rewards them.
