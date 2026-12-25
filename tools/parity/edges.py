#!/usr/bin/env python3
"""Commands, numbers and nesting at their edges, on vanilla and Flint side by side.

    edges.py VANILLA_RCON FLINT_RCON commands|numbers|written|blocks|deep [--worlds VANILLA_WORLD FLINT_WORLD]
    edges.py 0 FLINT_RCON everyone --reports REPORTS
    edges.py 0 FLINT_RCON items|rules --game FLINT_PORT

commands  the commands of edges.txt, one after the other: empty boxes, the smallest and largest
          numbers, things that are not there
numbers   the second half of edges.txt with numbers without an end, just too large, and negative,
          in every place that takes one
written   infinite values stored into the data of all kinds of mobs and things, which then live for
          a few ticks
blocks    the same, and the smallest and largest whole numbers, in the data of blocks
everyone  the same in every number that entities of all kinds have, a field of each kind at a time;
          only asked of Flint, which has to live through it without a long tick (REPORTS: what
          vanilla's data generator writes)
items     the same in every number of every item component: a player eats, drinks, shoots, throws, wears
          and hits with such items and digs and places them, a zombie and an armor stand wear them, a
          dispenser fires them; only asked of Flint
rules     every game rule with a number at the smallest and largest it takes, while a player dies and is
          born again among mobs, fire, water, rain and carts; only asked of Flint
deep      functions of very deep nesting, and such as call themselves or wrap data into itself, in a
          pack this puts into both worlds (`--worlds`)

What differs is printed. The two servers need flat worlds without structures and with RCON (password
"parity"), as command_fuzz.py. Some of these stop vanilla: a very large angle hangs it, so commands
that turn something are only asked of Flint, which has to live. Counts of entities and heights of
what falls differ by chance.
"""
import argparse
import json
import os
import re
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import command_fuzz as cf  # noqa: E402

NINES = "9" * 400
# The most a double and a float can be, nearly: twice of it has no end.
MOST, MOST_FLOAT = "17" + "0" * 307, "4" + "0" * 38


def lists():
    parts = [[], []]
    at = -1
    for line in open(os.path.join(HERE, "edges.txt")):
        if line.startswith("# "):
            at += 1
        else:
            parts[at].append(line.rstrip("\n"))
    return parts


class Both:
    def __init__(self, ports):
        self.ports, self.con = ports, [cf.Rcon(p) for p in ports]
        self.asked = self.differ = 0

    def ask(self, i, c):
        try:
            return cf.plain(self.con[i].cmd(c), c)
        except (EOFError, OSError) as e:
            time.sleep(1.5)
            try:
                self.con[i] = cf.Rcon(self.ports[i])
            except OSError:
                sys.exit(f"{('Vanilla', 'Flint')[i]} is gone after: {short(c)}")
            return f"<{type(e).__name__}>"

    def quietly(self, *commands):
        for c in commands:
            for i in (0, 1):
                self.ask(i, c)

    def compare(self, c, only_flint=False):
        self.asked += 1
        y = self.ask(1, c)
        x = y if only_flint else self.ask(0, c)
        if x != y or y.startswith("<"):
            self.differ += 1
            print(f"{short(c)}\n   V {short(x)[:260]!r}\n   F {short(y)[:260]!r}", flush=True)


def short(s):
    return s.replace(NINES, "NINES").replace(MOST, "MOST").replace(MOST_FLOAT, "MOST_FLOAT")[:400]


def numbers(b, templates):
    b.quietly("forceload add 0 0", "scoreboard objectives add n dummy", "kill @e[type=!player]")
    for t in templates:
        turns = re.search(r"rotat|3 -58 3 ([~#]|0 #)|facing|Rotation", t) and "e[" not in t
        for n in (NINES, MOST, MOST_FLOAT, "-" + NINES, "2147483648", "9223372036854775808"):
            c = t.replace("#", n).replace("--", "")
            if len(c) > 1440:  # (All that vanilla's RCON takes.)
                continue
            b.quietly("kill @e[type=!player]", "summon husk 3 -58 3 {Tags:[q],NoAI:1b,NoGravity:1b}")
            b.compare(c, turns)


