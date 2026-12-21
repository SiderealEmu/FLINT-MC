# Java check of brushing against Flint (or a vanilla server: the checks pass on both). A
# brush held on suspicious sand or gravel sweeps every ten ticks: the block shows more of
# its find after the first, third and sixth stroke, the tenth drops the find out of the
# face the brushing began on and leaves plain sand or gravel. A block left alone covers
# itself up again. A second player hears the bristles (the brusher's own game plays them).
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Digger:
#   python3 tools/brush_bot.py ops > <server folder>/ops.json
#   python3 tools/brush_bot.py host port outdir
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, vi, pos_long
from interactbot import Bot, ITEM, STATE, ops_json, snbt

WEST, UP = 4, 1

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Digger'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, ITEM)
    a = Bot('Digger', f'{out}/Digger').join()
    b = Bot('Watcher', f'{out}/Watcher').join()
    a.also = [b]
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    S = (x + 3, y, z)       # the block that is brushed, three blocks east of the brusher
    a.run(f'fill {x-3} {y} {z-3} {x+8} {y+3} {z+3} air')
    a.run('kill @e[type=item]')
    a.run('difficulty peaceful')
    a.run('scoreboard objectives add brushes minecraft.used:minecraft.brush')
    a.run('gamemode survival Digger')
    a.run('clear @a')
    a.move(x + 0.5, y, z + 0.5); a.pump(0.25)
    a.run(f'tp Watcher {x + 0.5} {y} {z + 3.5}'); b.pump(0.4)
    a.run('item replace entity Digger weapon.mainhand with brush', 0.3)

    def said(cmd, secs=0.5):
        a.fresh(); a.run(cmd, secs)
        return list(a.chat)

    def held(path):
        for c in said(f'data get entity Digger SelectedItem.{path}'):
            if 'commands.data.entity.query' in c:
                return c.split(' ', 2)[2]
        return None

    def wear():
        return int(held('components."minecraft:damage"') or 0)

    def saved():
        """The block's saved data, as /data get shows it."""
        for c in said(f'data get block {S[0]} {S[1]} {S[2]}'):
            if 'commands.data.block.query' in c:
                return snbt(c.split(' ', 4)[4])
        return None

    def uses():
        for c in said('scoreboard players get Digger brushes'):
            if 'commands.scoreboard.players.get.success' in c:
                return int(c.split()[2])
        return 0

    def lying(item, count):
        for c in said(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{item}",count:{count}}}}}]'):
            if 'conditional.pass' in c:
                return True
        return False

    placed = [None]

    def put(block, data=''):
        a.run(f'setblock {S[0]} {S[1]} {S[2]} air', 0.15)
        a.run(f'setblock {S[0]} {S[1]} {S[2]} {block}{data}', 0.3)
        placed[0] = (block, {'dusted': '0'} if block.startswith('suspicious') else {})

    def dropped():
        """Where the nearest item lies: [x, y, z] or None."""
        for c in said('data get entity @e[type=item,limit=1,sort=nearest] Pos'):
            if 'commands.data.entity.query' in c:
                return [float(v.rstrip('d')) for v in snbt(c.split(' ', 2)[2])]
        return None

    def aim(dx=0.5, dy=0.5):
        a.look_at(S[0] + dx, S[1] + dy, S[2] + 0.5); a.pump(0.15)

    def start(face=WEST):
        """Press use on the block (the brush is held down from here on)."""
        a.fresh(); b.fresh()
        a.click(S, face)

    def let_go():
        a.send(41, vi(6) + pos_long(0, 0, 0) + bytes([0]) + vi(0)); a.pump(0.2)

    def states(bot=None):
        """The states the block went through since the click. (A server answers a click by
        sending the clicked block once more: an unchanged first state is left out.)"""
        l = [STATE.get(e[2]) for e in (bot or a).events if e[0] == 'block_update' and tuple(e[1]) == S]
        return l[1:] if l and l[0] == placed[0] else l

    def dusted(n, block='suspicious_sand'):
        return (block, {'dusted': str(n)})

    def strokes(bot, name):
        return sum(1 for e in bot.events if e[0] == 'sound' and e[1] in (name, 'minecraft:' + name))

    def crumbled(bot=None):
        return [e for e in (bot or a).events if e[0] == 'level_event' and e[1] == 3008]

    def raw_entity(bot=None):
        u = [e for e in (bot or a).events if e[0] == 'block_entity' and tuple(e[1]) == S]
        return u[-1][3] if u else b''

    # =================== a find is brushed out ===================
    put('suspicious_sand', '{item:{id:"minecraft:emerald",count:3}}')
    aim()
    before = uses()
    start()
    first = a.wait(lambda: a.block(S) == dusted(1), 1.5)
    expect(first, f'the first stroke shows a little of the find: {a.block(S)}')
    got = a.entity(S)
    expect(got is not None and got[0] == 'brushable_block', f'  the block tells what it hides: {got}')
    tag = got[1] if got else {}
    expect(tag.get('hit_direction') == WEST, f'  and the face it is brushed from: {tag.get("hit_direction")}')
    expect(b'\x01\x00\x0dhit_direction' in raw_entity(), '  (the face is a byte)')
    item = tag.get('item') or {}
    expect(item.get('id') == 'minecraft:emerald' and item.get('count') == 3, f'  the find is shown to the players: {item}')
    b.pump(0.1)
    heard = strokes(b, 'item.brush.brushing.sand'), strokes(a, 'item.brush.brushing.sand')
    expect(heard == (1, 0), f'  the other player hears the bristles, the brusher\'s own game plays them: {heard}')
    a.wait(lambda: a.block(S) == dusted(2), 1.6)
    seen = states()
    expect(seen == [dusted(1), dusted(2)], f'the third stroke shows more (the second does not): {seen}')
    b.pump(0.1)
    expect(strokes(b, 'item.brush.brushing.sand') == 3, f'  three strokes so far, one every ten ticks: {strokes(b, "item.brush.brushing.sand")}')
    done = a.wait(crumbled, 5.0); a.pump(0.15)
    seen = states()
    expect(done and seen == [dusted(1), dusted(2), dusted(3), ('sand', {})], f'the tenth stroke leaves plain sand: {seen}')
    ev = done[0] if done else (0, 0, None, -1)
    expect(tuple(ev[2] or ()) == S and STATE.get(ev[3]) == dusted(3), f'  the block crumbles for everyone (level event 3008 with the block): {ev[2]} {STATE.get(ev[3])}')
    b.pump(0.15)
    expect(len(crumbled(b)) == 1 and states(b) == seen, f'  the other player sees the same: {states(b)}')
    expect(strokes(b, 'item.brush.brushing.sand') == 10, f'  after ten strokes: {strokes(b, "item.brush.brushing.sand")}')
    pos = dropped()
    expect(lying('emerald', 3), 'the find lies on the ground')
    expect(pos is not None and (pos[0], pos[2]) == (S[0] - 0.5, S[2] + 0.5), f'  in front of the face the brushing began on: {pos}')
    expect(wear() == 1, f'  the brush wore by one: {wear()}')
    a.fresh(); b.fresh()
    a.pump(1.0); b.pump(0.1)
    expect(strokes(b, 'item.brush.brushing.generic') >= 1 and not states(), 'the brush goes on sweeping the plain sand, with the plain sound')
    let_go()
    a.fresh(); b.fresh()
    a.pump(1.0); b.pump(0.1)
    expect(strokes(b, 'item.brush.brushing.generic') == 0, f'letting go of the button ends it: {strokes(b, "item.brush.brushing.generic")}')
    expect(uses() == before + 1, f'the click counted as one use of the brush: {uses() - before}')
    a.run('kill @e[type=item]')

    # =================== a block left alone covers itself up ===================
    put('suspicious_gravel', '{item:{id:"minecraft:diamond",count:1}}')
    aim()
    start()
    a.wait(lambda: a.block(S) == dusted(2, 'suspicious_gravel'), 3.0)
    b.pump(0.1)
    heard = strokes(b, 'item.brush.brushing.gravel')
    expect(a.block(S) == dusted(2, 'suspicious_gravel') and heard == 3, f'gravel is brushed the same way, with its own sound: {a.block(S)} {heard}')
    aim(0.5, 30.0)      # the sky
    a.fresh(); b.fresh()
    a.pump(1.0); b.pump(0.1)
    expect(strokes(b, 'item.brush.brushing.gravel') + strokes(b, 'item.brush.brushing.generic') == 0, 'looking away ends the brushing')
    aim()
    a.pump(0.6); b.pump(0.1)
    expect(strokes(b, 'item.brush.brushing.gravel') == 0, '  and looking back does not take it up again')
    a.wait(lambda: a.block(S) == dusted(0, 'suspicious_gravel'), 3.0)
    seen = states()
    expect(seen == [dusted(1, 'suspicious_gravel'), dusted(0, 'suspicious_gravel')], f'two seconds later the block covers itself up again: {seen}')
    got = a.entity(S)
    tag = got[1] if got else {}
    expect('hit_direction' not in tag and (tag.get('item') or {}).get('id') == 'minecraft:diamond', f'  and no longer names a face: {tag}')
    expect(wear() == 1, '  the brush did not wear')
    aim(0.8, 1.0)       # over the edge, onto the top
    start(UP)
    a.wait(lambda: a.block(S) == dusted(1, 'suspicious_gravel'), 1.5)
    got = a.entity(S)
    expect(got is not None and got[1].get('hit_direction') == UP, f'brushed anew from above, the find will leave upwards: {got and got[1].get("hit_direction")}')
    done = a.wait(crumbled, 6.0); a.pump(0.15)
    expect(done and states()[-1:] == [('gravel', {})], f'  and does: plain gravel is left: {states()[-1:]}')
    pos = dropped()
    expect(pos is not None and (pos[0], pos[2]) == (S[0] + 0.5, S[2] + 0.5) and pos[1] >= S[1] + 1, f'  the diamond lies on top of it: {pos}')
    let_go()
    a.run('kill @e[type=item]')

    # =================== the loot table is rolled by the first stroke ===================
    put('suspicious_gravel', '{LootTable:"minecraft:archaeology/trail_ruins_common"}')
    was = saved() or {}
    expect(was.get('LootTable') == 'minecraft:archaeology/trail_ruins_common' and 'item' not in was, f'an untouched block keeps its loot table: {sorted(was)}')
    aim()
    start()
    a.wait(lambda: a.block(S) == dusted(1, 'suspicious_gravel'), 1.5)
    let_go()
    got = a.entity(S)
    item = (got[1].get('item') if got else None) or {}
    now = saved() or {}
    expect(str(item.get('id', '')).startswith('minecraft:'), f'the first stroke decides the find: {item}')
    expect('LootTable' not in now and (now.get('item') or {}).get('id') == item.get('id'), f'  the block now keeps the find, not the table: {sorted(now)}')
    a.wait(lambda: a.block(S) == dusted(0, 'suspicious_gravel'), 4.0)
    after = saved() or {}
    expect((after.get('item') or {}).get('id') == item.get('id'), '  covered up again, it still hides the same thing')

    # =================== what does not brush ===================
    put('stone')
    aim()
    worn = wear()
    start()
    a.pump(0.4); b.pump(0.1)
    heard = strokes(b, 'item.brush.brushing.generic'), strokes(a, 'item.brush.brushing.generic')
    expect(heard == (1, 0) and not states(), f'any other block only gives the plain sound: {heard}')
    let_go()
    put('suspicious_sand', '{item:{id:"minecraft:emerald",count:1}}')
    a.run(f'tp Watcher {x + 1.7} {y} {z + 0.5}'); b.pump(0.4)
    aim()
    start()
    a.pump(0.8); b.pump(0.1)
    expect(strokes(b, 'item.brush.brushing.sand') == 0 and not states(), f'a player standing in the way takes the aim: {states()}')
    let_go()
    a.run(f'tp Watcher {x + 0.5} {y} {z + 3.5}'); b.pump(0.4)
    a.run('gamemode adventure Digger')
    start()
    a.pump(0.8); b.pump(0.1)
    expect(strokes(b, 'item.brush.brushing.sand') == 0 and not states(), f'an adventure player cannot brush: {states()}')
    let_go()
    a.run('gamemode creative Digger')
    start()
    done = a.wait(crumbled, 6.0); a.pump(0.15)
    let_go()
    expect(bool(done) and wear() == worn, f'a creative player brushes without wearing the brush: {wear()}')
    a.run('kill @e[type=item]')
    print('done')

if __name__ == "__main__":
    main()
