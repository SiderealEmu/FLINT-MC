#!/usr/bin/env python3
"""Write src/data/bedrock_events.txt: the events `/event entity` knows of each mob, and what they do.

    python3 -I tools/gen_bedrock_events.py BEDROCK_SERVER_FOLDER

reads the mobs of Mojang's dedicated server (1.26.71) and says what each event changes in Java's
words. A line that begins with `#` names a mob as Bedrock calls it; the lines after it are its
events, and after a space their deeds, one after the other:

    {..}          data merged into the mob's own (Java's names; no spaces)
    (3 a b|1 c)   one of these, by weight
    word[:what]   what sim/commands/bedrock_event.rs does by that name

An event without deeds changes nothing that a player sees at once or that Java's mobs have
(which goals a Bedrock mob follows, mostly).
"""
import glob
import json
import os
import re
import struct
import sys

COLORS = "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split()
CATS = "white black red siamese british_shorthair calico persian ragdoll tabby all_black jellie".split()
WOLVES = "pale ashen black chestnut rusty snowy spotted striped woods".split()
JOBS = ("none farmer fisherman shepherd fletcher librarian cartographer cleric armorer weaponsmith toolsmith butcher "
        "leatherworker mason nitwit").split()
OLD_JOBS = "farmer librarian cleric armorer butcher".split()
GENES = "normal lazy worried playful brown weak aggressive".split()
FLOWERS = ("poppy cornflower red_tulip azure_bluet lily_of_the_valley dandelion blue_orchid allium oxeye_daisy wither_rose "
           "torchflower open_eyeblossom closed_eyeblossom").split()
# Java's names of what they say.
SOUNDS = {"default": "classic", "moody": "moody", "picky": "picky", "royal": "royal", "mad": "angry"}
SMALL = {"zombie", "husk", "drowned", "zombie_villager", "zombie_villager_v2", "zombie_pigman", "piglin", "zoglin", "frostbite"}
OXIDATION = {"unoxidized": "unaffected"}
# What turns into something else by a clock of its own (15 seconds, as there).
CLOCKS = {("zombie", "drowned"): "drown", ("husk", "zombie"): "drown", ("frostbite", "zombie"): "drown",
          ("zombie", "frostbite"): "freeze", ("husk", "frostbite"): "freeze"}
JAVA = {"pig_zombie": "zombified_piglin", "zombie_villager_v2": "zombie_villager", "zombie_pigman": "zombified_piglin"}
RAIDERS = "pillager vindicator evocation_illager ravager witch".split()
# Those whose deeds are not told by what changes in them.
BY_NAME = {
    **{(m, "start_celebrating"): "cheer" for m in RAIDERS}, **{(m, "stop_celebrating"): "nocheer" for m in RAIDERS},
    ("ravager", "become_stunned"): "{StunTick:40}", ("ravager", "start_roar"): "{StunTick:0,RoarTick:20} roar",
    ("ravager", "end_roar"): "{RoarTick:0}",
    ("tnt_minecart", "on_prime"): "{fuse:80}", ("tnt_minecart", "on_instant_prime"): "{fuse:0}",
    ("vindicator", "start_johnny"): "{Johnny:1b}", ("vindicator", "stop_johnny"): "{Johnny:0b}",
    ("iron_golem", "from_player"): "{PlayerCreated:1b}", ("iron_golem", "from_village"): "{PlayerCreated:0b}",
    ("skeleton_horse", "set_trap"): "{SkeletonTrap:1b}", ("skeleton_horse", "spring_trap"): "{SkeletonTrap:0b}",
    ("turtle", "become_pregnant"): "{has_egg:1b}", ("turtle", "laid_egg"): "{has_egg:0b}",
    ("bee", "exited_hive"): "{HasNectar:0b}", ("bee", "countdown_to_perish_event"): "{HasStung:1b} calm",
    ("snow_golem", "on_sheared"): "{Pumpkin:0b}",
    ("tadpole", "ageable_grow_up"): "{Age:23999}",
    ("camel", "start_sitting"): "sit", ("camel", "stop_sitting"): "stand",
    ("camel", "start_sitting_adult"): "sit", ("camel", "stop_sitting_adult"): "stand",
    ("camel", "start_sitting_baby"): "sit", ("camel", "stop_sitting_baby"): "stand",
    ("camel_husk", "start_sitting"): "sit", ("camel_husk", "stop_sitting"): "stand",
    ("armadillo", "roll_up"): "{state:\"scared\"}", ("armadillo", "unroll"): "{state:\"idle\"}",
    ("creaking", "crumble"): "crumble", ("creaking", "crumble_and_notify_creaking_heart"): "crumble",
    ("copper_golem", "on_take_flower"): "flower", ("copper_golem", "on_sheared"): "noflower",
    ("copper_golem", "wax_on"): "{next_weather_age:-2L}", ("copper_golem", "wax_off"): "{next_weather_age:-1L}",
    ("copper_golem", "oxidize_copper"): "oxidize", ("copper_golem", "remove_oxidation_layer"): "scrape",
    ("ender_dragon", "start_fly"): "{DragonPhase:0}", ("ender_dragon", "start_land"): "{DragonPhase:3}",
    ("ender_dragon", "start_death"): "{DragonPhase:9}",
    ("ender_crystal", "crystal_explode"): "explode", ("fireball", "explode"): "explode",
    ("wither_skull", "explode"): "explode", ("wither_skull_dangerous", "explode"): "explode",
    ("sniffer", "on_pregnant"): "egg", ("sniffer", "on_egg_spawned"): "",
    ("sulfur_cube", "try_priming"): "prime", ("sulfur_cube", "try_priming_on_explosion"): "prime",
    ("sulfur_cube", "on_block_ejected"): "eject",
    ("zombie_villager", "villager_converted"): "{ConversionTime:2000}", ("zombie_villager_v2", "villager_converted"): "{ConversionTime:2000}",
    ("villager", "become_zombie"): "zombify", ("villager_v2", "become_zombie"): "zombify",
    ("player", "gain_raid_omen"): "omen", ("player", "clear_add_raid_omen"): "", ("player", "trigger_raid"): "raid",
}