MOBS = """zombie armor_stand oak_boat minecart item arrow cow creeper tnt falling_block text_display area_effect_cloud
experience_orb villager bee slime bat item_frame fireball wither_skull end_crystal squid ghast phantom interaction happy_ghast
shulker ender_dragon wither""".split()
PATHS = "Motion[0] Motion[1] Motion[2] Pos[0] Pos[1] Rotation[0] Rotation[1] Health fall_distance AbsorptionAmount attributes[0].base".split()
OWN = {
    "item": "Age PickupDelay Health",
    "area_effect_cloud": "Radius RadiusPerTick RadiusOnUse Duration",
    "creeper": "Fuse ExplosionRadius",
    "tnt": "fuse explosion_power",
    "text_display": "transformation.scale[0] transformation.left_rotation[0] view_range width height line_width interpolation_duration",
    "fireball": "acceleration_power ExplosionPower",
    "wither_skull": "acceleration_power",
    "arrow": "damage weapon.count",
    "slime": "Size",
    "phantom": "size",
    "interaction": "width height",
    "falling_block": "FallHurtAmount FallHurtMax Time",
    "experience_orb": "Value Age Count",
}


def written(b, mobs):
    b.quietly("forceload add 0 0", "fill 0 -61 0 15 -50 15 air", "scoreboard objectives add n dummy", "scoreboard players set two n 2", "scoreboard players set less n -2", "difficulty easy")
    for mob in mobs:
        own = OWN.get(mob, "").split()
        for path in PATHS + own:
            for who in ("two", "less"):
                kind = "float" if path.split("[")[0] in ("Rotation", "Health", "AbsorptionAmount") or path in own else "double"
                b.compare(f'summon {mob} 3 -58 3 {{Tags:["q"],attributes:[{{id:"max_health",base:20d}}]}}')
                b.compare(f"execute store result entity @n[tag=q] {path} {kind} {MOST} run scoreboard players get {who} n")
                b.compare(f"data get entity @n[tag=q] {path.split('[')[0]}")
                time.sleep(0.16)
                b.compare("execute as @e[tag=q] at @s run tp @s ~ ~ ~")
                b.compare("kill @e[tag=q]")


def numbers_in(v, path=""):
    """The paths of all numbers in what `mob_sweep.snbt` made of an entity's data."""
    if isinstance(v, dict):
        return [x for k, w in v.items() if k != "UUID" for x in numbers_in(w, f'{path}.{json.dumps(k) if ":" in k else k}'.lstrip("."))]
    if isinstance(v, list):
        return [x for i, w in enumerate(v) for x in numbers_in(w, f"{path}[{i}]")]
    return [path] if re.fullmatch(r"-?[\d.]+(E-?\d+)?[bsLfd]?", v, re.I) else []


