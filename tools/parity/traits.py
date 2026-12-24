"""What the types of entity have of their own, as `/data merge` writes it (for course_watch.py, ONLY=traits).

{c}: a colour's number, {d}: its name, {n}: up to 5, {t}: up to 99, {b}: 0b or 1b, {f}: up to 3."""
import re

ITEMS = '{id:"stone",count:3}', '{id:"iron_sword"}', '{id:"leather_chestplate",components:{dyed_color:255}}', '{id:"potion",components:{potion_contents:{potion:"swiftness"}}}', '{id:"white_banner"}', '{}'
STATES = '"minecraft:stone"', '{id:"oak_log",properties:{axis:"x"}}', '{id:"tnt"}', '{id:"chest",properties:{facing:"west"}}', '"minecraft:air"'
WORDS = '"plain"', '{text:"red",color:"red",bold:true}', '["a",{text:"b",italic:true}]', '{translate:"block.minecraft.stone"}', '{text:"x",click_event:{action:"suggest_command",command:"x"}}'

OF_ALL = '''CustomName:{word}
CustomNameVisible:{b}
Glowing:{b}
Silent:{b}
NoGravity:{b}
TicksFrozen:{t}
HasVisualFire:{b}
Fire:{t}s
Invulnerable:{b}'''.split('\n')
OF_LIVING = '''equipment:{{head:{item}}}
equipment:{{chest:{item},mainhand:{item}}}
equipment:{{body:{item}}}
equipment:{{saddle:{{id:"saddle"}}}}
AbsorptionAmount:{n}f
Health:{n}f
LeftHanded:{b}
NoAI:{b}
active_effects:[{{id:"speed",duration:{t},amplifier:{n}b,ambient:{b}}},{{id:"poison",duration:{t},show_particles:{b}}}]
active_effects:[]
active_effects:[{{id:"invisibility",duration:{t}}},{{id:"glowing",duration:{t}}}]
attributes:[{{id:"scale",base:{f}d}}]
attributes:[{{id:"max_health",base:{t}d}},{{id:"armor",base:{n}d}}]
attributes:[{{id:"movement_speed",base:0.3d,modifiers:[{{id:"x",amount:{f}d,operation:"add_value"}}]}}]
HurtTime:{n}s
DeathTime:0s
FallFlying:{b}
Air:{t}s
CanPickUpLoot:{b}
PersistenceRequired:{b}
locator_bar_icon:{{color:{t}}}'''.split('\n')
YOUNG = 'Age:-{t};Age:{t};AgeLocked:{b};ForcedAge:{t};InLove:{t}'
HORSE = 'Tame:{b};Bred:{b};EatingHaystack:{b};Temper:{t};' + YOUNG
PET = 'Sitting:{b};Owner:[I;1,2,3,4];CollarColor:{c}b;' + YOUNG
SHOT = 'Item:{item};life:{t}s;crit:{b};PierceLevel:{n}b;inGround:{b};item:{item};shake:{n}b;ExplosionPower:{n}b;dangerous:{b};LeftOwner:{b};HasBeenShot:{b}'
DISPLAY = ('transformation:{{translation:[{f}f,0f,1f],scale:[1f,{f}f,1f],left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f]}};interpolation_duration:{t};start_interpolation:{n};teleport_duration:{n};view_range:{f}f;'
           'shadow_radius:{f}f;shadow_strength:{f}f;width:{f}f;height:{f}f;glow_color_override:{t};brightness:{{sky:{n},block:{n}}};billboard:"center";billboard:"vertical";billboard:"fixed"')
