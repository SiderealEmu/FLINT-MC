#!/usr/bin/env python3
"""Typed data that fits badly: every field of every entity and block entity is written with
numbers of another kind, texts, lists and objects that do not belong there, on vanilla and on
Flint, and what both then hold (`/data get`) is compared field by field.

    typed_data.py VANILLA_RCON FLINT_RCON [-k entity|block] [-t cow,item] [-n PROBES] [-s SEED]

Both servers: flat worlds, RCON password "parity". The game stands still meanwhile (`/tick freeze`),
so timers do not matter. Which fields a type has is found out from vanilla: those it saves, and
those of `WORDS` it saves once something was written there. Every difference is told once by type and
field, with the command that made it. About 3,000 probes a minute.
"""
import argparse
import os
import random
import re
import sys
import time
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from command_fuzz import Rcon, fields  # noqa: E402
from mob_sweep import snbt, types  # noqa: E402

# Names that some entity or block entity reads from its data.
WORDS = """
Pos Motion Rotation fall_distance Fire Air OnGround Invulnerable invulnerable_time PortalCooldown CustomName CustomNameVisible Silent
NoGravity Glowing TicksFrozen HasVisualFire Tags data Team locator_bar_icon Health HurtTime HurtByTimestamp DeathTime AbsorptionAmount FallFlying
active_effects attributes Brain equipment sleeping_pos CanPickUpLoot PersistenceRequired drop_chances home_radius home_pos LeftHanded
DeathLootTable DeathLootTableSeed NoAI leash Age ForcedAge AgeLocked InLove LoveCause Owner Sitting anger_end_time AngerTime angry_at IsBaby
CanBreakDoors DrownedConversionTime InWaterTime ConversionTime ConversionPlayer width height attack interaction response transformation
interpolation_duration start_interpolation teleport_duration billboard brightness view_range shadow_radius shadow_strength glow_color_override
line_width text_opacity background shadow see_through default_background alignment text block_state item item_display Duration WaitTime
ReapplicationDelay DurationOnUse RadiusOnUse RadiusPerTick Radius custom_particle potion_contents potion_duration_scale LifeTime Life
FireworksItem ShotAtAngle ExplosionPower DragonPhase Offers AttackTick StunTick RoarTick powered Fuse ExplosionRadius ignited carriedBlockState
Lifetime BatFlags AttachFace Peek Color SpellTicks patrol_target PatrolLeader Patrolling bound_pos life_ticks owner Warmup LootTable LootTableSeed
Steps TXD TYD TZD Dir Target Inventory IsImmuneToZombification BlockState Time HurtEntities FallHurtAmount FallHurtMax DropItem TileEntityData
CancelDrop CannotHunt fuse explosion_power explosion_speed_factor block_pos Item ItemRotation ItemDropChance Facing facing Invisible Fixed
profile hidden_layers main_hand pose immovable hide_description description anger Small ShowArms DisabledSlots NoBasePlate Marker Pose
VillagerData VillagerDataFinalized Gossips Xp LeftOwner HasBeenShot can_break PushX PushZ Fuel Enabled pickup_timer from_bucket DisplayState
DisplayOffset FlippedRotation Size wasOnGround Invul DespawnDelay wander_target beam_target ShowBottom dangerous life inBlockState shake
inGround damage pickup crit PierceLevel SoundEvent weapon DealtDamage PickupDelay Thrower Value Count IsChickenJockey EggLayTime sound_variant
sheared LastPoseTick Trusted Sleeping Type Crouching CollarColor variant next_weather_age weather_state PlayerCreated Variant IsScreamingGoat
HasLeftHorn HasRightHorn Strength FromBucket ChestedHorse Items stew_effects HuntingCooldown listener DuplicationCooldown EatingHaystack Bred
Temper Tame HasNectar HasStung TicksSincePollination CannotEnterHiveTicks CropsGrownSincePollination hive_pos flower_pos SkeletonTrap
SkeletonTrapTime Sheared Trusting RabbitType MoreCarrotTicks DarkTicksRemaining type PuffState MainGene HiddenGene state scute_time still_timeout
has_egg GotFish Moistness LastRestock LastGossipDecay RestocksToday FoodLevel Pumpkin Command SuccessCount LastOutput TrackOutput UpdateLastExecution
LastExecution CustomDisplayTile Lock lock TransferCooldown Delay SpawnData SpawnPotentials MinSpawnDelay MaxSpawnDelay SpawnCount MaxNearbyEntities
RequiredPlayerRange SpawnRange cooking_time_spent cooking_total_time lit_time_remaining lit_total_time RecipesUsed align_items_to_bottom name
target pool final_state joint placement_priority selection_priority last_interacted_slot last_vibration_frequency bees sherds OutputSignal
countdown note_block_sound custom_name BrewTime total_brew_time total_fuel speed_multiplier mode message primary_effect secondary_effect
hit_direction exit_portal ExactTeleport patterns warning_level front_text back_text is_waxed RecordItem ticks_since_song_started playlist_position
CookingTimes CookingTotalTimes server_data config shared_data Book Page author metadata posX posY posZ sizeX sizeY sizeZ rotation mirror
ignoreEntities strict showair showboundingbox integrity seed conditionMet auto normal_config ominous_config target_cooldown_length
required_player_range spawn_range total_mobs simultaneous_mobs ticks_between_spawn spawn_potentials spawn_data next_mob_spawns_at cooldown_ends_at
current_mobs registered_players crafting_ticks_remaining disabled_slots triggered components flower_pos blockState progress extending source
""".split()