def everyone(port, reports, only):
    import mob_sweep

    con = cf.Rcon(port)
    kinds = [k.split(":")[1] for k in json.load(open(os.path.join(reports, "registries.json")))["minecraft:entity_type"]["entries"]]
    kinds = [k for k in kinds if k not in ("player", "fishing_bobber") and (not only or k in only)]
    for c in ("forceload add 0 0 47 47", "fill 0 -61 0 47 -61 47 stone", "fill 0 -60 0 47 -50 47 air", "scoreboard objectives add n dummy", "scoreboard players set two n 2",
              "scoreboard players set less n -2", "difficulty easy", "kill @e[type=!player]"):
        con.cmd(c)
    fields = {}
    for k in kinds:
        con.cmd(f'summon {k} 3 -58 3 {{Tags:["q"]}}')
        said = con.cmd("data get entity @n[tag=q]")
        con.cmd("kill @e[type=!player]")
        if "{" in said:
            fields[k] = numbers_in(mob_sweep.snbt(said[said.index("{"):]))
    print(sum(map(len, fields.values())), "numbers in", len(fields), "kinds", flush=True)
    asked = 0
    for n in range(max(map(len, fields.values()))):
        for who, kind, scale in (("two", "double", MOST), ("less", "double", MOST), ("two", "int", "1073741823.5"), ("less", "int", "1073741824")):
            now = [(k, f[n]) for k, f in fields.items() if n < len(f)]
            t = time.time()
            try:
                for i, (k, path) in enumerate(now):
                    con.cmd(f'summon {k} {1 + i % 12 * 4} -58 {1 + i // 12 * 4} {{Tags:["q"]}}')
                    con.cmd(f"execute store result entity @n[type={k},tag=q] {path} {kind} {scale} run scoreboard players get {who} n")
                time.sleep(0.2)
                con.cmd("execute as @e[tag=q] at @s run tp @s ~ ~ ~")
                con.cmd("kill @e[type=!player]")
                con.cmd("kill @e[type=!player]")
            except (EOFError, OSError):
                sys.exit(f"Flint is gone after {who} {kind} into one of: " + " ".join(f"{k}:{p}" for k, p in now))
            asked += len(now)
            if time.time() - t > 3:
                print(f"{time.time() - t:.1f} s with {who} {kind} into:", " ".join(f"{k}:{p}" for k, p in now), flush=True)
    print(asked, "asked, Flint is alive")


# What a component is tried on, if not on a stick.
BASES = {
    "blocks_attacks": "shield", "bees": "beehive", "charged_projectiles": "crossbow", "container": "shulker_box", "container_loot": "chest", "death_protection": "totem_of_undying",
    "equippable": "iron_chestplate", "fireworks": "firework_rocket", "firework_explosion": "firework_star", "food": "apple", "consumable": "apple", "instrument": "goat_horn",
    "kinetic_weapon": "iron_spear", "map_id": "filled_map", "map_decorations": "filled_map", "potion_contents": "splash_potion", "potion_duration_scale": "lingering_potion",
    "suspicious_stew_effects": "suspicious_stew", "tool": "iron_pickaxe", "damage": "bow", "max_damage": "trident", "ominous_bottle_amplifier": "ominous_bottle", "entity_data": "cow_spawn_egg",
    "block_entity_data": "spawner", "bucket_entity_data": "salmon_bucket", "intangible_projectile": "arrow", "cooking_fuel": "coal", "compostable": "wheat", "use_cooldown": "ender_pearl",
}
# What has no number in item_components.GOOD, or has more of them.
MORE_ITEMS = [
    ("bow", {"enchantments": {"power": 255, "punch": 255, "flame": 255, "infinity": 255}}), ("trident", {"enchantments": {"riptide": 255}}), ("trident", {"enchantments": {"loyalty": 255}}),
    ("mace", {"enchantments": {"density": 255, "breach": 255, "wind_burst": 255}}), ("iron_sword", {"enchantments": {"sharpness": 255, "knockback": 255, "fire_aspect": 255, "sweeping_edge": 255, "looting": 255}}),
    ("crossbow", {"enchantments": {"multishot": 255, "quick_charge": 255, "piercing": 255}}), ("fishing_rod", {"enchantments": {"lure": 255, "luck_of_the_sea": 255}}),
    ("iron_boots", {"enchantments": {"thorns": 255, "soul_speed": 255, "swift_sneak": 255, "frost_walker": 255, "depth_strider": 255, "feather_falling": 255, "protection": 255}}),
    ("iron_spear", {"enchantments": {"lunge": 255, "sharpness": 255}}), ("iron_pickaxe", {"enchantments": {"efficiency": 255, "fortune": 255, "unbreaking": 255}}),
    ("lingering_potion", {"potion_contents": {"custom_effects": [{"id": "instant_damage", "amplifier": 255, "duration": 7}]}}),
    ("tipped_arrow", {"potion_contents": {"custom_effects": [{"id": "wind_charged", "amplifier": 127, "duration": -1}]}}),
    ("potion", {"potion_contents": {"custom_effects": [{"id": e, "amplifier": 255, "duration": 40} for e in ("speed", "jump_boost", "levitation", "haste", "absorption", "health_boost", "resistance", "regeneration", "hunger")]}}),
    ("cow_spawn_egg", {"entity_data": {"id": "slime", "Size": 126}}), ("firework_rocket", {"fireworks": {"flight_duration": 127, "explosions": [{"shape": "burst", "colors": [1]}] * 30}}),
]
EXTREMES = ("1.7976931348623157E308d", "-1.7976931348623157E308d", "3.4028234E38f", "2147483647", "-2147483648", "1.0E-44f")


