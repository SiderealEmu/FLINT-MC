#!/usr/bin/env python3
"""A player hits every kind of mob with every kind of weapon, on vanilla and on Flint: what the
blow does to the mob, what is heard and seen, and what it costs the player.

usage: attack_sweep.py run OUT_JSON GAME_PORT RCON_PORT PASSWORD REGISTRIES_JSON [scenes=a,b] [weapons=a,b] [mobs=a,b]
       attack_sweep.py compare VANILLA_JSON FLINT_JSON

Both servers: a flat world, RCON on, offline mode, nobody online. REGISTRIES_JSON is the report of
vanilla's data generator. A scene (60 weapons on 100 mobs) takes about a minute.

Scenes: `stand`, `sprint`, `fall` (critical hits), `tired` (the arm has not come back at all), and
`young`, `burning` and `tamed` (the player's own) mobs hit by one who stands.
"""
import collections, json, os, re, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
from interact_sweep import ME, Stage, differences, save
from javabot import vi

ATTACK, PUNCH, PLAYER_COMMAND = 1, 46, 42
SPRINT, STOP_SPRINT = 1, 2
MADE_OF = ("wooden", "stone", "copper", "golden", "iron", "diamond", "netherite")


def enchanted(item, **with_):
    return item, 'enchantments={%s}' % ",".join(f'"minecraft:{k}":{v}' for k, v in with_.items())


# Name: (item, its components[, what else the player has]).
WEAPONS = {
    "air": ("air", ""), "stick": ("stick", ""), "bow": ("bow", ""), "egg": ("egg", ""),
    **{f"{m}_{t}": (f"{m}_{t}", "") for m in MADE_OF for t in ("sword", "axe", "spear")},
    **{f"iron_{t}": (f"iron_{t}", "") for t in ("pickaxe", "shovel", "hoe")},
    "trident": ("trident", ""), "mace": ("mace", ""),
    **{f"{e}_sword": enchanted("iron_sword", **{e: n}) for e, n in (("sharpness", 5), ("smite", 5), ("bane_of_arthropods", 5), ("fire_aspect", 2), ("knockback", 2), ("sweeping_edge", 3))},
    "impaling_trident": enchanted("trident", impaling=5), "density_mace": enchanted("mace", density=5), "breach_mace": enchanted("mace", breach=4), "wind_burst_mace": enchanted("mace", wind_burst=3),
    "lunge_spear": enchanted("iron_spear", lunge=3), "sharpness_axe": enchanted("diamond_axe", sharpness=5), "knockback_stick": enchanted("stick", knockback=2), "fire_aspect_spear": enchanted("iron_spear", fire_aspect=2),
    "both_sword": enchanted("diamond_sword", sharpness=3, fire_aspect=1, knockback=1, looting=3),
    "strength": ("iron_sword", "", "strength"), "weakness": ("wooden_sword", "", "weakness"), "weak_hand": ("air", "", "weakness"), "strong_hand": ("air", "", "strength 5 1"), "blind": ("iron_sword", "", "blindness"),
    "slow_falling": ("iron_sword", "", "slow_falling"), "levitation": ("iron_sword", "", "levitation"),
    "wind_type": ("iron_sword", 'damage_type="minecraft:wind_charge"'), "fire_type": ("iron_sword", 'damage_type="minecraft:in_fire"'), "magic_type": ("iron_sword", 'damage_type="minecraft:magic"'),
}
MOBS = {"young": "baby", "burning": "wild", "tamed": "owned"}


class Blows(Stage):
    """A stage on which the player hits instead of using what he holds."""

    def __init__(self, *args, how):
        self.how = how
        super().__init__(*args)
        me, r = self.me, self.r
        speed = 0.0001 if how == "tired" else 1024
        for c in (f"gamemode survival {ME}", f"attribute {ME} attack_speed base set {speed}", "gamerule fall_damage false"):
            r.cmd(c)

    def put(self, places):
        super().put(places)
        if self.how == "burning":
            for i in places:
                self.r.cmd(f"data merge entity @e[tag=t{i},limit=1] {{Fire:100s}}")
            self.was = self.read()

    def read(self):
        self.said = super().read()
        return self.said

    def changes(self):
        got, log = super().changes()
        for i, text in self.said.items():
            v = [round(float(p.strip(" d")), 4) + 0.0 for p in re.search(r"\bMotion: \[(.*?)\]", text)[1].split(",")]
            if any(v):
                got.setdefault(i, {})["Motion"] = v
        return got, log

    def ready(self):
        """The player as the scene wants him; what he sends last counts when the blows fall."""
        me = self.me
        if self.how == "fall":
            self.r.cmd(f"tp {ME} 0.5 -56 0.5 0 0")
            time.sleep(0.1)
            for y in (-56.1, -56.3, -56.6):
                me.move(0.5, y, 0.5, ground=False)
        else:
            me.move(0.5, -60, 0.5)
        if self.how == "sprint":
            me.send(PLAYER_COMMAND, vi(me.id) + vi(STOP_SPRINT) + vi(0))
            me.send(PLAYER_COMMAND, vi(me.id) + vi(SPRINT) + vi(0))

    def hit(self, who):
        me = self.me
        me.turned.clear()
        if self.how == "tired":
            me.send(PUNCH, b"")
        if self.how == "fall":
            # (With the blows, before a tick may forget the fall.)
            me.move(0.5, -56.7, 0.5, ground=False)
        for i in who:
            if self.how == "sprint":
                # (A blow that knocks back ends the sprint.)
                me.send(PLAYER_COMMAND, vi(me.id) + vi(SPRINT) + vi(0))
            me.send(ATTACK, vi(self.eid[i]))
            me.send(PUNCH, b"")
        for _ in range(5):
            me.touch(self.eid["frame"], False)
            if me.turned.wait(1):
                return
        raise RuntimeError("no answer")


