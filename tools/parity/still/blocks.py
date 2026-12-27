"""Commands about 45 kinds of blocks that keep data in a game that stands still.

  blocks.py SEED COUNT > LIST        then: COMMANDS=LIST NEAR=1 told_fuzz.py ...

The game is frozen and only goes on by the `tick step`s in the list. So chance goes away, and what is still told by
only one server is real.
"""
import random
import sys

R = random.Random()
c = R.choice
DYE = ['white', 'red', 'blue', 'lime', 'black']
IT = ['stone', 'diamond_sword', 'apple', 'potato', 'beef', 'coal', 'lava_bucket', 'potion', 'splash_potion', 'blaze_powder', 'nether_wart', 'music_disc_cat', 'written_book', 'writable_book', 'book', 'enchanted_book', 'player_head', 'brick', 'angler_pottery_sherd', 'oak_log', 'bucket', 'air', 'bundle', 'filled_map', 'iron_ingot', 'emerald', 'white_banner', 'honeycomb']
item = lambda: '{id:%s,count:%d}' % (c(IT[:21] + IT[22:]), R.randint(1, 4))
items = lambda n: '[%s]' % ','.join('{Slot:%db,id:%s,count:%d}' % (s, c(IT[:21] + IT[22:]), R.randint(1, 3)) for s in sorted(R.sample(range(n), R.randint(0, min(n, 3)))))
f = lambda n: 'facing=' + c(('north', 'south', 'east', 'west'))
b = lambda: '%db' % R.randint(0, 1)
box = lambda n: lambda: c(('Items:' + items(n), 'CustomName:"c%d"' % R.randint(0, 9), 'lock:{items:"stone"}', 'LootTable:"chests/igloo_chest"', 'Items:[]'))
sign = lambda: '%s:{messages:["a%d",{text:"b",color:"red"},"",{translate:"block.minecraft.stone"}],color:%s,has_glowing_text:%s}' % (c(('front_text', 'back_text')), R.randint(0, 9), c(DYE), b())
pat = lambda: 'patterns:[%s]' % ','.join('{pattern:%s,color:%s}' % (c(('stripe_top', 'cross', 'creeper', 'flower')), c(DYE)) for _ in range(R.randint(0, 3)))
K = {
 'chest': (lambda: '[%s,type=%s]' % (f(0), c(('single', 'single', 'left', 'right'))), box(27)), 'trapped_chest': (lambda: '[%s]' % f(0), box(27)), 'barrel': (lambda: '[facing=up]', box(27)), 'red_shulker_box': (lambda: '', box(27)),
 'copper_chest': (lambda: '[%s]' % f(0), box(27)), 'hopper': (lambda: '[facing=down,enabled=%s]' % c(('true', 'false')), box(5)), 'dispenser': (lambda: '', box(9)), 'dropper': (lambda: '', box(9)), 'crafter': (lambda: '', lambda: c(('Items:' + items(9), 'disabled_slots:[I;1,4]', 'triggered:1'))),
 'furnace': (lambda: '[lit=%s]' % c(('true', 'false')), lambda: c(('Items:' + items(3), 'lit_time_remaining:%ds' % R.randint(0, 200), 'cooking_time_spent:%ds' % R.randint(0, 199)))), 'smoker': (lambda: '', box(3)), 'brewing_stand': (lambda: '', lambda: c(('Items:' + items(5), 'Fuel:%db' % R.randint(0, 20), 'BrewTime:100s'))),
 'oak_sign': (lambda: '[rotation=%d]' % R.randint(0, 15), lambda: c((sign(), 'is_waxed:' + b()))), 'birch_hanging_sign': (lambda: '', lambda: c((sign(), 'is_waxed:' + b()))),
 'white_banner': (lambda: '[rotation=%d]' % R.randint(0, 15), lambda: c((pat(), 'CustomName:"b"'))), 'player_head': (lambda: '[rotation=%d]' % R.randint(0, 15), lambda: c(('profile:{name:"Ann"}', 'profile:{id:[I;1,2,3,4]}', 'note_block_sound:"entity.pig.ambient"', 'custom_name:"h"'))),
 'campfire': (lambda: '[lit=%s]' % c(('true', 'false')), lambda: c(('Items:' + items(4), 'CookingTimes:[I;5,9,0,0]'))), 'jukebox': (lambda: '', lambda: c(('RecordItem:{id:music_disc_cat,count:1}', 'RecordItem:{id:stone,count:1}', 'ticks_since_song_started:50L'))),
 'lectern': (lambda: '[%s]' % f(0), lambda: c(('Book:{id:written_book,count:1,components:{written_book_content:{title:"t",author:"a",pages:["x","y","z"]}}}', 'Page:%d' % R.randint(0, 3)))), 'beacon': (lambda: '', lambda: c(('primary_effect:speed', 'secondary_effect:regeneration', 'CustomName:"bc"'))),
 'spawner': (lambda: '', lambda: c(('SpawnData:{entity:{id:%s}}' % c(('pig', 'zombie', 'cow')), 'Delay:%ds' % R.randint(1, 400), 'SpawnRange:%ds' % R.randint(1, 9), 'MaxNearbyEntities:0s'))), 'trial_spawner': (lambda: '', lambda: c(('spawn_data:{entity:{id:pig}}', 'normal_config:{simultaneous_mobs:2f}', 'required_player_range:3'))),
 'vault': (lambda: '[%s]' % f(0), lambda: c(('config:{key_item:{id:stone,count:1}}', 'shared_data:{display_item:{id:apple,count:1}}', 'config:{activation_range:2,deactivation_range:3}'))),
 'decorated_pot': (lambda: '[%s]' % f(0), lambda: c(('sherds:[brick,angler_pottery_sherd,brick,heart_pottery_sherd]', 'item:' + item(), 'LootTable:"chests/igloo_chest"'))), 'chiseled_bookshelf': (lambda: '[%s]' % f(0), lambda: c(('Items:[{Slot:%db,id:book,count:1}]' % R.randint(0, 5), 'last_interacted_slot:3'))),
 'oak_shelf': (lambda: '[%s]' % f(0), lambda: c(('Items:' + items(3), 'align_items_to_bottom:' + b()))), 'command_block': (lambda: '[facing=up,conditional=%s]' % c(('true', 'false')), lambda: c(('Command:"say %d"' % R.randint(0, 9), 'auto:' + b(), 'powered:' + b(), 'TrackOutput:' + b(), 'LastOutput:"o"', 'SuccessCount:3'))),
 'structure_block': (lambda: '[mode=%s]' % c(('save', 'load', 'corner', 'data')), lambda: c(('name:"a:b"', 'mode:"%s"' % c(('SAVE', 'LOAD', 'CORNER', 'DATA')), 'sizeX:%d' % R.randint(0, 48), 'showboundingbox:' + b(), 'metadata:"m"', 'rotation:"CLOCKWISE_90"', 'integrity:0.5f'))), 'jigsaw': (lambda: '', lambda: c(('name:"a:b"', 'final_state:"stone"', 'joint:"aligned"', 'pool:"a:c"'))),
 'suspicious_sand': (lambda: '[dusted=%d]' % R.randint(0, 3), lambda: c(('item:' + item(), 'LootTable:"archaeology/desert_pyramid"'))), 'bell': (lambda: '', lambda: 'x:1'), 'enchanting_table': (lambda: '', lambda: 'CustomName:"e"'), 'conduit': (lambda: '', lambda: 'Target:[I;1,2,3,4]'),
 'comparator': (lambda: '[mode=%s]' % c(('compare', 'subtract')), lambda: 'OutputSignal:%d' % R.randint(0, 15)), 'daylight_detector': (lambda: '', lambda: 'x:1'), 'bee_nest': (lambda: '[honey_level=%d]' % R.randint(0, 5), lambda: c(('flower_pos:[I;1,-60,1]', 'bees:[{entity_data:{id:bee},ticks_in_hive:0,min_ticks_in_hive:9999}]'))),
 'sculk_sensor': (lambda: '', lambda: 'last_vibration_frequency:%d' % R.randint(0, 15)), 'sculk_shrieker': (lambda: '', lambda: 'warning_level:%d' % R.randint(0, 4)), 'creaking_heart': (lambda: '', lambda: 'x:1'), 'ender_chest': (lambda: '[%s]' % f(0), lambda: 'x:1'), 'copper_golem_statue': (lambda: '[%s]' % f(0), lambda: 'CustomName:"g"'),
 'end_gateway': (lambda: '', lambda: c(('Age:%dL' % R.randint(0, 300), 'exit_portal:[I;1,-60,1]', 'ExactTeleport:1b'))), 'skeleton_skull': (lambda: '', lambda: 'note_block_sound:"x"'), 'red_bed': (lambda: '[part=foot,facing=north]', lambda: 'x:1'), 'test_block': (lambda: '[mode=%s]' % c(('start', 'log', 'fail')), lambda: 'message:"m"'),
 'test_instance_block': (lambda: '', lambda: c(('data:{size:[I;3,3,3],status:"cleared",rotation:"none",ignore_entities:0b}', 'x:1'))),
}