def with_extremes(v, raw):
    """What comes of `v` with one of its numbers replaced, for each of its numbers."""
    if isinstance(v, bool) or isinstance(v, str):
        return []
    if isinstance(v, (int, float)):
        return [raw(x) for x in EXTREMES]
    if isinstance(v, list):
        return [v[:i] + [x] + v[i + 1:] for i, w in enumerate(v) for x in with_extremes(w, raw)]
    return [{**v, k: x} for k, w in v.items() for x in with_extremes(w, raw)]


def player_at(game, name):
    """A player who only answers what has to be answered."""
    import javabot

    class Player(javabot.Client):
        seen = zombies = None

        def pump(self, secs):
            end = time.time() + secs
            while (left := end - time.time()) > 0:
                self.sock.settimeout(left)
                try:
                    data = self.sock.recv(1 << 16)
                except OSError:
                    break
                if not data:
                    raise EOFError
                self.buf += data
                for pid, body in self.frames():
                    if self.state == "play" and pid == 1:  # (add_entity)
                        who, at = javabot.rvi(body, 0)
                        kind = javabot.rvi(body, at + 16)[0]
                        self.zombies = self.zombies or kind  # (the first there is)
                        self.seen = who if kind == self.zombies else self.seen
                    self.on_packet(pid, body)

        def let_go(self):
            self.send(41, javabot.vi(6) + bytes(9) + javabot.vi(0))

        def strike(self):
            if self.seen is not None:
                self.send(1, javabot.vi(self.seen))
                self.seen = None
            self.send(46)

    javabot.setup("127.0.0.1", game, "/tmp/edges_bot", {})
    javabot.Client = Player
    return javabot.join(name)


RULES = """fire_spread_radius_around_player max_block_modifications max_command_forks max_command_sequence_length max_entity_cramming
max_minecart_speed max_snow_accumulation_height players_nether_portal_creative_delay players_nether_portal_default_delay
players_sleeping_percentage respawn_radius random_tick_speed"""


def rules(port, game, only):
    con = cf.Rcon(port)
    for c in ("forceload add 0 0", "fill 0 -61 0 15 -61 15 grass_block", "fill 0 -60 0 15 -50 15 air", "kill @e[type=!player]", "gamerule immediate_respawn true", "difficulty easy",
              "fill 0 -60 12 15 -60 12 rail", "setblock 15 -60 1 water", "fill 12 -60 5 14 -60 7 oak_leaves", "setblock 8 -60 14 wheat", "weather rain"):
        con.cmd(c)
    who = player_at(game, "Edge")
    con.cmd("gamemode survival Edge")
    names = only or RULES.split()
    for rule in names:
        was = re.search(r"-?\d+$", con.cmd(f"gamerule {rule}").strip())
        if not was:
            print(f"{rule}: no number", flush=True)
            continue
        for v in ("2147483647", "-2147483648", "1000000", "0"):
            said = con.cmd(f"gamerule {rule} {v}")
            if "is now set to" not in said:
                continue
            t = time.time()
            try:
                for c in ("tp Edge 4.5 -60 4.5 0 0", "summon zombie 4.5 -60 6.5", "summon minecart 3 -60 12.5 {Motion:[5.0,0.0,0.0]}", "setblock 12 -59 6 fire", "setblock 14 -60 1 lava", "summon tnt 10 -55 10 {fuse:3}",
                          "execute positioned 6 -60 6 run summon cow ~ ~ ~", "execute positioned 6 -60 6 run summon cow ~ ~ ~", "kill Edge"):
                    con.cmd(c)
                who.pump(0.5)
                con.cmd("kill @e[type=!player]")
                con.cmd("fill 0 -60 0 11 -57 11 air")
                who.pump(0.1)
                con.cmd("seed")
            except (EOFError, OSError) as e:
                sys.exit(f"Flint or the player is gone ({e!r}) with {rule} {v}")
            if time.time() - t > 1.5:
                print(f"{time.time() - t:.1f} s with {rule} {v}", flush=True)
        con.cmd(f"gamerule {rule} {was.group()}")
    print(len(names), "rules, Flint is alive")