def me_now(r):
    out = {}
    for what in ("Health", "foodExhaustionLevel", "SelectedItem.components", "Motion", "fall_distance"):
        said = r.cmd(f"data get entity {ME} {what}")
        said = said.split("data: ")[1].strip() if "data: " in said else None
        out[what] = str(round(float(said[:-1]), 2)) if said and said[-1] in "fd" else said
    return out


def run(out, game, rcon, password, registries, opts):
    found = json.load(open(out)) if os.path.exists(out) else {}
    for scene in opts["scenes"].split(",") if "scenes" in opts else ("stand", "sprint", "fall", "tired", *MOBS):
        stage = Blows(game, rcon, password, registries, MOBS.get(scene, "wild"), opts["mobs"].split(",") if "mobs" in opts else None, how=scene)
        r, rows, started = stage.r, found.setdefault(scene, {}), time.time()
        stage.set(stage.kinds)
        for name in opts["weapons"].split(",") if "weapons" in opts else WEAPONS:
            item, more, *effect = WEAPONS[name]
            # (It must last for a hundred blows; its wear says how many counted.)
            long = "max_damage=9000,max_stack_size=1,damage=0" if item not in ("air", "stick", "egg") else ""
            data = ",".join(c for c in (more, long) if c)
            r.cmd(f"effect clear {ME}")
            r.cmd(f"effect give {ME} saturation infinite 0 true")
            for e in effect:
                e, *rest = e.split()
                r.cmd(f"effect give {ME} {e} {' '.join(rest) or 'infinite'}")
            r.cmd(f"item replace entity {ME} weapon.mainhand with {item}" + (f"[{data}]" if data else ""))
            time.sleep(0.05)  # (the hand's attributes count from the player's next tick)
            stage.ready()
            before = me_now(r)
            stage.hit(range(len(stage.kinds)))
            got, said = stage.changes()
            now = me_now(r)
            rows[name] = {stage.kinds[i]: row for i, row in got.items()}
            rows[name]["player"] = {**{k: [before[k], now[k]] for k in now if before[k] != now[k]}, "log": sorted(set(said))}
            stage.home()
            stage.renew(list(got))
        save(out, found)
        for c in (f"attribute {ME} attack_speed base reset", f"effect clear {ME}", "gamerule fall_damage true"):
            r.cmd(c)
        stage.end()
        print(f"{scene}: {len(rows)} weapons, {time.time() - started:.0f} s", flush=True)


def compare(a, b):
    a, b = json.load(open(a)), json.load(open(b))
    groups = collections.defaultdict(lambda: ([], [], []))
    for scene in a:
        for weapon in sorted(set(a[scene]) & set(b.get(scene, {}))):
            x, y = a[scene][weapon], b[scene][weapon]
            for mob in sorted(set(x) | set(y)):
                u, v = x.get(mob, {}), y.get(mob, {})
                # (Hunger comes in steps of its own time, camels note the hour.)
                found = {k: d for k, d in differences(u, v).items() if k not in ("LastPoseTick", "foodExhaustionLevel")}
                if ("gone" in u) != ("gone" in v):
                    found = {"death": ["dies" if "gone" in w else w.get("Health", "whole") for w in (u, v)]}
                for k, (p, q) in found.items():
                    for into, one in zip(groups[k, json.dumps(p), json.dumps(q)], (scene, weapon, mob)):
                        into.append(one)
    for (k, u, v), where in sorted(groups.items(), key=lambda g: -len(g[1][0])):
        some = "; ".join(", ".join(sorted(set(w))[:5]) + (f" and {len(set(w)) - 5} more" if len(set(w)) > 5 else "") for w in where)
        print(f"{len(where[0])}x {k}: vanilla {u[:160]} | flint {v[:160]}  [{some}]")
    print(len(groups), "differences")


if __name__ == "__main__":
    if sys.argv[1] == "compare":
        compare(sys.argv[2], sys.argv[3])
    else:
        run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6], dict(o.split("=", 1) for o in sys.argv[7:]))