def parse(s):
    s = re.sub(r'("(?:\\.|[^"\\])*")|//[^\n]*|/\*.*?\*/', lambda m: m.group(1) or "", s, flags=re.S)
    return json.loads(re.sub(r",(\s*[}\]])", r"\1", s))


def archive(path):
    b = open(path, "rb").read()
    n = struct.unpack_from("<QII", b, 0)[1]
    base = 16 + 256 * n
    for i in range(n):
        o = 16 + 256 * i
        off, size = struct.unpack_from("<II", b, o + 248)
        yield b[base + off:base + off + size].decode("utf-8-sig")


def version(folder):
    m = re.search(r"vanilla_([\d.]+)$", folder)
    return tuple(map(int, m.group(1).split("."))) if m else (0,)


def mobs(server):
    found = {}
    for d in sorted(glob.glob(server + "/behavior_packs/vanilla*"), key=version):
        p = d + "/__brarchive/entities.brarchive"
        for text in archive(p) if os.path.exists(p) else ():
            e = parse(text).get("minecraft:entity") or {}
            if "description" in e:
                found[e["description"]["identifier"].split(":")[1]] = e
    return found


def looks(mob, group):
    """What the variant, the marks and the colours of a group say."""
    has = {c.removeprefix("minecraft:"): v for c, v in group.items()}
    n = lambda k: has[k].get("value") if k in has else None
    v, mark, color = n("variant"), n("mark_variant"), n("color")
    out = []
    if mob == "tropicalfish" and v is not None and mark is not None:
        return ["{Variant:%d}" % (v | mark << 8 | (color or 0) << 16 | (n("color2") or 0) << 24)]
    if mob == "mooshroom" and mark is not None and mark >= 0:
        out.append("ate:" + FLOWERS[mark])
    if mob == "sheep" and color is not None:
        out.append("{Color:%db}" % color)
    if v is None:
        return out
    word = lambda key, list: '{%s:"minecraft:%s"}' % (key, list[v])
    if mob in ("horse", "llama", "trader_llama", "parrot"):
        out.append("{Variant:%d}" % v)
    elif mob == "axolotl":
        out.append("{Variant:%d}" % [0, 3, 2, 1, 4][v])
    elif mob == "rabbit":
        out.append("{RabbitType:%d}" % v)
    elif mob == "cat":
        out.append(word("variant", CATS))
    elif mob == "wolf":
        out.append(word("variant", WOLVES))
    elif mob == "frog":
        out.append(word("variant", ["temperate", "cold", "warm"]))
    elif mob == "mooshroom":
        out.append('{Type:"%s"}' % ["red", "brown"][v])
    elif mob == "fox":
        out.append('{Type:"%s"}' % ["red", "snow"][v])
    elif mob == "goat":
        out.append("{IsScreamingGoat:%db}" % v)
    elif mob == "shulker":
        out.append("{Color:%db}" % (15 - v if v < 16 else 16))
    elif mob == "panda":
        out.append('{MainGene:"%s",HiddenGene:"%s"}' % (GENES[v], GENES[v]))
    elif mob == "pufferfish":
        out.append("{PuffState:%d}" % v)
    elif mob in ("slime", "magma_cube", "sulfur_cube"):
        out.append("{Size:%d}" % (v - 1))
    elif mob in ("villager_v2", "zombie_villager_v2"):
        out.append("job:" + JOBS[v])
    elif mob in ("villager", "zombie_villager"):
        out.append("job:" + OLD_JOBS[v])
    return out