def items(port, game, only):
    import item_components as ic
    import javabot

    con = cf.Rcon(port)
    for c in ("forceload add 0 0", "fill 0 -61 0 15 -61 15 stone", "fill 0 -60 0 15 -50 15 air", "kill @e[type=!player]", "gamerule keep_inventory true", "gamerule immediate_respawn true",
              "setblock 9 -60 9 dispenser[facing=east]", "difficulty easy", "gamerule block_drops false"):
        con.cmd(c)
    who = player_at(game, "Edge")
    con.cmd("gamemode survival Edge")
    todo = [(base, f"{name}={ic.snbt(value)}") for base, parts in MORE_ITEMS for name, value in parts.items()]
    for name, good in ic.GOOD.items():
        for g in good:
            todo += [(BASES.get(name, "stick"), f"{name}={ic.snbt(x)}") for x in ({} if isinstance(g, str) else {ic.snbt(x): x for x in with_extremes(g, ic.Raw)}).values()]
    todo = [t for t in todo if not only or t[1].split("=")[0] in only]
    taken = 0
    for base, comp in todo:
        item = f"{base}[{comp}]"
        t = time.time()
        try:
            con.cmd("tp Edge 4.5 -60 4.5 0 0")
            if "Replaced" not in con.cmd(f"item replace entity Edge weapon.mainhand with {item} 2") and "Replaced" not in con.cmd(f"item replace entity Edge weapon.mainhand with {item}"):
                continue
            taken += 1
            con.cmd("summon zombie 4.5 -60 6.5 {Tags:[z],PersistenceRequired:1b}")
            con.cmd("summon armor_stand 6.5 -60 6.5 {Tags:[z]}")
            for c in ("entity @e[tag=z] weapon.mainhand", "entity @e[tag=z] armor.chest", "entity @e[tag=z] armor.feet", "entity Edge armor.head", "entity Edge armor.feet", "entity Edge inventory.0", "block 9 -60 9 container.0"):
                con.cmd(f"item replace {c} from entity Edge weapon.mainhand")
            con.cmd("setblock 9 -60 10 redstone_block")
            who.pump(0.02)
            who.use_item(0.0, 0.0)
            who.pump(0.12)
            who.let_go()
            who.strike()
            who.use_on(4, -61, 5)
            who.dig(5, -61, 4)
            who.drop_one()
            who.pump(0.06)
            con.cmd("damage Edge 3 mob_attack by @n[type=zombie]")
            con.cmd("damage @n[type=zombie] 3 player_attack by Edge")
            con.cmd("execute as @a at @s run tp @s ~ ~1 ~")
            who.pump(0.06)
            for c in ("setblock 9 -60 10 air", "item replace block 9 -60 9 container.0 with air", "kill @e[type=!player]", "clear Edge", "effect clear Edge", "fill 0 -60 0 15 -57 8 air", "fill 0 -61 0 15 -61 15 stone",
                      "effect give Edge instant_health 1 20"):
                con.cmd(c)
        except (EOFError, OSError) as e:
            sys.exit(f"Flint or the player is gone ({e!r}) after {item}")
        if time.time() - t > 2:
            print(f"{time.time() - t:.1f} s with {item}", flush=True)
    print(taken, "of", len(todo), "items used, Flint is alive")


