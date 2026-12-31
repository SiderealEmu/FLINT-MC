#!/usr/bin/env python3
"""Makes src/assets/older.z: what the older Java versions that may join count and call differently.

    python3 tools/older/gen.py DIR

DIR holds a folder per version (`VERSIONS` and the current one) with what vanilla itself says:
  reports/       the reports of its data generator (--reports)
  server.jar     for the tags of its data pack
  entities.txt   Dump.java run on its classes with their names (see README.md)
  packets.txt    only up to 1.20.6, whose reports lack packets.json: `state side name` lines

The file is a list of sections, one for each version, oldest first and the current one last,
each deflated by itself; src/java/older/tables.rs reads it. Only names and numbers go in.
"""

import io
import json
import pathlib
import re
import struct
import sys
import zipfile
import zlib

import stand_ins

HERE = pathlib.Path(__file__).resolve().parent
VERSIONS = [
    ("1.20.1", 763), ("1.20.2", 764), ("1.20.4", 765), ("1.20.6", 766), ("1.21.1", 767), ("1.21.3", 768), ("1.21.4", 769), ("1.21.5", 770),
    ("1.21.6", 771), ("1.21.8", 772), ("1.21.10", 773), ("1.21.11", 774), ("26.1.2", 775), ("26.2", 776), ("26.3", 777), ("26.4", 778),
]
NOW = ("26.4.1", 779)
NONE = 0xFFFF

# Registries whose entries the protocol numbers by the game's own order, and the stand-ins
# for entries an older version lacks.
NUMBERED = {
    "item": None, "block": None, "entity_type": stand_ins.ENTITIES, "block_entity_type": {}, "menu": stand_ins.MENUS, "particle_type": stand_ins.PARTICLES,
    "mob_effect": stand_ins.EFFECTS, "attribute": {}, "data_component_type": {}, "sound_event": None, "custom_stat": {},
    "map_decoration_type": stand_ins.MAP_DECORATIONS, "potion": stand_ins.POTIONS, "villager_type": {}, "villager_profession": {}, "game_event": {}, "fluid": {},
    "command_argument_type": {}, "consume_effect_type": {}, "number_format_type": {}, "recipe_display": {}, "slot_display": {},
    "recipe_book_category": {}, "stat_type": {}, "data_component_predicate_type": {}, "position_source_type": {}, "debug_subscription": {},
    "recipe_serializer": {}, "recipe_type": {}, "dialog_type": {}, "point_of_interest_type": {},
}
# Registries that were numbered by the game once and are sent by the server now.
ONCE_NUMBERED = ["enchantment", "banner_pattern", "painting_variant", "instrument", "cat_variant", "frog_variant", "decorated_pot_pattern", "decorated_pot_patterns"]
# Registries the server sends.
SENT = [
    "worldgen/biome", "chat_type", "trim_pattern", "trim_material", "wolf_variant", "wolf_sound_variant", "pig_variant", "pig_sound_variant", "frog_variant",
    "cat_variant", "cat_sound_variant", "cow_variant", "cow_sound_variant", "chicken_variant", "chicken_sound_variant", "zombie_nautilus_variant",
    "painting_variant", "dimension_type", "damage_type", "banner_pattern", "enchantment", "jukebox_song", "instrument", "test_environment",
    "test_instance", "dialog", "world_clock", "timeline", "sulfur_cube_archetype", "decorated_pot_pattern", "block_transformer",
    "worldgen/block_state_provider", "block_sound_set", "dispense_behavior",
]
TAG_FOLDERS = {"blocks": "block", "items": "item", "entity_types": "entity_type", "fluids": "fluid", "game_events": "game_event"}

