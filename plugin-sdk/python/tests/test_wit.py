"""What is made of flint.wit: the tables, the types for editors, and builds that go wrong."""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from harness import API, ROOT, build
from flint_plugin_build import generate
from flint_plugin_build.__main__ import new_plugin
from flint_plugin_build.wit import read_wit, snake, wit_of


class Made(unittest.TestCase):
    def test_every_default_belongs_to_a_field(self):
        self.assertEqual(generate.stray_defaults(API, build.defaults()), [])

    def test_the_types_can_be_read(self):
        stubs = generate.Stubs(API, build.defaults())
        for name in ("types", "server", "on"):
            compile(getattr(stubs, name)(), f"{name}.pyi", "exec")
        self.assertIn("def send_message(player: HasId, message: Mapping[str, Any] | Sequence[str | Mapping[str, Any]] | str) -> None:", stubs.server())
        self.assertIn("def __init__(self, x: int, y: int, z: int, dimension: DimensionLike = 'overworld') -> None: ...", stubs.types())


class Asked(unittest.TestCase):
    def asked(self, source: str) -> list[str]:
        """What the file of a plugin with this code asks the server for."""
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "plugin.py").write_text(source, "utf-8")
            # (The copy of the SDK that a new plugin's folder has is no part of it.)
            Path(folder, "flint-plugin").mkdir()
            Path(folder, "flint-plugin", "all.py").write_text("server.kick(1)")
            named = build.named_in(Path(folder))
        read = read_wit(wit_of(build.source("flint.wit").read_text("utf-8"), lambda name: named(snake(name))))
        self.assertEqual((len(read.events), read.types), (len(API.events), API.types), "nothing else goes")
        return [f.name for f in read.functions]

    def test_a_plugin_asks_for_what_it_names(self):
        little = self.asked("server.add_ban('Eve')")
        self.assertTrue("add-ban" in little and "log" in little and len(little) < 80, little)
        self.assertFalse({"kick", "http-send", "create-world", "tcp-listen", "set-operator", "drop-item"} & set(little))
        for code, call in {"fetch('https://a.org')": "http-send", "websocket('wss://a.org')": "socket-open", "tcp.listen(25)": "tcp-listen"}.items():
            self.assertIn(call, self.asked(code))
        for code in ("getattr(server, name)()", "vars(server)", "server.__dict__[name]"):
            self.assertEqual(self.asked(code), [f.name for f in API.functions], code)


