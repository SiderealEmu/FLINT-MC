#!/usr/bin/env python3
# Day/night and weather check for a Java client. Prepare the world first with
# tools/time_bot.py prep <world dir> (overworld clock at 13000, raining for 60 more ticks),
# start Flint on it, then: tools/time_bot.py run host port outdir.
# Checks: SET_TIME with both clocks on join, the once-a-second sync, the clock running,
# rain on join (START_RAINING, strengths), the rain stopping and fading out.
import gzip, os, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot

def nbt_root(tags):
    """A root compound from [(type, name, payload bytes)]."""
    out = b'\x0a\x00\x00'
    for t, n, p in tags:
        out += bytes([t]) + struct.pack('>H', len(n)) + n.encode() + p
    return out + b'\x00'

def compound(tags):
    return b''.join(bytes([t]) + struct.pack('>H', len(n)) + n.encode() + p for t, n, p in tags) + b'\x00'

def prep(world):
    d = os.path.join(world, 'data', 'minecraft'); os.makedirs(d, exist_ok=True)
    clocks = compound([(10, 'minecraft:overworld', compound([(4, 'total_ticks', struct.pack('>q', 13000))])),
                       (10, 'minecraft:the_end', compound([(4, 'total_ticks', struct.pack('>q', 0))]))])
    open(os.path.join(d, 'world_clocks.dat'), 'wb').write(gzip.compress(nbt_root([(10, 'data', clocks), (3, 'DataVersion', struct.pack('>i', 5141))])))
    w = compound([(3, 'clear_weather_time', struct.pack('>i', 0)), (3, 'rain_time', struct.pack('>i', 60)),
                  (3, 'thunder_time', struct.pack('>i', 100000)), (1, 'raining', b'\x01'), (1, 'thundering', b'\x00')])
    open(os.path.join(d, 'weather.dat'), 'wb').write(gzip.compress(nbt_root([(10, 'data', w), (3, 'DataVersion', struct.pack('>i', 5141))])))

def run(host, port, out):
    javabot.setup(host, int(port), out, {})
    times, events = [], []
    orig = javabot.Client.on_packet
    def on_packet(self, pid, data):
        if self.state == 'play' and pid == 116:
            gt = struct.unpack('>q', data[:8])[0]; n, j = javabot.rvi(data, 8); clocks = {}
            for _ in range(n):
                cid, j = javabot.rvi(data, j)
                r = 0; s = 0
                while True:
                    c = data[j]; j += 1; r |= (c & 0x7f) << s; s += 7
                    if not c & 0x80: break
                partial, rate = struct.unpack('>ff', data[j:j+8]); j += 8
                clocks[cid] = (r, partial, rate)
            times.append((time.time(), gt, clocks))
        elif self.state == 'play' and pid == 40:
            events.append((data[0], struct.unpack('>f', data[1:5])[0]))
        orig(self, pid, data)
    javabot.Client.on_packet = on_packet
    c = javabot.join('Clock')
    c.pump(8)
    ok = True
    ok &= javabot.expect(len(times) > 0 and len(times[0][2]) == 2, f'join SET_TIME carries both clocks: {times[:1]}')
    ow = times[0][2].get(0) if times else None
    ok &= javabot.expect(ow is not None and 13000 <= ow[0] < 13100 and ow[2] == 1.0, f'overworld clock near 13000, rate 1: {ow}')
    syncs = [t for t in times[1:] if not t[2]]
    ok &= javabot.expect(len(syncs) >= 3, f'once-a-second syncs: {len(syncs)}')
    if len(syncs) >= 2:
        ok &= javabot.expect(syncs[-1][1] > syncs[0][1], f'game time runs: {syncs[0][1]} -> {syncs[-1][1]}')
    first = events[:4]
    ok &= javabot.expect(first[:3] == [(1, 0.0), (7, 1.0), (8, 0.0)], f'rain on join: {first[:3]}')
    stop = [i for i, e in enumerate(events) if e[0] == 2]
    ok &= javabot.expect(len(stop) == 1, f'STOP_RAINING once: {stop}')
    rain = [v for e, v in events if e == 7]
    ok &= javabot.expect(len(rain) > 50 and rain[-1] < 0.3 and all(a >= b for a, b in zip(rain[1:], rain[2:])), f'rain fades: {len(rain)} updates, last {rain[-1] if rain else None}')
    print('ALL PASS' if ok else 'SOME FAILED')
    return ok

if __name__ == '__main__':
    if sys.argv[1] == 'prep':
        prep(sys.argv[2])
    else:
        sys.exit(0 if run(*sys.argv[2:5]) else 1)
