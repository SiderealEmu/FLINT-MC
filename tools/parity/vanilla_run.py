#!/usr/bin/env python3
"""Run a redstone/fluid parity scenario on a real vanilla server and record, tick by tick,
the block states (and scheduled ticks) in the scenario's area.

usage: vanilla_run.py WORLD_DIR SCENARIO OUT_TXT [rcon_port] [rcon_password]

The server must be running on WORLD_DIR with enable-rcon=true, a flat world and
pause-when-empty-seconds=0. Each scenario uses its own `origin`, so one world serves many.
The output format matches the Flint side (`cargo test --release parity -- --ignored`).
"""
import os, select, socket, struct, sys, time, zlib

# ---------------------------------------------------------------- RCON

class Rcon:
    def __init__(self, port, password):
        self.s = socket.create_connection(("127.0.0.1", port))
        self.id = 0
        self.cmd(password, kind=3)

    def cmd(self, text, kind=2):
        # (DIM=fuzz:nether plays the random tests in another dimension: see odd_dims.py.)
        if kind == 2 and os.environ.get('DIM'):
            text = f'execute in {os.environ["DIM"]} run {text}'
        self.id += 1
        body = text.encode() + b"\0\0"
        self.s.sendall(struct.pack("<iii", len(body) + 8, self.id, kind) + body)
        answer = b""
        while True:
            n = struct.unpack("<i", self._read(4))[0]
            data = self._read(n)
            rid = struct.unpack("<i", data[:4])[0]
            if rid == -1:
                raise RuntimeError("rcon auth failed")
            if rid != self.id:
                continue  # (What was left of the answer before.)
            answer += data[8:-2]
            # Long answers come in pieces of 4096 (and vanilla hangs up when it is asked
            # again before the last one is sent).
            if n - 10 < 4096 or not select.select([self.s], [], [], 0.5)[0]:
                return answer.decode(errors="replace")

    def _read(self, n):
        b = b""
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c:
                raise RuntimeError("rcon closed")
            b += c
        return b

# ---------------------------------------------------------------- NBT and regions

def nbt(b, i, t):
    if t == 1: return struct.unpack_from(">b", b, i)[0], i + 1
    if t == 2: return struct.unpack_from(">h", b, i)[0], i + 2
    if t == 3: return struct.unpack_from(">i", b, i)[0], i + 4
    if t == 4: return struct.unpack_from(">q", b, i)[0], i + 8
    if t == 5: return struct.unpack_from(">f", b, i)[0], i + 4
    if t == 6: return struct.unpack_from(">d", b, i)[0], i + 8
    if t == 7:
        n = struct.unpack_from(">i", b, i)[0]; return b[i + 4:i + 4 + n], i + 4 + n
    if t == 8:
        n = struct.unpack_from(">H", b, i)[0]; return b[i + 2:i + 2 + n].decode("utf-8", "replace"), i + 2 + n
    if t == 9:
        et = b[i]; n = struct.unpack_from(">i", b, i + 1)[0]; i += 5; out = []
        for _ in range(n):
            v, i = nbt(b, i, et); out.append(v)
        return out, i
    if t == 10:
        out = {}
        while True:
            et = b[i]; i += 1
            if et == 0: return out, i
            n = struct.unpack_from(">H", b, i)[0]; k = b[i + 2:i + 2 + n].decode("utf-8", "replace"); i += 2 + n
            out[k], i = nbt(b, i, et)
    if t == 11:
        n = struct.unpack_from(">i", b, i)[0]; return list(struct.unpack_from(">%di" % n, b, i + 4)), i + 4 + 4 * n
    if t == 12:
        n = struct.unpack_from(">i", b, i)[0]; return list(struct.unpack_from(">%dq" % n, b, i + 4)), i + 4 + 8 * n
    raise ValueError(t)

