# Java check of jukeboxes and music discs against a creative-mode Flint (or a vanilla server:
# the checks pass on both). A disc goes in and plays (level event 1010 with the song's id in
# the jukebox_song registry), a click pops it out again (1011); the jukebox powers redstone
# while it plays and a comparator reads the song's own strength; a hopper below waits for the
# song to end; a chest on top turns the jukebox into a playlist player that takes one disc
# after the other, and opens as the playlist screen; /item and /data reach the disc.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Deejay:
#   python3 tools/jukebox_bot.py ops > <server folder>/ops.json
#   python3 tools/jukebox_bot.py host port outdir
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect
from interactbot import Bot, ITEM, ENTITY, ops_json

MENU_JUKEBOX = 8            # minecraft:jukebox in the menu registry
SECONDS = {'11': 71, 'cat': 185}    # how long these songs last

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Deejay'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, ITEM)
    a = Bot('Deejay', f'{out}/Deejay').join()
    b = Bot('Guest', f'{out}/Guest').join()
    a.also = [b]
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    a.run(f'fill {x-1} {y} {z-9} {x+6} {y+3} {z+4} air')
    a.run('kill @e[type=item]')
    a.run('gamemode creative Deejay')
    a.move(x + 0.5, y, z + 0.5); a.look(-90, 30); a.pump(0.2)
    a.run(f'tp Guest {x + 0.5} {y} {z - 0.5}'); b.pump(0.5)     # vanilla spreads players around the spawn

    songs = a.registries.get('minecraft:jukebox_song', [])
    expect(len(songs) > 20, f'the server sends its songs: {len(songs)}')

    def song(name):
        return songs.index('minecraft:' + name)

    def setblock(p, block):
        a.run(f'setblock {p[0]} {p[1]} {p[2]} {block}', 0.25)

    def said(cmd, secs=0.5):
        """Run a command and return the chat lines it answered with."""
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

    def count_of(item):
        """How many of an item Deejay carries (the answer of /clear with a count of 0)."""
        for c in said(f'clear Deejay {item} 0'):
            if 'commands.clear.test' in c:
                return int(c.split()[1])
        return 0

    def click(p, face=4, cursor=(0.0, 0.5, 0.5), secs=0.4):
        a.fresh(); b.fresh()
        a.click(p, face, cursor); a.pump(secs); b.pump(0.1)

    def started(bot, p):
        """The songs a jukebox started since the last step (level event 1010)."""
        return [e[3] for e in bot.events if e[0] == 'level_event' and e[1] == 1010 and tuple(e[2]) == tuple(p)]

    def stopped(bot, p):
        """How often a jukebox fell silent since the last step (level event 1011)."""
        return len([e for e in bot.events if e[0] == 'level_event' and e[1] == 1011 and tuple(e[2]) == tuple(p)])

    def item_spawned(bot):
        return any(e[0] == 'add_entity' and e[2] == ENTITY['item'] for e in bot.events)

    def dropped(item):
        """Whether the item entity that just appeared is this item: it lies on the ground, or
        it bounced close enough to a player to be picked up."""
        lines = said('data get entity @e[type=item,limit=1,sort=nearest] Item.id')
        return any(item in c for c in lines) or any('commands.clear.test' in c for c in said(f'clear @a {item} 0')), lines

    def tidy():
        a.run('kill @e[type=item]'); a.run('clear @a')

    def juke(record, playlist=False):
        return ('jukebox', {'has_record': 'true' if record else 'false', 'playlist_mode': 'true' if playlist else 'false'})

    def lamp(lit):
        return ('redstone_lamp', {'lit': 'true' if lit else 'false'})

    J = (x + 2, y, z)            # the jukebox
    L = (x + 3, y, z)            # a lamp behind it
    C = (x + 2, y, z + 1)        # a comparator reading it

    # ---- a disc goes in and comes out ----
    setblock(L, 'redstone_lamp')
    setblock(C, 'comparator[facing=north]')
    a.fresh()
    setblock(J, 'jukebox')
    expect(a.block(J) == juke(False), f'an empty jukebox: {a.block(J)}')
    a.hold('music_disc_13')
    a.run('gamemode survival Deejay')
    click(J)
    expect(a.block(J) == juke(True), f'a disc goes into a jukebox: {a.block(J)}')
    expect(started(a, J) == [song('13')], f'  its song starts: {started(a, J)}, wanted {song("13")}')
    expect(started(b, J) == [song('13')] and b.block(J) == juke(True), f'  a player nearby hears it too: {started(b, J)} {b.block(J)}')
    expect(a.block(L) == lamp(True), f'  the jukebox powers the lamp next to it while it plays: {a.block(L)}')
    expect(count_of('music_disc_13') == 0, '  and the disc left the hand')
    expect(data(C, 'OutputSignal') == '1', f'a comparator reads the strength of the song (1 for "13"): {data(C, "OutputSignal")}')
    record, ticks = data(J, 'RecordItem.id'), data(J, 'ticks_since_song_started')
    expect(record == '"minecraft:music_disc_13"', f'/data shows the disc: {record}')
    expect(ticks is not None and ticks.endswith('L') and 0 < int(ticks[:-1]) < 200, f'  and how long the song has played: {ticks}')
    click(J)
    expect(a.block(J) == juke(False), f'a click takes the disc out: {a.block(J)}')
    expect(stopped(a, J) == 1 and stopped(b, J) == 1, f'  the music stops: {stopped(a, J)} {stopped(b, J)}')
    expect(item_spawned(a) and item_spawned(b), '  and the disc pops out')
    a.wait(lambda: a.block(L) == lamp(False), 1.5)
    expect(a.block(L) == lamp(False), f'  the lamp goes out: {a.block(L)}')
    ok, lines = dropped('music_disc_13')
    expect(ok, f'  (disc 13: {lines})')
    expect(data(C, 'OutputSignal') == '0', f'  and the comparator reads nothing: {data(C, "OutputSignal")}')
    expect(data(J, 'RecordItem.id') is None, f'  /data shows no disc: {data(J, "RecordItem.id")}')
    a.run('gamemode creative Deejay')
    tidy()

    # ---- what is no disc ----
    a.hold('stone')
    click(J)
    W = (J[0] - 1, J[1], J[2])
    expect(a.block(W) == ('stone', {}), f'a block in the hand is placed against an empty jukebox: {a.block(W)}')
    expect(not started(a, J) and is_block(J, 'jukebox[has_record=false]'), '  which stays empty')
    setblock(W, 'air')

    # ---- creative players keep the disc; a second disc only pops the first ----
    a.hold('music_disc_cat')
    click(J)
    expect(a.block(J) == juke(True) and started(a, J) == [song('cat')], f'a creative player plays a disc: {a.block(J)} {started(a, J)}')
    expect(count_of('music_disc_cat') == 1, '  and keeps it')
    expect(data(C, 'OutputSignal') == '2', f'  the comparator reads 2 for "cat": {data(C, "OutputSignal")}')
    a.hold('music_disc_far')
    click(J)
    expect(a.block(J) == juke(False) and stopped(a, J) == 1 and not started(a, J), f'a click with another disc pops the first one out and plays nothing: {a.block(J)} {stopped(a, J)} {started(a, J)}')
    ok, lines = dropped('music_disc_cat')
    expect(ok, f'  (disc cat: {lines})')
    tidy()

    # ---- anything made playable plays ----
    a.run('item replace entity Deejay weapon.mainhand with stick[jukebox_playable="minecraft:mellohi"]')
    click(J)
    expect(a.block(J) == juke(True) and started(a, J) == [song('mellohi')], f'a stick made playable plays its song: {a.block(J)} {started(a, J)}')
    expect(data(J, 'RecordItem.id') == '"minecraft:stick"', f'  and sits in the jukebox: {data(J, "RecordItem.id")}')
    tidy()

    # ---- /item ----
    a.fresh(); b.fresh()
    a.run(f'item replace block {J[0]} {J[1]} {J[2]} container.0 with music_disc_strad', 0.4)
    expect(started(a, J) == [song('strad')], f'/item puts a disc into a jukebox and it plays: {started(a, J)}')
    expect(data(J, 'RecordItem.id') == '"minecraft:music_disc_strad"', f'  the stick is gone: {data(J, "RecordItem.id")}')
    expect(data(C, 'OutputSignal') == '9', f'  the comparator reads 9 for "strad": {data(C, "OutputSignal")}')

    # ---- breaking ----
    a.fresh(); b.fresh()
    a.dig(*J); a.pump(0.5); b.pump(0.1)
    expect(a.block(J) == ('air', {}), f'a creative player breaks the jukebox: {a.block(J)}')
    expect(stopped(a, J) >= 1 and stopped(b, J) >= 1, f'  the music stops: {stopped(a, J)} {stopped(b, J)}')
    expect(item_spawned(a), '  and the disc drops')
    a.wait(lambda: a.block(L) == lamp(False), 1.5)
    expect(a.block(L) == lamp(False), f'  the lamp goes out: {a.block(L)}')
    ok, lines = dropped('music_disc_strad')
    expect(ok, f'  (disc strad: {lines})')
    tidy()

    # ---- a hopper below waits for the song to end ----
    a.move(x + 0.5, y, z - 2.5); a.pump(0.3)
    HH = (x + 2, y, z - 3)
    HJ = (x + 2, y + 1, z - 3)
    setblock(HH, 'hopper[facing=down]')
    setblock(HJ, 'jukebox')
    a.hold('music_disc_11')
    click(HJ)
    expect(started(a, HJ) == [song('11')], f'a disc plays in a jukebox on a hopper: {started(a, HJ)}')
    a.wait(lambda: a.block(HH) == ('hopper', {'enabled': 'false', 'facing': 'down'}), 1.0)
    expect(a.block(HH) == ('hopper', {'enabled': 'false', 'facing': 'down'}), f'  the playing jukebox locks the hopper: {a.block(HH)}')
    a.pump(1.5)
    expect(is_block(HJ, 'jukebox[has_record=true]'), '  so the disc stays while the song plays')
    a.fresh()
    a.run(f'data merge block {HJ[0]} {HJ[1]} {HJ[2]} {{ticks_since_song_started:{SECONDS["11"] * 20 + 5}L}}', 0.1)
    a.wait(lambda: stopped(a, HJ), 3.0)
    expect(stopped(a, HJ) == 1, f'the song ends a second after its length: {stopped(a, HJ)}')
    a.wait(lambda: a.block(HJ) == juke(False), 3.0)
    expect(a.block(HJ) == juke(False), f'  and the hopper takes the disc: {a.block(HJ)}')
    items = data(HH, 'Items')
    expect(items is not None and 'music_disc_11' in items, f'  (in the hopper: {items})')
    setblock(HJ, 'air'); setblock(HH, 'air')
    tidy()

    # ---- a chest on top makes a playlist ----
    a.move(x + 0.5, y, z - 5.5); a.pump(0.3)
    Q = (x + 2, y, z - 6)
    QC = (x + 2, y + 1, z - 6)
    setblock(Q, 'jukebox')
    a.fresh(); b.fresh()
    setblock(QC, 'chest{Items:[{Slot:3b,id:"minecraft:music_disc_cat",count:1},{Slot:7b,id:"minecraft:music_disc_far",count:1},{Slot:9b,id:"minecraft:stick",count:1}]}')
    a.wait(lambda: started(a, Q), 1.5)
    expect(a.block(Q) == juke(True, True), f'a chest on top puts the jukebox into playlist mode: {a.block(Q)}')
    expect(started(a, Q) == [song('cat')], f'  and it takes the first disc out of the chest: {started(a, Q)}')
    expect(data(Q, 'playlist_position') == '3', f'  remembering the slot: {data(Q, "playlist_position")}')
    items = data(QC, 'Items')
    expect(items is not None and 'music_disc_cat' not in items and 'music_disc_far' in items, f'  (left in the chest: {items})')
    a.hold(None)
    a.fresh()
    a.click(QC, 4, (0.0, 0.5, 0.5)); a.pump(0.5)
    opened = a.opened()
    expect(len(opened) == 1 and opened[0][2] == MENU_JUKEBOX, f'the chest opens as the playlist screen: {[(e[1], e[2]) for e in opened]}')
    expect(a.data.get((a.window, 0)) == 3, f'  which shows the slot being played: {a.data.get((a.window, 0))}')
    a.close(); a.pump(0.2)
    a.fresh(); b.fresh()
    a.run(f'data merge block {Q[0]} {Q[1]} {Q[2]} {{ticks_since_song_started:{SECONDS["cat"] * 20 + 5}L}}', 0.1)
    a.wait(lambda: started(a, Q), 3.0)
    expect(stopped(a, Q) == 1 and started(a, Q) == [song('far')], f'when the song ends the next disc plays: {stopped(a, Q)} {started(a, Q)}')
    expect(data(Q, 'playlist_position') == '7', f'  from its slot: {data(Q, "playlist_position")}')
    back = data(QC, 'Items[{Slot:7b}].id')
    expect(back == '"minecraft:music_disc_cat"', f'  and the finished disc takes its place in the chest: {back}')
    click(Q)
    a.wait(lambda: started(a, Q), 1.5)
    expect(stopped(a, Q) == 1 and item_spawned(a), f'a click still pops the disc out: {stopped(a, Q)}')
    expect(started(a, Q) == [song('cat')], f'  and the jukebox goes on with the next disc in the chest: {started(a, Q)}')
    ok, lines = dropped('music_disc_far')
    expect(ok, f'  (disc far popped out: {lines})')
    a.fresh()
    setblock(QC, 'air')
    expect(a.block(Q) == juke(True, False), f'without the chest the playlist mode ends: {a.block(Q)}')
    tidy()

    # ---- placed below a chest ----
    P = (x + 4, y, z - 6)
    setblock((P[0], P[1] + 1, P[2]), 'chest')
    a.hold('jukebox')
    a.fresh()
    a.click((P[0], P[1] - 1, P[2]), 1, (0.5, 1.0, 0.5)); a.pump(0.4)
    expect(a.block(P) == juke(False, True), f'a jukebox placed below a chest starts in playlist mode: {a.block(P)}')
    print('done')

main()