class Unknown(unittest.TestCase):
    def odd(self, source: str) -> list[str]:
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "plugin.py").write_text(source, "utf-8")
            return build.unknown_in(Path(folder), [snake(f.name) for f in API.functions])

    def test_calls_that_there_are_not_are_told(self):
        self.assertEqual(
            self.odd("from flint_plugin import *\na = b = 1\nserver.sendMessage(a, b)\nserver.kick(a)\nserver.xyzzy()"),
            ["plugin.py:3: there is no server.sendMessage: did you mean server.send_message?", "plugin.py:5: there is no server.xyzzy"],
        )
        for code in ('if hasattr(server, "new_call"): server.new_call()', "my = 1\nmy.server.x()", "# server.x()", "def f(server): server.x()", "server = 1\nserver.x()", "a = ("):
            self.assertEqual(self.odd(f"from flint_plugin import server\n{code}"), [], code)
        self.assertEqual(self.odd("from .mine import server\nserver.x()"), [])

    def test_events_and_commands_as_elsewhere_are_told(self):
        def odd(code):
            return self.odd(f"from flint_plugin import *\n{code}")

        none = "plugin.py:3: there is no event object: each value stands by itself, def dug(player, pos, block), and `return False` stops it"
        self.assertEqual(odd("@on.block_break\ndef dug(event):\n    event.cancel()\n    event.player.kick('a')\n    event.cancelled = True"), [none])
        self.assertEqual(odd("@on.quit\ndef left(e):\n    e.reason = 'x'"), ["plugin.py:3: there is no event object: each value stands by itself, def left(player)"])
        for code in ("@on.entity_death\ndef died(e): return e.kind", "@on.join\ndef came(event): return 1", "def helper(event): event.x = 1"):
            self.assertEqual(odd(code), [], code)
        event = "an event is told to a function below its name, such as `@on.join` above `def join(player): ...`"
        command = "`@command` above `def heal(player: Player): ...` makes /heal"
        self.assertEqual(odd("@event\ndef a(): pass\n@add_command\ndef b(): pass\nserver.on('join', a)"), [f"plugin.py:2: there is no event: {event}", f"plugin.py:4: there is no add_command: {command}", f"plugin.py:6: there is no server.on: {event}"])
        self.assertEqual(odd("def a(): raise CommandError('x')"), ['plugin.py:2: there is no CommandError: `raise Refuse("Not now")` tells whoever typed a command why not, in red'])
        self.assertEqual(odd("def a(): return Material.STONE"), ['plugin.py:2: there is no Material: blocks, items, mobs, sounds, effects and the like are their ids: `"diamond_sword"`'])
        self.assertEqual(odd("@on('playerQuit')\ndef a(): pass"), ["plugin.py:2: `on` is no function: `@on.quit` above a function has it hear of that event"])
        # Nobody calls it.
        self.assertEqual(odd("def on_join(player): player.kick('a')"), ["plugin.py:2: nobody calls on_join: `@on.join` above it makes it hear of that event"])
        for code in ("@on.join\ndef on_join(player): pass", "def on_join(player): pass\non.join(on_join)", "def on_thing(a): pass"):
            self.assertEqual(odd(code), [], code)

    def test_what_is_read_that_is_nowhere_is_told(self):
        def odd(event, code, *more):
            return [line.partition(": ")[2] for line in self.odd(f"from flint_plugin import *\nother = 1\n@on.{event}\ndef x({', '.join(more)}):\n    {code}")]

        self.assertEqual(odd("join", "player.hp, player.health, player.location.world, player.name.upper(), player.held_item.amount", "player"), [f"there is no player.{a}: did you mean player.{b}?" for a, b in (("held_item.amount", "held_item.count"), ("hp", "health"), ("location.world", "location.dimension"))])
        self.assertEqual(odd("interact", "item.data['door']", "player", "hand", "item"), ["there is no item.data: did you mean item_data(item)?"])
        self.assertEqual(
            odd("damage", "who.foo, attacker.name, attacker.nam, attacker.location.world, cause.type, amount.real", "who", "attacker", "cause", "amount"),
            [
                "there is no attacker.location.world: did you mean attacker.location.dimension?",
                "there is no attacker.nam: attacker is a number (on.damage tells player, amount, cause, attacker)",
                "there is no cause.type: cause is a text (on.damage tells player, amount, cause, attacker)",
                "there is no who.foo: it has id, uuid, name, edition, location, game_mode, health, max_health, food, level, op_level, held_item, sneaking (on.damage tells player, amount, cause, attacker)",
            ],
        )
        self.assertEqual(odd("block_break", "pos.block, pos.offset(0, 1, 0)", "player", "pos", "block"), ["there is no pos.block: server.get_block(pos) says what stands there (on.block_break tells player, pos, block)"])
        self.assertEqual(
            odd("damage", "attacker.heal(3), attacker.item_in_hand, attacker.set_health(3), player.device", "player", "attacker"),
            [
                "there is no attacker.heal: did you mean attacker.set_health(...)?",
                "there is no attacker.item_in_hand: did you mean attacker.held_item?",
                "there is no player.device: a player has it: `edition`, and server.get_client says more (on.damage tells player, amount, cause, attacker)",
            ],
        )
        self.assertEqual(odd("entity_death", "return entity.kind == 'zombie' or entity.kind in ('pig', 'a:b') or entity.name == 'x'", "entity"), [f"entity.kind is never '{kind}': it is the whole id, 'minecraft:{kind}'" for kind in ("pig", "zombie")])
        own = "from flint_plugin import *\ncontent(items=[CustomItem('ruby', 'R', b''), {'name': 'opal'}], blocks={'ore': {}})\n"
        for name, whole in {"ruby": "plugin:ruby", "opal": "plugin:opal", "ore": "plugin:ore", "stick": "minecraft:stick"}.items():
            said = self.odd(f"{own}@on.entity_death\ndef x(entity): return entity.item.id == '{name}'")
            self.assertEqual(said, [f"plugin.py:4: entity.item.id is never '{name}': it is the whole id, '{whole}'"])
        self.assertEqual(odd("join", "player.game_mode == 'Survival' or player.game_mode == 'god'", "player"), ["player.game_mode is never 'god', but one of survival, creative, adventure, spectator"])
        # What lacks its brackets.
        self.assertEqual(
            odd("death", "a = [i for i in player.inventory if i]; len(server.online_players); player.location.block.x; f'{player.killer}'; player.kick(player.name)", "player"),
            [f"{one} is a function, and what it gives is {one}()" for one in ("player.inventory", "player.killer", "player.location.block", "server.online_players")],
        )
        # What is only said of them.
        self.assertEqual(
            odd("join", "player.health = 20; player.op_level += 1; player.kills = 3; player.name = 'Al'", "player"),
            [
                "player.health is only what the server said, and to set it changes nothing in the game: player.set_health(...) does",
                "player.name is only what the server said, and to set it changes nothing in the game",
                "player.op_level is only what the server said, and to set it changes nothing in the game: server.set_operator(player.name, ...) does",
            ],
        )
        # The plugin's own is wherever it was put, and nobody calls their own `hp`.
        self.assertEqual(
            self.odd("from flint_plugin import *\n@on.join\ndef a(player): player.mined = 1; player.hp = 5\n@on.quit\ndef b(player): player.mined, player.mind"),
            [
                "plugin.py:3: there is no player.hp, and to set it changes nothing in the game: player.set_health(...) does",
                "plugin.py:5: there is no player.mind: it has id, uuid, name, edition, location, game_mode, health, max_health, food, level, op_level, held_item, sneaking (on.quit tells player)",
            ],
        )
        # What a plugin keeps: of one kind, wherever it is put there.
        self.assertEqual(
            self.odd('''from flint_plugin import *
boss = other = None
count = 0
class Boss:
    def __init__(self, at):
        self.mob = server.spawn_entity("pig", at)
        self.phase, self.either = 1, server.get_block(at)
        self.either = 5
    def tick(self):
        if self.mob.hp < 5 or self.mob.kind == "pig":
            self.mob.health = 9
        self.mob.add_effect("speed"); self.phase.x; self.either.x
@on.join
def a(player):
    global boss, other, count
    boss = server.spawn_entity("pig", player)
    boss.health = 5
    count += boss.health
    other = server.spawn_entity("pig", player)
    other = Boss(player)
def b():
    boss.hp; other.hp; count.x
    for one in [1]: one.hp
def c(boss): boss.hp
def d():
    boss = Boss()
    boss.hp
'''),
            [
                "plugin.py:10: self.mob.kind is never 'pig': it is the whole id, 'minecraft:pig'",
                "plugin.py:10: there is no self.mob.hp: did you mean self.mob.health?",
                "plugin.py:11: self.mob.health is only what the server said, and to set it changes nothing in the game: self.mob.set_health(...) does",
                "plugin.py:17: boss.health is only what the server said, and to set it changes nothing in the game: boss.set_health(...) does",
                "plugin.py:22: there is no boss.hp: did you mean boss.health?",
            ],
        )
        # What somebody has is asked of them.
        self.assertEqual(
            odd("join", "player.inventory.add_item('bread'); player.inventory.clear(); player.get_inventory().contains('bread'); player.inventory()[0]", "player"),
            [
                "there is no player.get_inventory.contains: did you mean player.count_items(...)?",
                "there is no player.inventory.add_item: did you mean player.give_item(...)?",
                "there is no player.inventory.clear: did you mean player.clear_inventory()?",
            ],
        )
        self.assertEqual(odd("join", "after(5, player.clear_effects); run = player.kick; [player.inventory() for i in server.online_players()]", "player"), [])
        for code in ("player = other; player.hp", "[player.hp for player in other]", "f = lambda player: player.hp", "player.location.dimension == 'nether'", "player.__class__"):
            self.assertEqual(odd("join", code, "player"), [], code)
        self.assertEqual(self.odd("from flint_plugin import *\ndef x(player): player.hp"), [])
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "plugin.py").write_text("from flint_plugin import *\n@on.block_break\ndef x(player, block):\n    if block == 'stone' or block in ('a', 'b'): pass\n    match block:\n        case 'c' | 'd': pass", "utf-8")
            blocks = []
            self.assertEqual(build.unknown_in(Path(folder), [], blocks), [])
        self.assertEqual(sorted(blocks), [("plugin.py:4", "block", one) for one in ("a", "b", "stone")] + [("plugin.py:5", "block", one) for one in "cd"])

    def test_what_db_and_storage_do_not_have_is_told(self):
        found = self.odd("from flint_plugin import *\ndb.execute('a')\ndb.run('a')\nstorage.save()\nstorage.get('a')\nstorage.setdefault('a', 1)\nstorage.items()")
        self.assertEqual([line.partition("`:")[0] for line in found], ["plugin.py:2: db has no `execute", "plugin.py:4: storage has no `save"])
        for code in ("from flint_plugin import server\nfrom mine import db\ndb.execute()", "from flint_plugin import *\ndb = 1\ndb.x", "from flint_plugin import *\ndef a(db): db.x"):
            self.assertEqual(self.odd(code), [], code)

    def test_what_the_server_gave_is_read_right_as_well(self):
        def odd(code, head="def x(player):"):
            return [line.partition(": ")[2] for line in self.odd(f"from flint_plugin import *\nother = []\n{head}\n    " + code.replace("\n", "\n    "))]

        self.assertEqual(
            odd("b = server.get_block((1, 2, 3))\nb.type\nif p := server.find_player('a'): p.hp\nserver.get_player(1).health.x\np.game_mode == 'god'"),
            ['there is no b.type: a block is a text, "minecraft:oak_stairs[facing=north,half=bottom]", so b.startswith("minecraft:oak_stairs") or "half=bottom" in b', "there is no p.hp: did you mean p.health?", "there is no server.get_player(...).health.x: server.get_player(...).health is a number", "p.game_mode is never 'god', but one of survival, creative, adventure, spectator"],
        )
        self.assertEqual(
            odd("all = server.online_players()\nfor p in all: p.hp\n[q.lvl.x for q in server.online_players() if q.level.x]\nall[0].hp\nall.size"),
            ["there is no p.hp: did you mean p.health?", "there is no q.level.x: q.level is a number", "there is no q.lvl: it has id, uuid, name, edition, location, game_mode, health, max_health, food, level, op_level, held_item, sneaking", "there is no all[0].hp: did you mean all[0].health?", "there is no all.size: all is a list"],
        )
        self.assertEqual(odd("call.player.hp, who.hp, call.hp", "@command\ndef x(call, who: Player, how: int):"), ["there is no call.player.hp: did you mean call.player.health?", "there is no who.hp: did you mean who.health?"])
        # A command is given its call, and not the player, unless it says so.
        self.assertEqual(
            odd("who.name, who.command, who.ask(1), who.kick()", "@command\ndef x(who):"),
            [f"who is the call of /x, which has no `{name}`: did you mean `def x(who: Player)`, which is given the player?" for name in ("ask", "kick", "name")],
        )
        self.assertEqual(odd("player.name, player.hp, player.reply('a')", "@command\ndef x(player):"), ["player is who runs /x, and has no `reply`: `def x(call)` is given the call, which has it, and call.player", "there is no player.hp: did you mean player.health?"])
        self.assertEqual(odd("player.name, player.ask(1), player.open_menu(2), player.nam", "@command\ndef x(player: Player):")[0].partition(": it has")[0], "there is no player.nam")
        for code in ("p = server.get_player(1)\np = other\np.hp", "player.hp", "other[0].hp", "server.http_get.x", "server.write_building(1, 2).decode()", "for p in other: p.hp", "server.nothing().hp"):
            self.assertEqual([one for one in odd(code) if "server.nothing" not in one], [], code)

    def test_names_that_nobody_gave_to_anything_are_told(self):
        self.assertEqual(
            self.odd("from flint_plugin import *\nimport json\n\ndef a(player):\n    log.info(jsn)\n    brodcast(json, player, Player, a, B.c, print)\n\nclass B:\n    c = [d for d in 'x']\n    e: Playr = c"),
            [
                "plugin.py:5: there is no jsn",
                'plugin.py:5: there is no log: `print(...)` writes into the log, and `server.log("warn", ...)` a warning',
                "plugin.py:6: there is no brodcast: did you mean server.broadcast?",
                "plugin.py:10: there is no Playr: did you mean Player?",
            ],
        )
        self.assertEqual(self.odd("from flint_plugin import on\nserver.broadcast('x')"), ["plugin.py:2: there is no server: write `from flint_plugin import server` at the top"])
        for code in (
            "def f():\n    global x\n    x = 1\ndef g(): return x",
            "from json import *\nloads(y)",
            "try: tomllib\nexcept NameError: pass",
            "def f(a, *b, c=1, **d):\n    def g():\n        nonlocal a\n        a = b, c, d, __file__, __name__\n    return lambda h: (h, g, [i for i in b])",
            "with open('x') as f: pass\nfor a, (b, *c) in f: a, b, c\nmatch a:\n    case {'x': d, **e} | [d, *e]: d, e\nif (n := 1): n\ntry: pass\nexcept OSError as err: err\ndel n",
            "class A:\n    x = 1\n    def f(self): return __class__, super().f(), A",
            "def top(a, b=1):\n    global x\n    x = 1\n    return [c for c in (a, b)]\nprint(x)",
        ):
            self.assertEqual(self.odd(code), [], code)

    def test_calls_without_their_brackets_are_told(self):
        self.assertEqual(
            self.odd(
                "from flint_plugin import *\nplayers = server.online_players\nGame(server.online_players, tick=server.current_tick)\nawait_all(*server.teams)\n\n"
                "def Game(*a, **b): ...\ndef await_all(*a): ...\nafter(20, server.save_world)\nevery(20, server.broadcast)\nall = server.online_players\nall()\nf = [server.online_players]"
            ),
            [f"plugin.py:{line}: server.{name} is a function, and what it gives is server.{name}()" for line, name in ((2, "online_players"), (3, "current_tick"), (3, "online_players"), (4, "teams"))],
        )

    def test_the_package_by_its_own_name(self):
        code = "import flint_plugin as flint\nfrom flint_plugin import types\nflint.server.broadcast('x'); flint.types; flint.Player; flint.%s"
        self.assertEqual(self.odd(code % "storage"), [])
        self.assertRegex(self.odd(code % "run(x())")[0], r"^plugin.py:3: flint_plugin has no run: `asyncio.create_task\(turn\(\)\)` starts")
        self.assertRegex(self.odd(code % "command_handler")[0], r"^plugin.py:3: flint_plugin has no command_handler")