# Blocks that keep numbers: what they are placed with, and where the numbers go.
BLOCKS = {
    "furnace[lit=true]": ('{Items:[{Slot:0b,id:beef,count:2},{Slot:1b,id:coal,count:2}]}', "lit_time_remaining lit_total_time cooking_time_spent cooking_total_time"),
    "brewing_stand": ('{Items:[{Slot:0b,id:potion,components:{potion_contents:{potion:water}}},{Slot:3b,id:nether_wart}]}', "BrewTime Fuel"),
    "beacon": ("{}", "Levels"),
    "spawner": ('{SpawnData:{entity:{id:pig}},Delay:1s}', "Delay MinSpawnDelay MaxSpawnDelay SpawnCount MaxNearbyEntities RequiredPlayerRange SpawnRange"),
    "trial_spawner[trial_spawner_state=active]": (
        '{spawn_data:{entity:{id:pig}},normal_config:{spawn_range:2,total_mobs:2f,simultaneous_mobs:1f,total_mobs_added_per_player:1f,simultaneous_mobs_added_per_player:1f,ticks_between_spawn:20}}',
        "required_player_range target_cooldown_length cooldown_ends_at next_mob_spawns_at total_mobs_spawned normal_config.spawn_range normal_config.total_mobs normal_config.simultaneous_mobs "
        "normal_config.total_mobs_added_per_player normal_config.simultaneous_mobs_added_per_player normal_config.ticks_between_spawn",
    ),
    "vault": ("{config:{activation_range:4d,deactivation_range:4.5d}}", "config.activation_range config.deactivation_range server_data.state_updating_resumes_at server_data.total_ejections_needed"),
    "hopper": ('{Items:[{Slot:0b,id:stone,count:3}]}', "TransferCooldown Items[0].Slot Items[0].count"),
    "crafter": ('{Items:[{Slot:0b,id:oak_log,count:3}]}', "crafting_ticks_remaining triggered disabled_slots"),
    "campfire": ('{Items:[{Slot:0b,id:beef}],CookingTimes:[I;0,0,0,0],CookingTotalTimes:[I;60,0,0,0]}', "CookingTimes[0] CookingTotalTimes[0] Items[0].Slot"),
    "jukebox[has_record=true]": ('{RecordItem:{id:music_disc_cat}}', "ticks_since_song_started"),
    "end_gateway": ("{ExactTeleport:1b,exit_portal:[I;5,-60,5]}", "Age exit_portal[0] exit_portal[1]"),
    "sculk_sensor": ("{}", "last_vibration_frequency"),
    "calibrated_sculk_sensor": ("{}", "last_vibration_frequency"),
    "sculk_shrieker": ("{}", "warning_level"),
    "sculk_catalyst": ("{cursors:[{pos:[I;3,-59,3],charge:5,facings:[],decay_delay:1,update_delay:0}]}", "cursors[0].charge cursors[0].decay_delay cursors[0].update_delay cursors[0].pos[0]"),
    "comparator": ("{}", "OutputSignal"),
    "beehive": ("{bees:[{entity_data:{id:bee},ticks_in_hive:0,min_ticks_in_hive:10}]}", "bees[0].ticks_in_hive bees[0].min_ticks_in_hive"),
    "moving_piston": ('{blockState:{id:stone},facing:0,progress:0f,extending:1b,source:0b}', "facing progress"),
    "lectern[has_book=true]": ('{Book:{id:written_book,components:{written_book_content:{title:a,author:b,pages:["a","b"]}}}}', "Page"),
    "structure_block": ('{mode:SAVE,name:"a:b",sizeX:1,sizeY:1,sizeZ:1}', "posX posY sizeX sizeZ integrity seed"),
    "jigsaw": ("{}", "placement_priority selection_priority"),
    "command_block": ('{Command:"say a"}', "SuccessCount LastExecution"),
    "chiseled_bookshelf": ('{Items:[{Slot:0b,id:book}]}', "last_interacted_slot Items[0].Slot"),
    "suspicious_sand": ('{item:{id:stone}}', "hit_direction"),
    "test_instance_block": ("{}", "data.size[0] data.size[1]"),
    "chest": ('{Items:[{Slot:0b,id:stone,count:3}]}', "Items[0].Slot Items[0].count LootTableSeed"),
    "decorated_pot": ('{item:{id:stone,count:3}}', "item.count LootTableSeed"),
    "potent_sulfur": ("{}", "eruption_ticks"),
}


