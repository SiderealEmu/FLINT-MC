#!/usr/bin/env python3
"""Benchmark harness: start a server, measure startup, idle and loaded CPU/RAM with flint-bench bots.

usage: run_bench.py <name> <port> <ready-regex> <cwd> -- <server command...>
Writes one JSON line to stdout. Linux only (reads /proc), used for the README numbers.
"""
import json, os, re, subprocess, sys, threading, time

BENCH = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'tools', 'bench', 'target', 'release', 'flint-bench')
TICK = os.sysconf('SC_CLK_TCK')

def proc_cpu(pid):
    with open(f'/proc/{pid}/stat') as f:
        parts = f.read().rsplit(')', 1)[1].split()
    return (int(parts[11]) + int(parts[12])) / TICK  # utime + stime, seconds

def proc_rss_mb(pid):
    with open(f'/proc/{pid}/status') as f:
        for line in f:
            if line.startswith('VmRSS:'):
                return int(line.split()[1]) / 1024
    return 0.0

def sample(pid, seconds):
    """Average CPU (% of one core) and peak/avg RSS over `seconds`."""
    c0, t0 = proc_cpu(pid), time.time()
    rss = []
    end = t0 + seconds
    while time.time() < end:
        time.sleep(0.5)
        rss.append(proc_rss_mb(pid))
    c1, t1 = proc_cpu(pid), time.time()
    return {'cpu_pct': round(100 * (c1 - c0) / (t1 - t0), 1), 'rss_mb_avg': round(sum(rss) / len(rss), 1), 'rss_mb_peak': round(max(rss), 1)}

def run_bots(port, bots, secs, mode, interval_ms):
    out = subprocess.run([BENCH, f'127.0.0.1:{port}', str(bots), str(secs), mode, str(interval_ms)], capture_output=True, text=True, timeout=secs + 120)
    line = [l for l in out.stdout.splitlines() if l.startswith('{')]
    return json.loads(line[-1]) if line else {'error': out.stderr[-500:]}

def main():
    name, port, ready, cwd = sys.argv[1], int(sys.argv[2]), re.compile(sys.argv[3]), sys.argv[4]
    cmd = sys.argv[sys.argv.index('--') + 1:]
    t0 = time.time()
    p = subprocess.Popen(cmd, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
    startup = None
    log = []
    def reader():
        nonlocal startup
        for line in p.stdout:
            log.append(line)
            if startup is None and ready.search(line):
                startup = time.time() - t0
    threading.Thread(target=reader, daemon=True).start()
    while startup is None:
        if p.poll() is not None or time.time() - t0 > 300:
            print(json.dumps({'server': name, 'error': 'did not start', 'log': ''.join(log[-20:])}))
            return
        time.sleep(0.05)
    res = {'server': name, 'startup_s': round(startup, 2)}
    time.sleep(10)  # let JIT/world settle
    res['idle'] = sample(p.pid, 15)
    # 100 bots walking for 60 s (joins spread over 5 s), sampled while all are online.
    box = {}
    t = threading.Thread(target=lambda: box.update(run_bots(port, 100, 60, 'walk', 50)))
    t.start()
    time.sleep(10)
    res['walk100'] = sample(p.pid, 40)
    t.join()
    res['walk100_bots'] = box
    time.sleep(5)
    # 50 bots flying in straight lines at 10 blocks/s: constant new-chunk streaming.
    box2 = {}
    t = threading.Thread(target=lambda: box2.update(run_bots(port, 50, 40, 'explore', 50)))
    t.start()
    time.sleep(8)
    res['explore50'] = sample(p.pid, 25)
    t.join()
    res['explore50_bots'] = box2
    time.sleep(3)
    res['after'] = sample(p.pid, 5)
    try:
        p.stdin.write('stop\n'); p.stdin.flush()
    except Exception:
        pass
    try:
        p.wait(30)
    except subprocess.TimeoutExpired:
        p.kill()
    if p.poll() is None:
        p.kill()
    print(json.dumps(res))

if __name__ == '__main__':
    main()
