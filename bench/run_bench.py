#!/usr/bin/env python3
"""Benchmark harness: start a server, then measure startup, idle and loaded CPU, RAM and tick
time while flint-bench bots play on it.

usage: run_bench.py <name> <port> <ready-regex> <cwd> [--phases LIST] [--sample SECS]
                    [--tick-cmd CMD] [--out FILE] -- <server command...>

LIST is comma separated, each entry `<bots>@<mode>` with a flint-bench mode, for example
`25@walk,100@walk,50@explore` (the default is `100@walk,50@explore`) or, on generated
terrain with a creative-mode server, `50@hover:30,10@fly:280:10`. The phases run one after
the other on the same server, so memory carries over from one to the next.

Tick time comes from the server's own `tick query` command (vanilla's, which Flint, Paper
and Pumpkin also have), asked several times while the bots are online. Pass `--tick-cmd ""`
for a server without it, `--tick-cmd tps` for Folia and its kin (the average of the slowest region).

Writes one JSON line to stdout (and to FILE). Linux only (reads /proc). `compare.py` runs it
for Flint and other servers side by side.
"""
import json, os, re, resource, subprocess, sys, threading, time

BENCH = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'tools', 'bench', 'target', 'release', 'flint-bench')
TICK = os.sysconf('SC_CLK_TCK')
ANSI = re.compile(r'\x1b\[[0-9;?]*[a-zA-Z]')
# Folia's `tps`: a line for each of the busiest regions, which have ticks of their own.
REGION = re.compile(r'at ([\d.]+) MSPT')
AVG = re.compile(r'Average time per tick:\s*([\d.]+)\s*ms')
PCT = re.compile(r'P50:\s*([\d.]+)\s*ms.*?P95:\s*([\d.]+)\s*ms.*?P99:\s*([\d.]+)\s*ms')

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

class Server:
    def __init__(self, cmd, cwd, ready):
        self.t0 = time.time()
        self.p = subprocess.Popen(cmd, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1, errors='replace')
        self.pid = self.p.pid
        self.log = []
        self.startup = None
        self.ready = ready
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.p.stdout:
            line = ANSI.sub('', line)
            self.log.append(line)
            if self.startup is None and self.ready.search(line):
                self.startup = time.time() - self.t0

    def send(self, text):
        try:
            self.p.stdin.write(text + '\n')
            self.p.stdin.flush()
        except Exception:
            pass

    def stop(self, seconds=60):
        """Ask it to stop: whether it did in time (it is killed otherwise)."""
        self.send('stop')
        try:
            self.p.wait(seconds)
            return True
        except subprocess.TimeoutExpired:
            self.p.kill()
            return False

    def tick_query(self, cmd):
        """One `tick query`: (average ms, p50, p95, p99) over the server's last 100 ticks."""
        mark = len(self.log)
        self.send(cmd)
        avg = pct = None
        end = time.time() + 3
        while time.time() < end and (avg is None or pct is None):
            time.sleep(0.05)
            regions = [float(m) for line in self.log[mark:] for m in REGION.findall(line)]
            if regions:
                time.sleep(0.05)
                return max(regions), pct
            for line in self.log[mark:]:
                m = AVG.search(line)
                if m:
                    avg = float(m.group(1))
                m = PCT.search(line)
                if m:
                    pct = tuple(float(x) for x in m.groups())
        return avg, pct