class Builds(unittest.TestCase):
    def built(self, source: str, name="plugin.py") -> str:
        """What the tool says of a plugin that cannot be built."""
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "helper.py").write_text("def broken():\n    return 1 // 0\n")
            Path(folder, name).write_text(source, "utf-8")
            with self.assertRaises(build.Problem) as caught:
                build.build(folder)
            return str(caught.exception)

    def test_what_is_wrong_is_told_with_its_place(self):
        self.assertRegex(self.built("from flint_plugin import *\n\ndef x(:\n    pass\n"), r'(?s)File "plugin.py", line 3.*SyntaxError')
        self.assertEqual(
            self.built("import helper\n\nhelper.broken()\n"),
            "ZeroDivisionError: division by zero\n  at helper.py:2, in broken: return 1 // 0\n  at plugin.py:3, in <module>: helper.broken()",
        )
        said = self.built("from flint_plugin import *\nserver.broadcast('hi')\n")
        self.assertTrue(said.startswith("RuntimeError: server.broadcast was called while the plugin was being built.") and said.endswith("at plugin.py:2, in <module>: server.broadcast('hi')"), said)
        self.assertRegex(self.built("", "other.py"), "has no plugin.py")

    def test_a_new_plugin_can_be_built(self):
        with tempfile.TemporaryDirectory() as folder:
            new_plugin(f"{folder}/my-plugin")
            made = build.build(f"{folder}/my-plugin")
            self.assertEqual((made.id, made.version, made.wasm[:4]), ("my-plugin", API.version, b"\0asm"))
            with open(f"{folder}/my-plugin/pyproject.toml", "a", encoding="utf-8") as project:
                project.write("\n[tool.flint]\nimpact = 11\n")
            with self.assertRaisesRegex(build.Problem, "impact is 11, not a whole number from 1 to 10"):
                build.build(f"{folder}/my-plugin")
            self.assertEqual(build.impact_of({"tool": {"flint": {"impact": 10}}}), b"\0\x0f\x0cflint:impact10")
            with self.assertRaisesRegex(build.Problem, "is not empty"):
                new_plugin(f"{folder}/my-plugin")
            with self.assertRaisesRegex(build.Problem, "cannot be a plugin's name"):
                new_plugin(f"{folder}/My Plugin")

    def test_the_examples_go_by_the_types(self):
        try:
            import mypy  # noqa: F401
        except ImportError:
            self.skipTest("mypy is not here")
        build.write_types()
        for example in [*sorted((ROOT / "examples").iterdir()), ROOT / "tests/ground-python"]:
            run = subprocess.run(
                [sys.executable, "-m", "mypy", "--check-untyped-defs", "--follow-imports=silent", "--no-incremental", "plugin.py"],
                cwd=example, env={**os.environ, "MYPYPATH": str(ROOT)}, capture_output=True, text=True,
            )  # fmt: skip
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)


if __name__ == "__main__":
    unittest.main()