GUESSES = [
    "1b", "7", "1.5f", "'minecraft:stone'", "'minecraft:cow'", "'red'", "'x'", "{id:'minecraft:stone',count:1}", "[I;1,2,3,4]", "[I;1,2,3]", "[1.0f,1.0f]",
    "[1.0d,1.0d,1.0d]", "{Name:'minecraft:stone'}", "{id:'minecraft:stone'}", "[{id:'minecraft:stone',count:1}]", "['a','b']", "{a:1}", "true",
]

NUMBERS = ["1e10d", "-1e10f", "40000", "-40000.5d", "300.5f", "-200L", "65536", "4294967297L", "2147483648L", "1e300d", "256s", "-129", "0.9d", "-0.1f"]
VALUES = GUESSES + [
    "0b", "-1b", "127b", "300s", "-5", "0", "1", "2", "3", "15", "16", "100", "70000", "2147483647", "-2147483648", "5000000000L", "-1L", "0.5f",
    "-0.5d", "3.99d", "-3.99f", "1e10d", "1e30f", "1e300d", "false", "''", "'1'", "'true'", "'minecraft:'", "'Bad Name'", "'stone'", "'cow'",
    "'minecraft:nothing_such'", "'#minecraft:logs'", "'blue'", "'BLUE'", "'north'", "'none'", "'standing'", "'plains'", "{}", "[]", "[B;]", "[I;]", "[L;]",
    "[B;1b,2b]", "[I;1,2]", "[I;1,2,3,4,5]", "[L;1L,2L,3L]", "[1,2]", "[1,2,3]", "[1,2,3,4]", "[1b,2,3.5d]", "[1.5f,2.5f,3.5f]", "[0.5d,'a',2]", "[1,{a:1}]", "['a',1]",
    "[[1,2],[3]]", "[{}]", "[{},{}]", "[{a:1},'b']", "{text:'hi'}", "{text:'hi',color:'red',bold:1b}", "{text:5}", "{translate:'a.b',with:[1,'x']}",
    "['a',{text:'b'}]", "{id:'stone'}", "{id:'minecraft:stone',count:0}", "{id:'minecraft:stone',count:-3}", "{id:'minecraft:stone',count:100}",
    "{id:'minecraft:stone',count:2.7d}", "{id:'minecraft:stone',count:'2'}", "{id:'minecraft:stone',Count:3b}", "{id:'minecraft:nope',count:1}",
    "{id:'minecraft:air',count:1}", "{id:'minecraft:diamond_sword',count:1,components:{damage:5}}", "{id:'minecraft:diamond_sword',count:1,components:{damage:'x'}}",
    "{id:'minecraft:bundle',count:2,components:{custom_name:'n','!minecraft:lore':{}}}", "[{Slot:0b,id:'minecraft:stone',count:1},{Slot:0b,id:'minecraft:dirt',count:2}]",
    "[{Slot:200b,id:'stone',count:1},{Slot:3,id:'minecraft:dirt',count:2},{id:'minecraft:sand',count:3}]", "{id:'minecraft:oak_log',properties:{axis:'x'}}",
    "{id:'oak_log',properties:{axis:'nope',more:'y'}}", "{Name:'minecraft:oak_log',Properties:{axis:'x'}}", "{X:1,Y:2,Z:3}", "{x:1.0f,y:2.0f}", "{amount:3,Name:'max_health'}",
    "[{id:'minecraft:max_health',base:30}]", "[{id:'max_health',base:'a'}]", "[{id:'minecraft:speed',duration:100,amplifier:1b}]", "[{id:'speed',duration:-1,amplifier:300}]",
    "[{id:'minecraft:nope',duration:5}]", "{mainhand:{id:'minecraft:stone',count:1},feet:{id:'stone'}}", "{mainhand:0.5f,head:2.0f}", "{mainhand:'x'}",
    "{UUID:[I;1,2,3,4]}", "{sky:15,block:3}", "{sky:20,block:-1}", "{type:'minecraft:plains',profession:'farmer',level:3}", "{type:'x',level:9}",
    "{messages:['a','b','c','d'],color:'red',has_glowing_text:1b}", "{messages:['a','b']}", "{player:[I;1,2,3,4],timestamp:5L}", "'0,0,0,0'", "{entity:{id:'minecraft:pig'}}",
    "[{data:{entity:{id:'minecraft:pig'}},weight:2}]", "[{weight:1}]", "['minecraft:angler_pottery_sherd','brick']", "[{pattern:'minecraft:base',color:'red'}]", "[{pattern:'nope',color:'red'},{pattern:'cross',color:'x'}]",
]