def blocks(b, only):
    b.quietly("forceload add 0 0", "fill 0 -61 0 15 -50 15 air", "fill 0 -61 0 15 -61 15 stone", "scoreboard objectives add n dummy", "scoreboard players set two n 2", "scoreboard players set less n -2")
    for block, (data, paths) in BLOCKS.items():
        if only and block.split("[")[0] not in only:
            continue
        for path in paths.split():
            for who, kind, scale in (("two", "double", MOST), ("less", "double", MOST), ("two", "int", "1073741823.5"), ("less", "int", "1073741824"), ("less", "int", "0.5"), ("two", "int", "0")):
                b.quietly("kill @e[type=!player]", "setblock 3 -60 3 air")
                b.compare(f"setblock 3 -60 3 {block}{data}")
                b.compare(f"execute store result block 3 -60 3 {path} {kind} {scale} run scoreboard players get {who} n")
                b.compare(f"data get block 3 -60 3 {path.split('[')[0]}")
                time.sleep(0.16)
                b.compare("execute if block 3 -60 3 air")
                b.compare(f"data get block 3 -60 3 {path.split('[')[0]}")
    b.quietly("setblock 3 -60 3 air")


def nested():
    fns = {}
    for n in (100, 400, 500, 511, 512, 513, 600, 3000, 20000):
        of = lambda a, b, mid="": a * n + mid + b * n  # noqa: E731
        fns[f"compound{n}"] = "data merge storage d:c " + of("{a:", "}", "1")
        fns[f"list{n}"] = "data modify storage d:l a set value " + of("[", "]")
        fns[f"call{n}"] = "data modify storage d:s a set value " + of("bool(", ")", "1")
        fns[f"path{n}"] = "data modify storage d:p " + ".".join(["a"] * n) + " set value 1"
        fns[f"text{n}"] = "tellraw @a " + of('{text:"a",extra:[', "]}", '"b"')
        fns[f"texts{n}"] = "tellraw @a " + of("[", "]", '"b"')
        fns[f"parts{n}"] = "execute " + "as @s " * n + "run seed"
        fns[f"runs{n}"] = "execute run " * n + "seed"
        fns[f"nbt{n}"] = "execute if entity @e[nbt=" + of("{a:", "}", "1") + "]"
        fns[f"predicate{n}"] = "execute if predicate " + of('{type:"inverted",term:', "}", '{type:"random_chance",chance:1}')
        fns[f"not{n}"] = "clear @s *[" + "!" * n + "damage]"
        fns[f"macro{n}"] = "$say " + "$(a)" * n
    return fns


# (Calls without an end; then loops that go on while the score `k` lasts.)
ENDLESS = {
    "self_if": "execute if function edges:self_if run say a",
    "self_return": "return run function edges:self_return",
    "self_return_if": "return run execute if function edges:self_return_if",
    "self_run": "function edges:self_run",
    "self_store": "execute store result score a n run function edges:self_store",
    "self_unless": "execute unless function edges:self_unless run function edges:self_unless",
    "self_reward": "advancement revoke @a only edges:reward\nadvancement grant @a only edges:reward",
}
LOOPS = {
    "double": "data modify storage d:n a set from storage d:n a.b",
    "wrap": "data modify storage d:w t.a set from storage d:w a\ndata modify storage d:w a set from storage d:w t",
    "wrap_list": "data modify storage d:v t set value []\ndata modify storage d:v t append from storage d:v a\ndata modify storage d:v a set from storage d:v t",
    "merge": "data modify storage d:m a.a merge from storage d:m a",
    "tower": "execute as @n[type=pig,tag=top] run tag @s add was\ntag @e[tag=top] remove top\nsummon pig 5 -55 5 {NoAI:1b,Tags:[top,twr]}\n"
    "ride @n[tag=top] mount @n[tag=was]\ntag @e[tag=was] remove was",
}


