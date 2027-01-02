# What players see

*A chapter of the [guide to Flint's plugins](../README.md).*

## Menus and the screen

A plugin says what it wants on a player's screen, never how. Flint shows it with what
each game has: a form is a Bedrock form for one player and a Java dialog for the next,
and the answer comes back the same from both.

```rust
// A menu of buttons.
let form = Form::menu("Starter kits", "Pick the kit you want.")
    .button("Miner").with_item("minecraft:iron_pickaxe")    // a picture beside its words
    .button("Farmer").with_item("minecraft:wheat_seeds");
let number = player.show_form(&form)?;

// A yes-or-no question.
player.show_form(&Form::confirm("Leave your kit?", "Its items are taken away.", "Yes", "No"))?;

// Fields to fill in.
let form = Form::input("Your profile")
    .label("Tell the others who you are.")
    .text("Nickname", "Steve", "")              // label, hint, what it starts with
    .toggle("Show my nickname", true)
    .dropdown("Favourite colour", &["Red", "Green", "Blue"], 1)
    .slider("Level", 1.0, 10.0, 1.0, 3.0)       // min, max, step, start
    .submit("Save");
player.show_form(&form)?;
```

`show_form` returns a number, and the answer arrives with it. (In a [task](events.md#later-and-waiting-for-an-answer)
`tasks::ask(&player, &form).await?` is the answer.)

```rust
fn on_form_response(&mut self, player: Player, form: u32, response: FormResponse) {
    match response {
        FormResponse::Button(n) => { /* the n-th button of a menu, from 0 */ }
        FormResponse::Confirmed(yes) => { /* a question */ }
        FormResponse::Values(values) => { /* one FormValue for each field, in order */ }
        FormResponse::Closed => { /* closed without an answer */ }
    }
}
```

- A field's value is `FormValue::Text`, `Toggle`, `Choice` (the option's number, from 0)
  or `Number`; a label's is `FormValue::Empty`, so the values line up with the fields.
- `with_item` puts the picture of an item beside the words of the button before it: one of the game's,
  or a plugin's (`gems:ruby`), blocks among them. `with_icon` does the same with an icon of a plugin's
  own (`gems:coin`, see [Icons in text](texts.md#icons-in-text)). Java draws it as high as the words, Bedrock
  larger, on the left. The game's own blocks show one side, as neither game can draw them turned
  there; a plugin's block with a model is seen as in a slot. An item nobody has is an error. Players on
  Java versions before 1.21.9 see the words alone.
- A second line in a button's words says what it is for (`.button("Miner\nA pickaxe and torches")`): Java
  shows it when the button is pointed at, Bedrock below the first.
- Words on buttons and titles may have colours (`§aBuy`). Java's buttons are dark and Bedrock's light grey, so there white
  and grey become the game's own dark grey, and `§a`, `§b`, `§c`, `§d`, `§e` and `§6` the dark colour of their kind. They stay
  as you say them if a plugin [brings](sounds.md#any-other-file) a `ui/server_form.json` or a picture of its own for those buttons.
- A player has one form at a time. A new one closes the one before, whose plugin hears
  `Closed`. Closing a question counts as "no", and closing a menu with a single button
  counts as that button. A player who leaves the server answers nothing.
- On Bedrock a form also closes the chest or menu that was open (`on_menu_close`), because
  the game shows no form over one. Java shows it over the menu, which stays open.
- Flint checks every answer against the form it showed: a button the form does not
  have, a choice outside the list, a number outside the slider or an answer to a form
  that is no longer open never reach the plugin. Text is cut at the field's length.
- Limits: 32 buttons or fields in a form, 1,024 characters on a button to pick (all its lines together), 64 options in
  a dropdown, 64 characters in a text line (a longer one, up to 256, is a `TextField` with its own
  `max_length`). `show_form` returns an error that says what is wrong with a form.

An item menu is a screen like a chest's whose items are buttons: a shop, a kit
selector, a list of warps. Nobody can take what it shows or put anything in, except in
slots the plugin [opens for that](#menus-to-put-things-into).

```rust
let menu = ItemMenu::new("§8Shop", 3)                       // title, rows (1 to 6)
    .item(11, ItemStack::new("minecraft:bread", 1).named("§eBread").lore("§7Click to buy"))
    .item(26, ItemStack::new("minecraft:barrier", 1).named("§cClose"))
    .fill(ItemStack::new("minecraft:gray_stained_glass_pane", 1).named(" "));

tasks::start(async move {
    let mut shop = tasks::open(&player, &menu)?;
    while let Some(clicked) = shop.click().await {
        match clicked.slot {
            11 => player.give("minecraft:bread", if clicked.click == MenuClick::Shift { 16 } else { 1 })?,
            26 => shop.close(),
            _ => continue,
        }
        // The menu is the plugin's to change while it is open.
        player.set_menu_item(13, Some(&ItemStack::new("minecraft:clock", 1).named("§bSold!")));
    }
    player.send_message("Come again");
    Ok(())
});
```

- In a [task](events.md#later-and-waiting-for-an-answer), as here, `click()` is the next click, and `None` once the menu is gone from
  the screen. Without one, `player.show_menu(&menu)` returns a number, and the clicks come with it to `on_menu_click`, the end to
  `on_menu_close`.
- Slots count from 0 at the top left, nine to a row. Any item works, a plugin's own
  too, with a name, lore and enchantments as its label.
- A click is `MenuClick::Primary` (a click or a tap), `Secondary` (a right click),
  `Shift` or `Other` (number keys, the middle button, the drop key). Nothing moves by
  itself, and the player's own items stay where they are while the menu is open.
- A player has one screen at a time: a menu closes the chest or menu that was open. A menu is gone
  whoever closed it, also when the player leaves.
- Java players get a chest screen of exactly the rows asked for. Bedrock chests have
  three or six rows, so a Bedrock player sees a menu of up to three rows as three and a
  bigger one as six, with the extra slots empty (unless it has [a picture](#menus-with-a-picture-of-your-own)). A Bedrock game opens a chest screen
  only on a chest it can see, so Flint shows that one player a chest above their head
  while the menu is open and the world's real block again afterwards; other players
  never see it.
- Bedrock tells a right click from a click only on a stack of two or more (it picks up
  half). On a touch screen an item is tapped and then sent to the inventory, which
  arrives as `Shift`; a menu that treats every kind of click alike works everywhere.
  For a plain list of choices a form (`Form::menu`) is the more comfortable screen on
  a phone.

### Screens the plugin draws itself

A form with buttons can look like anything at all: an open book, a blackboard, a stone with a dial.
On Bedrock a pack says how forms look (`ui/server_form.json`, one of the plugin's
[files](sounds.md#any-other-file)). For Java the form brings the screen along:

```rust
let page = DrawnText::new(300)
    .piece(DrawnPiece::new("\u{e000}").font("gems:book"))                 // a picture as large as the page
    .piece(DrawnPiece::new("Rubies").font("gems:book").color("#402010").presses(0).hint("All about them"))
    .line()
    .piece(DrawnPiece::new("Mines").font("gems:book").color("#402010").presses(1))
    .items("gems:shelf", vec!["gems:ruby".into(), "minecraft:diamond_pickaxe".into()])
    .close(80, vec![DrawnPiece::new("Close the book")]);
player.show_form(&Form::menu("Gems", "What do you want to know?").button("Rubies").button("Mines").drawn(page))?;
```

- The screen is a text. A font of the plugin's own (`assets/gems/font/book.json` among its
  files) has pictures for letters, up to 256 by 256 each, and `space` letters that move the pen to where the next
  one belongs. A picture may hang below its line, and lines are drawn one after another, so later ones lie
  over earlier ones.
- `.presses(n)` makes a piece a button of the form, `.hint(...)` shows something when it is
  pointed at. The answer is the same `FormResponse::Button(n)` that the others give. For an area
  without letters in it use a `space` letter as wide as the area, on each line it covers: a line is 9 high. The
  game looks for them only between the first and the last picture of a line, so give a line without any a clear
  one as wide as the screen.
- All lines should be as wide as the screen says, as the game puts each into the middle. Some 400
  by 200 fit on most screens.
- `.items(board, items)` lays items over the text, blocks in 3D as in an inventory. Where they lie and how large
  is said once, with the plugin's content:
  `.item_board(ItemBoard::new("shelf", 300, 180).place(20, 30, 16.0).place(40, 30, 32.0))`. Any item can lie in any
  place, also those of other plugins. Each place costs players some of their game's memory (60 about 40 MB), so
  use one board for many pages. In place of a board `.model("gems:wheel")` shows one look for items of the plugin's
  own, which can move.
- It stays until the plugin shows the next one or has answered without, so pages follow each other
  without a flicker and the mouse stays where it is.
- Who has not taken the server's pack, plays an older version of Java or is on Bedrock gets the title,
  the text and the buttons: let them say all that the drawn screen says.

### Menus to put things into

A menu can have *open* slots, which players use as they do a chest's: a backpack, a trade
window, a workbench, a bin. All its other slots stay buttons.

<!-- code: fn gilded(player: &Player) -> Option<ItemStack> { any() } -->
```rust
// A backpack: 27 slots that keep what is in them, one for each player.
player.show_menu(&ItemMenu::new("Backpack", 3).open(0..27).stash(&player.uuid))?;

// A workbench: a sword here, gold there, and what comes out of it.
let bench = ItemMenu::new("Gilding bench", 3)
    .open_for([11], &["#minecraft:swords"], 1)            // which items, and how many at most
    .open_for([13], &["minecraft:gold_ingot"], 0)         // (0: a whole stack)
    .take_only([15])                                      // to take from, not to put into
    .fill(ItemStack::new("minecraft:gray_stained_glass_pane", 1).named(" "));    // or a picture: see below
player.show_menu(&bench)?;

/// Something was put in or taken out: work out what the bench makes now.
fn on_menu_change(&mut self, player: Player, menu: u32, slots: Vec<u32>) {
    player.set_menu_item(15, gilded(&player).as_ref());   // reads player.menu_item(11) and (13)
}

/// The player is about to take the result: take what it costs, or say no.
fn on_menu_take(&mut self, player: Player, menu: u32, slot: u32, item: ItemStack) -> Outcome {
    if gilded(&player) != Some(item) { return Outcome::Cancel; }
    player.set_menu_item(11, None);
    /* four ingots less in slot 13 */
    Outcome::Allow
}
```

- `.open(slots)` takes every item; `.open_for(slots, only, most)` those with an id or a
  `#tag` of the list, a plugin's own items and data packs' tags too. Everything players
  know from chests works: shift-clicks, dragging, number keys, a tap on a phone.
- What a `.take_only(slots)` slot holds is always taken as a whole (what a shift-click finds
  no room for falls at the player's feet), after the plugin said yes in `on_menu_take`. What
  lies on the bench can have changed since `on_menu_change` last came (that comes once a
  tick), so look again there, as above.
- What is in the open slots when the menu closes goes back to the player, and what has no
  room is dropped at their feet, as from a crafting table. With `.hand_over()` it is the
  plugin's instead: `shop.items()` has them once the menu is gone, or `on_menu_close` brings them (a sale, an offering, a mail). If
  the plugin stops while the menu is open they go back to the player.
- With `.stash(name)` the slots show a *stash*: 54 slots under a name that the server keeps
  for the plugin and saves with the world. The same slots can be on any number of screens
  at once, and everybody sees what the others move, so one stash is a guild's vault. A
  player's `uuid` is a good name for one of their own. If no slot is said to be open, all that hold no button are.
- In JavaScript and Python: `player.openMenu({ title: 'Backpack', rows: 3, stash: player.uuid })`, and
  `{ title: 'Sell', rows: 3, open: true, keeping: 'hand-over', onClose: ({ player, items }) => sell(player, items) }`,
  where `open: true` is every slot without an item of the menu, and `open: [11, 13]` these two.
- `stash::items(name)`, `stash::set(name, slot, item)`, `stash::add(name, slots, item)`,
  `stash::remove(name)` and `stash::names()` reach stashes without a menu: hand out a
  reward to somebody who is not there, empty a vault. Whoever looks at it sees it change.
- Bedrock's bigger chest screens (see above) take nothing in the rows the menu does not have.

### Menus with a picture of your own

A menu does not have to look like a chest. A picture of the plugin's own can lie behind its
items, on both editions and with nothing installed: wood with an awning over it for a market, a
map of the islands to travel to, a frame around the kit that is chosen.

```rust
fn content() -> Content {
    Content::new()
        .menu_picture(MenuPicture::new("bench", include_bytes!("../assets/bench.png")))   // 176 x 168
        .menu_picture(MenuPicture::new("stall", include_bytes!("../assets/stall.png")).at(-4, -28))
        .menu_picture(MenuPicture::new("chosen", include_bytes!("../assets/chosen.png")).at_slot(3).layer(1))
}

player.show_menu(&ItemMenu::new("Gilding bench", 3).picture("menus:bench").open([11, 13]))?;
let stall = player.show_menu(&ItemMenu::new("Market: Food", 3).picture("menus:stall").picture("menus:chosen"))?;

// Another page of the same menu: its items, its title, its pictures.
player.set_menu_title("Market: Light", &["menus:stall"])?;
```

- A picture is a PNG of at most 256x256, drawn pixel for pixel as the game draws its own
  screens. It starts at the menu's upper left corner, or as far to the right of that and below
  it as `.at(left, top)` says: a picture may reach out of the menu. What it leaves clear shows the
  chest below.
- A menu is 176 wide and `114 + 18 * rows` high, 168 for three rows. A cell is 18 by 18. The
  menu's own begin at 7, 17, those of the player's inventory at 7, `30 + 18 * rows`, and the
  hotbar at 7, `88 + 18 * rows`: a picture that covers the menu draws those cells itself. The
  title is written from 8, 6 on and "Inventory" from 8, `20 + 18 * rows`, both dark grey (a
  title can have `§` codes, or be empty). `.at_slot(n)` is the corner of a slot's cell.
- Up to 8 lie in one menu, one over the other by their `.layer(0 to 7)`; items and words are
  above all of them.
- `player.set_menu_title(title, pictures)` changes both while the menu is open. Java shows it at
  once. A Bedrock game has to close the screen and open it again, which takes about a second and
  puts what is on the cursor back into the inventory. For what changes often, a bar that fills or
  a lamp that lights up, use an item with a picture of its own and `set_menu_item`.
- With a picture a Bedrock player sees exactly the rows of the menu, laid out as on Java, on a
  phone too. Flint makes that screen from the parts of the game's own; it is tested against the
  files of the game but was not yet seen on a real Bedrock device.
- They come with the pack the server sends. A Java player who refuses it sees a plain chest with
  the same title, so do not let a picture say anything the items and the title do not.

### Trade screens

The screen villagers trade on, with offers of the plugin's own. The game does the trading: it
takes the payment, hands over the goods, and crosses out what is sold out.

<!-- code: let sword: ItemStack -->
```rust
let offers = [
    TradeOffer::new(ItemStack::new("minecraft:emerald", 1), ItemStack::new("market:coin", 4)),
    TradeOffer::new(ItemStack::new("market:coin", 12), sword).and(ItemStack::new("minecraft:stick", 1)).times(2).experience(),
];
let menu = player.open_trades("The Market", &offers)?;

fn on_offer_taken(&mut self, player: Player, menu: u32, offer: u32) {
    // They have paid and have what they bought; `offer` is its place in the list.
}
```

- Costs and goods can be plugins' items. An item with a name, enchantments or components as a
  cost takes only items that have the same.
- An offer without `.times(n)` never runs out. `uses` says how often it was taken: the screen
  counts for itself, so a plugin that has two swords for everybody counts in `on_offer_taken`
  and gives the others who look at the screen the new list with `player.set_trades(&offers)`.
- `on_menu_close` says when the screen is gone, and `player.close_menu()` closes it. A payment
  that was left lying goes back to the player.
- **Villagers:** `entity.trades()` is what a villager or a wandering trader sells, and
  `entity.set_trades(&trades)` changes it: add an offer, take one away, set `uses` to 0. They keep
  them until they take up another profession, and with each new level a villager learns the offers
  of that level too. `.villager(experience, price_multiplier)` says what they learn from a trade
  and how much its price moves. What players buy from them comes as `on_trade`. A mob of your own
  can be [a merchant too](mobs.md#mobs-that-trade).
- Bedrock's trade screen needs somebody to trade with, so a Bedrock player is sent a villager too
  small to see, three blocks below them, while a plugin's trade screen is open. That is what the
  Geyser proxy does too; Flint's tests check what is sent, not yet a real Bedrock client.

A toast is a short notice that slides in at the top of the screen and leaves by
itself; a book is pages of text to read:

```rust
player.show_toast(&Toast::new("§6Kit ready").message("Type /kits to pick it").icon("minecraft:chest"))?;

let book = Book::new("Server rules", "The staff")
    .page("§lRules§r\n\n1. Be kind.\n2. No griefing.")
    .page("Have fun.");
player.show_book(&book)?;
```

- A toast has a title, an optional second line and an item pictured beside it (any
  item by id, a plugin's own too; a bell when none is named). Bedrock shows the two
  lines and no picture. Java has no toast of its own for servers, so Flint shows it the
  way the game shows an advancement: the picture, and the text under the heading
  "Notice" (in the player's language); with a second line that heading shows first and
  the text takes its place. The heading is in the pack Flint makes of what plugins add: a
  player without it, and everybody on a server whose plugins add nothing, reads
  "Advancement Made!" there. Nothing is added to the player's advancements.
- A book opens on the player's screen and gives them nothing. Java opens a real
  written book: for the moment the game needs, the player's hand is shown the book,
  then again what it holds. Bedrock's game opens a book by itself only from the player's own
  hand or on a lectern, so that one player's game is told of a lectern above their head, and
  shows its screen: two pages side by side, to turn like those of any book. (Checked with
  scripted clients, not yet seen on a real Bedrock device.)
- A book has 1 to 100 pages of at most 1024 characters, and a title of at most 32. A
  page holds about 14 short lines; `\n` starts a new line. Opening a
  book closes the form, chest or menu the player had open.
- `show_toast` and `show_book` return an error that says what is wrong (an unknown
  item, too many pages, a player who is not online).

A boss bar, a sidebar and the player list:

```rust
let bar = BossBar::new("§bCharging", 0.4).color(BarColor::Blue).style(BarStyle::Notched10);
player.set_boss_bar("charge", &bar);      // the same name again changes the bar
player.remove_boss_bar("charge");

player.set_sidebar("§6§lFlint", &["Player: §aAlex", "Coins: 12", "", "play.example.org"]);
player.clear_sidebar();

player.set_tab_list("§6My server", "§7Have fun");   // "" and "" takes it away
```

- Each call is for one player, so every player can see something different. Call it
  again to change what shows; only what changed is sent.
- The sidebar has a title and up to 15 lines, top down. It takes the place of the
  scoreboard's sidebar for that player until it is cleared, and then the scoreboard's
  comes back. Where several plugins have one, the one that came last is seen; the others can go on changing
  theirs, and the one before it is back when it goes. Bedrock shows a number next to each line; Java shows the lines alone.
- Bedrock shows one boss bar at a time (the newest) and has no notches; Java shows
  them all.
- The text around the player list is Java's alone: Bedrock has no such place, and the
  call does nothing for its players.
- What a plugin put on a screen goes away when the plugin stops or is reloaded.
- Checked so far with scripted clients of both editions, and Java's dialogs, menu
  screens, toasts and books were read with the game's own code and seen in the
  real Java game. Not yet looked at in a real Bedrock game. Some details rest on how the games are known to behave, not
  on a test: how a Java game writes a switch and a slider into its answer (Flint reads
  the plausible forms), whether a Bedrock game leaves labels out of its answer (Flint
  reads both), the chest a Bedrock item menu opens on (the method Geyser uses for
  Java's chest menus), and that a Java game shows a toast for an advancement that is
  taken away again in the next packet (the method plugins for other servers use).

## The server's menu

Players do not know what your plugins can do, and typing commands is slow on a phone. So there is one
place where they find it all, whichever plugin it is from: the server's menu. A plugin puts something
into it once, and hears who picks it:

<!-- code: fn shop() -> ItemMenu { any() } fn prices() -> Form { any() } -->
```rust
fn enable() -> Result<Self, String> {
    server::set_menu_entry(&MenuEntry::new("shop", "Shop").about("Buy and sell").with_item("minecraft:emerald"))?;
    server::set_menu_entry(&MenuEntry::new("prices", "Change the prices").permission("shop.edit"))?;
    Ok(Shop)
}

fn on_menu_entry(&mut self, player: Player, entry: String) {
    match entry.as_str() {
        "shop" => _ = player.show_menu(&shop()),
        _ => _ = player.show_form(&prices()),
    }
}
```

- **On Java** the pause screen has a button for it, and the key for quick actions (`G`, unless they chose
  another) opens it, from 1.21.6 on. **On Bedrock** the game's settings have a page for it, with a list to pick
  from. `/menu` opens it for everybody, and `player.show_server_menu()` from wherever you like: a compass in the
  hand, a person at the spawn.
- The [dialogs of data packs](packs.md#dialogs-of-data-packs) that Java has on its pause screen are in it as well,
  and for Bedrock players [what can be clicked in the chat](packs.md#menus-in-the-chat) and Java's screens of
  [advancements](packs.md#advancements-of-data-packs) and statistics.
- Without anything in it none of this is there on Java. A plugin with a command `/menu` of its own keeps it.
- **Title and line** can be keys of the plugin's texts ([Several languages](texts.md#several-languages)); each
  player reads them in their language. Java shows the line when the button is pointed at, Bedrock below the title.
- **With a permission** only those who have it find the entry, from the moment they have it.
- The same id again changes an entry, `server::remove_menu_entry("shop")` takes it out. A plugin has up to
  16, and they go with it.
- A Java game is told what its pause screen has when the player joins. When something changes later, the button
  there leads to one that opens the menu as it is by then.
- Not tried on a real Bedrock game yet: the page in the settings.

The example [`afk`](../examples/afk/src/lib.rs) has "Take a break" in it, [`hub`](../examples/hub/src/lib.rs) the
other servers of a network.

## What only one player sees

Blocks and entities can be on one player's screen and on nobody else's: the outline of what
they are about to build, a path to follow, words that float for them, a find that is only
theirs.

<!-- code: let outline: Vec<BlockPos>; let over: Location; let friend: Player; self.words: String -->
```rust
p.show_block(pos, Some("minecraft:gold_block"))?;        // nothing in the world changes
p.show_blocks(outline, Some("minecraft:lime_stained_glass"))?;
p.show_block(pos, None)?;                                // the real one again
p.show_real_blocks();                                    // everywhere

// (`saved: false`: not left behind in the world.)
let data = format!("{{billboard:'center',text:'Yours',saved:false,seenBy:['{}']}}", p.uuid);
let words = server::spawn_entity("minecraft:text_display", over, Some(&data))?;
let words = server::get_entity(words).ok_or("gone")?;
self.words = words.uuid.clone();                         // server::entity_by_uuid finds it again
words.show_only_to(&[&p.uuid, &friend.uuid])?;           // later somebody else sees it, too
```

```rust
fn on_shown_block_click(&mut self, player: Player, pos: BlockPos, block: String, attack: bool) {
    player.show_block(pos, None).ok();
}
```

- **Lights** (`p.show_lights([(pos, 14)])`) light up what is around for them, as a lamp there would: the torch
  in a hand, a burning mob, the lanterns of a ship. Each call says all the lights your plugin shows them from now on. A light
  gives way to every block, real or shown, and is only there in air and still water; the player walks and
  builds through it. In the world it stays dark: mobs spawn there as before. The `light` blocks of `show_blocks` would
  hide what is really built there, so take this for anything that moves.
- **Blocks** stay on the player's screen whatever happens to the real ones meanwhile, when the
  player walks away and comes back, and through a trip to another dimension. They go when the
  plugin shows the real ones, when it stops and when the player leaves. A player can be
  shown 65536 at a time. Blocks of a plugin's own go too. Where many change all the time, a weak
  device and whoever plays over a slow line are told of fewer of the steps, each time how the
  blocks look then: nothing has to be done for them, and it ends with the right ones.
- **At once, whatever it costs:** `show_blocks_now` is for the rare plugin where being fast counts for more than being
  light, such as a portal one sees through, whose picture has to follow each step. Its blocks wait for nothing, neither on a
  weak device nor behind land that is on its way, and a Bedrock game is asked to draw those near the player at once. That
  is work for the player's game, which may draw fewer pictures a second for it. So give only what changed since the last
  call, a few hundred blocks at a time, and take `show_blocks` for everything else.

  <!-- code: let changed: Vec<ShownBlock> -->
  ```rust
  p.show_blocks_now(&changed)?;      // ShownBlock { pos, block: Some("minecraft:netherrack".into()) }; none: the real one
  ```
- **They are pictures.** The world, its mobs and its light know nothing of them, and the server
  goes by the real blocks: a wall shown as air still stops whoever walks into it, and a floor
  that is only shown does not hold them. (Two things follow what the player sees: with the eyes
  in a place shown as air they breathe, and nobody is thrown out of the boat they steer because
  the real water stands over it. So a plugin can show a sea with waves.) For something everybody can stand on, see
  [Structures that move](machines.md#structures-that-move).
- **A sea with waves or tides** goes chunk by chunk, as far as the player sees: `show_sea` takes how much
  higher (or lower, below zero) the water stands in each column of a chunk, in eighths of a block.
  A whole sea costs little that way, and it also covers the chunks that a player only sees from
  afar (`[far_terrain]`), which are not loaded and whose blocks a plugin cannot show one by one. Give
  0 for all columns that are not open water: Flint does not look what is there. Whatever is shown
  by `show_block` goes before the sea at the same place.

  <!-- code: let chunk: ChunkPos; fn wave(x: i32, z: i32) -> i8 { any() } -->
  ```rust
  // x + z * 16; y is that of the still sea's highest blocks of water.
  let heights = (0..256).map(|i| wave(chunk.x * 16 + i % 16, chunk.z * 16 + i / 16)).collect();
  p.show_sea(&[ShownSea { chunk, y: 62, heights }])?;
  p.show_sea(&[ShownSea { chunk, y: 62, heights: vec![] }])?;   // as it is again
  ```
- **Foam on the crests**, or ice that drifts, comes with the sea: `show_covered_sea` takes a list of blocks, and for
  each column which of them lies on its water (0: none, 1: the first). It goes up and down with the water, and
  costs next to nothing beside it.

  <!-- code: let sea: ShownSea; let cover: Vec<u8> -->
  ```rust
  p.show_covered_sea(&["ocean:foam"], &[CoveredSea { sea, cover }])?;   // cover: x + z * 16, like the heights
  ```
- **Leaves that move in the wind:** the game's own, on the block itself, for everybody and with nothing
  installed. Your content says so once, with how far they are pushed (1 is what looks right for most) and how
  many seconds one round takes, on a usual day and in a storm:

  ```rust
  Content::new().leaves_in_wind((1.0, 4.0), (1.0, 2.4))
  ```

  From then on all leaves move gently. `player.show_storm_leaves(&chunks)` names the chunks whose leaves that
  player sees shake as in a storm, in place of those they did before (`&[]`: nowhere). Only what is
  different is sent, but the game draws a chunk anew when that changes: keep to those near the player and
  change a few at a time. Flint makes the pictures from the game's own, which it reads from Mojang once.
- **Plants that bend in the wind:** grass, flowers, saplings, bushes and crops, on both editions with nothing
  installed. `reach` is how far (1 is what looks right for most), then how many seconds one round takes, with
  one gust in each:

  ```rust
  Content::new().plants_in_wind(1.0, 8.0)
  ```

  Plants that plugins add (`CustomBlock::plant`) bend with them, unless they are drawn with a model or their
  pictures move in a way of their own (`moves`). So do the game's own where a pack or a plugin gives them another model,
  such as several flowers on one block, as long as it shows the game's picture. They bend alike everywhere, in a storm too; only the shaders of the
  [companion mod](../../companion/README.md) bend them further then.
- **Lava that glows** for Bedrock players with Vibrant Visuals. By itself its surface does not shine there.
  Any of the game's own pictures of blocks can, by its name in Bedrock's pack; the brighter parts of the
  picture shine more (here 40 of 255, as glowstone) than the darker ones (3):

  ```rust
  Content::new().glowing_picture("blocks/lava_still", 3, 40).glowing_picture("blocks/lava_flow", 3, 40)
  ```

- **Clicks** on them, with either button, do nothing to the world and come as
  `on_shown_block_click`, to all plugins: compare `pos` with your own.
- **Entities** of any kind but players (`hide` is for those) can be shown to a list of players,
  by their UUIDs. Say so in the same call that spawns it, and nobody else catches a glimpse.
  Others may hear it, and mobs and blocks notice it as ever; an item can be picked up by anyone
  unless its data names an `Owner`. The world keeps the list with the entity.
- **Nothing left behind:** the world keeps every entity unless it is told not to. With
  `set_saved(false)`, which is good for any helper of a plugin's and not only for these, it is
  gone when its chunk goes out of play and when the server or your plugin stops. Take it away
  yourself when the player leaves (`remove_entity`).
- **An entity's id is not for keeping.** It gets another one each time its chunk comes back
  into play and when it changes dimensions. Remember its UUID and ask `entity_by_uuid`, which
  is none while the entity is not in play.

The [`hunt`](../examples/hunt/src/lib.rs) example is made of these: gold that everybody looks for
on their own.

**How far they see:** `player.set_view_distance(Some(6))` shows a player fewer chunks than the
server's `view_distance` says, in a crowded arena for example, or more (up to 32), for whoever
builds there. The setting of their own game still counts, and what their device and line can take.
`None`: as everybody.

### Drawing into the world

Lines, arrows, the edges of boxes, circles and words in the world, for one player: where a claim ends, what an
editor has marked, how far a tower shoots, the way to the next quest.

<!-- code: let low: BlockPos; let high: BlockPos; let goal: Location; let tower: Location -->
```rust
p.draw(&[
    Drawing::blocks("claim", low, high).color(0x55ff55).through_blocks().lasts(200),    // ticks
    Drawing::arrow("way", p.location.offset(0.0, 1.0, 0.0), goal),
    Drawing::circle("reach", tower, 12.0).color(0xff5555),
    Drawing::text("name", tower.offset(0.0, 3.0, 0.0), "§cArcher tower\n§7Level 3"),
])?;
p.erase(&["way"]);
p.erase_all();
```

- **Names** are your plugin's own. Another drawing of the same name takes the place of the first, so an arrow that
  turns with the player is the same call again every few ticks: on Java it glides to where it is to be. One that is
  just as it was costs nothing.
- **Shapes:** `line`, `arrow`, `edges` (a box by two corners), `blocks` (the box around all blocks from the one to the
  other), `circle` (level), `ball` (three circles) and `text`, whose words stand above their place and turn to whoever looks.
- **They are there** until their time is over (`lasts`), you erase them, the player leaves or your plugin stops.
  After a trip through a portal the player finds them again. Nobody can touch them, and the world knows nothing of them.
- **How it looks:** Bedrock's game draws thin lines in just the colour you say. Java's has none for servers: its
  players see beams a sixteenth of a block thick, in the colour of the wool, concrete or other block that comes closest.
  `through_blocks` has them glow through walls on Java, with the outline that all glowing things have; on Bedrock only
  words are seen through walls.
- **How many:** a player sees up to 256 drawings of all plugins, of 4,096 lines together. A circle has up to 96, and a long
  line counts anew every 32 blocks. If something is wrong with one drawing of a call, none of them is drawn.
- In [tests](../README.md#testing-a-plugin): `Alex sees the drawing "claim"`, `Alex sees "Archer tower" in the world`.
- Not seen on a real Bedrock game yet.

The examples [`claims`](../examples/claims/src/lib.rs) (`/claim show`) and [`mason`](../examples/mason/src/lib.rs) (the box that
is marked) use it.

## Marks on the locator bar

The locator bar stands above the hotbar and shows which way others are. A plugin can put marks of
its own there, for one player at a time: where a quest leads, the place somebody died, a friend.

<!-- code: let cave: BlockPos; let home: BlockPos; let friend: Player -->
```rust
player.set_mark("home", &Mark::at(home))?;                              // the game's dot
player.set_mark("quest", &Mark::at(cave).icon("quests:star"))?;         // a picture of yours
player.set_mark("friend", &Mark::on(friend.id).color(0x55_ffff))?;      // goes along with them
player.remove_mark("quest");
```

- The name is the plugin's own: the same name again moves the mark or changes its look, and only
  what changed is sent. A player has at most 64 marks.
- A mark on a block is there while the player is in the block's dimension. One on an entity or a
  player goes along, and is not there while they are in another dimension or unloaded; take it away
  when it is no longer wanted.
- It shows the direction however far away the place is, with an arrow when it is above or below the
  screen. The game's dot gets smaller with the distance; an icon does not.
- An icon is one of `Content::icon`, of this plugin or another (see "Icons in text"). It is drawn
  9 by 9 pixels of the game's interface, so a square picture of 9x9 or 18x18 is sharpest. `color`
  tints it: draw it white where the colour should show. A Java player who turned the server's
  pack down sees the game's dot instead (Bedrock does not tell the server), and so does everybody
  while no plugin has that icon (one that came with `/plugins reload` waits for the next start).
- Marks stay through deaths and journeys, and go when the plugin stops or the player leaves. The game
  rule `locator_bar` is about players and mobs only.
- The example [`scout`](../examples/scout/src/lib.rs) leads players to what `/find` finds, and to one
  another. Checked with scripted clients of both editions and in the real
  Java game, not yet in a real Bedrock game.

## Scenes: the camera and the dark

A plugin can take a player's camera away from their eyes and fly it from place to place: the opening
of a story, a flight over the new arena, a look at the boss that has just woken up. And it can cover
their screen with a colour, slowly, so that nobody sees how the camera comes and goes.

<!-- code: let throne: Vec3; let above_throne: Location -->
```rust
let gate = Location::new(120.5, 80.0, -40.5);
player.move_camera(&[
    CameraShot::cut(&gate.facing(throne)).stay(20),                     // there at once, for a second
    CameraShot::fly(&gate.offset(0.0, 10.0, 30.0).facing(throne), 80),  // four seconds on the way
    CameraShot::fly(&above_throne, 60).ease(Ease::SlowDown),
])?;
// ... and when it is over:
player.release_camera();

player.fade_screen(0x000000, 10, 20, 10);   // black in half a second, for a second, and clear again
```

- A shot is a place, the way the camera looks there, how many ticks it takes to fly there from the
  last one (0: a cut), and how many it stays. `Location::facing` turns a place to look at a point.
  `Ease` says how it gathers speed: `CameraShot::fly` starts and ends slowly (`Smooth`), and flights
  that go on into one another without a stop are `Linear`. After the last shot the camera stays
  until `release_camera`; a second `move_camera` sends it on from where it is.
- In JavaScript and Python a shot says what it looks at: `player.moveCamera([{ at: [0, 90, 0], lookAt: player, ticks: '4s' }])`,
  `player.move_camera([CameraShot((0, 90, 0), look_at=player, ticks="4s")])`. Colours have names there, those of the chat and of
  the dyes: `player.fadeScreen('black', 10, 20, 10)`.
- Meanwhile the player's body stands where it stood: it does not walk, hit, use or drop anything,
  and their hotbar, hearts and hand are off the screen. Chat, titles, the line above the hotbar, boss
  bars and the sidebar stay, so a scene can speak. `on_toggle_sneak` and `server::held_keys` still
  tell what they press: let them sneak to leave. They can be hurt as ever: cancel `on_damage` if a
  scene takes long, or hide them from mobs (`set_unnoticed_by`).
- A game only has the land and the mobs round its player, not round the camera. If the scene is
  further away than they see, teleport them there first.
- A Bedrock player sees their own body standing there. A Java player does not; a person who looks
  like them can stand in (`spawn_npc` with the skin `NpcSkin::Player`).
- A scene ends by itself when the player dies, leaves or goes to another dimension, and when the
  plugin stops; `Player::camera` is then `None`.
- `fade_screen` is above everything but titles, chat and the sidebar. To begin a scene in the dark,
  cover the screen for longer than you need, move the camera, and call it again with 0 ticks to come
  and 0 to stay. Bedrock's game does this by itself. Java's takes it from the server's resource pack,
  and for that some plugin has to have asked for pictures (`Content::pictures`, see "Pictures and
  maps"); `fade_screen` returns false for a Java player who turned the pack down.
- The example [`cinema`](../examples/cinema/src/lib.rs) makes scenes in the game: stand somewhere,
  `/scene add intro`, stand somewhere else, `/scene add intro 5s`, and `/scene play intro`.
  Checked with scripted clients of both editions and in the real Java game,
  not yet in a real Bedrock game.

### A view that comes nearer

```rust
player.set_zoom(4.0, 6);          // four times as near; six ticks to get there on Bedrock
player.set_zoom(1.0, 6);          // as ever again
player.set_spyglass(Some(4.0));   // Java: their spyglass brings things 4 times as near, not 10
```

`set_zoom` is for binoculars, the sight of a rifle, a look at something far away. It ends when the player
leaves or the plugin stops.

- **Java** gets there in a quarter of a second, up to ten times as near. It starts from the player's own
  angle of view, and does nothing for those who turned "FOV Effects" down in their settings. The mouse
  turns them as fast as ever, so from 5 or so on it is hard to aim.
- **Bedrock** draws no angle of view below 30 degrees: about 2.0 is the most.

`set_spyglass` says what a spyglass does while a player looks through it, also in the middle of that. The
spyglass stays one for everybody and everything: recipes, advancements, other plugins and the world.
Only the player's own game takes it for something else that looks the same (from Java 1.21.5 on). `None`
gives them the game's own back. Bedrock's spyglass is always the game's.

### A view that shakes

```rust
player.shake_camera(2.0, 40);                                    // two seconds
player.show_screen_effect(ScreenEffect::ElderGuardian);          // or Totem
```

`shake_camera` is for an earthquake, a boss that stamps its foot, a ship that runs aground: how strong
(0.5 trembles, 4 is the most) and for how many ticks. A second call takes the place of the first, and 0
ticks end it. Bedrock's game shakes its camera. Java's has nothing like it but the jerk of a blow, so
Java players get that again and again, the more often the stronger. Players of both can turn it down in
their settings, so do not let it be all that tells them of something.

`show_screen_effect` shows what the game itself shows over everything else for a moment: the ghost of
an elder guardian, or a totem of undying that springs up. It does nothing to the player.

## Pictures and maps

A plugin can draw. On a player's screen, over the game like the hotbar:

<!-- code: let pixels: Vec<u32> -->
```rust
fn content() -> Content {
    Content::new().pictures()      // the resource pack then carries what draws them
}

if server::can_show_pictures(p.id) {
    let picture = ScreenPicture { width: 64, height: 64, pixels, corner: ScreenCorner::TopRight, x: 4, y: 4 };
    server::show_picture(p.id, "map", &picture)?;      // the same name again changes it
}
server::hide_picture(p.id, "map");
```

and on maps, for everyone:

<!-- code: let pixels: Vec<u32> -->
```rust
let id = server::new_map()?;       // once: keep the id in `storage`
server::draw_map(id, 0, 0, 128, 128, &pixels)?;
server::set_map_markers(id, &[MapMarker { icon: "minecraft:player".into(), x: 64.0, y: 64.0, rotation: p.location.yaw, label: None }])?;
let item = ItemStack::new("minecraft:filled_map", 1).components(&format!("{{\"minecraft:map_id\":{id}}}"));
server::give_item(p.id, &item)?;
```

- A pixel is `0xAARRGGBB`, row by row from the top left, see-through where the alpha is
  below `0x80` and solid elsewhere.
- A picture on the screen is at most 96x96 pixels of the game's interface and 128 colours,
  in the top left, the top middle or the top right, at most 64 pixels down; a player has
  at most four. It needs the server's resource pack, which a player may refuse:
  `can_show_pictures` says who has it (from a moment after joining on). The corners are
  those of a 16:9 window at the GUI scale the game picks by itself; in a wider window the
  picture stands a little further in.
- **Items:** `server::show_item(p.id, "helmet", &item, ScreenCorner::TopRight, 3, 82)` puts an item there as a slot shows it, 16x16
  pixels, with the bar of how worn it is, the game's and every plugin's. `hide_picture` takes it away. At most twelve a player, which do
  not count among the four, and down to 200 pixels from the top. The game's own pictures come from Mojang the first time, so an item
  may turn up a moment later. Leather has its colour, and a block shows one of its sides; armour trims, the gleam
  of enchantments, the faces of heads and the number of a stack are not drawn. `server::item_durability(&item)` says how much an item
  takes before it breaks, to write beside it what is left: that less `item.damage`. Draw again when `on_inventory_change` tells of
  something, and not in every tick.
- **Over the hearts and the hunger bar:** `ScreenCorner::Hearts` and `ScreenCorner::HungerBar` put a picture of
  at most 81x9 exactly over these rows, to say more with them (what a food would fill, a poison to come). Signs are 8
  apart, hearts from the left and drumsticks from the right, and each row takes two pictures. They do not count
  among the four. The rows are there in survival and adventure mode only, and Java shows a mount's hearts in place
  of the hunger bar: take the picture away then. On Java these pictures come with the text above the
  hotbar (`send_action_bar`), which stands beside them if it is in plain English letters; with others the pictures
  are gone while it shows.
- **Beside the hotbar:** `ScreenCorner::BesideHotbar` is a place of 34x16 pixels at the right end of the hotbar, for a sign that
  somebody has to see in a fight, such as how long a move rests. It takes two pictures, which do not count among the four, and items too. It
  is there in every game mode, and on Java it comes with the text above the hotbar as those over the bars do. Java's attack
  indicator stands there for those who have set it to the hotbar, and so does what left-handed players have in their other hand.
- The whole picture travels with every change (once it is packed, a map of 70x77 pixels
  is some 2 to 3 KB, and a picture of that size in which hardly any pixel is like the next
  10 KB), so change it a few times a second at most, and draw patches of one colour where
  you can.
- No game has a call for it, so Flint draws the picture as text, with characters from the
  server's pack. On Java they are small columns, in the title of a boss bar whose bar is blank. For that the
  yellow boss bar is given up: players with such a pack see yellow bars as white ones. The
  blank bar is always the first, so pictures stay in place whatever bars come and go;
  while there are pictures, the bars one sees start 19 pixels lower.
- On Bedrock each pixel is a character, in a title that the pack keeps in the corner and
  never shows as a title. Each pixel is shown in the nearest of some 2000 colours, in the
  true corner of the window, at most 96 pixels from the side. The game has one title at a
  time: while a real one shows (`send_title`, `/title`), the picture stays as it is, and
  changes again after it.
- A map's picture is 128x128 pixels in the some 240 colours maps have (each pixel gets the
  nearest), with up to 64 of the game's own markers on it. Only what changed is sent, to
  those who carry the map, and the game itself draws nothing on it. The map is kept in the
  world for good, so make few and use them again.
- Checked with the code of the Java client that lays out text and boss bars, and with
  scripted clients, and seen in the Java game. On Bedrock what a scripted client is sent has
  been drawn again from the pack's files; it has not been seen in a real game yet.

A picture can also fill the screen: a map to look over, a board to play on.

<!-- code: let pixels: Vec<u32> -->
```rust
let (width, height, scale) = if p.edition == Edition::Java { (480, 240, 1) } else { (160, 90, 2) };
server::show_full_picture(p.id, &FullPicture { width, height, scale, pixels })?;   // again: changes it
p.hold_still(true);                                    // so that their keys are free for it
// ... server::held_keys(p.id), on_hold_slot (the mouse wheel), and where they look
server::hide_full_picture(p.id);
p.hold_still(false);
```

- Its pixels are solid (`0xRRGGBB`), at most 128 colours, each `scale` pixels of the interface wide.
  Chat, titles, forms and menus stay above it, all else is covered.
- Java: up to 480x240 pixels of the interface, from the top of the screen. Windows are 427 to 480
  of them wide, most of them, so what matters should stay 30 away from the sides. A full
  picture in much detail is 100 KB and more before packing: show a coarser one (`scale` 2) while
  it moves.
- Changes are not queued up: a player on a slow line is sent the newest picture whenever there is room
  for one, and never sees what is in between. So how often you change it is for the eye alone.
- Bedrock: a `scale` of 2 and up to 240x135 pixels, in the middle; phones have room for some 160x90.
  It changes six times a second at most.
- **Give everyone a way out.** The picture covers the hotbar, and nobody has tried yet how well the
  buttons on a phone's screen can be seen above it. So let anything close it that a player may press:
  sneaking (`on_toggle_sneak`), jumping (`held_keys`), another slot (`on_hold_slot`); say so in
  the picture itself or in chat; and close it when they die or go to another dimension. The example `atlas`
  (`/atlas full`) does all this. If your plugin crashes, the server takes its pictures away and
  lets go of those it held still.
- Checked as the small pictures are.

## Fog for one Bedrock player

A fog file in the pack is the same for everybody. `set_fogs` lays one over the biome's for a single
player, such as clearer water for who wears a diver's helmet:

<!-- code: const CLEAR_WATER: &str = "{}" -->
```rust
Content::new().bedrock_file("fogs/clear_water.json", CLEAR_WATER)  // "identifier": "diver:clear_water"

player.set_fogs(&["diver:clear_water"])?;                          // and set_fogs(&[]) to take it back
```

What the file does not say stays as the biome has it. Java players notice nothing of it.

## Fog and sky for one Java player

On Java, timelines change the fog and the colours of the sky with a clock. Bring a clock of your own and
a timeline that goes by it, and each player can have another time on it:

```rust
Content::new()
    .world_file("storms/world_clock/haze.json", "{}")
    // At 0 all is as ever, at 1000 the fog is 5% as far away.
    .world_file("storms/timeline/haze.json", r#"{"clock": "storms:haze", "tracks": {
        "minecraft:visual/fog_end_distance": {"modifier": "multiply", "keyframes": [{"ticks": 0, "value": 1.0}, {"ticks": 1000, "value": 0.05}]}}}"#)
    .world_file("minecraft/tags/timeline/in_overworld.json", r#"{"values": ["storms:haze"]}"#)

player.set_clock("storms:haze", Some(PlayerTime { ticks: 400, moving: false }))?;  // None: the world's again
```

Pause the clock itself (`/time of storms:haze pause`), or it goes on for everyone. A step of it every tick or
two looks smooth. Bedrock players and those with Java before 26.1 notice nothing of it.

## The server list

```rust
server::set_server_list(Some(&ServerList::new()
    .motd("§6Build contest tonight\n§7Doors open at eight")
    .line("§eAda leads with 12 points")))?;
```

What the entry leaves out stays as the owner set it: the text (`motd`, up to two lines; Bedrock
shows the first as the server's name), the numbers of players (only what is said: more than
`max_players` never get in), the lines Java shows at the mouse and Java's picture (`icon`, a
PNG of 64 by 64). It is asked for by people who are not on the server, so the plugin is not
called: set it again when it should say something else. It ends when your plugin stops.