def read_chunk(region_dir, cx, cz):
    path = os.path.join(region_dir, "r.%d.%d.mca" % (cx >> 5, cz >> 5))
    with open(path, "rb") as f:
        data = f.read()
    k = (cx & 31) + (cz & 31) * 32
    off = struct.unpack_from(">I", data, k * 4)[0]
    if off == 0:
        return None
    start = (off >> 8) * 4096
    n, comp = struct.unpack_from(">IB", data, start)
    raw = data[start + 5:start + 4 + n]
    if comp == 2:
        raw = zlib.decompress(raw)
    root, _ = nbt(raw, 3, 10)
    return root

def state_str(p):
    if isinstance(p, str):
        # 26.x palettes may hold "name[k=v,...]" strings.
        if "[" not in p:
            return p
        name, props = p[:-1].split("[", 1)
        kv = sorted(props.split(","))
        return name + "[" + ",".join(kv) + "]"
    if "" in p:
        return state_str(p[""])
    name = p.get("id") or p["Name"]
    props = p.get("properties") or p.get("Properties")
    if props:
        name += "[" + ",".join("%s=%s" % (k, props[k]) for k in sorted(props)) + "]"
    return name

class Chunk:
    def __init__(self, root):
        self.sections = {}
        for s in root.get("sections", []):
            bs = s.get("block_states")
            if bs is None:
                continue
            pal = [state_str(p) for p in bs["palette"]]
            self.sections[s["Y"]] = (pal, bs.get("data"))
        self.ticks = root.get("block_ticks", [])
        # Unchanged chunks are not saved again: delays are relative to the last save.
        self.saved_at = root.get("LastUpdate", 0)
        self.fluid_ticks = root.get("fluid_ticks", [])
        self.pistons = [b for b in root.get("block_entities", []) if b.get("id") == "minecraft:piston"]
        self.containers = [b for b in root.get("block_entities", []) if "Items" in b]

    def get(self, x, y, z):
        sec = self.sections.get(y >> 4)
        if sec is None:
            return "minecraft:air"
        pal, data = sec
        if data is None or len(pal) == 1:
            return pal[0]
        bits = max(4, (len(pal) - 1).bit_length())
        per = 64 // bits
        i = ((y & 15) << 8) | ((z & 15) << 4) | (x & 15)
        v = data[i // per] & ((1 << 64) - 1)
        return pal[(v >> ((i % per) * bits)) & ((1 << bits) - 1)]

# ---------------------------------------------------------------- scenario

def load_scenario(path):
    origin = (0, 0, 0); area = None; ops = []
    for line in open(path):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        w = line.split()
        if w[0] == "origin":
            origin = tuple(int(v) for v in w[1:4])
        elif w[0] == "area":
            area = [int(v) for v in w[1:7]]
        elif w[0] == "set":
            ops.append(("set", int(w[1]), int(w[2]), int(w[3]), w[4]))
        elif w[0] == "step":
            ops.append(("step", int(w[1])))
        else:
            raise ValueError(line)
    return origin, area, ops

def main():
    world, scen, out = sys.argv[1], sys.argv[2], sys.argv[3]
    port = int(sys.argv[4]) if len(sys.argv) > 4 else 25575
    pw = sys.argv[5] if len(sys.argv) > 5 else "parity"
    (ox, oy, oz), area, ops = load_scenario(scen)
    x0, y0, z0, x1, y1, z1 = area
    region = os.path.join(world, "dimensions", "minecraft", "overworld", "region")
    if not os.path.isdir(region):
        region = os.path.join(world, "region")
    r = Rcon(port, pw)
    # Flint's side reads the same variable: both worlds need the experiment, or neither.
    exp = os.environ.get("PARITY_EXPERIMENT")
    packs = r.cmd("datapack list enabled")
    on = [e for e in ("redstone_experiments", "minecart_improvements", "trade_rebalance") if e in packs]
    if on != ([exp] if exp else []):
        sys.exit("the vanilla world has the experiments %s, wanted %s" % (on, exp))
    cx0, cz0, cx1, cz1 = (ox + x0 - 16) >> 4, (oz + z0 - 16) >> 4, (ox + x1 + 16) >> 4, (oz + z1 + 16) >> 4
    r.cmd("forceload add %d %d %d %d" % (cx0 * 16, cz0 * 16, cx1 * 16 + 15, cz1 * 16 + 15))
    r.cmd("tick freeze")
    r.cmd("gamerule random_tick_speed 0")
    r.cmd("gamerule randomTickSpeed 0")
    time.sleep(0.5)
    lines = []
    tick = 0

    def gametime():
        return int(next(w for w in r.cmd("time query gametime").split() if w.isdigit()))

    keys = sorted({((ox + x) >> 4, (oz + z) >> 4) for x in range(x0, x1 + 1) for z in range(z0, z1 + 1)})

    def record():
        # Scheduling a tick does not mark a chunk for saving: touch a marker block at the
        # top of each chunk so every chunk is written (Flint does the same).
        for (cx, cz) in keys:
            r.cmd("setblock %d 319 %d %s" % (cx * 16, cz * 16, "stone" if tick % 2 == 0 else "air"))
        r.cmd("save-all flush")
        chunks = {}
        for x in range(x0, x1 + 1):
            for z in range(z0, z1 + 1):
                ax, az = ox + x, oz + z
                key = (ax >> 4, az >> 4)
                if key not in chunks:
                    chunks[key] = Chunk(read_chunk(region, *key))
                c = chunks[key]
                for y in range(y0, y1 + 1):
                    lines.append("%d %d %d %d %s" % (tick, ax, oy + y, az, c.get(ax, oy + y, az)))
        now = gametime()
        for c in chunks.values():
            for t in c.ticks:
                if ox + x0 <= t["x"] <= ox + x1 and oy + y0 <= t["y"] <= oy + y1 and oz + z0 <= t["z"] <= oz + z1:
                    delay = t["t"] + c.saved_at - now
                    if delay <= 0:
                        continue  # ran since the chunk was last saved
                    lines.append("%d T %d %d %d %s %d %d" % (tick, t["x"], t["y"], t["z"], t["i"], delay, t["p"]))
            for t in c.fluid_ticks:
                if ox + x0 <= t["x"] <= ox + x1 and oy + y0 <= t["y"] <= oy + y1 and oz + z0 <= t["z"] <= oz + z1:
                    delay = t["t"] + c.saved_at - now
                    if delay <= 0:
                        continue
                    lines.append("%d F %d %d %d %s %d" % (tick, t["x"], t["y"], t["z"], t["i"], delay))
            for b in c.containers:
                if ox + x0 <= b["x"] <= ox + x1 and oy + y0 <= b["y"] <= oy + y1 and oz + z0 <= b["z"] <= oz + z1:
                    for it in b["Items"]:
                        lines.append("%d I %d %d %d %d %s %d" % (tick, b["x"], b["y"], b["z"], it["Slot"], it["id"], it.get("count", 1)))
            for b in c.pistons:
                if ox + x0 <= b["x"] <= ox + x1 and oy + y0 <= b["y"] <= oy + y1 and oz + z0 <= b["z"] <= oz + z1:
                    lines.append("%d B %d %d %d %s %d %g %d %d" % (tick, b["x"], b["y"], b["z"], state_str(b["blockState"]), b["facing"], b["progress"], b["extending"], b["source"]))

    for op in ops:
        if op[0] == "set":
            _, x, y, z, st = op
            res = r.cmd("setblock %d %d %d %s" % (ox + x, oy + y, oz + z, st))
            if "Changed" not in res and "changed" not in res:
                print("setblock:", res, file=sys.stderr)
        else:
            record()
            for _ in range(op[1]):
                before = gametime()
                r.cmd("tick step 1")
                for _ in range(100):
                    time.sleep(0.03)
                    if gametime() > before:
                        break
                else:
                    raise RuntimeError("tick step did not run")
                tick += 1
                record()
    r.cmd("tick unfreeze")
    with open(out, "w") as f:
        f.write("\n".join(lines) + "\n")

if __name__ == "__main__":
    main()