def commands(seed, count):
    """`count` commands, one in a line."""
    R.seed('blocks' + seed)
    out = ['tick freeze', 'gamerule entity_drops false', 'gamerule block_drops false', 'gamerule random_tick_speed 0', 'kill @e[type=!player]', 'gamemode creative @a', 'gamerule spawn_mobs false', 'fill -9 -60 -9 9 -55 9 air', 'summon armor_stand 0 -60 0 {Tags:[st]}']
    KIND = list(K); R.shuffle(KIND); KIND = KIND[:20]
    P = [(x, -60 + y, z) for y in (0, 2) for x in (-6, -3, 1, 4, 7) for z in (-5, 4)]
    at = {i: KIND[i] for i in range(len(P))}
    pos = lambda i: '%d %d %d' % P[i]
    state = lambda k: k + K[k][0]()
    data = lambda k: '{' + ','.join(sorted({K[k][1]() for _ in range(R.randint(1, 2))})) + '}'
    out.append('say ' + ' '.join(KIND))
    def place(i, k=None):
        k = k or at[i]; at[i] = k
        return f'setblock {pos(i)} {state(k)}{data(k) if R.random() < .6 else ""}{c(("", "", " replace", " destroy", " strict"))}'
    for i in range(len(P)): out.append(place(i))
    SLOT = lambda: c(('container.0', 'container.1', 'container.2', 'container.4', 'container.*', 'container.26', 'contents'))
    def cmd():
        k = R.randrange(24); i = R.randrange(len(P)); j = R.randrange(len(P))
        if k < 7: return f'data merge block {pos(i)} {data(at[i])}'
        if k == 7: return f'data remove block {pos(i)} {c(("Items", "Items[0]", "CustomName", "front_text", "patterns", "profile", "RecordItem", "Book", "SpawnData", "sherds", "item", "Command", "config"))}'
        if k == 8: return f'data modify block {pos(i)} {c(("Items", "CustomName", "front_text", "components"))} set from block {pos(j)} {c(("Items", "CustomName", "front_text", "back_text", "components"))}'
        if k in (9, 10): return place(i)
        if k == 11: return place(i, c(KIND))
        if k == 12: return f'setblock {pos(i)} {c(("air", "stone", "water"))}{c(("", " destroy", " strict", " keep"))}'
        if k == 13:
            at[j] = at[i]; return f'clone {pos(i)} {pos(i)} {pos(j)}{c(("", " replace force", " masked", " replace move", " strict"))}'
        if k in (14, 15): return f'item replace block {pos(i)} {SLOT()} with {c(IT)}{c(("", " 3", " 64"))}'
        if k == 16: return f'item replace block {pos(i)} {SLOT()} from block {pos(j)} {SLOT().replace("*", "0")}'
        if k == 17: return f'item modify block {pos(i)} {SLOT()} {c(("{function:set_count,count:%d}" % R.randint(1, 9), "{function:set_name,name:n}", "{function:enchant_randomly}"))}'
        if k == 18: return f'loot {c(("insert " + pos(i), "replace block " + pos(i) + " container.0"))} loot {c(("blocks/stone", "chests/simple_dungeon"))}'
        if k == 19: return f'fill {pos(i)} ~ ~ ~ stone'.replace(' ~ ~ ~', ' ' + pos(i)) + c(('', ' keep', ' destroy', ' strict'))
        if k == 20: return f'setblock {P[i][0]} {P[i][1] + c((-1, 1))} {P[i][2]} {c(("redstone_block", "air", "stone", "gold_block", "fire", "oak_fence"))}'
        if k == 21: return f'data modify entity @e[tag=st,limit=1] equipment.mainhand set from block {pos(i)} {c(("Items[0]", "RecordItem", "item"))}'
        if k == 22: return f'execute if data block {pos(i)} {c(("Items", "components"))} run say yes'
        return '\n'.join(['tick step 3'] * c((3, 5, 12)))
    while len(out) < count:
        out.append(cmd())
        if R.random() < .4: out.append(f'tick step {R.randint(1, 3)}')
    return '\n'.join(out)


if __name__ == '__main__':
    print(commands(sys.argv[1], int(sys.argv[2])))