def deep(b, worlds):
    fns = {**nested(), **ENDLESS}
    for k, v in LOOPS.items():
        fns[k] = f"{v}\nscoreboard players remove k n 1\nexecute if score k n matches 1.. run function edges:{k}"
    for w in worlds:
        at = os.path.join(w, "datapacks", "edges")
        for d in ("function", "advancement"):
            os.makedirs(os.path.join(at, "data", "edges", d), exist_ok=True)
        json.dump({"pack": {"description": "edges", "min_format": [107, 0], "max_format": [200, 0]}}, open(os.path.join(at, "pack.mcmeta"), "w"))
        json.dump({"criteria": {"a": {"trigger": "minecraft:impossible"}}, "rewards": {"function": "edges:self_reward"}}, open(os.path.join(at, "data", "edges", "advancement", "reward.json"), "w"))
        for k, v in fns.items():
            with open(os.path.join(at, "data", "edges", "function", k + ".mcfunction"), "w") as f:
                f.write(v + "\n")
    b.quietly("forceload add 0 0", "scoreboard objectives add n dummy", "gamerule max_command_sequence_length 65536", "kill @e[type=!player]", "datapack enable \"file/edges\"", "reload")
    time.sleep(6)
    # (Where vanilla runs out of stack, between 500 and 1,500 deep, is no rule: what it leaves out
    # Flint may take, and the other way round from 512 on.)
    for k in nested():
        b.compare(f"function edges:{k}")
    for k in ENDLESS:
        b.compare(f"function edges:{k}")
    b.quietly("data modify storage d:n a set value {b:{b:{b:1}}}", "data modify storage d:w a set value 1", "data modify storage d:v a set value 1", "data modify storage d:m a set value {b:1}", "summon pig 5 -55 5 {NoAI:1b,Tags:[top,twr]}")
    for k, times in (("double", 10), ("wrap", 600), ("wrap_list", 600), ("merge", 12), ("tower", 600)):
        b.quietly(f"scoreboard players set k n {times}")
        b.compare(f"function edges:{k}")
    for c in ("d:n", "d:w", "d:v", "d:m"):
        b.compare(f"data get storage {c}")
    b.compare("execute if entity @e[tag=twr]")
    b.compare("tp @e[tag=twr,limit=1] 9 -55 9")
    b.compare("kill @e[tag=twr]")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("vanilla", type=int)
    p.add_argument("flint", type=int)
    p.add_argument("part", choices=["commands", "numbers", "written", "everyone", "items", "rules", "blocks", "deep"])
    p.add_argument("--worlds", nargs=2, help="for `deep`: the folders of the two worlds")
    p.add_argument("--only", default="", help="for `written`, `everyone`, `items` and `blocks`: which kinds, with commas")
    p.add_argument("--game", type=int, help="for `items` and `rules`: the port players join at")
    p.add_argument("--reports", help="for `everyone`: the folder with registries.json")
    a = p.parse_args()
    if a.part == "everyone":
        if not a.reports:
            p.error("everyone needs --reports")
        return everyone(a.flint, a.reports, a.only.split(",") if a.only else [])
    if a.part in ("items", "rules"):
        return (items if a.part == "items" else rules)(a.flint, a.game, a.only.split(",") if a.only else [])
    b = Both([a.vanilla, a.flint])
    commands, templates = lists()
    if a.part == "commands":
        for c in commands:
            b.compare(c)
    elif a.part == "numbers":
        numbers(b, templates)
    elif a.part == "written":
        written(b, a.only.split(",") if a.only else MOBS)
    elif a.part == "blocks":
        blocks(b, a.only.split(",") if a.only else [])
    else:
        if not a.worlds:
            p.error("deep needs --worlds")
        deep(b, a.worlds)
    print(b.asked, "asked,", b.differ, "differ")


if __name__ == "__main__":
    main()
