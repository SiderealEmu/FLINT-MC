#!/usr/bin/env python3
"""Who is still there when a player comes back: monsters, named monsters and cows at several distances, while a player
stands still, teleports away and back, goes to the Nether and back, dies and leaves the game.

  leaving.py WORK_DIR VANILLA_DIR FLINT_BINARY [VIEW] [SIMULATION]
"""
import os
import shutil
import sys
import threading
import time

import world_swap as ws
from beside_sweep import Sitter

VIEW, TICKS = (int(sys.argv[n]) if len(sys.argv) > n else d for n, d in ((4, 10), (5, 4)))
ws.PORTS.update({'vanilla': (29538, 29539), 'flint': (29540, 29541)})
FAR = (24, 50, 90, 120, 140, 170, 190)
KINDS = {'zombie': '', 'named': 'PersistenceRequired:1b,', 'cow': ''}


def run(kind, folder, where, out):
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(f'{folder}/world')
    s = ws.Server(kind, folder, where, 'flat', 'false', far=VIEW, ticks=TICKS)
    s.cmd('tick unfreeze')
    for c in ('gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule advance_time false', 'time set midnight', 'gamerule immediate_respawn true', 'setworldspawn 0 -60 0'): s.cmd(c)

    def come():
        with ws.JOIN:
            ws.javabot.setup('127.0.0.1', ws.PORTS[kind][0], '/tmp/leaving', {})
            w = Sitter('P0', {})
            while not (w.pos and w.id): time.sleep(0.02)
        s.cmd('gamemode creative P0')
        return w

    def ready():
        s.cmd('tp P0 0.5 -60 0.5')
        time.sleep(4)

    def count():
        said = []
        for d in FAR:
            n = [s.cmd(f'execute if entity @e[type={"cow" if k == "cow" else "zombie"},tag={k},x={d},y=-60,z=0,distance=..6]') for k in KINDS]
            said.append(' '.join(str(int(a.split('Count: ')[1])) if 'Count' in a else '0' for a in n))
        return said

    def put():
        s.cmd('kill @e[type=!player]')
        time.sleep(1.5)
        for d in FAR:
            s.cmd(f'forceload add {d} 0')
        time.sleep(1.5)
        for d in FAR:
            for k, nbt in KINDS.items():
                for i in range(4): s.cmd(f'summon {"cow" if k == "cow" else "zombie"} {d}.5 -60 {i - 2}.5 {{NoAI:1b,Silent:1b,{nbt}Tags:["{k}"]}}')
        s.cmd('forceload remove all')

    w = come()
    ready()

    def tale(name, go):
        put()
        go()
        out[name] = count()

    def away(there, back='tp P0 0.5 -60 0.5'):
        def go():
            s.cmd(there)
            time.sleep(2)
            if there.startswith('kill'): w.send(12, b'\0')  # client_command: be born again
            time.sleep(2)
            s.cmd(back)
            time.sleep(4)
        return go
    tale('stands there', lambda: time.sleep(3))
    tale('teleports 3,000 blocks away and back', away('tp P0 3000 -60 0'))
    tale('teleports 200 blocks aside and back', away('tp P0 0 -60 200'))
    tale('teleports 100 blocks aside and back', away('tp P0 0 -60 100'))
    tale('goes to the Nether and back', away('execute in the_nether run tp P0 0 200 0', 'execute in overworld run tp P0 0.5 -60 0.5'))
    s.cmd('spawnpoint P0 3000 -60 0')
    tale('dies, is born 3,000 blocks away and comes back', away('kill P0'))

    def leave():
        nonlocal w
        w.open = False
        w.sock.close() if hasattr(w, 'sock') else None
        time.sleep(4)
        w = come()
        ready()
    tale('leaves the game and comes back', leave)
    w.open = False
    s.stop()


def main():
    work, vanilla, flint = sys.argv[1:4]
    a, b = {}, {}
    jobs = [threading.Thread(target=run, args=j) for j in (('vanilla', f'{work}/vanilla', vanilla, a), ('flint', f'{work}/flint', flint, b))]
    for j in jobs: j.start()
    for j in jobs: j.join()
    print('Of four each: zombies, named zombies, cows, at', ', '.join(map(str, FAR)), 'blocks')
    for k in a:
        print(k)
        print('  vanilla', ' | '.join(a[k]))
        print(f'{"* flint  " if a[k] != b.get(k) else "  flint  "}', ' | '.join(b.get(k, [])))


if __name__ == '__main__':
    main()
