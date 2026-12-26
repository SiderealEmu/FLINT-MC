# Set up your own Flint server

This guide is for you if you have never run a server before. At the end you have a Minecraft
server on your own computer that Java and Bedrock players can join, with backups, and you know
what to do when something goes wrong. Plan about 15 minutes, most of it for the last part, letting
friends in from the internet.

> [!WARNING]
> Flint is young and still has bugs. Turn on [backups](#6-turn-on-backups) before you build
> anything you would miss.

**You need** a 64-bit computer with Windows (Intel or AMD), Linux (Intel, AMD or ARM), or a Mac with
an Apple chip (M1 or newer). There is no download for Macs with an Intel chip. You don't need to
install Java or anything else.

1. [Download Flint](#1-download-flint)
2. [Start it](#2-start-it)
3. [Join](#3-join)
4. [Make yourself an operator](#4-make-yourself-an-operator)
5. [Change the settings](#5-change-the-settings)
6. [Turn on backups](#6-turn-on-backups)
7. [Let friends in from the internet](#7-let-friends-in-from-the-internet)
8. [Undo damage](#8-undo-damage)
9. [Add plugins](#9-add-plugins)
10. [Update](#10-update)
11. [When something goes wrong](#11-when-something-goes-wrong)

## 1. Download Flint

Make a new, empty folder for your server, for example `Flint` in your home folder. Flint keeps
everything in there: the world, the settings and the backups.

On a Mac, go on with [step 2](#mac): the download is part of it. Otherwise, get the file for your system from the
[download page](https://github.com/SiderealEmu/FLINT-MC/releases/tag/dev-build), under *Assets*:

| Your computer | File |
| --- | --- |
| Windows | `flint-windows-x86_64.exe` |
| Linux, Intel or AMD | `flint-linux-x86_64` |
| Linux, ARM | `flint-linux-arm64` |

Put it into your folder. Then rename it to `flint.exe` on Windows, or `flint` on Linux. The
rest of this guide uses those names.

## 2. Start it

### Windows

Double-click `flint.exe`. A black window opens: that is the server's console.

- If Windows says it protected your PC, that is because Flint's file is not signed. Click *More info*,
  then *Run anyway*.
- If Windows asks about the firewall, allow access. Otherwise nobody else can join.

### Mac

Open the *Terminal* app and type these lines. The first one goes to your folder; change it if yours is
somewhere else.

```sh
cd ~/Flint
curl -L -o flint https://github.com/SiderealEmu/FLINT-MC/releases/download/dev-build/flint-macos-arm64
chmod +x flint
./flint
```

The second line downloads Flint, so you don't need the file from your browser. If macOS asks whether Flint may accept
connections or find devices on your network, allow it.

If you use the file from your browser instead, `./flint` seems to hang, and macOS says that Apple could not verify it, because Flint's
file is not signed. Click *Done*, not *Move to Trash*, and download it with the line above.

### Linux

```sh
cd ~/Flint
chmod +x flint
./flint
```

### What you should see

The first start downloads Minecraft's own server files from Mojang (about 65 MB, once). It also measures for a
second or two how fast your computer is, and [chooses settings that fit it](technical.md#fitting-the-machine). Then it
makes a new world, and a line says:

```
[06:12:23 INFO] Flint ready in 13.2 ms
```

A line after it with `WARN` tells you if players of one edition can't join. If the server stops instead, or a line
says `ERROR`, see [When something goes wrong](#11-when-something-goes-wrong).

The server runs as long as this window is open. You can type commands into it, without a `/` in front.
Two to know from the start:

- `list` says who is online.
- `stop` saves the world and ends the server. **Always stop it this way** (Ctrl+C does the same) instead
  of closing the window.

To start the server again, do the same as before: double-click it, or `./flint` in its folder.

## 3. Join

Your game has to be up to date: Java Edition 26.4.1 or Bedrock Edition 1.26.71. Older Java versions
down to 1.20 can join as well ([what they see](older-java.md)).

On the same network as the server, it appears in the game by itself: in Java under *Multiplayer*, in
Bedrock on the *Servers* or *Worlds* screen among the LAN games. If it does not, add it by its address.

**The address** is:

- `localhost` if the game runs on the same computer as the server.
- The server computer's local address if you are on the same network. It looks like `192.168.1.20`.
  To find it, type `ipconfig` in a terminal on Windows (the line *IPv4 Address*), `ipconfig getifaddr en0` on a
  Mac, or `hostname -I` on Linux.
- Your public address if you are somewhere else. That needs [one more step](#7-let-friends-in-from-the-internet).

| Your game | What to do |
| --- | --- |
| **Java** | *Multiplayer*, *Add Server*, and type the address. |
| **Bedrock** on a phone, tablet or PC | *Play*, *Servers*, *Add Server*. Type the address, and `19132` as the port. The game may ask once whether you trust the server. |
| **Xbox, PlayStation, Switch** | On the same network, look among the LAN games. Consoles have no button to add a server by address. For joining from elsewhere, see [Joining from a console](consoles.md). |

Bedrock players may be asked to download a small resource pack when they join. Flint makes it so that
fights look the same on both editions.

## 4. Make yourself an operator

An operator may use commands such as `/gamemode` and `/tp` in the game. Type this in the server's console, with
your own name:

```
op Steve
```

It answers `Made Steve a server operator`. If you play on Bedrock, join the server once first, because Flint can't look
up Bedrock names. A name with a space in it works like any other: `op Two Words`.

In the console, the Tab key completes what you type, and the arrow keys bring back earlier lines.

`deop Steve` takes the rights away again.

As soon as there is an operator, everyone else can no longer build within 16 blocks of the world's
spawn. Minecraft's own server does that, too. Set `spawn_protection = 0` in the settings if you don't want it.

### Only let in people you know

Do this before you open the server to the internet. In the console:

1. Type `whitelist add Steve` with your own name, and the same for each friend who plays on Java.
2. Type `whitelist on`. From now on only people on the list can join. It stays on when you restart the server.
3. Ask your friends on Bedrock to try to join. They are turned away, and the console shows the line that lets them in, such
   as `whitelist add "Two Words"`. Type it, and they can join.

`whitelist off` opens the server to everyone again.

To remove someone for good, type `ban Alex`. `pardon Alex` lets them back in.

## 5. Change the settings

All settings are in the file `flint.toml` in your server's folder. Stop the server, open the file with a
text editor such as Notepad or TextEdit, change what you like, save it and start the server again. Each setting has an
explanation above it.

These are the ones most people change:

| Setting | What it does |
| --- | --- |
| `motd = "A Flint server"` | The name shown in the server list. |
| `max_players = 100` | How many can be online at once. |
| `gamemode = "survival"` | `survival`, `creative`, `adventure` or `spectator`, for new players. |
| `difficulty = "easy"` | `peaceful`, `easy`, `normal` or `hard`. |
| `pvp = true` | `false`: players can't hurt each other. |
| `view_distance = "auto"` | How far players can see, in chunks. `"auto"` fits your computer. A low number such as `10` saves memory and bandwidth. |
| `world = "world"` | The world's folder. Another name makes a new world and leaves the old one alone. |
| `seed = ""` | The seed. It only counts for a new world. |

Keep the quotation marks where there are some. When you start the server, look for lines that say `flint.toml`: Flint tells you
about settings it doesn't know, such as misspelled ones, but not about every wrong value.

Leave `online_mode = true` as it is. It makes sure that players are who they say they are.

[All settings](technical.md#configuration-flinttoml) are explained in the technical details.

### Use a world you already have

Copy the folder of a world from Java Edition (1.18 or newer) into the server's folder
and put its name into `world`. Use a copy, because older versions of the game can't open the world
afterwards. Bedrock worlds don't work.

### Move here from another server

If you already run Minecraft's own server for Java Edition, Paper or Spigot (1.18 or newer), Flint takes over
what it can:

1. Stop the old server and make a copy of its whole folder. Work with the copy.
2. Put Flint into the copy, next to `server.properties`, and [start it](#2-start-it).

The world with its Nether and End, the players' things, operators, the whitelist, bans and data packs come along. The first
start writes the settings of `server.properties` into a new `flint.toml` and says which ones. From then on only
`flint.toml` counts. The old server's `.jar` file, `libraries` and `versions` are not needed any more. If a script started it
with options such as `--nogui`, `--port` or `--world`, Flint takes the same ones (`./flint --help` lists them).

Plugins for Paper and Spigot, what they saved, worlds they added, and the settings in `bukkit.yml`, `spigot.yml` and `config` don't come
along. Flint names the ones it finds in the `plugins` folder, and [this list](../plugin-sdk/guide/paper.md#where-the-well-known-plugins-work-is)
says where their work is done here. Groups and ranks from LuckPerms do come along, with
[`/perm import`](../plugin-sdk/guide/server.md#permissions).

If your players came through a proxy such as Velocity or BungeeCord, don't move yet: Flint can't check whom a proxy sends.

## 6. Turn on backups

In `flint.toml`, find `[backup]` and change the first setting:

```toml
[backup]
every_minutes = 60
```

After a restart, Flint takes a backup every hour while somebody plays, and deletes old ones by itself. It
holds the game for a few thousandths of a second, and only what has changed takes up room.

You can also take one whenever you want, in the console or, as an operator, in the game (with a `/`):

| Command | What it does |
| --- | --- |
| `backup now before the party` | Takes a backup with that name. It stays until you delete it. |
| `backup list` | Shows your backups and their numbers. |
| `backup restore 2` | Takes the world back to number 2. It asks you to confirm first. |

A restore takes back everything: the land, and what players carry. The world as it was just before is
backed up first, so you can change your mind. Players stay connected during a restore.

If the server no longer starts, type this in [a terminal in its folder](#11-when-something-goes-wrong). It lists your backups,
and takes the world back to number 2:

```
./flint --backups
./flint --restore 2
```

On Windows, write `.\flint.exe` instead of `./flint`.

**Copy your backups to another disk or computer now and then.** They don't help when the disk they are on
breaks. Copy the `backups` folder, and with it `flint.toml`, the `plugins` folder, all files that end in `.json`, and `nethernet-key.pem`:
those are not part of a backup. More: [Backups](backups.md).

## 7. Let friends in from the internet

People on your own network can already join. For everyone else, your router has to pass their connections on to
the server. This is called *port forwarding*.

1. Open your router's settings in a web browser. The address is often on a sticker on the router.
2. Look for *Port forwarding* and add these, all to the local address of the server computer:

   | Port | Type | For |
   | --- | --- | --- |
   | 25565 | TCP | Java players |
   | 19132 | TCP **and** UDP | Bedrock players |

3. Allow the same ports in the firewall of the server computer if it has one.
4. Look up your public address, for example by searching the web for "what is my IP", and give it to your friends.

Routers differ a lot, so search for the name of yours together with "port forwarding" if you get stuck. Some internet
providers share one address between many customers, and then forwarding can't work. A rented server doesn't have that problem.

Your friends see your public address. Only give it to people you trust, and
[let in only people you know](#only-let-in-people-you-know).

## 8. Undo damage

Flint can remember who changed what, and take back what one player did without touching the rest. Turn it on
**before** you need it, because it only knows what happened from then on:

```toml
[history]
enabled = true
```

After a restart, an operator can type in the game:

| Command | What it does |
| --- | --- |
| `/history inspect` | Click a block to see who changed it. The same command again ends it. |
| `/history player Alex` | Shows the latest things Alex did. |
| `/rollback player Alex 2h` | Takes back what Alex did in the last two hours. |
| `/rollback area 20 1h` | Takes back everything within 20 blocks around you in the last hour. |
| `/rollback undo` | Puts back what the last rollback took away. |

More: [History and rollbacks](rollbacks.md).

## 9. Add plugins

Plugins add things to your server, and they work for Java and Bedrock players alike. Nobody has to install
anything in their game. Flint has its own kind of plugins, files that end in `.wasm`. Plugins for Paper, Spigot or
Bukkit (`.jar` files) don't work. If there are some in the folder, `plugins` in the console says what they are, and what does the
same in Flint where that is built in.

1. Put the `.wasm` file into the `plugins` folder.
2. Type `plugins reload changed` in the console. The plugins you have already go on meanwhile. A plugin with new blocks or items may need a restart; Flint tells you so.
3. Type `plugins`. It lists the plugins that run, and says what is wrong with those that don't.

Flint can also fetch a plugin itself, from its author's page on GitHub or from a web address:

```
plugins get github:someone/shop
```

`plugins find shop` looks for plugins on GitHub, and `plugins find github:someone/shop` tells which ones are there.

It finds data packs on [Modrinth](https://modrinth.com) too, and gets them with what they need. Java and Bedrock players both have them.
New land, dimensions and pictures come with the next start of the server, and Flint tells you when a pack needs one:

```
plugins get modrinth:terralith
```

To switch a plugin off, type `plugins off shop`. To remove it, type `plugins remove shop`.

Plugins can't reach the files on your computer, but in the game they can do a lot. Only use plugins from people you trust.
Flint's official ones are at [FLINT-MC-PLUGINS](https://github.com/SiderealEmu/FLINT-MC-PLUGINS), and
[the plugin guide](../plugin-sdk/README.md#running-plugins) has more commands.

## 10. Update

When Minecraft on your players' devices updates, your server needs a newer Flint before they can join again.

1. Type `backup now before the update`, then `stop`.
2. Rename the old file, for example to `flint-old` (`flint-old.exe` on Windows), so that you can go back.
3. Download the new file into the same folder and rename it, as in [step 1](#1-download-flint). On a Mac, use the `curl` and
   `chmod` lines of [step 2](#mac).
4. If you use plugins or data packs, ask the new version whether they still work: `./flint --check-plugins`, or `.\flint.exe --check-plugins` on Windows.
5. Start the server as always. Your world and settings stay.

If the new version makes trouble, stop it, go back to the old file, and use it to
[restore](#6-turn-on-backups) the backup you made.

On Linux and Mac you can also update without disconnecting anyone: put the new file in place with
`mv new-flint flint` while the server runs, and type `upgrade` in the console ([how it works](live-updates.md)).

## 11. When something goes wrong

Read what the server said first. Lines with `ERROR` tell you what is wrong. If the window has already closed, open the file
`latest.log` in the `logs` folder with a text editor: everything the window showed is in there, too. The logs of earlier
days and starts are beside it, packed (`.log.gz`).

Some steps need a terminal in the server's folder. On Windows, right-click an empty spot in the folder and choose *Open in
Terminal* (on Windows 10: hold Shift while you right-click, and choose *Open PowerShell window here*).

| What you see | What to do |
| --- | --- |
| `cannot download ... server.jar` at the first start | Flint can't reach Mojang. Check your internet connection and firewall, then start it again. |
| `config error: flint.toml: ...` | There is a typing mistake in `flint.toml`. The message shows the line. If you can't find it, rename the file and start Flint: it makes a new one with the normal settings. |
| `another program already uses port ...` | Usually another Minecraft server is still running, or Flint itself. Stop it and start Flint again. If only one edition's port is taken, Flint runs, but players of that edition can't join until you do this. |
| `world is in use by another server` | Flint is still running. On a Mac or Linux it goes on when you close its window. `pkill flint` stops it and saves the world. On Windows, look for it in the Task Manager. |
| `Permission denied` on a Mac or Linux | Type `chmod +x flint` first. |
| `there is no setting ...` | A setting in `flint.toml` is misspelled or in the wrong section. The message has the line and often the right name. |
| `That player does not exist` | There is no Java player of that name, or it is a Bedrock player who has not tried to join yet. |
| `Mojang did not answer who ... is` | Try again in a moment. |
| You are not on the list ("not white-listed") | Type `whitelist add` and your name in the console. |
| The server is not in the game's list | Add it by its address. Both devices have to be on the same network, and guest Wi-Fi often keeps devices apart. |
| It works at home, but not for friends elsewhere | Check the [port forwarding](#7-let-friends-in-from-the-internet). Bedrock needs port 19132 for both TCP and UDP. |
| A message about an old client or server | The game and the server are on different versions. Update the older one of the two. |
| Friends can't build near the spawn | That is the [spawn protection](#4-make-yourself-an-operator). |
| A plugin is `not used` | The message says why. If it needs a newer Flint, [update](#10-update). |
| The game stutters | Set `view_distance` in `flint.toml` to a lower number, such as `10`. With plugins, type `plugins times` in the console to see whether one is slow. |
| The computer crashed | Start Flint again. It saves every five minutes, so at most the last few minutes are lost. |

### Tell us about it

If this didn't help, please [open an issue](https://github.com/SiderealEmu/FLINT-MC/issues). It helps us most if you
write:

- what you did, what happened, and what you expected
- the version: `./flint --version`, or `.\flint.exe --version` on Windows
- your system, and the edition and device the player was on
- the last lines of `logs/latest.log`. Look through them first: the log has players' names, their internet addresses and what they
  wrote in the chat. Take out what others should not see.
