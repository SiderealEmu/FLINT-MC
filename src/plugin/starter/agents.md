# {id}, a plugin for Flint

Flint is a Minecraft server that Java and Bedrock players join at the same time. This folder makes one plugin for it. The plugin
runs on the server alone: players install nothing. This page is for whoever works on it, people and coding agents.

## Building and testing

```sh
{build}
flint --test-plugin
```

- The code is in `{code}`, and the build makes `{made}`. {tools}
- `flint --test-plugin` plays the tests in `tests` without a game, each of them once with Java players and once with Bedrock players,
  and says on which line one failed and what the player saw instead. It ends with an error then. Write a test for whatever you
  add: [`{sdk}/{guide}`]({sdk}/{guide}#testing-a-plugin) has all lines a test can have.
- To use it, put `{made}` into the server's `plugins` folder and type `/plugins reload changed`.

## Where things are written down

- [`{sdk}/README.md`]({sdk}/README.md): {page}
- [`{sdk}/{guide}`]({sdk}/{guide}#what-a-plugin-can-do) has a table of all that plugins can do, with links to the chapters in `{sdk}/guide`.
- `{sdk}/wit/flint.wit` is the whole API, each call, event and value with what it does. Search it before you decide that something cannot be
  done, or guess a name. What is `set-health` there is {spelled} here.
- `{sdk}` is a copy of Flint's own and not to be changed: `flint --new-plugin <this folder>` with a newer Flint renews it.

## Good to know

- Flint has an API of its own. Names from Bukkit, Paper, Fabric or Bedrock's scripts are not in it, though most of what they do is, under
  other names.
- What a plugin is told of a player, a mob or a block is how it was then. Keep the `id` or the `uuid`, and ask the server again later. The
  `id` is another one after they left and came back, the `uuid` stays.
- Time is counted in ticks, twenty to a second: a cooldown of 60 is over after three seconds, one of 3 at once.
- The game waits while a plugin works: do later what has time, and give long work to a job (`{sdk}/guide/events.md`). A plugin that keeps the
  game waiting for more than a second is stopped.
- What is to last goes into the plugin's storage or its database (`{sdk}/guide/data.md`). What it keeps in variables is gone when the server
  stops or the plugin is loaded again.
- Its own items, blocks, mobs and recipes begin with its id, as in `{id}:ruby`, and so do its permissions, as in `{id}.use`.
- Do not tell Java and Bedrock players apart. Texts, forms, menus, items and blocks work for both, and the guide says where one of them sees less.