BLOCKS = """chest trapped_chest barrel furnace smoker blast_furnace oak_sign oak_hanging_sign white_banner player_head shulker_box decorated_pot
suspicious_sand beehive campfire comparator daylight_detector spawner structure_block jigsaw command_block conduit vault trial_spawner end_gateway
end_portal ender_chest calibrated_sculk_sensor sculk_sensor sculk_shrieker sculk_catalyst crafter hopper dispenser dropper lectern jukebox beacon bell
enchanting_table brewing_stand chiseled_bookshelf oak_shelf creaking_heart copper_golem_statue potent_sulfur test_block test_instance_block""".split()

pool = ThreadPoolExecutor(2)

SPEED = "attributes[minecraft:movement_speed].base"
# Drawn anew for each one made: compared only when they were written.
DRAWN = ("VillagerData.profession",)
# What a type needs to be there at all, or to be the same on both.
SUMMON = {"item": "Item:{id:'minecraft:stone',count:1},", "chicken": "EggLayTime:6000,", "armadillo": "scute_time:6000,"}
RUN = random.randrange(1, 1 << 30)
# Told by chance or clock.
LEFT = {"UUID", "Motion", "Brain.memories"}


class Thing:
    """One entity or block, on one server."""

    def __init__(self, rcon, kind, name, at):
        self.r, self.kind, self.name, self.at, self.n = rcon, kind, name, at, 0
        self.target = f"block {16 * (at % 8) + 8} 150 {16 * (at // 8) + 8}"

    def make(self):
        x, z = 16 * (self.at % 8) + 8, 16 * (self.at // 8) + 8
        if self.kind == "entity":
            # (The dead lie there until the game goes on, so each has a UUID of its own.)
            self.r.cmd(f"kill {self.target[7:]}") if self.n else None
            self.n += 1
            self.target = f"entity {RUN:x}-{self.n:x}-0-1-{self.at:x}"
            return self.r.cmd(f"summon {self.name} {x} 150 {z} {{{SUMMON.get(self.name, '')}UUID:[I;{RUN},{self.n << 16},65536,{self.at}]}}")
        self.r.cmd(f"setblock {x} 150 {z} air")
        return self.r.cmd(f"setblock {x} 150 {z} {self.name}")

    def merge(self, data):
        return self.r.cmd(f"data merge {self.target} {data}")

    def dump(self):
        return self.r.cmd(f"data get {self.target}")


def held(answer):
    """The fields of a dump, or what was said instead."""
    if "{" not in answer or "data" not in answer:
        return {"": re.sub(r"[\d.]+", "#", answer)}
    return {k: v for k, v in fields(answer).items() if not any(k == w or k.startswith(w + ".") for w in LEFT)}


def odd(rng, was, far=True):
    """A value for a field that now is `was`: at random, or what is there, a little off (`far`: or a
    good deal)."""
    if isinstance(was, str) and re.fullmatch(r"-?[\d.]+(?:[eE][-+]?\d+)?[bslfdBSLFD]?", was) and rng.random() < 0.4:
        return rng.choice(NUMBERS)  # (for what a small number makes of a large one)
    if was is None or rng.random() < 0.55:
        return rng.choice(VALUES)

    def text(v):
        if isinstance(v, Raw):
            return str(v)
        if isinstance(v, dict):
            return "{" + ",".join(f'"{k}":{text(w)}' for k, w in v.items()) + "}"
        if isinstance(v, list):
            return "[" + ",".join(map(text, v)) + "]"
        return v if re.fullmatch(r"-?[\d.]+(?:[eE][-+]?\d+)?[bslfdBSLFD]?", v) else "'" + v.replace("\\", "\\\\").replace("'", "\\'") + "'"

    def off(v):
        if isinstance(v, dict) and v:
            v = dict(v)
            k = rng.choice(list(v))
            how = rng.random()
            if how < 0.2:
                del v[k]
            elif how < 0.3:
                v["odd"] = "1"
            else:
                v[k] = off(v[k])
            return v
        if isinstance(v, list) and v:
            v = list(v)
            i = rng.randrange(len(v))
            how = rng.random()
            if how < 0.2:
                del v[i]
            elif how < 0.35:
                v.append(v[i])
            else:
                v[i] = off(v[i])
            return v
        n = re.fullmatch(r"(-?[\d.]+(?:[eE][-+]?\d+)?)[bslfdBSLFD]?", v) if isinstance(v, str) else None
        if n and rng.random() < 0.7:
            x = float(n[1]) + rng.choice([0, 0, 1, -1, 0.5, 100 if far else 2])
            return rng.choice([f"{int(x)}", f"{int(x) % 128}b", f"{int(x)}L", f"{x}f", f"{x}d"])
        return Raw(rng.choice(VALUES))

    return text(off(was))


class Raw(str):
    """Text that is a value already."""


def work(a, names, told):
    """(One question at a time to each server: vanilla mixes up the answers of several RCON connections.)"""
    v, f = Rcon(a.vanilla), Rcon(a.flint)
    count = 0
    for at, name in enumerate(names):
        rng = random.Random(f"{a.s} {name}")
        both = [Thing(r, a.k, name, at) for r in (v, f)]
        said = [t.make() for t in both]
        first = both[0].dump()
        if "{" not in first:
            print(f"{name}: {said[0]} / {first}"[:200])
            continue
        known = snbt(first[first.index("{"):])
        # Which of the words mean something to it?
        for g in GUESSES:
            both[0].make()
            some = [f"{w}:{g}" for w in WORDS if w not in known and w not in ("Pos", "Health")]
            while some:
                # (Vanilla's RCON takes 1,446 bytes.)
                n = max(i for i in range(1, len(some) + 1) if len(",".join(some[:i])) < 1200)
                both[0].merge("{" + ",".join(some[:n]) + "}")
                some = some[n:]
                now = both[0].dump()
                if "{" in now:
                    known.update({k: w for k, w in snbt(now[now.index("{"):]).items() if k not in known})
        names = [k for k in known if k not in ("id", "UUID", "x", "y", "z")]
        [t.make() for t in both]
        for _ in range(a.n):
            k = rng.choice(names)
            change = f'{{"{k}":{odd(rng, known.get(k), k != 'Pos')}}}'
            if len(change) > 1300:
                continue
            said, dumps = zip(*pool.map(lambda t: (t.merge(change), held(t.dump())), both))
            # (Vanilla knows the speed of who has never been ticked only when asked for it.)
            off = sorted(x for x in dumps[0].keys() | dumps[1].keys() if dumps[0].get(x) != dumps[1].get(x) and not (x == SPEED and x not in dumps[0]) and not (x in DRAWN and k not in x))
            count += 1
            if said[0] != said[1] and (name, k, "said") not in told:
                told.add((name, k, "said"))
                print(f"{name} {change}\n    says V {said[0][:150]}\n         F {said[1][:150]}", flush=True)
            for x in off[:4]:
                if (name, x) not in told:
                    told.add((name, x))
                    print(f"{name} {change}\n    {x}: V {str(dumps[0].get(x))[:150]}  F {str(dumps[1].get(x))[:150]}", flush=True)
            if off or "" in dumps[0]:
                [t.make() for t in both]
    return count


def empty(a):
    """Everybody goes, and nobody is saved while still falling over."""
    for _ in range(3):
        time.sleep(1.5)
        for port in (a.vanilla, a.flint):
            Rcon(port).cmd("kill @e[type=!player]")
    time.sleep(1.5)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("vanilla", type=int)
    p.add_argument("flint", type=int)
    p.add_argument("-k", default="entity")
    p.add_argument("-t", default="")
    p.add_argument("-n", type=int, default=20)
    p.add_argument("-s", type=int, default=1)
    a = p.parse_args()
    names = [t for t, _ in types()] if a.k == "entity" else BLOCKS
    names = [n for n in names if n not in ("player", "lightning_bolt", "fishing_bobber") and (not a.t or n in a.t.split(","))]
    for port in (a.vanilla, a.flint):
        r = Rcon(port)
        for c in ("tick unfreeze", "forceload add 0 0 127 447", "difficulty normal", "gamerule send_command_feedback true"):
            r.cmd(c)
    empty(a)
    for port in (a.vanilla, a.flint):
        Rcon(port).cmd("tick freeze")
    told = set()
    count = work(a, names, told)
    for port in (a.vanilla, a.flint):
        Rcon(port).cmd("tick unfreeze")
    empty(a)
    for port in (a.vanilla, a.flint):
        Rcon(port).cmd("forceload remove all")
    print(f"{count} probes of {len(names)} types, {len(told)} kinds of differences")


if __name__ == "__main__":
    main()