def deeds(mob, sign, group):
    out = looks(mob, group) if sign == "+" else []
    for c, v in group.items():
        c, on = c.removeprefix("minecraft:"), sign == "+"
        v = v if isinstance(v, dict) else {}
        if c == "is_baby":
            if mob in SMALL:
                out.append("{IsBaby:%db}" % on)
            elif mob != "tadpole":
                out.append("{Age:%d}" % (-24000 if on else 0))
        elif c == "is_tamed":
            out.append("tame" if on else "wild")
        elif c == "is_saddled":
            out.append("saddle" if on else "nosaddle")
        elif c == "is_sheared":
            out.append("{%s:%db}" % ("sheared" if mob == "bogged" else "Sheared", on))
        elif c == "is_charged":
            out.append("{powered:%db}" % on)
        elif c == "is_chested" and on:
            out.append("{ChestedHorse:1b}")
        elif c == "explode" and mob == "creeper":
            out.append("{ignited:%db}" % on)
        elif c == "angry":
            out.append("angry" if on else "calm")
        elif c == "is_illager_captain" and on:
            out += ["{PatrolLeader:1b}", "captain"]
        elif c == "transformation" and on:
            into = v["into"].split("<")[0].removeprefix("minecraft:")
            clock = CLOCKS.get((mob, into))
            out.append(clock or "into:" + JAVA.get(into, into))
        elif c == "spell_effects" and on:
            for e in v.get("add_effects") or []:
                out.append("effect:%s:%s" % (e["effect"], e["duration"]))
    return out


def properties(mob, node):
    for k, v in node.items():
        k = k.removeprefix("minecraft:")
        if k == "sound_variant":
            yield '{sound_variant:"minecraft:%s"}' % SOUNDS.get(v, v)
        elif k == "climate_variant" and mob != "egg":
            yield '{variant:"minecraft:%s"}' % v
        elif k == "has_nectar":
            yield "{HasNectar:%db}" % v
        elif k == "oxidation_level":
            yield '{weather_state:"%s"}' % OXIDATION.get(v, v)


def passes(f):
    """Whether what a filter guards is done: what asks for the land, for others or for what a mob
    that was summoned has long had is not."""
    if "all_of" in f:
        return all(map(passes, f["all_of"]))
    if "any_of" in f:
        return any(map(passes, f["any_of"]))
    grown = f.get("test") == "has_component" and f.get("value") == "minecraft:is_baby" and f.get("subject", "self") == "self"
    if grown or f.get("test") == "is_tamed":
        return f.get("operator") in ("!=", "not") or f.get("value") is False
    if f.get("test") == "has_component" and f.get("value") == "minecraft:is_charged":
        return f.get("operator") == "!="
    return False


def told(mob, e, node, depth=0):
    if not node or depth > 8:
        return []
    if isinstance(node, list):
        return [d for n in node for d in told(mob, e, n, depth + 1)]
    if "filters" in node:
        f = node["filters"]
        if not all(map(passes, f)) if isinstance(f, list) else not passes(f):
            return []
    groups, out = e.get("component_groups") or {}, []
    for sign, what in ("-", "remove"), ("+", "add"):
        for g in (node.get(what) or {}).get("component_groups") or []:
            out += deeds(mob, sign, groups.get(g) or {})
    out += properties(mob, node.get("set_property") or {})
    out += told(mob, e, node.get("sequence"), depth + 1)
    if "randomize" in node:
        ways = [(w.get("weight", 1), " ".join(told(mob, e, {k: v for k, v in w.items() if k != "weight"}, depth + 1))) for w in node["randomize"]]
        same = {}
        for n, w in ways:
            same[w] = same.get(w, 0) + n
        if len(same) == 1:
            out += [w for w in same if w]
        else:
            out.append("(%s)" % "|".join(("%g %s" % (n, w)).strip() for w, n in same.items()))
    then = node.get("trigger")
    if then:
        then = then if isinstance(then, str) else then.get("event")
        out += told(mob, e, (e.get("events") or {}).get(then), depth + 1)
    # What is taken away and put back at once is not told of.
    return [d for i, d in enumerate(out) if not any(undoes(d, l) for l in out[i + 1:])]


def undoes(d, later):
    if d == later:
        return True
    key = lambda s: s[1:].split(":")[0] if s[0] == "{" and "," not in s else {"angry": "calm", "wild": "tame", "nosaddle": "saddle"}.get(s, s)
    return key(d) == key(later) and d[0] != "("


def main(server):
    lines = []
    for mob, e in sorted(mobs(server).items()):
        if not e.get("events"):
            continue
        lines.append("#" + mob)
        for name, node in e["events"].items():
            by_name = BY_NAME.get((mob, name.removeprefix("minecraft:")))
            does = by_name if by_name is not None else " ".join(told(mob, e, node))
            lines.append((name + " " + does).strip())
    at = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../src/data/bedrock_events.txt")
    with open(at, "w") as f:
        f.write("\n".join(lines) + "\n")


main(sys.argv[1])
