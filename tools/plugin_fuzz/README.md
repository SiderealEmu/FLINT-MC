# Random calls of the plugin API

`plugin.js` is a plugin that calls every function the plugin API has (it reads them from
`flint:tables`, so new ones are in by themselves) with random values: names that exist and names
that do not, places near a player, numbers at their limits, NaN, texts of 70,000 letters. It hears of every
event too, and answers some of them (`--answers`, in a hundred) with a random one of the answers
there are. For that `run.py` lets things happen around the player: mobs, fires, blows, weather; and
the player acts too. Each call and answer is written to the log before it is made.

```sh
(cd plugin-sdk/js && npm install)
python3 tools/plugin_fuzz/run.py target/release/flint --cache cache --seed 5 --secs 60
```

A plugin must not be able to end the server, hold it up for long or send players away with any of
this. `run.py` prints panics, errors and calls that took more than 100 ms; `/mess` in the console
says for each function how often it went well. The same seed makes the same calls as long as the
world answers the same; `--from` and `--until` pick a stretch of them, `--only` and `--skip`
functions. The settings can be changed while the server runs (`plugins/mess/config.toml`).
With `--part 1/12` to `--part 12/12` each function is called some 500 times in a minute instead of 50, which finds what only one
value in a hundred brings about.
With `--long 20000` only what takes lists is called, and one list of each call has so many things in it: a plugin that asks for
too much gets an error, and must not hold the game up.
With `--many 20000` each function is called so often in a row, half of the names being new each time, and it says after which
of them the server had 10 MB more than before: what the server keeps for a plugin must have an end.
`--reload 4` starts the plugin anew every four seconds, with other calls each time, while those named
with `--with` go on.

With `--things 60` the plugin brings 60 random items (`mess:i0` and on), as many blocks (`mess:b0`) and some models,
mobs with shapes and movements, sounds, recipes, enchantments, paintings, particles and so on (`things.js`,
`moving.js`), other ones for each `--seed`. What is not allowed about one is told in the server's log, and it is left
out. With `--stay` it goes on in the world of the last run: with another seed, blocks that lie there and items in chests
are other ones now, or gone. The real Java game says in its log which pictures and models it misses; it takes a look to
see whether a block looks as it should. Bedrock's says nothing, so `packs.py` checks what its players are given: that
every picture, shape, animation, sound and property that is named somewhere is there.

```sh
bedrock_diff listen -url http://127.0.0.1:19190 -for 10s -keep out
python3 tools/plugin_fuzz/packs.py out
```

What clients make of it needs a client that is as strict as the real ones. Start the server with
`--alone --secs 600` and join it:

- the real Java game without a screen, `tools/java_client` (`tools/older` for older versions): it
  leaves over what it cannot read, and says why in `debug/disconnect-*.txt` in its folder;
- `bedrock_diff listen -url http://127.0.0.1:19190 -for 5m` (`tools/bedrock_diff`): prints packets
  that do not decode, numbers that are none and texts that are no text.

## Everything that plugins bring

`show.py` is for plugins that are real ones. It goes through all blocks, items, mobs and commands of the plugins in a folder
before a Bedrock player who reads strictly (`show.js` does it, with `server.registry` and `server.commands`), and
fails when a packet is wrong, the player is sent away, a plugin does not run or the server writes an error:

```sh
(cd tools/bedrock_diff && go build -o bedrock_diff .)
.github/scripts/fetch_published_plugins.sh /tmp/published/plugins
python3 tools/plugin_fuzz/show.py target/release/flint /tmp/published/plugins
```

The checks on GitHub do that with the published plugins (`ci.yml`, part 4 of the Bedrock test).

## Packs with mistakes in them

Data packs and resource packs in the plugins folder come from anybody. `bend.py` takes files out of real ones (Mojang's
client.jar has both kinds), breaks each in one to three places at random, starts the server with them, lets it make land and
use them, and tells of every start that ended in a crash, took too long or filled the memory:

```sh
python3 tools/plugin_fuzz/bend.py target/release/flint --cache cache --from client.jar --rounds 100 --seed 3
python3 tools/plugin_fuzz/bend.py target/release/flint --cache cache --from client.jar --only data/minecraft/worldgen --files 40 --land 4
python3 tools/plugin_fuzz/bend.py target/release/flint --cache cache --again /tmp/flint_bend/found-3026
```

It finds out by itself which files did it, and leaves them in a folder (`found-...`), with which `--again` starts once more.
A server that says what is wrong with a registry and does not start ("refused") is as it should be: so does Mojang's. Those
files are then left out, and it tries again with the rest.
