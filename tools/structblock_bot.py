# Java check of structure blocks and the jigsaw block's editor against a creative-mode
# Flint (or a vanilla server: the checks pass on both): only operators in creative mode
# place and edit them, the editor's packet sets a block's fields and mode, Save keeps the
# box as a template, Load takes its size on the first press and places it on the second,
# Detect finds the size between corner blocks, and the jigsaw editor's packet sets a
# jigsaw's fields.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Builder:
#   python3 tools/structblock_bot.py ops > <server folder>/ops.json
#   python3 tools/structblock_bot.py host port outdir
# With a fourth argument "generate" (a world with normal terrain) it also presses the jigsaw
# editor's Generate button and looks for the piece that grows from it.
import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, vi, st, pos_long
from interactbot import Bot, ITEM, ops_json

UPDATE, SAVE_AREA, LOAD_AREA, SCAN_AREA = 0, 1, 2, 3    # the editor packet's buttons
SAVE, LOAD, CORNER, DATA = 0, 1, 2, 3                   # and its modes

def varlong(n):
    n &= (1 << 64) - 1
    out = b''
    while True:
        b = n & 0x7f; n >>= 7
        out += bytes([b | (0x80 if n else 0)])
        if not n: return out

def set_structure(bot, pos, update, mode, name, offset=(0, 1, 0), size=(0, 0, 0), mirror=0, rotation=0, data='', integrity=1.0, seed=0, flags=1 | 4):
    """A button of the structure block editor (serverbound set_structure_block). Flags: 1
    ignore entities, 2 show air, 4 show the bounding box, 8 strict."""
    bot.send(60, pos_long(*pos) + vi(update) + vi(mode) + st(name) + struct.pack('>bbb', *offset) + struct.pack('>bbb', *size)
             + vi(mirror) + vi(rotation) + st(data) + struct.pack('>f', integrity) + varlong(seed) + bytes([flags]))

def set_jigsaw(bot, pos, name, target, pool, final_state, joint, selection=0, placement=0):
    """The jigsaw editor's Done button (serverbound set_jigsaw_block)."""
    bot.send(59, pos_long(*pos) + st(name) + st(target) + st(pool) + st(final_state) + st(joint) + vi(selection) + vi(placement))

