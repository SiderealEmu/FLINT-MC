# Kills the server at the n-th call to the system that touches files while it saves (strace does the counting).
#   points.py <binary> <work folder> <base port> <rounds> [seed]          (Linux, needs strace)
from common import *

CALLS = ['rename', 'lseek', 'write', 'openat', 'fsync', 'fdatasync', 'unlink', 'ftruncate']

def main():
    shutil.rmtree(WORK, ignore_errors=True); folder(); s = begin()
    n = lo = 1; sure = {}; most = {c: 40 for c in CALLS}; died = {}
    for r in range(1, ROUNDS + 1):
        bots = join(r, 2)
        for p in sure: came_back(s.rc, r, p, sure[p], n)
        n += 1; step(s.rc, n); c = rnd.choice(CALLS); k = rnd.randint(1, most[c])
        st = subprocess.Popen(['strace', '-f', '-qq', '-o', '/dev/null', '-e', f'trace={c}', '-e', f'inject={c}:signal=KILL:when={k}', '-p', str(s.p.pid)], stderr=subprocess.PIPE)
        time.sleep(0.25)
        try:
            for _ in range(2):
                ask(s.rc, 'save-all'); lo = n; sure = {p: n for p in names(2)}
                n += 1; step(s.rc, n)
            most[c] = max(10, k * 3 // 4)
        except (OSError, EOFError, struct.error): died[c] = died.get(c, 0) + 1; most[c] = max(most[c], k * 5 // 4 + 2)
        for b in bots: b.stop = True
        s.kill(); st.kill(); st.wait()
        log_faults(s, r); look(r, f', killed at {c} {k}')
        before = len(faults); s = Server(); settle(s.rc); inspect(s.rc, lo, n, r, [])
        if len(faults) > before: print('   killed at', c, k)
        if len(faults) > 40: break
    s.kill(); verdict(r, f', died in {died}')
main()