TRAITS = {k: re.split(r'(?<!\[I);', v) for names, v in {
    'sheep': 'Color:{c}b;Sheared:{b};' + YOUNG,
    'wolf': 'variant:"ashen";variant:"snowy";variant:"none";sound_variant:"cute";anger_end_time:{t}L;' + PET,
    'cat': 'variant:"red";variant:"jellie";variant:"none";' + PET,
    'parrot': 'Variant:{n};' + PET,
    'horse donkey mule': 'Variant:{t};ChestedHorse:{b};SkeletonTrap:{b};' + HORSE,
    'llama': 'Variant:{n};Strength:{n};ChestedHorse:{b};' + HORSE,
    'camel camel_husk': 'LastPoseTick:-{t}L;LastPoseTick:{t}L;' + HORSE,
    'nautilus': 'variant:"warm";variant:"temperate";Tame:{b};' + PET,
    'fox': 'Type:"snow";Type:"red";Sleeping:{b};Sitting:{b};Crouching:{b};Trusted:[[I;1,2,3,4]];' + YOUNG,
    'panda': 'MainGene:"lazy";MainGene:"brown";HiddenGene:"brown";HiddenGene:"weak";' + YOUNG,
    'bee': 'HasNectar:{b};HasStung:{b};anger_end_time:{t}L;' + YOUNG,
    'slime magma_cube sulfur_cube': 'Size:{n};wasOnGround:{b};fuse:{t};from_bucket:{b};equipment:{{body:{item}}};' + YOUNG,
    'phantom': 'size:{n};size:{t}',
    'creeper': 'powered:{b};Fuse:{t}s;ignited:0b;ExplosionRadius:{n}b',
    'ghast': 'ExplosionPower:{n}b',
    'happy_ghast': 'still_timeout:{n};' + YOUNG,
    'shulker': 'Color:{c}b;Peek:{t}b;Peek:0b;AttachFace:{n}b',
    'enderman': 'carriedBlockState:{state}',
    'villager': 'VillagerData:{{profession:"farmer",level:{n},type:"desert"}};VillagerData:{{type:"snow"}};Xp:{t};' + YOUNG,
    'zombie_villager': 'VillagerData:{{profession:"cleric",level:{n},type:"taiga"}};ConversionTime:9{t};ConversionTime:-1;IsBaby:{b}',
    'wandering_trader': 'DespawnDelay:9{t}',
    'zombie husk drowned zombified_piglin zoglin': 'IsBaby:{b};CanBreakDoors:{b};DrownedConversionTime:9{t};anger_end_time:{t}L',
    'piglin': 'IsBaby:{b};IsImmuneToZombification:{b};CannotHunt:{b};TimeInOverworld:{t}',
    'piglin_brute hoglin': 'IsImmuneToZombification:{b};CannotBeHunted:{b};Age:-{t};Age:{t}',
    'iron_golem': 'PlayerCreated:{b};anger_end_time:{t}L',
    'snow_golem': 'Pumpkin:{b}',
    'mooshroom': 'Type:"brown";Type:"red";' + YOUNG,
    'cow pig chicken': 'variant:"cold";variant:"warm";variant:"none";sound_variant:"none";IsChickenJockey:{b};' + YOUNG,
    'rabbit': 'RabbitType:{n};RabbitType:99;' + YOUNG,
    'axolotl': 'Variant:{n};FromBucket:{b};' + YOUNG,
    'cod': 'FromBucket:{b}',
    'pufferfish': 'PuffState:{n};FromBucket:{b}',
    'salmon': 'type:"small";type:"large";FromBucket:{b}',
    'tropical_fish': 'Variant:{t};Variant:117506305;FromBucket:{b}',
    'frog': 'variant:"cold";variant:"warm";' + YOUNG,
    'tadpole': 'Age:{t};AgeLocked:{b};FromBucket:{b}',
    'goat': 'HasLeftHorn:{b};HasRightHorn:{b};IsScreamingGoat:{b};' + YOUNG,
    'turtle': 'has_egg:{b};' + YOUNG,
    'strider ocelot polar_bear sniffer': 'Trusting:{b};anger_end_time:{t}L;' + YOUNG,
    'dolphin': 'GotFish:{b};Moistness:{t};' + YOUNG,
    'squid glow_squid': 'DarkTicksRemaining:{t};' + YOUNG,
    'armadillo': 'state:"scared";state:"rolling";state:"idle";' + YOUNG,
    'allay': 'DuplicationCooldown:{t}L;Inventory:[{item}]',
    'bat': 'BatFlags:{b}',
    'copper_golem': 'weather_state:"oxidized";weather_state:"exposed";next_weather_age:{t}L',
    'ender_dragon': 'DragonPhase:10;DragonPhase:3',
    'wither': 'Invul:{t}',
    'vex': 'life_ticks:9{t};bound_pos:[I;0,0,0]',
    'vindicator pillager': 'Johnny:{b};PatrolLeader:{b};Patrolling:{b};Wave:{n}',
    'evoker illusioner': 'SpellTicks:{t}',
    'ravager': 'AttackTick:{n};StunTick:{t};RoarTick:{n}',
    'bogged': 'sheared:{b}',
    'witch skeleton stray': 'StrayConversionTime:9{t};Patrolling:{b}',
    'guardian elder_guardian': 'Air:{t}s',
    'warden': 'anger:{{suspects:[{{uuid:[I;1,2,3,4],anger:{t}}}]}}',
    'creaking': 'home_pos:[I;1,2,3]',
    'endermite': 'Lifetime:{t}',
    'armor_stand': 'Small:{b};ShowArms:{b};NoBasePlate:{b};Marker:{b};Invisible:{b};Pose:{{Head:[{t}f,0f,{n}f],LeftArm:[{f}f,1f,2f]}};Pose:{{}};DisabledSlots:{t}',
    'mannequin': 'immovable:{b};hide_description:{b};description:{word};pose:"crouching";pose:"sleeping";pose:"standing";main_hand:"left";main_hand:"right";hidden_layers:["cape","hat"];hidden_layers:[];profile:{{name:"Steve"}}',
    'item_frame': 'Item:{item};ItemRotation:{n}b;Invisible:{b};Fixed:{b};Facing:{n}b',
    'painting': 'variant:"kebab";variant:"alban";variant:"pointer";facing:{n}b',
    'end_crystal': 'ShowBottom:{b};beam_target:[I;{n},0,{t}]',
    'cushion': 'color:"{d}"',
    'area_effect_cloud': 'Radius:{f}f;Duration:9{t};WaitTime:{t};RadiusPerTick:0.01f;custom_particle:{{type:"flame"}};potion_contents:{{potion:"healing"}};potion_contents:{{custom_color:{t}}};Age:{n}',
    'interaction': 'width:{f}f;height:{f}f;response:{b}',
    'evoker_fangs': 'Warmup:{t}',
    'minecart': 'DisplayState:{state};DisplayOffset:{t};FlippedRotation:{b};Fuel:{t}s;PushX:{f}d;Enabled:{b};Command:"say {n}";LastOutput:{word};TrackOutput:{b};Items:[{{Slot:0b,id:"stone",count:1}}]',
    'boat raft': 'Items:[{{Slot:0b,id:"stone",count:1}}]',
    'block_display': 'block_state:{state};' + DISPLAY,
    'item_display': 'item:{item};item_display:"head";item_display:"gui";' + DISPLAY,
    'text_display': 'text:{word};line_width:{t};text_opacity:{t}b;background:{t};shadow:{b};see_through:{b};default_background:{b};alignment:"left";alignment:"right";' + DISPLAY,
    'item': 'Item:{item};PickupDelay:{t}s;Age:{t}s;Health:{n}s',
    'experience_orb': 'Value:{t}s;Age:{t}s;Count:{n}',
    'tnt': 'fuse:9{t}s;block_state:{state}',
    'falling_block': 'BlockState:{state};Time:1;DropItem:{b};HurtEntities:{b}',
    'ominous_item_spawner': 'item:{item};spawn_item_after_ticks:9{t}L',
    'arrow': 'Color:{t};potion_contents:{{custom_color:{t}}};item:{{id:"tipped_arrow",count:1,components:{{potion_contents:{{potion:"healing"}}}}}};Duration:{t};' + SHOT,
    'trident': 'DealtDamage:{b};item:{{id:"trident",components:{{enchantments:{{loyalty:{n},mending:1}}}}}};' + SHOT,
    'fireball wither_skull wind_charge pearl snowball egg potion experience_bottle spit shulker_bullet eye_of_ender': SHOT,
    'firework_rocket': 'LifeTime:9{t};Life:0;ShotAtAngle:{b};FireworksItem:{{id:"firework_rocket",components:{{fireworks:{{flight_duration:3b,explosions:[{{shape:"star",colors:[I;{t}]}}]}}}}}}',
}.items() for k in names.split()}
# (Ends of the names of what does not live.)
DEAD = 'boat raft minecart display item frame painting crystal cushion cloud interaction fangs orb tnt falling_block spawner arrow trident fireball skull charge pearl snowball egg potion bottle spit bullet ender_eye eye_of_ender rocket marker knot'.split()


def merge(r, kind):
    """The inside of a `/data merge` that changes something of an entity of this kind."""
    name = max((x for x in TRAITS if kind.endswith(x)), key=len, default=None)
    dead = any(kind.endswith(x) for x in DEAD)
    of = TRAITS[name] if name and r.random() < (0.9 if dead else 0.65) else OF_ALL if dead or r.random() < 0.2 else OF_LIVING
    return r.choice(of).format(c=r.randrange(16), d=r.choice(('red', 'white', 'black', 'cyan')), n=r.randrange(6), t=r.randrange(10, 100), b=f'{r.randrange(2)}b', f=round(r.uniform(0.2, 3), 2),
                               item=r.choice(ITEMS), state=r.choice(STATES), word=r.choice(WORDS))