def said(bot, key):
    return any(key in c for c in bot.chat)

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Builder'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    generate = len(sys.argv) > 4 and sys.argv[4] == 'generate'
    javabot.setup(host, port, out, ITEM)
    a = Bot('Builder', f'{out}/Builder').join()
    g = Bot('Guest', f'{out}/Guest').join()
    a.also = [g]
    a.run('gamemode creative @a')
    if generate:
        return jigsaw_generate(a)
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    S = (x + 2, y, z)                    # the saving block
    L = (x + 2, y, z + 6)                # the loading block
    a.run(f'fill {x+1} {y} {z-3} {x+8} {y+6} {z+10} air')
    a.move(x + 0.5, y, z + 0.5); a.look(-90, 30); a.pump(0.2)
    a.run(f'tp Guest {x + 0.5} {y} {z - 1.5}'); g.pump(0.5)      # vanilla spreads players around the spawn
    g.look(-90, 30); g.pump(0.2)

    # --- placing: operators in creative only; the block remembers who placed it
    g.fresh(); g.hold('structure_block'); g.click((S[0], y - 1, S[2])); g.pump(0.5); a.pump(0.3)
    expect(not any(e[0] == 'block_update' and tuple(e[1]) == S and name_of(e[2]) == 'structure_block' for e in a.events), 'a player who is no operator cannot place a structure block')
    a.fresh(); a.hold('structure_block'); a.click((S[0], y - 1, S[2])); a.pump(0.5)
    blk = a.block(S)
    expect(blk is not None and blk[0] == 'structure_block' and blk[1].get('mode') == 'load', f'an operator in creative mode places one, in load mode: {blk}')
    be = a.entity(S)
    expect(be is not None and be[0] == 'structure_block' and be[1].get('author') == 'Builder' and be[1].get('mode') == 'LOAD', f'and the block remembers who placed it: {be}')

    # --- the editor sets the fields and the mode
    a.fresh(); set_structure(a, S, UPDATE, SAVE, 'bot:hut', size=(2, 2, 2), data='note', flags=1 | 2); a.pump(0.5)
    blk, be = a.block(S), a.entity(S)
    expect(blk is not None and blk[1].get('mode') == 'save', f'the editor changes the mode the block shows: {blk}')
    d = be[1] if be else {}
    expect(d.get('name') == 'bot:hut' and d.get('mode') == 'SAVE' and (d.get('sizeX'), d.get('sizeY'), d.get('sizeZ')) == (2, 2, 2) and d.get('posY') == 1
           and d.get('metadata') == 'note' and d.get('showair') == 1 and d.get('showboundingbox') == 0 and d.get('author') == 'Builder', f'and every client gets the new fields: {d}')
    g.fresh(); set_structure(g, S, UPDATE, DATA, 'bot:hacked'); g.pump(0.5); a.pump(0.3)
    a.fresh(); a.run(f'data get block {S[0]} {S[1]} {S[2]} name', 0.5)
    expect(any('bot:hut' in c for c in a.chat), f"a player who is no operator changes nothing: {a.chat}")

    # --- Save keeps the box as a template
    a.run(f'setblock {S[0]} {y+1} {S[2]} gold_block'); a.run(f'setblock {S[0]+1} {y+1} {S[2]} oak_stairs[facing=east]')
    a.run(f'setblock {S[0]} {y+2} {S[2]+1} structure_void'); a.run(f'setblock {S[0]+1} {y+2} {S[2]+1} glass')
    a.fresh(); set_structure(a, S, SAVE_AREA, SAVE, 'bot:hut', size=(2, 2, 2)); a.pump(0.7)
    expect(said(a, 'structure_block.save_success') and said(a, 'bot:hut'), f'Save answers that the structure is saved: {a.chat}')
    a.fresh(); set_structure(a, S, SAVE_AREA, LOAD, 'bot:hut', size=(2, 2, 2)); a.pump(0.5)
    expect(said(a, 'structure_block.save_failure'), f'a block that is not in save mode saves nothing: {a.chat}')
    a.fresh(); set_structure(a, S, UPDATE, SAVE, 'Not A Name', size=(2, 2, 2)); a.pump(0.5)
    expect(said(a, 'structure_block.invalid_structure_name') and said(a, 'Not A Name'), f'a name that is no identifier is refused: {a.chat}')

    # --- Load: the first press takes the size, the second places the structure
    a.run(f'setblock {L[0]} {L[1]} {L[2]} structure_block[mode=load]'); a.run(f'setblock {L[0]} {y+2} {L[2]+1} emerald_block')
    a.fresh(); set_structure(a, L, LOAD_AREA, LOAD, 'bot:missing'); a.pump(0.5)
    expect(said(a, 'structure_block.load_not_found'), f'Load says when there is no such structure: {a.chat}')
    a.fresh(); set_structure(a, L, LOAD_AREA, LOAD, 'bot:hut'); a.pump(0.5)
    d = (a.entity(L) or (None, {}))[1]
    expect(said(a, 'structure_block.load_prepare') and (d.get('sizeX'), d.get('sizeY'), d.get('sizeZ')) == (2, 2, 2), f'the first Load takes the size of the structure: {a.chat} {d}')
    a.fresh(); set_structure(a, L, LOAD_AREA, LOAD, 'bot:hut', size=(2, 2, 2)); a.pump(0.7)
    expect(said(a, 'structure_block.load_success'), f'the second Load places it: {a.chat}')
    gold, stairs, glass = a.block((L[0], y + 1, L[2])), a.block((L[0] + 1, y + 1, L[2])), a.block((L[0] + 1, y + 2, L[2] + 1))
    expect(gold is not None and gold[0] == 'gold_block' and stairs is not None and stairs[0] == 'oak_stairs' and stairs[1].get('facing') == 'east' and glass is not None and glass[0] == 'glass',
           f'with its blocks: {gold} {stairs} {glass}')
    a.fresh(); a.run(f'execute if block {L[0]} {y+2} {L[2]+1} emerald_block', 0.5)
    expect(said(a, 'commands.execute.conditional.pass'), f'a structure void leaves the block that was there: {a.chat}')
    # Turned a quarter: the stairs turn with it.
    a.run(f'fill {L[0]} {y+1} {L[2]-2} {L[0]+3} {y+2} {L[2]+3} air')
    a.fresh(); set_structure(a, L, LOAD_AREA, LOAD, 'bot:hut', size=(2, 2, 2), rotation=1); a.pump(0.7)
    turned = a.block((L[0], y + 1, L[2] + 1))
    expect(said(a, 'structure_block.load_success') and turned is not None and turned[0] == 'oak_stairs' and turned[1].get('facing') == 'south', f'a rotated Load turns the structure: {turned}')

    # --- Detect: the size between corner blocks of the same name
    a.fresh(); set_structure(a, S, SCAN_AREA, SAVE, 'bot:yard'); a.pump(0.5)
    expect(said(a, 'structure_block.size_failure'), f'Detect fails with no corner blocks: {a.chat}')
    a.run(f'setblock {S[0]+4} {y+5} {S[2]+3} structure_block[mode=corner]{{mode:"CORNER",name:"bot:yard"}}')
    a.run(f'setblock {S[0]-1} {y+1} {S[2]-2} structure_block[mode=corner]{{mode:"CORNER",name:"bot:yard"}}')
    a.fresh(); set_structure(a, S, SCAN_AREA, SAVE, 'bot:yard'); a.pump(0.5)
    d = (a.entity(S) or (None, {}))[1]
    expect(said(a, 'structure_block.size_success') and (d.get('posX'), d.get('posY'), d.get('posZ')) == (0, 2, -1) and (d.get('sizeX'), d.get('sizeY'), d.get('sizeZ')) == (4, 3, 4),
           f'Detect finds the box between the corners: {a.chat} {d}')

    # --- a structure that holds its own structure block writes over the block that loads it
    P, Q = (x + 4, y, z + 6), (x + 6, y, z + 6)
    a.run(f'setblock {P[0]} {P[1]} {P[2]} structure_block[mode=save]')
    a.fresh(); set_structure(a, P, SAVE_AREA, SAVE, 'bot:self', offset=(0, 0, 0), size=(1, 1, 1)); a.pump(0.6)
    a.run(f'setblock {Q[0]} {Q[1]} {Q[2]} structure_block[mode=load]')
    a.fresh(); set_structure(a, Q, LOAD_AREA, LOAD, 'bot:self', offset=(0, 0, 0), size=(1, 1, 1)); a.pump(0.7)
    blk, d = a.block(Q), (a.entity(Q) or (None, {}))[1]
    expect(said(a, 'structure_block.load_success') and blk is not None and blk[1].get('mode') == 'save' and d.get('mode') == 'SAVE' and d.get('name') == 'bot:self',
           f'a structure holding its own structure block replaces the block that loads it: {blk} {d}')

    # --- the jigsaw editor
    J = (x + 6, y, z)
    g.fresh(); g.hold('jigsaw'); g.click((J[0], y - 1, J[2])); g.pump(0.5); a.pump(0.3)
    a.fresh(); a.hold('jigsaw'); a.click((J[0], y - 1, J[2])); a.pump(0.5)
    blk = a.block(J)
    expect(blk is not None and blk[0] == 'jigsaw', f'an operator in creative mode places a jigsaw: {blk}')
    a.fresh(); set_jigsaw(a, J, 'bot:plug', 'bot:socket', 'minecraft:village/plains/houses', 'minecraft:stone', 'aligned', selection=2, placement=5); a.pump(0.5)
    d = (a.entity(J) or (None, {}))[1]
    expect(d.get('name') == 'bot:plug' and d.get('target') == 'bot:socket' and d.get('pool') == 'minecraft:village/plains/houses' and d.get('final_state') == 'minecraft:stone'
           and d.get('joint') == 'aligned' and d.get('selection_priority') == 2 and d.get('placement_priority') == 5, f"the jigsaw editor sets the block's fields: {d}")
    g.fresh(); set_jigsaw(g, J, 'bot:hacked', 'bot:socket', 'minecraft:empty', 'minecraft:air', 'rollable'); g.pump(0.5); a.pump(0.3)
    a.fresh(); a.run(f'data get block {J[0]} {J[1]} {J[2]} name', 0.5)
    expect(any('bot:plug' in c for c in a.chat), f'a player who is no operator changes nothing: {a.chat}')

    # --- a player who cannot edit uses the item in hand instead
    g.fresh(); g.hold('stone'); g.click(S, face=4); g.pump(0.5)
    beside = (S[0] - 1, S[1], S[2])
    expect((g.block(beside) or ('',))[0] == 'stone', f'a click by anyone else places the held block against it: {g.block(beside)}')

    a.run(f'fill {x-1} {y} {z-3} {x+8} {y+6} {z+10} air')
    print('done')

