# Kills the server at random moments and looks at what is left.
#   kill.py <binary> <work folder> <base port> <rounds> save|backup|update|idle|mix|restore [seed]
# While it saves, while it makes a backup, during a live update (half of the time one of the two processes a little
# before the other), or while nothing special goes on. `restore`: while the world is taken back to a backup with players
# in it; afterwards all of it is as in the backup, or all of it as just before.
from common import *

WHAT = REST[0] if REST else 'mix'

def main():
    shutil.rmtree(WORK, ignore_errors=True); folder(); s = begin()
    n = lo = 1
    inspect(s.rc, 1, 1, 0, [])
    if faults: print(s.said()[-3000:]); s.kill(); verdict(0)
    t0, tally, sure = time.time(), {}, {}   # (player -> the last number that was surely saved of them)
    for r in range(1, ROUNDS + 1):
        what = rnd.choice(['save', 'backup', 'update', 'idle']) if WHAT == 'mix' else WHAT
        bots = join(r, 3)
        for p in sure: came_back(s.rc, r, p, sure[p], n)
        for b in bots: b.speed = rnd.choice([0, 0, 10, 20])
        def work():
            nonlocal n, lo
            try:
                while True:
                    n += 1; step(s.rc, n); now = n
                    if what != 'idle' and rnd.random() < 0.7 and 'Saved' in ask(s.rc, 'save-all'):
                        lo = now
                        for p in names(3): sure[p] = now
            except (OSError, EOFError, struct.error): pass
        t = threading.Thread(target=work); t.start()
        time.sleep(rnd.uniform(0, 1.2))
        if what == 'backup':
            try: ask(rcon_open(), 'backup now')
            except (OSError, EOFError): pass
            time.sleep(rnd.uniform(0, 0.25))
        if what == 'update':
            os.kill(max(s.pids()), signal.SIGHUP); time.sleep(rnd.uniform(0, 1.0))
            if rnd.random() < 0.5:   # one of the two dies; the world is somebody's all the same
                try: os.kill(rnd.choice(s.pids()), signal.SIGKILL)
                except (ProcessLookupError, IndexError): pass
                time.sleep(rnd.uniform(0, 0.4))
        elif s.p.poll() is not None: fault(r, f'the server ended by itself: {s.p.poll()}')
        s.kill(); t.join()
        for b in bots: b.stop = True
        tally[what] = tally.get(what, 0) + 1
        log_faults(s, r); look(r)
        if what == 'backup' and r % 4 == 0: try_backup(r)
        s = Server(); settle(s.rc); inspect(s.rc, lo, n, r, names(3))
        if r % 10 == 0: print(f'round {r}: {time.time()-t0:.0f} s, n {n}, chunks {sum(map(len, known.values()))}, faults {len(faults)}', flush=True)
        if len(faults) > 60: break
    s.kill(); verdict(r, f' {tally}')

def restores():
    """The server dies while a world is taken back to a backup."""
    shutil.rmtree(WORK, ignore_errors=True); folder(); s = begin(); n = sure = 1; tally = {'back': 0, 'as it was': 0}
    for r in range(1, ROUNDS + 1):
        bots = join(r, 3)
        n += 1; then = n; step(s.rc, n); ask(s.rc, 'backup now')
        k, end = None, time.time() + 20
        while k is None and time.time() < end:
            m = re.search(r'#(\d+)', ask(s.rc, 'backup list')); k = int(m.group(1)) if m and int(m.group(1)) != tally.get('last') else None; time.sleep(.05)
        if k is None: fault(r, 'no backup: ' + ask(s.rc, 'backup list')); break
        for _ in range(rnd.randint(1, 5)): n += 1; step(s.rc, n)
        def go():
            try: said.append(ask(s.rc, f'backup restore {k} confirm'))
            except (OSError, EOFError, struct.error): pass
        said = []; t = threading.Thread(target=go); t.start()
        time.sleep(rnd.choice([rnd.uniform(0, .6), rnd.uniform(0, 3)]))
        if rnd.random() < .4:   # one of the two dies a little earlier
            try: os.kill(rnd.choice(s.pids()), signal.SIGKILL)
            except (ProcessLookupError, IndexError): pass
            time.sleep(rnd.uniform(0, .5))
        s.kill(); t.join()
        for b in bots: b.stop = True
        log_faults(s, r); known.clear(); look(r)
        old = s.said(); s = Server(); back = f'as it was in backup {k}' in old + s.said(); settle(s.rc)
        tally['back' if back else 'as it was'] += 1
        # (What was not saved yet when it died is lost, as ever.)
        inspect(s.rc, then if back else sure, then if back else n, r, [], plugin=False)
        bots = join(r, 3); [came_back(s.rc, r, b.name, 1, n) for b in bots]
        for b in bots: b.stop = True
        n += 1; step(s.rc, n); ask(s.rc, 'save-all'); sure = n
        m = re.search(r'#(\d+)', ask(s.rc, 'backup list')); tally['last'] = int(m.group(1)) if m else None
        if r % 10 == 0: print(f'round {r}: {tally}, faults {len(faults)}', flush=True)
    s.kill(); verdict(r, f' {tally}')

def try_backup(r):
    """One of the last backups comes back whole."""
    c, out = flint('--backups')
    if c: fault(r, f'flint --backups: {out[-400:]}')
    last = [int(q) for q in re.findall(r'#(\d+)', out)]
    if not last: return
    k = rnd.choice(last[:4]); shutil.rmtree(f'{WORK}/again', ignore_errors=True)
    c, out = flint('--restore', str(k), '--to', 'again')
    if c: fault(r, f'flint --restore {k}: {out[-400:]}')
    else:
        for b in files.check(f'{WORK}/again')[0]: fault(r, f'backup {k}: {b}')

restores() if WHAT == 'restore' else main()