# Values of a mob that are kept in another way today: (older field) -> (field now, how).
# The numbers are `Turn` in src/java/older/entity.rs.
SAME, UNTIL, PARROT, HAND, MOOSHROOM, SALMON, SHOWN, SHOWS, COLOR, CLOUD = range(10)
TURNED = {
    "Display.DATA_INTERPOLATION_START_DELTA_TICKS_ID": ("Display.DATA_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS_ID", SAME),
    "Display.DATA_INTERPOLATION_DURATION_ID": ("Display.DATA_TRANSFORMATION_INTERPOLATION_DURATION_ID", SAME),
    "Bee.DATA_REMAINING_ANGER_TIME": ("Bee.DATA_ANGER_END_TIME", UNTIL),
    "Wolf.DATA_REMAINING_ANGER_TIME": ("Wolf.DATA_ANGER_END_TIME", UNTIL),
    "Player.DATA_SHOULDER_LEFT": ("Player.DATA_SHOULDER_PARROT_LEFT", PARROT),
    "Player.DATA_SHOULDER_RIGHT": ("Player.DATA_SHOULDER_PARROT_RIGHT", PARROT),
    "AbstractMinecart.DATA_ID_DISPLAY_BLOCK": ("AbstractMinecart.DATA_ID_CUSTOM_DISPLAY_BLOCK", SHOWN),
    "AbstractMinecart.DATA_ID_CUSTOM_DISPLAY": ("AbstractMinecart.DATA_ID_CUSTOM_DISPLAY_BLOCK", SHOWS),
    "LivingEntity.DATA_EFFECT_COLOR_ID": ("LivingEntity.DATA_EFFECT_PARTICLES", COLOR),
    "AreaEffectCloud.DATA_COLOR": ("AreaEffectCloud.DATA_PARTICLE", CLOUD),
}
RETYPED = {("HUMANOID_ARM", "BYTE"): HAND, ("OPTIONAL_LIVING_ENTITY_REFERENCE", "OPTIONAL_UUID"): SAME}

# The texts a server sends by their keys (`LANG_KEEP` in src/vanilla.rs).
TEXTS = tuple(re.findall(r'"([^"]+)"', re.search(r"LANG_KEEP.*?= &?\[(.*?)\];", (HERE.parent.parent / "src/vanilla.rs").read_text(), re.S)[1]))


def short(name):
    return name.removeprefix("minecraft:")


class Version:
    def __init__(self, root, name, protocol):
        self.name, self.protocol = name, protocol
        d = root / name
        reports = d / "reports"
        self.registries = {short(r): {short(k): e["protocol_id"] for k, e in v["entries"].items()} for r, v in json.loads((reports / "registries.json").read_text()).items()}
        self.blocks = {short(k): v for k, v in json.loads((reports / "blocks.json").read_text()).items()}
        self.packets = {}
        if (reports / "packets.json").exists():
            for state, sides in json.loads((reports / "packets.json").read_text()).items():
                for side, l in sides.items():
                    self.packets[state, side] = [short(n) for n, _ in sorted(l.items(), key=lambda e: e[1]["protocol_id"])]
        else:
            for line in (d / "packets.txt").read_text().splitlines():
                state, side, packet = line.split()
                self.packets.setdefault((state, side), []).append(packet)
        self.serializers, self.entities = [], {}
        for line in (d / "entities.txt").read_text().splitlines():
            kind, *rest = line.split()
            if kind == "S":
                assert int(rest[0]) == len(self.serializers)
                self.serializers.append(rest[1])
            elif kind == "E":
                fields = self.entities.setdefault(short(rest[0]), [])
            else:
                fields.append((int(rest[0]), rest[1], rest[2]))
        self.states = {}
        for b, v in self.blocks.items():
            for s in v["states"]:
                self.states[b, frozenset(s.get("properties", {}).items())] = s["id"]
        self.defaults = {b: next(s for s in v["states"] if s.get("default")) for b, v in self.blocks.items()}
        self.read_pack(d / "server.jar")

    def read_pack(self, path):
        """The tags of the data pack, and the entries of the registries it fills."""
        jar = zipfile.ZipFile(path)
        inner = [n for n in jar.namelist() if n.startswith("META-INF/versions/") and n.endswith(".jar")]
        if inner:
            jar = zipfile.ZipFile(io.BytesIO(jar.read(inner[0])))
        self.texts = set(json.loads(jar.read("assets/minecraft/lang/en_us.json")))
        self.sent, raw = {}, {}
        for n in jar.namelist():
            m = re.match(r"data/minecraft/(.+)\.json$", n)
            if not m:
                continue
            if m[1].startswith("tags/"):
                path = m[1].removeprefix("tags/")
                reg = next((r for r in SENT + list(TAG_FOLDERS) + list(NUMBERED) + ONCE_NUMBERED if path.startswith(r + "/")), None)
                if reg:
                    raw[TAG_FOLDERS.get(reg, reg), path.removeprefix(reg + "/")] = json.loads(jar.read(n))["values"]
            else:
                reg = next((r for r in SENT if m[1].startswith(r + "/")), None)
                if reg:
                    self.sent.setdefault(reg, set()).add(m[1].removeprefix(reg + "/"))
        self.tags = {key: self.members(raw, *key) for key in raw}

    def members(self, raw, reg, tag):
        out = []
        for v in raw.get((reg, tag), []):
            v = v["id"] if isinstance(v, dict) else v
            for e in self.members(raw, reg, short(v[1:])) if v.startswith("#") else [short(v)]:
                if e not in out:
                    out.append(e)
        return out


