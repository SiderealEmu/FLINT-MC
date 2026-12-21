# Java check of cake, candle cake, composters and flower pots against a creative-mode Flint
# (or a vanilla server: the checks pass on both). A slice of cake per click, a candle on an
# uneaten cake, the candle lit, pinched out and dropped when the cake is eaten; a full
# player in survival does not eat and places blocks against the cake instead; compostable
# items fill a composter with vanilla's level events, it ripens a second later and gives
# bone meal; hoppers feed and empty one; plants go into flower pots and come out again.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Baker:
#   python3 tools/cake_bot.py ops > <server folder>/ops.json
#   python3 tools/cake_bot.py host port outdir
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect
from interactbot import Bot, ITEM, ENTITY, ops_json

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Baker'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, ITEM)
    a = Bot('Baker', f'{out}/Baker').join()
    b = Bot('Guest', f'{out}/Guest').join()
    a.also = [b]
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    a.run(f'fill {x-1} {y} {z-8} {x+5} {y+3} {z+4} air')
    a.run('kill @e[type=item]')
    a.run('gamemode creative Baker')
    a.move(x + 0.5, y, z + 0.5); a.look(-90, 30); a.pump(0.2)
    a.run(f'tp Guest {x + 0.5} {y} {z - 0.5}'); b.pump(0.5)     # vanilla spreads players around the spawn

    def setblock(p, block):
        a.run(f'setblock {p[0]} {p[1]} {p[2]} {block}', 0.25)

    def said(cmd, secs=0.5):
        """Run a command and return the chat lines it answered with."""
        a.fresh(); a.run(cmd, secs)
        return list(a.chat)

    def is_block(p, block):
        return any('conditional.pass' in c for c in said(f'execute if block {p[0]} {p[1]} {p[2]} {block}'))

    def count_of(item):
        """How many of an item Baker carries (the answer of /clear with a count of 0)."""
        for c in said(f'clear Baker {item} 0'):
            if 'commands.clear.test' in c:
                return int(c.split()[1])
        return 0

    def click(p, face=4, cursor=(0.0, 0.3, 0.5), secs=0.4):
        a.fresh(); b.fresh()
        a.click(p, face, cursor); a.pump(secs); b.pump(0.1)

    def sounds():
        return [e[1] for e in a.events if e[0] == 'sound']

    def item_spawned(bot):
        return any(e[0] == 'add_entity' and e[2] == ENTITY['item'] for e in bot.events)

    def dropped(item):
        """Whether the item entity that just appeared is this item: it lies on the ground, or
        it bounced close enough to a player to be picked up."""
        lines = said('data get entity @e[type=item,limit=1,sort=nearest] Item.id')
        return any(item in c for c in lines) or any('commands.clear.test' in c for c in said(f'clear @a {item} 0')), lines

    C = (x + 2, y, z)            # the cake
    K = (x + 2, y, z + 2)        # the candle cake
    P = (x + 2, y, z - 2)        # the composter

    # ---- cake ----
    setblock(C, 'cake')
    a.hold(None)
    click(C)
    expect(a.block(C) == ('cake', {'bites': '1'}), f'a click eats a slice of cake (creative players always can): {a.block(C)}')
    expect(b.block(C) == ('cake', {'bites': '1'}), f'  and a player nearby sees it: {b.block(C)}')
    for _ in range(5):
        click(C, secs=0.25)
    expect(a.block(C) == ('cake', {'bites': '6'}), f'six slices leave the last one: {a.block(C)}')
    click(C)
    expect(a.block(C) == ('air', {}), f'and the seventh click eats the cake up: {a.block(C)}')

    # ---- candle cake ----
    setblock(K, 'cake')
    a.hold('red_candle')
    click(K)
    expect(a.block(K) == ('red_candle_cake', {'lit': 'false'}), f'a candle goes on an uneaten cake: {a.block(K)}')
    expect(a.heard('block.cake.add_candle'), f'  with its sound: {sounds()}')
    a.hold('flint_and_steel')
    click(K)
    expect(a.block(K) == ('red_candle_cake', {'lit': 'true'}), f'flint and steel lights the candle: {a.block(K)}')
    a.hold(None)
    click(K, 1, (0.5, 0.9, 0.5))
    expect(a.block(K) == ('red_candle_cake', {'lit': 'false'}), f'an empty hand on the candle pinches it out: {a.block(K)}')
    expect(a.heard('block.candle.extinguish'), f'  with its sound: {sounds()}')
    click(K, 1, (0.5, 0.9, 0.5))
    expect(a.block(K) == ('cake', {'bites': '1'}), f'unlit, the click eats: a cake with one bite is left: {a.block(K)}')
    expect(item_spawned(a) and item_spawned(b), f'  and the candle drops: {[e for e in a.events if e[0] == "add_entity"]}')
    ok, lines = dropped('red_candle')
    expect(ok, f'  (a red candle: {lines})')
    a.run('kill @e[type=item]'); a.run('clear @a red_candle')
    setblock(K, 'cake[bites=1]')
    a.hold('red_candle')
    click(K)
    expect(a.block(K) == ('cake', {'bites': '2'}), f'on a cake with a bite out of it a candle does nothing, the player eats: {a.block(K)}')

    # ---- a full player in survival ----
    setblock(C, 'cake')
    a.hold('stone', 3)
    a.run('gamemode survival Baker')
    click(C)
    W = (C[0] - 1, C[1], C[2])
    cake, placed = a.block(C), a.block(W)
    expect(cake in (None, ('cake', {'bites': '0'})) and is_block(C, 'cake[bites=0]'), f'a full player in survival does not eat: {cake}')
    expect(placed == ('stone', {}), f'  the block in hand is placed against the cake instead: {placed}')
    expect(count_of('stone') == 2, '  and is used up')
    a.run('gamemode creative Baker')
    setblock(W, 'air'); setblock(C, 'air'); setblock(K, 'air')

    # ---- composter ----
    setblock(P, 'composter')
    a.hold('pumpkin_pie', 8)
    levels = []; events = []
    for _ in range(7):
        click(P, secs=0.25)
        levels.append(a.block(P) and a.block(P)[1].get('level'))
        events += [(e[1], e[3]) for e in a.events if e[0] == 'level_event' and tuple(e[2]) == P]
    expect(levels == [str(n) for n in range(1, 8)], f'seven pies fill a composter layer by layer: {levels}')
    expect(events == [(1500, 1)] * 7, f'  each with the fill event that says a layer was added: {events}')
    a.fresh()
    a.wait(lambda: a.block(P) == ('composter', {'level': '8'}), 2.5)
    expect(a.block(P) == ('composter', {'level': '8'}), f'a second later it is ripe: {a.block(P)}')
    expect(a.heard('block.composter.ready'), f'  with its sound: {sounds()}')
    click(P)
    expect(a.block(P) == ('composter', {'level': '0'}), f'a click takes the bone meal and empties it: {a.block(P)}')
    expect(item_spawned(a) and a.heard('block.composter.empty'), f'  the bone meal pops out with a sound: {sounds()}')
    ok, lines = dropped('bone_meal')
    expect(ok, f'  (bone meal: {lines})')
    a.run('kill @e[type=item]')
    setblock(P, 'composter[level=3]')
    a.hold('stick')
    click(P)
    told = [e for e in a.events if e[0] == 'level_event']
    expect(is_block(P, 'composter[level=3]') and not told, f'a stick does nothing to a composter: {told}')
    # Seeds add a layer three times in ten, and tell clients either way; an empty composter
    # always takes the first.
    setblock(P, 'composter')
    a.hold('wheat_seeds', 64)
    a.run('gamemode survival Baker')
    click(P)
    expect(a.block(P) == ('composter', {'level': '1'}), f'the first seed always fills an empty composter: {a.block(P)}')
    added = 0; told = 0
    for _ in range(30):
        click(P, secs=0.12)
        evs = [e[3] for e in a.events if e[0] == 'level_event' and e[1] == 1500]
        told += len(evs); added += sum(evs)
        if a.block(P) == ('composter', {'level': '7'}):
            break
    a.pump(0.3)
    used = 64 - count_of('wheat_seeds')
    expect(told == used - 1 and 0 < added < told, f'after that each seed is used up and adds a layer only now and then: {added} layers from {told} seeds, {used} used')
    a.run('gamemode creative Baker')

    # ---- hoppers ----
    H = (x + 2, y, z - 5)
    setblock(H, 'hopper[facing=north]')
    setblock((H[0], H[1] + 1, H[2]), 'composter')
    setblock((H[0], H[1] + 2, H[2]), 'hopper[facing=down]{Items:[{Slot:0b,id:"minecraft:stick",count:1},{Slot:1b,id:"minecraft:pumpkin_pie",count:10}]}')
    a.pump(6.0)
    expect(is_block((H[0], H[1] + 1, H[2]), 'composter[level=3]'), 'a hopper above fills a composter with what composts (ten pies: once full and three more)')
    lines = said(f'data get block {H[0]} {H[1]} {H[2]} Items')
    expect(any('bone_meal' in c for c in lines), f'  a hopper below takes the bone meal: {lines}')
    lines = said(f'data get block {H[0]} {H[1] + 2} {H[2]} Items')
    expect(any('stick' in c and 'pumpkin_pie' not in c for c in lines), f'  and the stick stays in the hopper above: {lines}')

    # ---- flower pots ----
    a.move(x + 0.5, y, z - 2.5); a.pump(0.3)
    F = (x + 2, y, z - 3)
    setblock(F, 'flower_pot')
    a.run('clear Baker')
    a.hold('poppy', 2)
    a.run('gamemode survival Baker')
    click(F)
    expect(a.block(F) == ('potted_poppy', {}), f'a poppy goes into a flower pot: {a.block(F)}')
    expect(b.block(F) == ('potted_poppy', {}), f'  a player nearby sees it: {b.block(F)}')
    expect(count_of('poppy') == 1, '  and one poppy is used')
    click(F)
    expect(is_block(F, 'potted_poppy') and count_of('poppy') == 1, 'a full pot takes no second plant')
    a.run('gamemode creative Baker')
    a.hold('stick')
    a.run('gamemode survival Baker')
    click(F)
    expect(a.block(F) == ('flower_pot', {}), f'a click with anything else takes the plant out: {a.block(F)}')
    expect(count_of('poppy') == 1, '  back into the inventory')
    a.run('gamemode creative Baker')
    for item, potted in [('oak_sapling', 'potted_oak_sapling'), ('azalea', 'potted_azalea_bush'), ('cactus', 'potted_cactus'), ('bamboo', 'potted_bamboo'), ('warped_fungus', 'potted_warped_fungus')]:
        setblock(F, 'flower_pot')
        a.hold(item)
        click(F, secs=0.3)
        expect(a.block(F) == (potted, {}), f'{item} makes {potted}: {a.block(F)}')
    print('done')

main()