def sample(srv, seconds, tick_cmd=None):
    """Average CPU (% of one core), RSS and tick time over `seconds`."""
    pid = srv.pid
    c0, t0 = proc_cpu(pid), time.time()
    rss, ticks = [], []
    end = t0 + seconds
    next_query = t0 + 8
    while time.time() < end:
        time.sleep(0.5)
        rss.append(proc_rss_mb(pid))
        if tick_cmd and time.time() >= next_query:
            next_query += 8
            ticks.append(srv.tick_query(tick_cmd))
    c1, t1 = proc_cpu(pid), time.time()
    out = {'cpu_pct': round(100 * (c1 - c0) / (t1 - t0), 1), 'rss_mb_avg': round(sum(rss) / len(rss), 1), 'rss_mb_peak': round(max(rss), 1)}
    avgs = [a for a, _ in ticks if a is not None]
    pcts = [p for _, p in ticks if p is not None]
    if avgs:
        out['tick_ms_avg'] = round(sum(avgs) / len(avgs), 2)
        out['tick_ms_worst_avg'] = round(max(avgs), 2)
    if pcts:
        out['tick_ms_p50'] = round(sorted(p[0] for p in pcts)[len(pcts) // 2], 2)
        out['tick_ms_p95'] = round(max(p[1] for p in pcts), 2)
        out['tick_ms_p99'] = round(max(p[2] for p in pcts), 2)
    return out

def run_bots(port, bots, secs, mode, interval_ms, prefix):
    r0, t0 = resource.getrusage(resource.RUSAGE_CHILDREN), time.time()
    out = subprocess.run([BENCH, f'127.0.0.1:{port}', str(bots), str(secs), mode, str(interval_ms), prefix], capture_output=True, text=True, timeout=secs + 180)
    line = [l for l in out.stdout.splitlines() if l.startswith('{')]
    res = json.loads(line[-1]) if line else {'error': out.stderr[-500:]}
    # The bots share the machine with the server: what they used, as % of one core.
    r1 = resource.getrusage(resource.RUSAGE_CHILDREN)
    res['bots_cpu_pct'] = round(100 * (r1.ru_utime + r1.ru_stime - r0.ru_utime - r0.ru_stime) / (time.time() - t0), 1)
    errs = [l.split(': ', 1)[1] for l in out.stderr.splitlines() if ': ' in l]
    if errs:
        res['errors'] = {e: errs.count(e) for e in sorted(set(errs))}
    return res

def measure(name, port, ready, cwd, cmd, phases, sample_s=40, tick_cmd='tick query', interval_ms=50):
    """Start `cmd`, put each of `phases` (`<bots>@<mode>`) on it and stop it: (results, its log)."""
    srv = Server(cmd, cwd, re.compile(ready))
    try:
        while srv.startup is None:
            if srv.p.poll() is not None or time.time() - srv.t0 > 600:
                return {'server': name, 'error': 'did not start', 'log': ''.join(srv.log[-20:])}, srv.log
            time.sleep(0.05)
        res = {'server': name, 'startup_s': round(srv.startup, 2), 'phases': []}
        time.sleep(10)  # let JIT/world settle
        res['idle'] = sample(srv, 15)
        for n, spec in enumerate(phases):
            bots, mode = spec.split('@', 1)
            bots = int(bots)
            ramp = bots * interval_ms / 1000 + 6  # all joined (one every 50 ms) and their first chunks sent
            if mode.startswith('fly'):
                top = float((mode.split(':') + ['280'])[1])
                ramp += (top - 60) / 10  # the climb to cruising height, at 10 blocks/s
            box = {}
            t = threading.Thread(target=lambda: box.update(run_bots(port, bots, int(ramp + sample_s + 4), mode, interval_ms, f'p{n}b')))
            t.start()
            time.sleep(ramp)
            ph = {'bots': bots, 'mode': mode}
            ph.update(sample(srv, sample_s, tick_cmd))
            t.join()
            ph['client'] = box
            res['phases'].append(ph)
            if srv.p.poll() is not None:
                res['error'] = 'server exited during ' + spec
                res['log'] = ''.join(srv.log[-20:])
                break
            time.sleep(6)  # players leave, chunks unload
        if srv.p.poll() is None:
            res['after'] = sample(srv, 5)
            t_stop = time.time()
            stopped = srv.stop()
            res['shutdown_s'] = round(time.time() - t_stop, 2) if stopped else None
        return res, srv.log
    finally:
        if srv.p.poll() is None:
            srv.p.kill()

def main():
    a = sys.argv[1:]
    split = a.index('--')
    cmd, a = a[split + 1:], a[:split]
    opts = {'--phases': '100@walk,50@explore', '--sample': '40', '--tick-cmd': 'tick query', '--out': ''}
    while len(a) > 4:
        opts[a[-2]] = a[-1]
        a = a[:-2]
    res, log = measure(a[0], int(a[1]), a[2], a[3], cmd, opts['--phases'].split(','), int(opts['--sample']), opts['--tick-cmd'])
    line = json.dumps(res)
    if opts['--out']:
        with open(opts['--out'], 'w') as f:
            f.write(line + '\n')
        with open(opts['--out'] + '.log', 'w') as f:
            f.writelines(log)
    print(line)

if __name__ == '__main__':
    main()