def relative(names, table, known):
    """The entry a version shows for this one: itself, or its closest known relative."""
    seen = set()
    while names not in known:
        if names in seen or names not in table:
            return None
        seen.add(names)
        names = table[names]
    return names


def block_state(old, name, props):
    """The older state for a block with these properties."""
    props = dict(props)
    if name == "pale_moss_carpet" and name not in old.blocks and props["bottom"] == "false":
        name, props = "vine", {k: "false" if v == "none" else "true" for k, v in props.items() if k != "bottom"}
    if name == "short_grass" and name in old.blocks:
        pass
    while name not in old.blocks:
        if name not in stand_ins.BLOCKS:
            raise SystemExit(f"{old.name}: nothing stands in for the block {name}")
        name, sets, renames = stand_ins.BLOCKS[name]
        props = {renames.get(k, k): v for k, v in props.items()} | sets
    default = old.defaults[name].get("properties", {})
    values = old.blocks[name].get("properties", {})
    want = {k: props[k] if props.get(k) in values[k] else v for k, v in default.items()}
    # (Water stays where it was, but nothing gets wet by itself.)
    if "waterlogged" in want and "waterlogged" not in props:
        want["waterlogged"] = "false"
    return old.states[name, frozenset(want.items())]


def item_table(now):
    """The items' relatives: a block's item follows the block."""
    table = {k: v[0] for k, v in stand_ins.BLOCKS.items() if k in now.registries["item"]}
    table["iron_chain"] = "chain"
    return table | stand_ins.ITEMS


def sound(old, name):
    known = old.registries["sound_event"]
    for _ in range(12):
        if name in known:
            return name
        for start, to in stand_ins.SOUNDS:
            if start.startswith("."):
                if name.endswith(start):
                    name = name.removesuffix(start) + to
                    break
            elif name.startswith(start) and start != to:
                if not to:
                    return None
                name = to + (name[len(start):] if start.endswith((".", "_")) and to.endswith((".", "_")) else "")
                break
        else:
            return None
    return None


def fields(now, old, kind, to):
    """The values of a mob: (number then, number now, how), by the names of its fields."""
    out = []
    ours = now.entities[kind]
    for index, name, ser in old.entities[to]:
        source, how = TURNED.get(name, (name, None))
        hit = next((f for f in ours if f[1] == source), None)
        if hit is None and (kind == to or name.split(".")[1] in ("ID_SIZE", "DATA_ITEM") or kind.endswith(("_boat", "_raft"))):
            same = [f for f in ours if f[1].split(".")[1] == name.split(".")[1]]
            hit = same[0] if len(same) == 1 else None
        if hit is None:
            continue
        if how is None:
            how = SAME if hit[2] == ser else RETYPED.get((hit[2], ser))
        if name in ("MushroomCow.DATA_TYPE", "Salmon.DATA_TYPE") and ser == "STRING":
            how = MOOSHROOM if name.startswith("Mush") else SALMON
        if how is None:
            print(f"{old.name}: {kind} {name}: {hit[2]} is not {ser}", file=sys.stderr)
            continue
        out.append((index, hit[0], how))
    return out


class Out:
    def __init__(self):
        self.b = bytearray()

    def u8(self, v):
        self.b.append(v)

    def u16(self, v):
        self.b += struct.pack("<H", v)

    def text(self, s):
        self.u16(len(s.encode()))
        self.b += s.encode()

    def names(self, l):
        self.text("\n".join(l))

    def numbers(self, l):
        """As differences to the one before plus one: whole registries become zeros. The low
        bytes come first, then the high ones."""
        diffs, last = [], -1
        for v in l:
            diffs.append((v - last - 1) & 0xFFFF)
            last = v
        self.u16(len(l))
        self.b += bytes(d & 0xFF for d in diffs) + bytes(d >> 8 for d in diffs)


def packets(o, v):
    o.u8(len(v.packets))
    for (state, side), l in sorted(v.packets.items()):
        o.text(f"{state} {side}")
        o.names(l)


