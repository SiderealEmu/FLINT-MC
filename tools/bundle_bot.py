# Java check of bundles against Flint (or a vanilla server: the checks pass on both). In
# the inventory screen an item on the cursor goes into the bundle it is clicked on, as much
# as fits; a right click takes the first stack out, or the one scrolled to; a bundle on the
# cursor picks a slot's items up and puts its first stack down; bundles nest. In the hand,
# holding use throws the stacks out one after the other. A second player hears the sounds.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Packer:
#   python3 tools/bundle_bot.py ops > <server folder>/ops.json
#   python3 tools/bundle_bot.py host port outdir
import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, vi, pos_long
from interactbot import Bot, ITEM, ENTITY, ops_json, snbt

HOTBAR = 36     # the inventory screen's slot of hotbar slot 0

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Packer'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, ITEM)
    a = Bot('Packer', f'{out}/Packer').join()
    b = Bot('Watcher', f'{out}/Watcher').join()
    a.also = [b]
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    a.run(f'fill {x-3} {y} {z-3} {x+8} {y+3} {z+3} air')
    a.run('kill @e[type=item]')
    a.run('difficulty peaceful')
    a.run('gamemode survival Packer')
    a.run('clear @a')
    a.move(x + 0.5, y, z + 0.5); a.look(-90, 0); a.pump(0.25)
    a.run(f'tp Watcher {x - 1.5} {y} {z + 0.5}'); b.pump(0.4)

    def said(cmd, secs=0.5):
        a.fresh(); a.run(cmd, secs)
        return list(a.chat)

    def inv(slot, path=''):
        """What /data get answers for a hotbar slot of Packer (or a path inside it), or None."""
        p = f'Inventory[{{Slot:{slot}b}}]' + ('.' + path if path else '')
        for c in said(f'data get entity Packer {p}'):
            if 'commands.data.entity.query' in c:
                return c.split(' ', 2)[2]
        return None

    CONTENTS = 'components."minecraft:bundle_contents"'

    def inside(slot):
        """The bundle's contents as [(item, count)], newest first; a bundle inside as
        (item, count, its contents)."""
        def entry(e):
            name, n = e['id'].replace('minecraft:', ''), int(e.get('count', 1))
            inner = e.get('components', {}).get('minecraft:bundle_contents')
            return (name, n) if inner is None else (name, n, [entry(x) for x in inner])
        got = snbt(inv(slot, CONTENTS))
        return None if got is None else [entry(e) for e in got]

    def saved(slot):
        """The same, as the fields each entry was saved with."""
        got = snbt(inv(slot, CONTENTS))
        return None if got is None else [sorted(e.items()) for e in got]

    def stack(slot):
        """(item, count) in a hotbar slot, (None, 0) when it is empty."""
        i = inv(slot, 'id')
        if i is None:
            return (None, 0)
        return (i.strip('"').replace('minecraft:', ''), int(inv(slot, 'count') or 1))

    def give(slot, what):
        a.run(f'item replace entity Packer hotbar.{slot} with {what}', 0.25)

    def click(slot, button=0, secs=0.35):
        """A left (0) or right (1) click on a hotbar slot in the inventory screen."""
        a.fresh(); b.fresh()
        a.slot_click(HOTBAR + slot, button); a.pump(secs); b.pump(0.15)

    def select(slot, index):
        a.send(3, vi(HOTBAR + slot) + vi(index)); a.pump(0.2)

    # =================== items into the bundle in a slot ===================
    give(0, 'bundle')
    give(1, 'stone 10')
    click(1)            # the stone is on the cursor
    click(0)            # and goes into the bundle
    expect(inside(0) == [('stone', 10)], f'an item clicked onto a bundle goes inside: {inside(0)}')
    expect(stack(1) == (None, 0), f'  nothing is left of it: {stack(1)}')
    click(1)            # a click with an empty cursor: nothing was left on it
    expect(stack(1) == (None, 0), '  the cursor is empty')
    give(2, 'ender_pearl 16')
    click(2)
    click(0)
    heard = b.heard('item.bundle.insert'), a.heard('item.bundle.insert')
    expect(inside(0) == [('ender_pearl', 13), ('stone', 10)], f'only as many as fit go in, in front of the others: {inside(0)}')
    expect(heard == (True, False), f'  the other player hears it, the player\'s own client plays it: {heard}')
    click(0)
    heard = b.heard('item.bundle.insert_fail')
    click(2)            # put the rest down
    expect(stack(2) == ('ender_pearl', 3), f'  the rest stayed on the cursor: {stack(2)}')
    expect(heard, '  a bundle with no room refuses with its own sound')
    give(3, 'shulker_box')
    click(3)
    click(0)
    click(3)
    expect(stack(3) == ('shulker_box', 1) and len(inside(0)) == 2, f'a shulker box does not go in: {stack(3)}')
    give(3, 'air')

    # =================== taking stacks out ===================
    click(0, 1)
    heard = b.heard('item.bundle.remove_one')
    click(4)
    expect(stack(4) == ('ender_pearl', 13), f'a right click takes the first stack out: {stack(4)}')
    expect(inside(0) == [('stone', 10)], f'  and leaves the rest: {inside(0)}')
    expect(heard, '  heard by the other player')
    give(0, 'bundle[bundle_contents=[{id:"minecraft:stone",count:3},{id:"minecraft:dirt",count:2},{id:"minecraft:stick"}]]')
    expect(saved(0) == [[('count', '3'), ('id', 'minecraft:stone')], [('count', '2'), ('id', 'minecraft:dirt')], [('id', 'minecraft:stick')]], f'a bundle from a command is saved as vanilla saves it (no count for a single item): {saved(0)}')
    select(0, 2)
    click(0, 1)
    click(5)
    expect(stack(5) == ('stick', 1), f'the stack scrolled to comes out instead of the first: {stack(5)}')
    click(0, 1)
    click(6)
    expect(stack(6) == ('stone', 3), f'  and the next click takes the first again: {stack(6)}')
    click(0, 1)
    click(7)
    expect(stack(7) == ('dirt', 2) and inv(0, 'components') is None and stack(0) == ('bundle', 1), f'the last stack out leaves a bundle like a new one: {inv(0)}')
    click(0, 1)
    click(8)
    expect(stack(8) == (None, 0), '  which gives nothing')
    a.run('clear Packer')

    # =================== the bundle on the cursor ===================
    give(0, 'bundle')
    give(1, 'dirt 5')
    give(2, 'stone 64')
    click(0)            # pick the bundle up
    click(1)
    expect(stack(1) == (None, 0), f'a bundle clicked onto a slot takes what is there: {stack(1)}')
    click(2)
    heard = b.heard('item.bundle.insert')
    expect(stack(2) == ('stone', 5), f'  only what fits leaves the slot: {stack(2)}')
    expect(heard, '  with the insert sound')
    click(2)
    heard = b.heard('item.bundle.insert_fail')
    expect(stack(2) == ('stone', 5) and heard, '  a full bundle takes no more')
    click(3, 1)
    heard = b.heard('item.bundle.remove_one')
    expect(stack(3) == ('stone', 59), f'a right click on an empty slot puts the first stack down: {stack(3)}')
    expect(heard, '  with the remove sound')
    click(4)            # a left click on an empty slot puts the bundle itself down
    expect(stack(4) == ('bundle', 1) and inside(4) == [('dirt', 5)], f'a left click on an empty slot puts the bundle down: {inv(4)}')
    # ---- bundles nest ----
    give(5, 'bundle')
    click(5)            # the empty bundle is on the cursor
    click(4)            # and swallows the one with the dirt
    click(6)
    expect(stack(4) == (None, 0) and inside(6) == [('bundle', 1, [('dirt', 5)])], f'a bundle goes into a bundle: {inside(6)}')
    a.run('clear Packer')
    a.run('kill @e[type=item]')

    # =================== emptying it by use ===================
    give(0, 'bundle[bundle_contents=[{id:"minecraft:stone",count:3},{id:"minecraft:dirt",count:2},{id:"minecraft:stick"}]]')
    a.fresh(); b.fresh()
    a.use_item(-90, 0); a.pump(0.25)
    thrown = lambda: len([e for e in a.events if e[0] == 'add_entity' and e[2] == ENTITY['item']])
    first = thrown()
    heard = a.heard('item.bundle.drop_contents'), b.heard('item.bundle.drop_contents'), a.heard('item.bundle.remove_one'), b.heard('item.bundle.remove_one')
    a.pump(0.15)
    still = thrown()
    a.pump(0.9)
    expect(first == 1 and still == 1, f'using a bundle throws its first stack out at once, and no more for a while: {first} {still}')
    expect(heard == (True, True, False, True), f'  everyone hears the throw, the others the stack coming out: {heard}')
    expect(thrown() == 3, f'held down, the other stacks follow: {thrown()}')
    expect(inv(0, 'components') is None and stack(0) == ('bundle', 1), f'  until the bundle is empty: {inv(0)}')
    a.send(41, vi(5) + pos_long(0, 0, 0) + bytes([0]) + vi(0)); a.pump(0.3)

    def on_ground(item):
        n = 0
        for c in said(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{item}"}}}}]'):
            if 'conditional.pass_count' in c:
                n += int(c.split()[-1])
            elif 'conditional.pass' in c:
                n += 1
        return n

    def has(item):
        for c in said(f'clear Packer {item} 0'):
            if 'commands.clear.test' in c:
                return int(c.split()[1])
        return 0

    got = [(i, on_ground(i) + (1 if has(i) else 0)) for i in ('stone', 'dirt', 'stick')]
    expect(all(n == 1 for _, n in got), f'  each stack lies on the ground (or was picked up again): {got}')
    give(0, 'bundle')
    a.fresh()
    a.use_item(-90, 0); a.pump(0.4)
    expect(not a.heard('item.bundle.drop_contents'), 'an empty bundle throws nothing')
    a.send(41, vi(5) + pos_long(0, 0, 0) + bytes([0]) + vi(0)); a.pump(0.2)
    print('done')

if __name__ == "__main__":
    main()