def jigsaw_generate(a):
    """The Generate button, in a world with terrain: a jigsaw whose pool is a village's
    town centres grows the centre piece in front of it."""
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]) + 40, int(a.pos[2] // 1)
    a.run(f'tp Builder {x + 0.5} {y} {z + 0.5}'); a.pump(1.0)
    J = (x + 3, y, z)
    block = f'setblock {J[0]} {J[1]} {J[2]} jigsaw[orientation=east_up]{{pool:"minecraft:village/plains/town_centers",target:"minecraft:bottom",name:"minecraft:empty",final_state:"minecraft:air",joint:"aligned"}}'
    a.run(block, 0.5)
    a.fresh(); a.send(27, pos_long(*J) + vi(1) + b'\x00'); a.pump(3.0)
    near = [e for e in a.events if e[0] == 'block_update' and abs(e[1][0] - J[0]) <= 48 and abs(e[1][2] - J[2]) <= 48 and (name_of(e[2]) or 'air') != 'air']
    expect(len(near) >= 20, f'Generate grows a structure from the pool: {len(near)} blocks changed')
    kept = [e for e in near if name_of(e[2]) == 'jigsaw']
    expect(not kept, f'and its jigsaws turn into their final blocks: {len(kept)} left')
    # The piece may have grown over the jigsaw itself: put it back.
    a.run(f'setblock {J[0]} {J[1]} {J[2]} air', 0.3); a.run(block, 0.5)
    a.fresh(); a.send(27, pos_long(*J) + vi(1) + b'\x01'); a.pump(3.0)
    kept = [e for e in a.events if e[0] == 'block_update' and name_of(e[2]) == 'jigsaw']
    expect(len(kept) >= 1, f'with "keep jigsaws" they stay: {len(kept)}')
    print('done')

def name_of(state):
    from interactbot import STATE
    return (STATE.get(state) or ('',))[0]

if __name__ == '__main__':
    main()