def section(now, old, note):
    o = Out()
    o.text(old.name)
    o.u16(old.protocol)
    packets(o, old)
    # Block states, one number for each of ours.
    states = [0] * sum(len(b["states"]) for b in now.blocks.values())
    for (name, props), n in now.states.items():
        states[n] = block_state(old, name, props)
    o.numbers(states)
    # Registries the game numbers: ours to theirs, theirs to ours.
    items = item_table(now)
    listed = [r for r in NUMBERED if r in old.registries and r in now.registries]
    o.u8(len(listed))
    for reg in listed:
        ours, theirs = now.registries[reg], old.registries[reg]
        there = [NONE] * (max(ours.values()) + 1)
        back = [NONE] * (max(theirs.values()) + 1)
        for name, n in ours.items():
            if reg == "sound_event":
                to = sound(old, name)
            elif reg == "item":
                to = relative(name, items, theirs)
            elif reg == "block":
                to = relative(name, {k: v[0] for k, v in stand_ins.BLOCKS.items()}, theirs)
            else:
                to = relative(name, NUMBERED[reg], theirs)
            if reg == "attribute" and to is None:
                to = next((p + name for p in ("generic.", "horse.", "zombie.", "player.") if p + name in theirs), None)
            if to is None:
                note.setdefault(reg, []).append(name)
                continue
            there[n] = theirs[to]
            if to == name or back[theirs[to]] == NONE and (reg == "attribute" or to not in ours):
                back[theirs[to]] = n
        o.text(reg)
        o.numbers(there)
        o.numbers(back)
        o.names([f"{n}={name}" for name, n in theirs.items() if name not in ours])
    # Registries the server fills: the entries this version has, in its order if it has one.
    once = [r for r in ONCE_NUMBERED if r in old.registries]
    filled = [(r, True, sorted(old.registries[r], key=old.registries[r].get)) for r in once]
    filled += [(r, False, sorted(l)) for r, l in sorted(old.sent.items()) if r not in once]
    o.u8(len(filled))
    for reg, numbered, l in filled:
        o.text(reg)
        o.u8(numbered)
        o.names(l)
        gone = {k: relative(k, stand_ins.DYNAMIC.get(reg, {}), l) for k in stand_ins.DYNAMIC.get(reg, {})}
        o.names([f"{k}={v}" for k, v in gone.items() if v and k != v and k not in l])
    # What mobs are made of.
    o.numbers([old.serializers.index(s) if s in old.serializers else NONE for s in now.serializers])
    kinds = sorted(now.registries["entity_type"], key=now.registries["entity_type"].get)
    for kind in kinds:
        to = relative(kind, stand_ins.ENTITIES, old.registries["entity_type"])
        l = fields(now, old, kind, to)
        o.u8(len(l))
        for f in l:
            o.b += bytes(f)
    # Tags that are gone today: the client may still ask them.
    gone = [(r, t, l) for (r, t), l in sorted(old.tags.items()) if (r, t) not in now.tags and (r in old.registries or r in old.sent)]
    o.u16(len(gone))
    for r, t, l in gone:
        o.text(r)
        o.text(t)
        # (By number where the version numbers them itself.)
        numbers = old.registries.get(r)
        o.names([str(numbers[n]) for n in l] if numbers else l)
    return o.b


def main():
    root = pathlib.Path(sys.argv[1])
    now = Version(root, *NOW)
    sections = []
    # The first version with each of today's texts, if that is not the oldest one here.
    since = {}
    for i, (name, protocol) in enumerate(VERSIONS):
        note = {}
        old = Version(root, name, protocol)
        body = section(now, old, note)
        since |= {k: i + 1 for k in now.texts - old.texts if k.startswith(TEXTS)}
        packed = zlib.compress(bytes(body), 9)
        sections.append((protocol, len(body), packed))
        print(name, len(body), "->", len(packed))
        for reg, l in note.items():
            print(f"   {reg}: nothing for {len(l)}: {' '.join(l)[:400]}")
    o = Out()
    packets(o, now)
    o.names(now.serializers)
    for i in range(1, len(VERSIONS) + 1):
        o.names(sorted(k for k, n in since.items() if n == i))
    sections.append((NOW[1], len(o.b), zlib.compress(bytes(o.b), 9)))
    out = bytearray([len(sections)])
    for protocol, size, packed in sections:
        out += struct.pack("<HII", protocol, size, len(packed))
    for _, _, packed in sections:
        out += packed
    (HERE.parent.parent / "src/assets/older.z").write_bytes(out)
    print("src/assets/older.z", len(out))


main()
