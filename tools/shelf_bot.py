# Java check of decorated pots, chiseled bookshelves and shelves against a creative-mode Flint
# (or a vanilla server: the checks pass on both). A pot takes one kind of item and wobbles, a
# tool shatters it into its sherds; books go into the slot of a bookshelf that was clicked
# and come out again; a shelf swaps the held stack with a slot, and a powered row of shelves
# swaps with the hotbar. Comparators read all three, hoppers and /item reach their slots.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Potter:
#   python3 tools/shelf_bot.py ops > <server folder>/ops.json
#   python3 tools/shelf_bot.py host port outdir
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect
from interactbot import Bot, ITEM, ENTITY, STATE, ops_json

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Potter'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, ITEM)
    a = Bot('Potter', f'{out}/Potter').join()
    b = Bot('Guest', f'{out}/Guest').join()
    a.also = [b]
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    a.run(f'fill {x-1} {y} {z-12} {x+6} {y+3} {z+4} air')
    a.run('kill @e[type=item]')
    a.run('difficulty peaceful')        # a flat world breeds slimes, and the bot stands in survival
    a.run('gamemode creative Potter')
    a.run('clear @a')

    def stand(dz):
        """Stand in front of the station at z + dz; the guest stands just behind."""
        a.move(x + 0.5, y, z + dz + 0.5); a.look(-90, 20); a.pump(0.25)
        a.run(f'tp Guest {x - 0.5} {y} {z + dz + 0.5}'); b.pump(0.4)

    def setblock(p, block, secs=0.25):
        a.run(f'setblock {p[0]} {p[1]} {p[2]} {block}', secs)

    def said(cmd, secs=0.5):
        a.fresh(); a.run(cmd, secs)
        return list(a.chat)

    def is_block(p, block):
        return any('conditional.pass' in c for c in said(f'execute if block {p[0]} {p[1]} {p[2]} {block}'))

    def data(p, path):
        """What /data get answers for a path of a block entity: the value as text, or None."""
        for c in said(f'data get block {p[0]} {p[1]} {p[2]} {path}'):
            if 'commands.data.block.query' in c:
                return c.split(' ', 4)[4]
        return None

    def count_of(item, who='Potter'):
        for c in said(f'clear {who} {item} 0'):
            if 'commands.clear.test' in c:
                return int(c.split()[1])
        return 0

    def click(p, face=4, cursor=(0.0, 0.5, 0.5), secs=0.4):
        a.fresh(); b.fresh()
        a.click(p, face, cursor); a.pump(secs); b.pump(0.1)

    def wobbles(bot, p):
        """The pot's block events since the last step: 0 for an item taken, 1 for a refusal."""
        return [e[3] for e in bot.events if e[0] == 'block_event' and tuple(e[1]) == tuple(p) and e[2] == 1]

    def pitch_of(bot, name):
        return [s[4] for s in bot.sounds if s[0] in (name, 'minecraft:' + name)]

    def spawned(bot):
        return len([e for e in bot.events if e[0] == 'add_entity' and e[2] == ENTITY['item']])

    def around(item):
        """How many of an item lie on the ground or were picked up by a player."""
        n = 0
        for c in said(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{item}"}}}}]'):
            if 'conditional.pass_count' in c:
                n += int(c.split()[-1])
            elif 'conditional.pass' in c:
                n += 1
        return n + (1 if count_of(item, '@a') else 0)

    def tidy():
        a.run('kill @e[type=item]'); a.run('clear @a')

    def hold(item, count=1):
        """Put a stack (None: nothing) into Potter's hand, in any game mode."""
        a.run(f'item replace entity Potter weapon.mainhand with {item or "air"} {count}', 0.2)

    def signal(c):
        return data(c, 'OutputSignal')

    def west(name, **props):
        p = {'facing': 'west'}; p.update(props)
        return (name, p)

    # =================== decorated pots ===================
    stand(0)
    P = (x + 2, y, z)
    C = (x + 2, y, z + 1)
    setblock(C, 'comparator[facing=north]')
    setblock(P, 'decorated_pot')
    a.run('gamemode survival Potter')
    hold('stone', 3)
    a.sounds.clear(); b.sounds.clear()
    click(P)
    expect(wobbles(a, P) == [0] and wobbles(b, P) == [0], f'a pot takes an item and nods: {wobbles(a, P)} {wobbles(b, P)}')
    expect(a.heard('block.decorated_pot.insert'), '  the item is heard going in')
    expect(data(P, 'item.id') == '"minecraft:stone"' and data(P, 'item.count') == '1', f'  one of the stack is in the pot: {data(P, "item")}')
    expect(count_of('stone') == 2, '  and left the hand')
    expect(signal(C) == '1', f'  a comparator reads the pot: {signal(C)}')
    a.sounds.clear()
    click(P)
    expect(data(P, 'item.count') == '2', f'the same item stacks up in the pot: {data(P, "item.count")}')
    want = round(0.7 + 0.5 * 2 / 64, 4)
    expect(pitch_of(a, 'block.decorated_pot.insert') == [want], f'  a little higher each time: {pitch_of(a, "block.decorated_pot.insert")}, wanted {want}')
    hold('dirt', 5)
    click(P)
    expect(wobbles(a, P) == [1] and wobbles(b, P) == [1], f'another kind of item makes the pot shake its head: {wobbles(a, P)} {wobbles(b, P)}')
    expect(a.heard('block.decorated_pot.insert_fail'), '  with the sound of a refusal')
    expect(data(P, 'item.count') == '2' and count_of('dirt') == 5, '  and nothing changes')
    hold(None)
    click(P)
    expect(wobbles(a, P) == [1], f'an empty hand is refused too: {wobbles(a, P)}')
    a.run('gamemode creative Potter')
    hold('stone')
    click(P)
    expect(data(P, 'item.count') == '3' and count_of('stone') == 1, f'a creative player keeps the item: {data(P, "item.count")}')
    tidy()

    # ---- /item and the comparator ----
    lines = said(f'item replace block {P[0]} {P[1]} {P[2]} container.0 with stone 63')
    expect(any('success' in c for c in lines), f'/item reaches the pot: {lines}')
    expect(data(P, 'item.count') == '63', f'  and fills it: {data(P, "item.count")}')
    expect(signal(C) == '1', f'  (a comparator does not notice that: {signal(C)})')
    hold('stone')
    click(P)
    expect(data(P, 'item.count') == '64' and signal(C) == '15', f'  a full pot reads 15: {data(P, "item.count")} {signal(C)}')
    click(P)
    expect(wobbles(a, P) == [1] and data(P, 'item.count') == '64', f'  and takes no more: {wobbles(a, P)}')
    a.run(f'item replace block {P[0]} {P[1]} {P[2]} container.0 with ender_pearl 7', 0.4)
    hold('ender_pearl')
    click(P)
    expect(signal(C) == '8', f'  half a stack of pearls reads 8: {signal(C)}')
    lines = said(f'item replace block {P[0]} {P[1]} {P[2]} container.1 with stone')
    expect(not any('success' in c for c in lines), f'  a pot has one slot: {lines}')
    a.fresh()
    setblock(P, 'air')
    expect(spawned(a) == 0, 'a pot replaced by a command spills nothing')
    tidy()

    # ---- hoppers ----
    PH = (x + 4, y + 1, z)
    setblock(PH, 'decorated_pot')
    a.fresh()
    setblock((PH[0], PH[1] + 1, PH[2]), 'hopper[facing=down]{Items:[{Slot:0b,id:"minecraft:emerald",count:2},{Slot:1b,id:"minecraft:dirt",count:1}]}')
    a.wait(lambda: False, 1.6)
    expect(data(PH, 'item.id') == '"minecraft:emerald"' and data(PH, 'item.count') == '2', f'a hopper fills a pot: {data(PH, "item")}')
    left = data((PH[0], PH[1] + 1, PH[2]), 'Items')
    expect(left is not None and 'dirt' in left and 'emerald' not in left, f'  with one kind of item only: {left}')
    setblock((PH[0], PH[1] + 1, PH[2]), 'air')
    tidy()
    setblock((PH[0], PH[1] - 1, PH[2]), 'hopper[facing=down]')
    a.wait(lambda: False, 1.6)
    got = data((PH[0], PH[1] - 1, PH[2]), 'Items')
    expect(got is not None and 'emerald' in got and data(PH, 'item') is None, f'a hopper below empties it: {got} / {data(PH, "item")}')
    setblock((PH[0], PH[1] - 1, PH[2]), 'air'); setblock(PH, 'air')
    tidy()

    # ---- breaking ----
    FANCY = 'decorated_pot{sherds:{front:"minecraft:skull_pottery_sherd",back:"minecraft:brick",left:"minecraft:brick",right:"minecraft:arms_up_pottery_sherd"},item:{id:"minecraft:emerald",count:3}}'
    a.fresh(); b.fresh()
    setblock(P, FANCY)
    expect('skull_pottery_sherd' in str(data(P, 'sherds.front')), f'a pot keeps its four sides: {data(P, "sherds")}')
    a.run('gamemode survival Potter')
    hold('iron_pickaxe')
    a.fresh(); b.fresh()
    a.dig(*P); a.pump(0.6); b.pump(0.2)
    expect(a.block(P) == ('air', {}) or is_block(P, 'air'), f'a pickaxe breaks the pot: {a.block(P)}')
    broke = [STATE.get(e[3]) for e in b.events if e[0] == 'level_event' and e[1] == 2001 and tuple(e[2]) == tuple(P)]
    expect(len(broke) == 1 and broke[0][0] == 'decorated_pot' and broke[0][1].get('cracked') == 'true', f'  it shatters (others see a cracked pot break): {broke}')
    n = {i: around(i) for i in ('skull_pottery_sherd', 'arms_up_pottery_sherd', 'brick', 'emerald', 'decorated_pot')}
    expect(n['skull_pottery_sherd'] >= 1 and n['arms_up_pottery_sherd'] >= 1 and n['brick'] >= 1, f'  into its sherds and bricks: {n}')
    expect(n['emerald'] >= 1 and n['decorated_pot'] == 0, f'  what it held spills, and no pot is left: {n}')
    tidy()
    setblock(P, FANCY)
    hold(None)
    a.fresh(); b.fresh()
    a.dig(*P); a.pump(0.6); b.pump(0.2)
    broke = [STATE.get(e[3]) for e in b.events if e[0] == 'level_event' and e[1] == 2001 and tuple(e[2]) == tuple(P)]
    expect(len(broke) == 1 and broke[0][1].get('cracked') == 'false', f'a bare hand takes the pot whole: {broke}')
    front = said('data get entity @e[type=item,limit=1,nbt={Item:{id:"minecraft:decorated_pot"}}] Item.components."minecraft:pot_decorations".front')
    expect(any('skull_pottery_sherd' in c for c in front) or count_of('decorated_pot', '@a') == 1, f'  as an item that remembers its sides: {front}')
    expect(around('emerald') >= 1 and around('brick') == 0, '  what it held still spills')
    tidy()

    # ---- placed from an item ----
    a.run('gamemode creative Potter')
    a.run('item replace entity Potter weapon.mainhand with decorated_pot[pot_decorations={front:"minecraft:angler_pottery_sherd"}]')
    a.fresh(); b.fresh()
    a.click((P[0], P[1] - 1, P[2]), 1, (0.5, 1.0, 0.5)); a.pump(0.5); b.pump(0.2)
    placed = a.block(P)
    sent = [(bot.name, bot.entity(P)) for bot in (a, b)]
    expect(placed is not None and placed[0] == 'decorated_pot', f'a pot is placed from its item: {placed}')
    expect(data(P, 'sherds.front') == '{id: "minecraft:angler_pottery_sherd"}', f'  with the sides the item had: {data(P, "sherds")}')
    for name, e in sent:
        expect(e is not None and e[0] == 'decorated_pot' and 'angler' in str(e[1].get('sherds')), f'  {name} is sent them: {e}')
    setblock(P, 'air'); setblock(C, 'air')
    tidy()

    # =================== chiseled bookshelves ===================
    stand(-4)
    S = (x + 2, y, z - 4)
    SC = (x + 2, y, z - 3)

    def shelf_state(*filled):
        p = {'facing': 'west'}
        for i in range(6):
            p[f'slot_{i}_occupied'] = 'true' if i in filled else 'false'
        return ('chiseled_bookshelf', p)

    setblock(SC, 'comparator[facing=north]')
    setblock(S, 'chiseled_bookshelf[facing=west]')
    a.run('gamemode survival Potter')
    hold('book', 3)
    click(S, 4, (0.0, 0.9, 0.5))
    expect(a.block(S) == shelf_state(1) and b.block(S) == shelf_state(1), f'a book goes into the slot that was clicked (top middle): {a.block(S)}')
    expect(a.heard('block.chiseled_bookshelf.insert'), '  it is heard')
    expect(count_of('book') == 2 and data(S, 'last_interacted_slot') == '1', f'  the book left the hand: {data(S, "last_interacted_slot")}')
    expect(signal(SC) == '2', f'  a comparator reads the slot touched last, counted from one: {signal(SC)}')
    click(S, 4, (0.0, 0.9, 0.5))
    expect(a.block(S) == shelf_state() and a.heard('block.chiseled_bookshelf.pickup'), f'a click on the book takes it out again: {a.block(S)}')
    expect(count_of('book') == 3 and signal(SC) == '2', f'  into the hand; the comparator stays: {signal(SC)}')
    hold('enchanted_book')
    click(S, 4, (0.0, 0.1, 0.9))
    expect(a.block(S) == shelf_state(5) and a.heard('block.chiseled_bookshelf.insert.enchanted'), f'an enchanted book goes into the last slot (bottom right): {a.block(S)}')
    expect(signal(SC) == '6', f'  which reads 6: {signal(SC)}')
    hold('stone', 2)
    click(S, 4, (0.0, 0.9, 0.1))
    expect(is_block((S[0] - 1, S[1], S[2]), 'air') and count_of('stone') == 2, 'the front takes a click with another item and nothing happens')
    click(S, 1, (0.5, 1.0, 0.5))
    expect(a.block((S[0], S[1] + 1, S[2])) == ('stone', {}), f'  the other sides let a block be placed: {a.block((S[0], S[1] + 1, S[2]))}')
    setblock((S[0], S[1] + 1, S[2]), 'air')
    a.run('gamemode creative Potter')
    tidy()

    # ---- /item ----
    a.fresh(); b.fresh()
    a.run(f'item replace block {S[0]} {S[1]} {S[2]} container.0 with written_book', 0.4)
    expect(a.block(S) == shelf_state(0, 5) and signal(SC) == '1', f'/item puts a book into a slot: {a.block(S)} {signal(SC)}')
    a.fresh()
    lines = said(f'item replace block {S[0]} {S[1]} {S[2]} container.2 with stone')
    expect(is_block(S, 'chiseled_bookshelf[slot_2_occupied=false]') and data(S, 'Items[{Slot:2b}]') is None, f'  but nothing that is not a book: {lines}')
    lines = said(f'item replace block {S[0]} {S[1]} {S[2]} container.6 with book')
    expect(not any('success' in c for c in lines), f'  and there are six slots: {lines}')

    # ---- hoppers ----
    a.fresh()
    setblock((S[0], S[1] + 1, S[2]), 'hopper[facing=down]{Items:[{Slot:0b,id:"minecraft:stone",count:1},{Slot:1b,id:"minecraft:book",count:2}]}')
    a.wait(lambda: a.block(S) == shelf_state(0, 1, 2, 5), 2.5)
    expect(a.block(S) == shelf_state(0, 1, 2, 5), f'a hopper shelves books, one a slot: {a.block(S)}')
    left = data((S[0], S[1] + 1, S[2]), 'Items')
    expect(left is not None and 'stone' in left and 'book' not in left, f'  and keeps what is no book: {left}')
    expect(signal(SC) == '3', f'  the comparator follows: {signal(SC)}')
    setblock((S[0], S[1] + 1, S[2]), 'air')
    tidy()

    # ---- breaking ----
    a.fresh(); b.fresh()
    a.dig(*S); a.pump(0.6); b.pump(0.2)
    items = spawned(a)
    n = around('book') + around('written_book') + around('enchanted_book')
    expect(items >= 4 and n >= 3, f'a broken bookshelf drops its books: {items} items, {n} found')
    setblock(SC, 'air')
    tidy()

    # =================== shelves ===================
    stand(-8)
    T = (x + 2, y, z - 8)           # the shelf
    TL = (x + 2, y, z - 9)          # its left neighbour (seen from the front)
    TR = (x + 2, y, z - 7)          # its right neighbour
    TC = (x + 3, y, z - 8)          # a comparator behind it

    def shelf(powered=False, part='unconnected'):
        return ('oak_shelf', {'facing': 'west', 'powered': 'true' if powered else 'false', 'side_chain': part, 'waterlogged': 'false'})

    def shown(bot, p):
        """The items a shelf was last sent with: {slot: (id, count)}."""
        e = bot.entity(p)
        if e is None or e[0] != 'shelf': return None
        return {i['Slot']: (i['id'].split(':')[1], i['count']) for i in e[1].get('Items', [])}

    setblock(TC, 'comparator[facing=west]')
    setblock(T, 'oak_shelf[facing=west]')
    a.run('gamemode survival Potter')
    hold('diamond', 7)
    click(T, 4, (0.0, 0.5, 0.1))
    expect(shown(a, T) == {0: ('diamond', 7)} and shown(b, T) == {0: ('diamond', 7)}, f'the held stack goes onto the slot of a shelf that was clicked: {shown(a, T)} {shown(b, T)}')
    expect(a.heard('block.shelf.place_item') and count_of('diamond') == 0, '  it is heard, and the hand is empty')
    expect(signal(TC) == '1', f'  a comparator behind the shelf reads the slot as a bit: {signal(TC)}')
    hold('stick', 2)
    click(T, 4, (0.0, 0.5, 0.1))
    expect(shown(a, T) == {0: ('stick', 2)} and a.heard('block.shelf.single_swap'), f'another stack swaps with it: {shown(a, T)}')
    expect(count_of('diamond') == 7, '  the first one is back in the hand')
    hold('coal', 1)
    click(T, 4, (0.0, 0.5, 0.9))
    expect(shown(a, T) == {0: ('stick', 2), 2: ('coal', 1)} and signal(TC) == '5', f'the right slot is the third: {shown(a, T)} {signal(TC)}')
    hold(None)
    click(T, 4, (0.0, 0.5, 0.1))
    expect(shown(a, T) == {2: ('coal', 1)} and a.heard('block.shelf.take_item'), f'an empty hand takes a stack: {shown(a, T)}')
    expect(count_of('stick') == 2 and signal(TC) == '4', f'  into the hand: {signal(TC)}')
    hold('stone', 2)
    click(T, 1, (0.5, 1.0, 0.5))
    expect(a.block((T[0], T[1] + 1, T[2])) == ('stone', {}), f'the other sides of a shelf let a block be placed: {a.block((T[0], T[1] + 1, T[2]))}')
    setblock((T[0], T[1] + 1, T[2]), 'air')
    a.run('gamemode creative Potter')
    tidy()
    hold('diamond')
    click(T, 4, (0.0, 0.5, 0.5))
    expect(shown(a, T) == {1: ('diamond', 1), 2: ('coal', 1)} and count_of('diamond') == 1, f'a creative player puts a copy on the shelf: {shown(a, T)}')
    tidy()

    # ---- /item and hoppers ----
    a.fresh(); b.fresh()
    a.run(f'item replace block {T[0]} {T[1]} {T[2]} container.0 with apple 3', 0.4)
    expect(shown(a, T) == {0: ('apple', 3), 1: ('diamond', 1), 2: ('coal', 1)} and shown(b, T) == shown(a, T), f'/item puts a stack on a shelf and everyone sees it: {shown(a, T)}')
    expect(signal(TC) == '7', f'  all three slots filled read 7: {signal(TC)}')
    a.run(f'item replace block {T[0]} {T[1]} {T[2]} container.1 with air', 0.4)
    setblock((T[0], T[1] - 1, T[2]), 'hopper[facing=down]')
    a.wait(lambda: False, 2.2)
    got = data((T[0], T[1] - 1, T[2]), 'Items')
    expect(got is not None and 'apple' in got, f'a hopper below takes stacks off the shelf: {got}')
    setblock((T[0], T[1] - 1, T[2]), 'dirt')
    a.run(f'item replace block {T[0]} {T[1]} {T[2]} container.0 with air')
    a.run(f'item replace block {T[0]} {T[1]} {T[2]} container.2 with air')
    tidy()

    # ---- a powered row ----
    setblock(TL, 'oak_shelf[facing=west]'); setblock(TR, 'oak_shelf[facing=west]')
    a.fresh()
    setblock((TR[0], TR[1] + 1, TR[2]), 'redstone_block', 0.4)
    expect(a.block(TR) == shelf(True) and a.heard('block.shelf.activate'), f'a shelf next to power is powered: {a.block(TR)}')
    a.fresh()
    setblock((T[0], T[1] + 1, T[2]), 'redstone_block', 0.4)
    expect(a.block(T) == shelf(True, 'left') and a.block(TR) == shelf(True, 'right'), f'two powered shelves side by side join: {a.block(T)} {a.block(TR)}')
    a.fresh()
    setblock((TL[0], TL[1] + 1, TL[2]), 'redstone_block', 0.4)
    expect(a.block(TL) == shelf(True, 'left') and a.block(T) == shelf(True, 'center'), f'  and a third makes a row with a middle: {a.block(TL)} {a.block(T)}')
    names = ['stone', 'dirt', 'sand', 'gravel', 'stick', 'coal', 'diamond', 'emerald', 'flint']
    for i, n in enumerate(names):
        a.creative(36 + i, n, i + 1)
    a.pump(0.3)
    a.sounds.clear()
    click(T, 4, (0.0, 0.5, 0.5), 0.6)
    expect(a.heard('block.shelf.multi_swap'), 'a click on a powered row swaps it with the hotbar')
    rows = [shown(a, p) for p in (TL, T, TR)]
    expect(rows == [{0: ('stone', 1), 1: ('dirt', 2), 2: ('sand', 3)}, {0: ('gravel', 4), 1: ('stick', 5), 2: ('coal', 6)}, {0: ('diamond', 7), 2: ('flint', 9), 1: ('emerald', 8)}], f'  three slots a shelf, from the left: {rows}')
    expect(sum(count_of(n) for n in names) == 0, '  the hotbar is empty')
    click(TL, 4, (0.0, 0.5, 0.5), 0.6)
    expect(count_of('stone') == 1 and count_of('flint') == 9, '  and a second click brings everything back')
    tidy()
    a.fresh()
    setblock((T[0], T[1] + 1, T[2]), 'air', 0.5)
    expect(a.block(T) == shelf(False) and a.heard('block.shelf.deactivate'), f'the middle shelf loses power: {a.block(T)}')
    expect(a.block(TL) == shelf(True) and a.block(TR) == shelf(True), f'  and the row falls apart: {a.block(TL)} {a.block(TR)}')

    # ---- placing and breaking ----
    PP = (x + 4, y, z - 8)
    setblock((PP[0], PP[1] + 1, PP[2]), 'redstone_block')
    hold('oak_shelf')
    a.fresh()
    a.click((PP[0], PP[1] - 1, PP[2]), 1, (0.5, 1.0, 0.5)); a.pump(0.4)
    got = a.block(PP)
    expect(got is not None and got[0] == 'oak_shelf' and got[1]['powered'] == 'true', f'a shelf placed next to power starts powered: {got}')
    a.run(f'item replace block {T[0]} {T[1]} {T[2]} container.1 with diamond 2')
    tidy()
    hold(None)
    a.fresh(); b.fresh()
    a.dig(*T); a.pump(0.6); b.pump(0.2)
    items = spawned(a)
    expect(items >= 1 and around('diamond') >= 1, f'a broken shelf drops what lay on it: {items}')
    tidy()
    print('done')

main()
