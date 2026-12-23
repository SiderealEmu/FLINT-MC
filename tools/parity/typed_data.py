#!/usr/bin/env python3
"""Typed data that fits badly: every field of every entity and block entity is written with
numbers of another kind, texts, lists and objects that do not belong there, on vanilla and on
Flint, and what both then hold (`/data get`) is compared field by field.

    typed_data.py VANILLA_RCON FLINT_RCON [-k entity|block] [-t cow,item] [-n PROBES] [-s SEED] [-r]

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

# Whole values of the fields that hold more: with -r only these are written, with one part of them off.
STONE, SWORD = "{id:'minecraft:stone',count:3}", "{id:'minecraft:diamond_sword',count:1,components:{'minecraft:damage':5,'minecraft:enchantments':{'minecraft:sharpness':2}}}"
EFFECT = "{id:'minecraft:speed',amplifier:1b,duration:200,ambient:0b,show_particles:1b,show_icon:1b,hidden_effect:{id:'minecraft:speed',amplifier:0b,duration:400}}"
MODIFIERS = "[{id:'a:b',amount:2.0d,operation:'add_value'},{id:'a:c',amount:0.5d,operation:'add_multiplied_base'}]"
HOME = "{value:{dimension:'minecraft:overworld',pos:[I;1,2,3]}}"
SPAWN = "{entity:{id:'minecraft:pig',Tags:['a']},custom_spawn_rules:{block_light_limit:{min_inclusive:0,max_inclusive:7},sky_light_limit:3},equipment:{loot_table:'minecraft:equipment/trial_chamber',slot_drop_chances:0.5f}}"
TRIAL = f"{{spawn_range:5,total_mobs:3.0f,simultaneous_mobs:2.0f,total_mobs_added_per_player:1.5f,simultaneous_mobs_added_per_player:1.0f,ticks_between_spawn:30,spawn_potentials:[{{data:{SPAWN},weight:2}}],loot_tables_to_eject:[{{data:'minecraft:chests/simple_dungeon',weight:3}}],items_to_drop_when_ominous:'minecraft:chests/igloo_chest'}}"
SIGN = "{messages:['a',{text:'b',color:'red'},{translate:'c.d',with:['x',1]},''],filtered_messages:['a','b','c','d'],color:'red',has_glowing_text:1b}"
MATRIX = "{left_rotation:[0.0f,0.0f,0.0f,1.0f],right_rotation:[0.0f,0.0f,0.0f,1.0f],translation:[0.5f,0.0f,0.0f],scale:[1.0f,2.0f,1.0f]}"
VIBRATION = "{game_event:'minecraft:step',distance:3.5f,pos:[1.0d,2.0d,3.0d],source:[I;1,2,3,4],projectile_owner:[I;5,6,7,8]}"
STATE = "{id:'minecraft:oak_stairs',properties:{facing:'west',half:'top',waterlogged:'true'}}"
RICH = {
    "Offers": f"{{Recipes:[{{buy:{{id:'minecraft:emerald',count:2}},buyB:{STONE},sell:{SWORD},uses:1,maxUses:12,rewardExp:1b,xp:2,priceMultiplier:0.05f,specialPrice:1,demand:3}},{{buy:{{id:'minecraft:dirt',count:1,components:{{'minecraft:damage':3}}}},sell:{STONE}}}]}}",
    "Gossips": "[{Type:'minor_negative',Value:5,Target:[I;1,2,3,4]},{Type:'trading',Value:9,Target:[I;1,2,3,4]}]",
    "VillagerData": "{type:'minecraft:desert',profession:'minecraft:farmer',level:3}",
    "active_effects": f"[{EFFECT},{{id:'minecraft:luck',duration:-1}}]",
    "potion_contents": f"{{potion:'minecraft:swiftness',custom_color:255,custom_effects:[{EFFECT}],custom_name:'x'}}",
    "attributes": f"[{{id:'minecraft:max_health',base:30.0d,modifiers:{MODIFIERS}}},{{id:'minecraft:armor',base:2.0d}}]",
    "equipment": f"{{mainhand:{SWORD},offhand:{STONE},head:{{id:'minecraft:stone',count:1}}}}",
    "drop_chances": "{mainhand:0.5f,head:2.0f}",
    "Brain": f"{{memories:{{'minecraft:home':{HOME},'minecraft:job_site':{HOME},'minecraft:meeting_point':{HOME},'minecraft:last_slept':{{value:5L}},'minecraft:last_worked_at_poi':{{value:7L,ttl:90L}},'minecraft:liked_player':{{value:[I;1,2,3,4]}},"
             f"'minecraft:liked_noteblock':{HOME},'minecraft:liked_noteblock_cooldown_ticks':{{value:600}},'minecraft:item_pickup_cooldown_ticks':{{value:50}},'minecraft:angry_at':{{value:[I;1,2,3,4],ttl:500L}},'minecraft:admiring_item':{{value:1b}},"
             f"'minecraft:hunted_recently':{{value:1b,ttl:30L}},'minecraft:is_panicking':{{value:0b}},'minecraft:is_pregnant':{{value:{{}}}},'minecraft:ram_cooldown_ticks':{{value:9}},'minecraft:long_jump_cooling_down':{{value:9}},'minecraft:temptation_cooldown_ticks':{{value:9}},"
             f"'minecraft:play_dead_ticks':{{value:9}},'minecraft:gaze_cooldown_ticks':{{value:9}},'minecraft:dig_cooldown':{{value:{{}},ttl:900L}},'minecraft:touch_cooldown':{{value:{{}}}},'minecraft:breeze_jump_target':{{value:[I;1,2,3]}},'minecraft:breeze_shoot':{{value:{{}},ttl:4L}},"
             f"'minecraft:sniffer_explored_positions':{{value:[{{dimension:'minecraft:overworld',pos:[I;1,2,3]}},{{dimension:'minecraft:the_end',pos:[I;1,2,4]}}]}},'minecraft:visited_block_positions':{{value:[{{dimension:'minecraft:overworld',pos:[I;1,2,3]}}],ttl:80L}}}}}}",
    "listener": f"{{event_delay:3,event:{VIBRATION},selector:{{tick:5L,event:{VIBRATION}}}}}",
    "anger": "{suspects:[{uuid:[I;1,2,3,4],anger:50},{uuid:[I;5,6,7,8],anger:90}]}",
    "transformation": MATRIX,
    "brightness": "{sky:15,block:3}",
    "leash": "[I;1,2,3]",
    "locator_bar_icon": "{style:'minecraft:default',color:255}",
    "custom_particle": "{type:'minecraft:dust',color:[1.0f,0.5f,0.0f],scale:2.0f}",
    "block_state": STATE, "BlockState": STATE, "DisplayState": STATE,
    "carriedBlockState": STATE, "inBlockState": STATE, "blockState": STATE,
    "TileEntityData": "{Items:[{Slot:0b,id:'minecraft:stone',count:1}]}",
    "item": SWORD, "Item": SWORD, "FireworksItem": "{id:'minecraft:firework_rocket',count:1,components:{'minecraft:fireworks':{flight_duration:2b,explosions:[{shape:'star',colors:[I;255,3],fade_colors:[I;1],has_trail:1b,has_twinkle:0b}]}}}",
    "weapon": SWORD, "RecordItem": "{id:'minecraft:music_disc_cat',count:1}", "Book": "{id:'minecraft:written_book',count:1,components:{'minecraft:written_book_content':{title:'t',author:'a',pages:['x',{raw:'y'}],generation:1}}}",
    "Inventory": f"[{STONE},{{id:'minecraft:bread',count:4}}]", "Items": f"[{{Slot:0b,id:'minecraft:stone',count:3}},{{Slot:1b,id:'minecraft:diamond_sword',count:1,components:{{'minecraft:damage':5}}}}]",
    "profile": "{name:'Ann',id:[I;1,2,3,4],properties:[{name:'textures',value:'eA==',signature:'x'}],texture:'minecraft:entity/a',model:'slim'}",
    "Pose": "{Head:[1.0f,2.0f,3.0f],Body:[0.0f,5.0f,0.0f],LeftArm:[1.0f,0.0f,0.0f]}",
    "attack": "{player:[I;1,2,3,4],timestamp:5L}", "interaction": "{player:[I;1,2,3,4],timestamp:5L}",
    "stew_effects": "[{id:'minecraft:speed',duration:20},{id:'minecraft:luck'}]", "Trusted": "[[I;1,2,3,4],[I;5,6,7,8]]",
    "SpawnData": SPAWN, "SpawnPotentials": f"[{{data:{SPAWN},weight:2}},{{data:{{entity:{{id:'minecraft:cow'}}}},weight:1}}]", "spawn_data": SPAWN, "normal_config": TRIAL, "ominous_config": TRIAL,
    "config": "{loot_table:'minecraft:chests/simple_dungeon',override_loot_table_to_display:'minecraft:chests/igloo_chest',activation_range:4.0d,deactivation_range:4.5d,key_item:{id:'minecraft:trial_key',count:1}}",
    "server_data": f"{{rewarded_players:[[I;1,2,3,4]],state_updating_resumes_at:5L,items_to_eject:[{STONE}],total_ejections_needed:2}}",
    "shared_data": f"{{display_item:{STONE},connected_players:[[I;1,2,3,4]],connected_particles_range:4.5d}}",
    "bees": "[{entity_data:{id:'minecraft:bee',HasNectar:1b},ticks_in_hive:5,min_ticks_in_hive:600}]", "patterns": "[{pattern:'minecraft:base',color:'red'},{pattern:'minecraft:cross',color:'blue'}]",
    "front_text": SIGN, "back_text": SIGN, "sherds": "['minecraft:angler_pottery_sherd','minecraft:brick','minecraft:brick','minecraft:brick']", "RecipesUsed": "{'minecraft:stone':3,'minecraft:charcoal':2}",
    "primary_effect": "'minecraft:speed'", "exit_portal": "[I;1,2,3]", "lock": "{items:'minecraft:stone',count:{min:1},components:{'minecraft:custom_name':'x'}}", "data": "{test:'a:b',size:[I;1,2,3],rotation:'none',ignore_entities:0b,status:'cleared',error_message:'x'}",
    "CustomName": "{text:'a',color:'red',bold:1b,extra:['b',{translate:'c'}],hover_event:{action:'show_text',value:'z'},click_event:{action:'suggest_command',command:'/x'}}",
    "text": "{text:'a',color:'red',bold:1b,extra:['b',{translate:'c'}],hover_event:{action:'show_text',value:'z'},click_event:{action:'suggest_command',command:'/x'}}",
}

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


def held(answer, key=""):
    """The fields of a dump after `key` was written, or what was said instead."""
    if "{" not in answer or "data" not in answer:
        return {"": re.sub(r"[\d.]+", "#", answer)}
    # (Vanilla writes gossips in the order of a hash map.)
    return {k: sorted(v, key=str) if k == "Gossips" and isinstance(v, list) else v for k, v in fields(answer).items() if not any(k == w or k.startswith(w + ".") for w in LEFT if w.split(".")[0] != key)}


def odd(rng, was, far=True, inside=False):
    """A value for a field that now is `was`: at random, or what is there, a little off (`far`: or a
    good deal; `inside`: only what is in it)."""
    if isinstance(was, str) and re.fullmatch(r"-?[\d.]+(?:[eE][-+]?\d+)?[bslfdBSLFD]?", was) and rng.random() < 0.4:
        return rng.choice(NUMBERS)  # (for what a small number makes of a large one)
    if was is None or not inside and rng.random() < 0.55:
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
        names = [k for k in known if k not in ("id", "UUID", "x", "y", "z") and (k in RICH or not a.r)]
        if not names:
            continue
        [t.make() for t in both]
        for _ in range(a.n):
            k = rng.choice(names)
            was = snbt(RICH[k]) if k in RICH and (a.r or rng.random() < 0.5) else known.get(k)
            if k == "Brain" and was and len(was.get("memories", ())) > 9:
                was = {"memories": dict(rng.sample(sorted(was["memories"].items(), key=lambda x: x[0]), 9))}
            change = f'{{"{k}":{odd(rng, was, k != "Pos", a.r)}}}'
            if len(change) > 1300:
                continue
            said, dumps = zip(*pool.map(lambda t: (t.merge(change), held(t.dump(), k)), both))
            # (Vanilla knows the speed of who has never been ticked only when asked for it.)
            off = sorted(x for x in dumps[0].keys() | dumps[1].keys() if dumps[0].get(x) != dumps[1].get(x) and not (x == SPEED and x not in dumps[0]) and not (x in DRAWN and k not in x))
            count += 1
            # (Vanilla writes attributes in the order of a hash map, so they may be "the same" by chance.)
            if said[0] != said[1] and k != "attributes" and (name, k, "said") not in told:
                told.add((name, k, "said"))
                print(f"{name} {change}\n    says V {said[0][:150]}\n         F {said[1][:150]}", flush=True)
            for x in off[:4]:
                if (name, x) not in told:
                    told.add((name, x))
                    print(f"{name} {change}\n    {x}: V {str(dumps[0].get(x))[:a.w]}  F {str(dumps[1].get(x))[:a.w]}", flush=True)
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
    p.add_argument("-w", type=int, default=150, help="how much of a value is told")
    p.add_argument("-r", action="store_true", help="only fields that hold more than one value, one part of them off")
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
