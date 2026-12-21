# Java check of command blocks against a creative-mode Flint (or a vanilla server: the
# checks pass on both): only operators in creative mode place and edit them, a click sends
# the block's data for the editor, the editor's packet sets the command, the mode and the
# options, and impulse, repeating and chain blocks run the way their settings say.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Builder:
#   python3 tools/cmdblock_bot.py ops > <server folder>/ops.json
#   python3 tools/cmdblock_bot.py host port outdir
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect, vi, st, pos_long
from interactbot import Bot, ITEM, ops_json

SEQUENCE, AUTO, REDSTONE = 0, 1, 2      # the editor packet's modes: chain, repeating, impulse

def set_block(bot, pos, command, mode, track=True, conditional=False, auto=False):
    """The editor's Done button (serverbound set_command_block)."""
    flags = (1 if track else 0) | (2 if conditional else 0) | (4 if auto else 0)
    bot.send(55, pos_long(*pos) + st(command) + vi(mode) + bytes([flags]))

def score(bot, who):
    """A score of objective cbbot, or None."""
    bot.fresh(); bot.run(f'scoreboard players get {who} cbbot', 0.5)
    for c in bot.chat:
        if 'commands.scoreboard.players.get.success' in c:
            return int(c.split()[2])
    return None

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Builder'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, ITEM)
    a = Bot('Builder', f'{out}/Builder').join()
    g = Bot('Guest', f'{out}/Guest').join()
    a.also = [g]
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    T = (x + 2, y, z)                    # the block the editor changes
    R = (x + 2, y + 1, z)                # redstone block above it
    C = (x + 3, y, z)                    # the chain block it points at
    a.run('gamemode creative @a'); a.run('scoreboard objectives remove cbbot'); a.run('scoreboard objectives add cbbot dummy')
    a.run(f'fill {x+1} {y} {z-3} {x+6} {y+3} {z+3} air')
    a.move(x + 0.5, y, z + 0.5); a.look(-90, 30); a.pump(0.2)
    a.run(f'tp Guest {x + 0.5} {y} {z - 1.5}'); g.pump(0.5)      # vanilla spreads players around the spawn
    g.look(-90, 30); g.pump(0.2)

    # --- placing: operators in creative only
    g.fresh(); g.hold('command_block'); g.click((T[0], y - 1, T[2])); g.pump(0.5); a.pump(0.3)
    expect(not any(e[0] == 'block_update' and tuple(e[1]) == T and javabot_name(e[2]) == 'command_block' for e in a.events), 'a player who is no operator cannot place a command block')
    a.fresh(); a.hold('command_block'); a.click((T[0], y - 1, T[2])); a.pump(0.5)
    expect((a.block(T) or ('',))[0] == 'command_block', f'an operator in creative mode places one: {a.block(T)}')

    # --- a click sends the block's data for the editor
    a.fresh(); a.hold(None); a.click(T, face=4); a.pump(0.5)
    be = a.entity(T)
    expect(be is not None and be[0] == 'command_block' and be[1].get('Command') == '' and be[1].get('TrackOutput') == 1, f'clicking it sends its data: {be}')
    g.fresh(); g.hold(None); g.click(T, face=4); g.pump(0.5)
    expect(g.entity(T) is None, 'but not to a player who may not edit it')

    # --- the editor sets the command; power runs it once
    a.fresh(); set_block(a, T, 'scoreboard players add once cbbot 1', REDSTONE); a.pump(0.5)
    expect(any('advMode.setCommand.success' in c and 'scoreboard players add once cbbot 1' in c for c in a.chat), f'the editor answers that the command is set: {a.chat}')
    a.run(f'setblock {R[0]} {R[1]} {R[2]} redstone_block', 0.6)
    expect(score(a, 'once') == 1, 'an impulse block runs once when it gets power')
    a.pump(0.5)
    expect(score(a, 'once') == 1, 'and not again while the power stays')
    a.run(f'setblock {R[0]} {R[1]} {R[2]} air', 0.3)

    # --- someone else's packet changes nothing
    g.fresh(); set_block(g, T, 'say hacked', AUTO, auto=True); g.pump(0.5)
    expect(any('advMode.notAllowed' in c for c in g.chat), f'a player who is no operator is refused: {g.chat}')
    a.fresh(); a.run(f'data get block {T[0]} {T[1]} {T[2]} Command', 0.5)
    expect(any('scoreboard players add once cbbot 1' in c for c in a.chat), 'and the command stays')

    # --- repeating and always active: the block changes and runs every tick
    a.fresh(); set_block(a, T, 'scoreboard players add many cbbot 1', AUTO, auto=True); a.pump(1.0)
    expect((a.block(T) or ('',))[0] == 'repeating_command_block', f'the editor turns it into a repeating block: {a.block(T)}')
    n1 = score(a, 'many'); a.pump(0.5); n2 = score(a, 'many')
    expect(n1 is not None and n2 is not None and n1 >= 5 and n2 > n1, f'which runs every tick: {n1} then {n2}')

    # --- a chain block behind it, conditional: runs after each success
    a.run(f'setblock {T[0]} {T[1]} {T[2]} repeating_command_block[facing=east]{{Command:"scoreboard players add many cbbot 1"}}')
    a.fresh(); a.run(f'setblock {C[0]} {C[1]} {C[2]} command_block[facing=east]'); a.pump(0.3)
    set_block(a, C, 'scoreboard players add chained cbbot 1', SEQUENCE, conditional=True, auto=True); a.pump(0.5)
    blk = a.block(C)
    expect(blk is not None and blk[0] == 'chain_command_block' and blk[1].get('conditional') == 'true' and blk[1].get('facing') == 'east', f'the editor makes a conditional chain block and keeps its facing: {blk}')
    expect(score(a, 'chained') is None, 'the chain waits for the block before it')
    a.run(f'setblock {R[0]} {R[1]} {R[2]} redstone_block', 0.6)
    c1 = score(a, 'chained')
    expect(c1 is not None and c1 >= 3, f'and runs once the repeating block is powered: {c1}')
    # The block before it starts failing: a conditional chain block stops.
    a.run(f'data merge block {T[0]} {T[1]} {T[2]} {{Command:"scoreboard players get nobody cbbot"}}', 0.5)
    c2 = score(a, 'chained'); a.pump(0.5); c3 = score(a, 'chained')
    expect(c2 == c3, f'a conditional chain block stops when the block before it fails: {c2} then {c3}')

    # --- the game rule switches them off
    a.run(f'data merge block {T[0]} {T[1]} {T[2]} {{Command:"scoreboard players add ruled cbbot 1"}}', 0.5)
    r1 = score(a, 'ruled')
    a.run('gamerule command_blocks_work false', 0.5)
    r2 = score(a, 'ruled'); a.pump(0.5); r3 = score(a, 'ruled')
    expect(r1 is not None and r2 == r3, f'gamerule command_blocks_work false stops them: {r1}, {r2}, {r3}')
    a.fresh(); set_block(a, C, 'say off', SEQUENCE, auto=True); a.pump(0.5)
    expect(any('advMode.setCommand.disabled' in c for c in a.chat), f'and the editor says so: {a.chat}')
    a.run('gamerule command_blocks_work true', 0.3)

    # --- a player who cannot edit uses the item in hand instead
    g.fresh(); g.hold('stone'); g.click(C, face=1); g.pump(0.5)
    above = (C[0], C[1] + 1, C[2])
    expect((g.block(above) or ('',))[0] == 'stone', f'a click by anyone else places the held block against it: {g.block(above)}')

    a.run(f'fill {x+1} {y} {z-3} {x+6} {y+3} {z+3} air'); a.run('scoreboard objectives remove cbbot')
    print('done')

def javabot_name(state):
    from interactbot import STATE
    return (STATE.get(state) or ('',))[0]

if __name__ == '__main__':
    main()
