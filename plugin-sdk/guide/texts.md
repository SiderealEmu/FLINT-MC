# Commands and texts

*A chapter of the [guide to Flint's plugins](../README.md).*

## Commands with parts

A command that says how it is written is shown, completed and checked by the game, on both
editions, before the plugin hears of it:

<!-- code: struct Warps; impl Plugin for Warps { fn enable() -> Result<Self, String> { any() } }
impl Warps { fn place(&self, name: &str) -> Option<Location> { any() } } -->
```rust
Command::new("warp")
    .description("Go to a place by its name")
    .form([part::name("name", "places")])
    .form([part::name("name", "places"), part::players("who")])
    .run(|me: &mut Warps, call| {
        let place = me.place(call.text("name").unwrap_or_default()).ok_or("There is no such warp")?;
        let who = if call.has("who") { call.players("who") } else { vec![call.me()?.clone()] };
        for p in &who { p.teleport(place); }
        server::reply(&format!("{} on the way", who.len()));
        Ok(())
    })?;
```

An error is told in red to whoever typed it, and the command counts as failed. `call.me()` is the player
who typed it, or such an error for the console and command blocks. `call.sender`, `call.command` (the name
that was typed, which may be an alias) and `call.args` (the words) are there too.

What asks something back or takes its time is a [task](events.md#later-and-waiting-for-an-answer). It has the call for itself, and
borrows the plugin when it needs it:

<!-- code: struct Homes; impl Plugin for Homes { fn enable() -> Result<Self, String> { any() } }
impl Homes { fn forget(&mut self, uuid: &str) {} } -->
```rust
async fn forget_home(call: Call) -> Result<(), String> {
    let player = call.me()?;
    if tasks::ask(player, &Form::confirm("Your home", "Forget where it is?", "Yes", "No")).await? == FormResponse::Confirmed(true) {
        tasks::with(|me: &mut Homes| me.forget(&player.uuid));
        call.reply("It is forgotten");
    }
    Ok(())
}

Command::new("forget-home").description("Forget where your home is").task(forget_home)?;
```

`call.reply` and `call.refuse`, and the error at the end, reach whoever typed the command also after a wait. A command that is added
with `register()` comes to the plugin's `on_command`, where `Command::given()` has the parts.

Each `form` is one way to write it, made of parts that each have a name of their own, words included.
`form([])` is the command alone. A line that fits no form is refused with the game's own words ("Expected
whole number") and never reaches the plugin.

| Part | Typed | `call.` |
| --- | --- | --- |
| `word("give")` | this very word | `has("give")` |
| `choice("colour", &["red", "blue"])` | one of these words | `text` |
| `yes_no("on")` | `true`, `false` | `yes_no` |
| `whole("count", 1..=64)`, `number("chance", 0.0..=1.0)` | a number between the two | `whole`, `number` |
| `time("for")` | `90s`, `2d`, `40` (ticks) | `whole`, in ticks |
| `player("to")`, `players("who")` | a name, `@p`, `@a[level=5..]` | `player`, `players` |
| `entity("what")`, `entities("which")` | the same, and `@e[type=cow]` | `entity`, `entities` |
| `position("where")`, `block_position("at")` | `10 64 -3.5`, `~ ~1 ~`, `^ ^ ^5` | `position`, `block_position` |
| `item("item")`, `block("block")` | `diamond`, `gems:ruby`, `oak_stairs[facing=east]` | `item`, `block` |
| `dimension("world")` | `the_nether`, `arenas:plots` | `dimension` |
| `name("warp", "places")` | a word or `"several words"`, completed from a list of yours | `text` |
| `text("title")`, `rest("reason")` | a word or `"several words"`; everything to the end of the line | `text` |

- **Players who are not here** are no answer to `player`: the game says so by itself. A plugin that
  wants the names of people who are away takes `text` or `name`. Selectors such as `@a` are for
  operators of level 2 and up, as in the game's own commands.
- **Lists of names:** `server::set_command_names("places", &names)` says what `name("...", "places")` is
  completed with. Set it again whenever it changes: Bedrock players' lists follow within two seconds.
  It is only an offer: the plugin says whether there is such a name.
- **`text` and `rest`** are completed by the plugin itself, in `on_complete` (Java only).
- **Refusing:** the error, or `server::refuse("why")`, tells the player so in red, and the command counts as failed for
  command blocks, functions and `/execute store success`. `server::reply` is the answer of one that
  worked.
- **The place:** `server::command_place()` is where the command is used: at the player's feet, on a
  command block, or where `/execute at` puts it. `~ ~ ~` means the same place.
- Bedrock lists what fits its own command screen: a name, a number, a choice, a player. For the
  rest (items with components, times) it shows a field for text, and Flint reads the line as ever.

Plugins' commands, with forms or without, work wherever commands do: `/execute as @a run warp home`,
command blocks, functions of data packs, `/schedule`. There the sender is the player the command is
run as, or else the console. The answer goes to whoever typed the command; a command block keeps it
as its last output, and in a function nobody reads it. When a plugin's command has the name of one of the game's, players and the console get the
plugin's; data packs and command blocks, which were written for the game's, keep that one, and reach
the plugin's as `<plugin>:<command>`. The example `warps` has a command with every kind of part.

## Colours

Texts have the game's codes on both editions: `§a` is green, `§l` bold, `§r` ends it all. For every other colour there are six
digits, `§#ff8800`, wherever a code does, in messages, titles, names of items, boards and menus:

```rust
player.send_message("§#ff8800Orange, §land bold, §rand plain");
player.send_message(&format!("{}Orange", color::rgb(0xff8800)));
player.send_title(&color::gradient("Welcome", &[0xff0000, 0xffff00]), "");
server::reply(&color::codes("&6Gold &#ff8800and orange, as owners write it in a file"));
```

- Like the other codes for colours it ends what came before: `§l` goes after it.
- Java players see exactly this colour. **Bedrock's game knows no other colours than its codes**, so its players see the nearest of
  them: a gradient becomes two or three steps there. Look whether a text is still good to read then.
- `gradient` is in every language: `gradient('Welcome', '#ff0000', '#ffff00')` in JavaScript and Python, `flint.Gradient` in
  Go, `Words.gradient` in Java, `Words.Gradient` in C#.

## Words to click on

A message can be made of pieces, and a piece can do something when a player clicks on it or
say more while the mouse is on it.

```rust
p.send_parts(&[
    MessagePart::new("§eAda wants to trade. "),
    MessagePart::new("§a[Accept]").hover("Opens the trade").runs("trade accept"),
    MessagePart::new(" "),
    MessagePart::new("§b[Write back]").suggests("/msg Ada "),
    MessagePart::new(" "),
    MessagePart::new("§n§9the rules").opens("https://example.org/rules"),
])?;
```

In JavaScript and Python any message can have them, `player.sendMessage(['Ada wants to trade. ', { text: '[Accept]', color: 'green', click: '/trade accept',
hover: 'Opens the trade' }])`, and the texts of the game's `/tellraw` (`click_event`, `hover_event`, `extra`) are taken as they are.

A click runs the command as the player, with their permissions: anyone can type it too, so
check in the command whether they may. Other clicks put text into the chat line
(`suggests`), offer to open a web page (`opens`) or copy something (`copies`).

Bedrock's chat cannot be clicked on. Its players read what a click would do behind the words
(`[Accept] (/trade accept)`), unless the words say it already; `hover` is for Java alone. The words are
buttons in [the server's menu](screens.md#the-servers-menu) (`/menu`), and a form with them opens by itself when
they are the answer to a command of the player's. For a question that has to be answered on both, use a
form ("Menus and the screen").

A piece starts without a colour, whatever the one before it had. Nothing is sent when a piece
is wrong, and the error says why: web addresses in particular have to be written the way Java
wants them (only plain letters, the rest as `%20` and so on).

## Words that stand for something

An owner writes in your plugin's settings: `Hello {player}, you have {bank.balance} coins`. You have
never heard of a bank, but one is running, and it knows. One call puts it all in:

```rust
let line = words::fill_in(self, &settings::text("greeting"), Some(&player));
```

- The game has words of its own: `{player}`, `{player.health}`, `{player.world}`, `{player.ping}`,
  `{player.prefix}`, `{player.score:kills}`, `{player.statistic:deaths}`, `{server.online}`,
  `{server.tps}`, `{server.time}` and more. `/plugins words` lists them with those of all plugins,
  and `/plugins words Hello {player}` tries a text out. `server::known_words` has the list.
- `{word|otherwise}` says what stands there when there is nothing to say, or no such word:
  `{bank.balance|no bank}`. Without that, a word nobody knows stays as it is, so a mistake is
  seen; so do braces that are no word, such as JSON.
- `{word:more}` tells the word more: which score, which place on a list.
- The last value is the player the text is about, if there is one.
- Fill in what owners and plugins wrote, never what a player typed: they could ask about others.
  What a word stands for is not looked through again, so a name with braces in it does nothing.

A plugin that knows something others may want to show has words, too. Their names begin with its id
and a dot:

<!-- code: impl Shown { fn coins(&self, who: &Player) -> i64 { any() } fn richest(&self, place: usize) -> Option<String>
  { any() } } -->
```rust
fn enable() -> Result<Self, String> {
    words::register("bank.balance", "how many coins the player has")?;
    words::register("bank.richest", "the names of the richest, `{bank.richest:3}` the third")?;
    Ok(Self::default())
}

fn on_word(&mut self, word: String, detail: String, about: Option<Player>) -> Option<String> {
    match word.as_str() {
        "bank.balance" => Some(self.coins(&about?).to_string()),
        "bank.richest" => self.richest(detail.parse().unwrap_or(1)), // {bank.richest:3}
        _ => None, // nothing to say
    }
}
```

- What a plugin `offers` works as well: whatever bank a server has, `{economy.balance}` is the
  `balance` of the one that offers an `economy`.
- Answer from what you know: texts on the screen are filled in again and again.
- `fill_in` does your own words itself. `server::fill_in` leaves them as they are, because a plugin
  cannot be called while it is calling.
- A plugin that waits for an answer itself cannot be asked meanwhile: its words are unknown then.

The [`board`](../examples/board/src/lib.rs) example is all this at once: a sidebar, the player list, names
above heads and lines of chat, as the owner writes them in a text file.

## Icons in text

An icon is a small picture that goes wherever text goes: a chat line, a title, a boss
bar, the sidebar, a form, an item's name, an item menu's title. The plugin declares it in
`content` like an item, and `icon` gives the text that shows it.

```rust
fn content() -> Content {
    Content::new().icon(CustomIcon::new("coin", include_bytes!("../assets/coin.png")))
}

// Anywhere later. The plugin `gems` with an icon named `coin` makes `gems:coin`.
let coin = flint_plugin::icon("gems:coin");
player.send_message(&format!("You have 12 §f{coin}"));
player.set_sidebar("§6Bank", &[&format!("§f{coin} §e12")]);
```

- The picture is a PNG of at most 64x64, no wider than it is tall. It is shown as tall
  as a line of text, which is 8 of the pixels that letters are made of. Bedrock's game
  can only draw signs in those pixels, so a finer picture loses detail there: 8x8 pixel
  art looks the same in both.
- Behind the scenes an icon is a character of its own (from a range no language uses),
  the same one for both editions, and each edition's pack gives it the picture: a font
  entry for Java, a glyph sheet for Bedrock. So the text a plugin builds is the same
  for everyone, and the icon also works in text a plugin keeps or passes on.
- An icon takes the colour of the text around it. Put `§f` (white) in front of it to
  show it as drawn.
- `icon` gives an empty text for an icon nobody declared, so a plugin may use another
  plugin's icons when that plugin is there. In `content` itself there are no icons yet.
- A player who turned the server's pack down sees an empty box instead. `require_pack`
  (see "Items of your own") keeps such players out.
- Up to 1,024 icons on a server. Like items, they are fixed until the server restarts.
- Fonts of your own (`font/icons.json` among a plugin's [files for Java's pack](sounds.md#any-other-file)) are seen on both
  editions too, as [those of resource packs](packs.md#signs-in-texts) are.
- Checked so far by reading both packs back (the font entry and file for Java, the
  glyph sheet for Bedrock), and seen in the real Java game. Not yet looked at in a real Bedrock game.

## Several languages

Give the plugin's texts in as many languages as you like, each in a file as mods have them:

```json
{
  "item.ruby": "Rubin",
  "block.ruby_block": "Rubinblock",
  "entity.ruby_knight": "Rubinritter",
  "enchantment.leap": "Sprung",
  "welcome": "§aWillkommen, %s!"
}
```

```rust
fn content() -> Content {
    Content::new()
        .item(CustomItem::new("ruby", "Ruby", include_bytes!("../assets/ruby.png")))
        .language("en_us", include_str!("../lang/en_us.json"))
        .language("de_de", include_str!("../lang/de_de.json"))
}

fn on_join(&mut self, player: Player) {
    player.send_translated("welcome", &[&player.name]);
}
```

- **Names** of what the plugin adds have the keys `item.<name>`, `block.<name>`, `entity.<name>`,
  `enchantment.<name>`, `song.<name>`, `horn.<name>` and `painting.<name>`; `name` is the plugin's
  own. Every player's game shows them in its own language: in inventories and chests, in death
  messages, in Bedrock's creative inventory. (Bedrock's games are told names of blocks and items;
  the others, and what stands in the chat, come in English there.) They are read as the server
  starts.
- **Texts of its own** have any other key. `player.translate(key, args)` gives one in the
  player's language, `player.send_translated` sends it, and `server::translate(key, args, language)`
  takes any language. `%s` is the next argument, `%2$s` the second one. A reload takes new ones.
- **What the game calls things:** `server::name_of(Named::Block, "minecraft:stone", "de_de")` is
  `Stein`; there are items, blocks, kinds of entities, effects, enchantments, biomes and attributes, the
  plugins' own too. `item.name_in(language)` is what players read as a stack's name, and
  `translate` knows the game's own keys (`death.attack.fall`).
- `player.language()` is `en_us`, `de_de`, `pt_br`, as Java names them, on both editions.
- Whoever speaks another language of the same tongue (`de_at`) gets the nearest one, and
  everybody else `en_us`, so have that one if you have any texts of your own.
- The game's words in a language come from Mojang the first time somebody who speaks it joins (half a
  megabyte, kept in `cache/`). Until they are there, a second or so later, they are in English; they
  stay so if the server cannot reach Mojang. In a [job](events.md#work-on-other-cores) `translate`, `name_of` and `name_in`
  wait for them (ten seconds at most), so a plugin that is asked for a language nobody speaks here can
  answer once they have come, as the example's `/what ja_jp` does.
