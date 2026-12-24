# The disk is full while the server saves. Half of the time it is killed then, half of the time there is room again
# and it goes on.
#   full.py <binary> <work folder> <base port> <rounds> [seed]            (Linux, as root: mounts a small tmpfs)
from common import *
import common

def own_fault(r, what, tell=common.fault):
    # (A plugin is told that its database has no room; what it has is of one time.)
    m = re.search(r'db (\d+) (\d+) log (\d+)', what)
    if not (what.startswith('plugin') and m and len(set(m.groups())) == 1): tell(r, what)
common.fault = own_fault

def fill(leave):
    st = os.statvfs(WORK); n = st.f_bavail * st.f_frsize - leave
    with open(f'{WORK}/junk', 'wb') as f:
        while n > 0:
            try: f.write(b'x' * min(n, 65536)); f.flush()
            except OSError: break
            n -= 65536

def main():
    os.makedirs(WORK, exist_ok=True); subprocess.check_call(['mount', '-t', 'tmpfs', '-o', 'size=90m', 'tmpfs', WORK])
    try: rounds()
    finally: subprocess.run(['umount', WORK])

def rounds():
    folder(view=3); s = begin(); n = lo = 1; told = {}
    for r in range(1, ROUNDS + 1):
        bots = join(r, 1)
        n += 1; step(s.rc, n); fill(rnd.choice([0, 0, 4096, 20000, 100000, 400000])); ask(s.rc, 'save-all')
        for _ in range(rnd.randrange(3)): n += 1; step(s.rc, n); ask(s.rc, 'save-all')
        kill = rnd.random() < .5
        if kill: s.kill(); os.remove(f'{WORK}/junk')
        else: os.remove(f'{WORK}/junk'); ask(s.rc, 'save-all'); lo = n; s.kill()
        for b in bots: b.stop = True
        for l in s.said().split('\n'):
            if re.search(r'panick|ERROR|WARN|unreadable', l) and 'offline mode' not in l: k = re.sub(r'[\d-]+|\S*/\S*', '#', l)[:150]; told[k] = told.get(k, 0) + 1
        look(r, f', killed {kill}')
        s = Server(); settle(s.rc); inspect(s.rc, lo, n, r, [])
        if len(faults) > 30: break
    s.kill(); s.log.close()
    for k, v in told.items(): print(v, k)
    print(f'rounds {r}, faults {len(faults)}')
main()
sys.exit(bool(faults))
