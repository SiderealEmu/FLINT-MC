# Java command test: an op bot and a regular bot type commands and check the replies and
# the packets they cause (command tree, tab completion, game mode, blocks, scoreboard,
# teams, titles, boss bars, /data storage, kick). Prints PASS/FAIL lines.
#
# The server runs in offline mode on a flat world, with ops.json naming CmdOp at level 4:
#   python3 tools/command_bot.py ops > <server folder>/ops.json
#   python3 tools/command_bot.py host port outdir
import sys, os, re, json, zlib, struct, hashlib, uuid, time
sys.path.insert(0, os.path.dirname(__file__))
import javabot
from javabot import vi, rvi, st, expect

# English text from Flint's vanilla cache (written at first start from Mojang's server jar)
LANG = json.load(open(os.environ.get('FLINT_LANG', os.path.join(os.path.dirname(__file__), '..', 'cache', 'vanilla-26.4.1', 'lang_en.json'))))

def offline_uuid(name):
    h = bytearray(hashlib.md5(b'OfflinePlayer:' + name.encode()).digest())
    h[6] = (h[6] & 0x0f) | 0x30
    h[8] = (h[8] & 0x3f) | 0x80
    return str(uuid.UUID(bytes=bytes(h)))

# ---- network NBT, enough for text components ----
def short_float(b):
    """A 32-bit float as Java writes it: 0.1, not 0.10000000149011612."""
    v = struct.unpack('>f', b)[0]
    return next((x for x in (float('%.*g' % (n, v)) for n in range(1, 10)) if struct.pack('>f', x) == b), v)


def nbt(b, i, t):
    if t == 1: return struct.unpack('>b', b[i:i+1])[0], i + 1
    if t == 2: return struct.unpack('>h', b[i:i+2])[0], i + 2
    if t == 3: return struct.unpack('>i', b[i:i+4])[0], i + 4
    if t == 4: return struct.unpack('>q', b[i:i+8])[0], i + 8
    if t == 5: return short_float(b[i:i+4]), i + 4
    if t == 6: return struct.unpack('>d', b[i:i+8])[0], i + 8
    if t == 8:
        n = struct.unpack('>H', b[i:i+2])[0]; return b[i+2:i+2+n].decode('utf-8', 'replace'), i + 2 + n
    if t == 7:
        n = struct.unpack('>i', b[i:i+4])[0]; return list(b[i+4:i+4+n]), i + 4 + n
    if t == 9:
        et = b[i]; n = struct.unpack('>i', b[i+1:i+5])[0]; i += 5; out = []
        for _ in range(n):
            v, i = nbt(b, i, et); out.append(v)
        return out, i
    if t == 10:
        out = {}
        while True:
            et = b[i]; i += 1
            if et == 0: return out, i
            k, i = nbt(b, i, 8); v, i = nbt(b, i, et); out[k] = v
    if t == 11:
        n = struct.unpack('>i', b[i:i+4])[0]; return list(struct.unpack(f'>{n}i', b[i+4:i+4+4*n])), i + 4 + 4 * n
    if t == 12:
        n = struct.unpack('>i', b[i:i+4])[0]; return list(struct.unpack(f'>{n}q', b[i+4:i+4+8*n])), i + 4 + 8 * n
    raise ValueError(f'nbt type {t}')

def text(b, i):
    """A text component at b[i:], rendered to plain English, and the index after it."""
    v, i = nbt(b, i + 1, b[i])
    return render(v), i

def render(c):
    if isinstance(c, str): return c
    if isinstance(c, list): return ''.join(render(x) for x in c)
    if not isinstance(c, dict): return str(c)
    s = ''
    if 'text' in c: s = c['text']
    elif '' in c: s = render(c[''])
    elif 'translate' in c:
        fmt = LANG.get(c['translate'], c.get('fallback', c['translate']))
        args = [render(a) for a in c.get('with', [])]
        out = ''; k = 0; j = 0
        while j < len(fmt):
            if fmt[j] == '%' and j + 1 < len(fmt):
                if fmt[j+1] == 's':
                    out += args[k] if k < len(args) else ''; k += 1; j += 2; continue
                if fmt[j+1] == '%':
                    out += '%'; j += 2; continue
                if fmt[j+1].isdigit() and fmt[j+2:j+4] == '$s':
                    n = int(fmt[j+1]) - 1; out += args[n] if n < len(args) else ''; j += 4; continue
            out += fmt[j]; j += 1
        s = out
    elif 'player' in c:
        # An object component (player head): vanilla's fallback text.
        p = c['player']
        name = p.get('name') if isinstance(p, dict) else p
        s = render(c['fallback']) if 'fallback' in c else (f'[{name} head]' if name else '[unknown player head]')
    return s + ''.join(render(x) for x in c.get('extra', []))

# How chat types show in English, by registry id (`minecraft:chat_type`, in id order).
CHAT_TYPES = ['<{0}> {1}', '* {0} {1}', '{0} whispers to you: {1}', 'You whisper to {2}: {1}', '[{0}] {1}', '{2} <{0}> {1}', '-> {2} <{0}> {1}']

def chat_type(b, i):
    """The chat type at b[i:], as a format for the sender, the content and the target, and the
    index after it: one of the registry, or one that is written out (what the chat shows, then
    what the narrator reads: a text or its key, which of the three it takes, and a style)."""
    ty, i = rvi(b, i)
    if ty: return CHAT_TYPES[ty - 1], i
    both = []
    for _ in range(2):
        n, i = rvi(b, i); key = b[i:i + n].decode(); i += n
        n, i = rvi(b, i); takes = []
        for _ in range(n):
            t, i = rvi(b, i); takes.append(['{0}', '{2}', '{1}'][t])
        style, i = nbt(b, i + 1, b[i])
        both.append(render({'translate': key, 'with': takes}))
    return both[0], i

def decorated(b, i, content):
    """The chat type, sender and target at b[i:], put around the content."""
    kind, i = chat_type(b, i)
    name, i = text(b, i)
    target = text(b, i + 1)[0] if b[i] else ''
    return kind.format(name, content, target)

def player_chat(b):
    """PLAYER_CHAT as the client shows it."""
    _, i = rvi(b, 0)
    _, i = rvi(b, i + 16)
    i += 257 if b[i] else 1
    n, i = rvi(b, i)
    body = b[i:i + n].decode('utf-8', 'replace'); i += n + 16
    seen, i = rvi(b, i)
    for _ in range(seen):
        ref, i = rvi(b, i)
        i += 256 if ref == 0 else 0
    if b[i]:
        body, i = text(b, i + 1)
    else:
        i += 1
    mask, i = rvi(b, i)
    if mask == 2:
        n, i = rvi(b, i); i += 8 * n
    return decorated(b, i, body)

class Bot(javabot.Client):
    def __init__(self, name, out):
        super().__init__(name, out)
        self.chat = []; self.pk = []; self.kicked = None

    def on_packet(self, pid, data):
        if self.state == 'play':
            self.pk.append((pid, data))
            if pid == 125:
                t, j = text(data, 0); self.chat.append(t)
            elif pid == 67:
                self.chat.append(player_chat(data))
            elif pid == 34:
                t, j = text(data, 0); self.chat.append(decorated(data, j, t))
            elif pid == 33:
                t, _ = text(data, 0); self.kicked = t
        super().on_packet(pid, data)

    def run(self, cmd, secs=0.5):
        self.chat.clear(); self.pk.clear()
        self.send(7, st(cmd))
        self.pump(secs)
        return self.chat

    def got(self, pid):
        return [d for p, d in self.pk if p == pid]

# A test data pack (a folder) and a zipped one, for the function checks.
PACK = {
    'pack.mcmeta': json.dumps({'pack': {'description': 'Flint test pack', 'min_format': 129, 'max_format': 129}}),
    'data/minecraft/tags/function/load.json': json.dumps({'values': ['flinttest:load']}),
    'data/minecraft/tags/function/tick.json': json.dumps({'values': ['flinttest:tick']}),
    'data/flinttest/function/load.mcfunction': 'scoreboard objectives add fn dummy\nscoreboard players set #loaded fn 1\n',
    'data/flinttest/function/tick.mcfunction': 'scoreboard players add #ticks fn 1\n',
    'data/flinttest/function/ret.mcfunction': '# returns early\nreturn 42\nscoreboard players set #unreachable fn 1\n',
    'data/flinttest/function/macro.mcfunction': '$scoreboard players set $(who) fn $(n)\n',
    'data/flinttest/function/rec.mcfunction': 'scoreboard players add #depth fn 1\nexecute if score #depth fn matches ..9999 run function flinttest:rec\n',
    'data/flinttest/function/cond.mcfunction': 'return 1\n',
    'data/flinttest/function/retrun.mcfunction': 'return run scoreboard players get #loaded fn\n',
    'data/flinttest/function/sched.mcfunction': 'scoreboard players set #sched fn 7\n',
    'data/flinttest/function/reward.mcfunction': 'scoreboard players set #reward fn 1\n',
    'data/flinttest/advancement/custom.json': json.dumps({
        'display': {'icon': {'id': 'minecraft:stone'}, 'title': 'Flint Test', 'description': 'Two steps',
                    'frame': 'goal', 'background': 'minecraft:gui/advancements/backgrounds/stone'},
        'criteria': {'a': {'trigger': 'minecraft:impossible'}, 'b': {'trigger': 'minecraft:impossible'}},
        'requirements': [['a'], ['b']],
        'rewards': {'experience': 7, 'function': 'flinttest:reward'}}),
}
ZPACK = {
    'pack.mcmeta': json.dumps({'pack': {'description': 'zipped', 'min_format': 129, 'max_format': 129}}),
    'data/ziptest/function/hello.mcfunction': 'scoreboard players set #zip fn 3\n',
}

def write_packs(world):
    import zipfile
    for name, body in PACK.items():
        path = os.path.join(world, 'datapacks', 'flinttest', name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        open(path, 'w').write(body)
    with zipfile.ZipFile(os.path.join(world, 'datapacks', 'ziptest.zip'), 'w', zipfile.ZIP_DEFLATED) as z:
        for name, body in ZPACK.items():
            z.writestr(name, body)

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid('CmdOp'), 'name': 'CmdOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
        return
    if sys.argv[1] == 'pack':
        write_packs(sys.argv[2])
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, {})
    op = Bot('CmdOp', f'{out}/CmdOp')
    for _ in range(80):
        op.pump(0.05)
        if op.pos and op.id: break
    trees = [d for p, d in op.pk if p == 17]
    levels = [d for p, d in op.pk if p == 35 and struct.unpack('>i', d[:4])[0] == op.id and 24 <= d[4] <= 28]
    expect(bool(trees), 'op receives the command tree')
    expect(levels and levels[-1][4] == 28, 'op is told permission level 4 (entity event 28)')
    op.pump(0.5)

    # Flat worlds spawn animals naturally (as vanilla does); the mob checks count summoned ones.
    op.run('gamerule spawn_mobs false')
    op.run('kill @e[type=!player]')
    op.pump(0.3)

    r = op.run('say hello there')
    expect('[CmdOp] hello there' in r, f'/say broadcasts ({r})')

    r = op.run('gamemode creative')
    ge = [d for d in op.got(40) if d[0] == 3]
    expect('Set own game mode to Creative Mode' in r and ge and struct.unpack('>f', ge[-1][1:5])[0] == 1.0, f'/gamemode creative changes game mode ({r})')

    y = int(op.pos[1]) - 1
    r = op.run(f'setblock 3 {y} 3 minecraft:gold_block')
    bu = [d for d in op.got(9) if javabot.unpos(struct.unpack('>q', d[:8])[0]) == (3, y, 3)]
    expect(f'Changed the block at 3, {y}, 3' in r and bu, f'/setblock changes the block ({r})')
    r = op.run(f'fill 4 {y} 4 6 {y} 6 minecraft:diamond_block')
    expect('Successfully filled 9 block(s)' in r, f'/fill reports 9 blocks ({r})')

    r = op.run('data merge storage flint:test {x: 1, list: [1, 2, 3]}')
    expect('Modified storage flint:test' in r, f'/data merge storage ({r})')
    r = op.run('data get storage flint:test')
    expect('Storage flint:test has the following contents: {x: 1, list: [1, 2, 3]}' in r, f'/data get storage pretty-prints like vanilla ({r})')

    r = op.run('scoreboard objectives add kills dummy "Kills"')
    expect('Created new objective [Kills]' in r, f'/scoreboard objectives add ({r})')
    r = op.run('scoreboard objectives setdisplay sidebar kills')
    expect(op.got(109) and op.got(101), 'setdisplay sends the objective and the display slot')
    r = op.run('scoreboard players set CmdOp kills 5')
    sc = op.got(113)
    expect('Set [Kills] for CmdOp to 5' in r and sc, f'/scoreboard players set sends the score ({r})')
    r = op.run('scoreboard players add CmdOp kills 2')
    expect('Added 2 to [Kills] for CmdOp (now 7)' in r, f'/scoreboard players add ({r})')
    r = op.run('scoreboard players operation CmdOp kills *= CmdOp kills')
    expect(any('49' in x for x in r) or op.run('scoreboard players get CmdOp kills') == ['CmdOp has 49 [Kills]'], 'scoreboard operation multiplies')

    r = op.run('team add red')
    expect('Created team [red]' in r and op.got(112), f'/team add sends the team ({r})')
    r = op.run('team join red')
    expect('Added 1 entity to team [red]' in r or 'Added CmdOp to team [red]' in r, f'/team join ({r})')

    r = op.run('title CmdOp title {"text":"Hi"}')
    expect(op.got(117), f'/title sends the title ({r})')

    r = op.run('bossbar add flint:bar "Bar"')
    expect('Created custom bossbar [Bar]' in r, f'/bossbar add ({r})')
    r = op.run('bossbar set flint:bar players CmdOp')
    expect(op.got(10), f'/bossbar set players shows the bar ({r})')

    r = op.run('gamerule keep_inventory true')
    expect(any('keep_inventory' in x and 'true' in x for x in r), f'/gamerule sets a rule ({r})')

    op.send(15, vi(7) + st('/scoreboard players get Cm'))
    op.pk.clear(); op.pump(0.5)
    sug = op.got(16)
    ok = False
    if sug:
        d = sug[-1]; tr, j = rvi(d, 0); s0, j = rvi(d, j); ln, j = rvi(d, j); n, j = rvi(d, j)
        names = []
        for _ in range(n):
            k, j = rvi(d, j); names.append(d[j:j+k].decode()); j += k
            if d[j]: _, j = text(d, j + 1)
            else: j += 1
        ok = tr == 7 and names == ['CmdOp'] and s0 == 24 and ln == 2
    expect(ok, 'tab completion suggests player names')

    r = op.run('worldborder set 100')
    expect('Set the world border to 100.0 block(s) wide' in r and op.got(93), f'/worldborder set sends the size ({r})')
    r = op.run('worldborder add 20 2s')
    expect('Growing the world border to 120.0 block(s) wide over 2.00 second(s)' in r and op.got(92), f'/worldborder add moves the border ({r})')
    r = op.run('worldborder center 10 20')  # vec2 centers whole numbers like vanilla
    expect('Set the center of the world border to 10.50, 20.50' in r and op.got(91), f'/worldborder center ({r})')
    op.pump(2.0)
    r = op.run('worldborder get')
    expect('The world border is currently 120 block(s) wide' in r, f'the border finishes growing ({r})')
    r = op.run('time set 1000')
    expect('Set minecraft:overworld to 1000 tick(s)' in r and op.got(116), f'/time set sends the time ({r})')
    r = op.run('time query minecraft:day')
    expect(any(x.startswith('Timeline minecraft:day is at 10') for x in r), f'/time query a timeline ({r})')
    r = op.run('weather rain')
    expect('Set the weather to rain' in r and op.got(40), f'/weather rain starts rain ({r})')

    r = op.run('damage CmdOp 2')
    expect(any('Target is invulnerable to the given damage type' in x for x in r), f'/damage cannot hurt a creative player ({r})')
    r = op.run('damage CmdOp 2 minecraft:out_of_world')
    # (Ten ticks later a full stomach has healed some of it.)
    hp = [struct.unpack('>f', d[:4])[0] for d in op.got(107)]
    expect('Applied 2.0 damage to CmdOp' in r and 18.0 in hp, f'/damage out_of_world hurts ({r}, {hp})')
    op.run('clear CmdOp'); op.run('give CmdOp diamond_sword')
    r = op.run('enchant CmdOp sharpness 3')
    expect("Applied enchantment Sharpness III to CmdOp's item" in r, f'/enchant ({r})')
    r = op.run('enchant CmdOp sharpness 2')
    expect('Diamond Sword cannot support that enchantment' in r, f'/enchant refuses a second sharpness ({r})')
    r = op.run('rotate CmdOp 90 10')
    tp = op.got(75)
    rot = struct.unpack('>f?f?', tp[-1])[::2] if tp else None
    expect('Rotated CmdOp' in r and rot == (90.0, 10.0), f'/rotate turns the player ({r}, {rot})')
    r = op.run('spreadplayers 0 0 1 5 false CmdOp')
    expect('Spread 1 entity/entities around 0.5, 0.5 with an average distance of 0.00 block(s) apart' in r and op.pos and abs(op.pos[0] - 0.5) <= 5.5, f'/spreadplayers ({r}, {op.pos})')
    r = op.run(f'spawnpoint CmdOp 5 {y + 1} 5')
    expect(f'Set spawn point to 5, {y + 1}, 5 [0.0, 0.0] in minecraft:overworld for CmdOp' in r, f'/spawnpoint ({r})')
    op.run('kill CmdOp')
    op.send(12, vi(0)); op.pump(1.0)
    expect(op.pos and abs(op.pos[0] - 5.5) < 0.01 and abs(op.pos[2] - 5.5) < 0.01, f'respawns at the spawn point ({op.pos})')

    # Functions and data packs (the server's world has the packs from `command_bot.py pack`).
    r = op.run('scoreboard players get #loaded fn')
    expect('#loaded has 1 [fn]' in r, f'#minecraft:load ran the load function ({r})')
    t1 = list(op.run('scoreboard players get #ticks fn')); op.pump(0.5); t2 = list(op.run('scoreboard players get #ticks fn'))
    num = lambda r: int(r[0].split(' has ')[1].split(' ')[0]) if r and ' has ' in r[0] else -1
    expect(num(t2) > num(t1) > 0, f'#minecraft:tick runs every tick ({t1}, {t2})')
    r = op.run('function flinttest:ret')
    expect('Running function flinttest:ret' in r and 'Function flinttest:ret returned 42' in r, f'/function and return ({r})')
    r = op.run('scoreboard players get #unreachable fn')
    expect(any("Can't get value of" in x for x in r), f'return stops the function ({r})')
    op.run('function flinttest:macro {who:"#m",n:5}')
    r = op.run('scoreboard players get #m fn')
    expect('#m has 5 [fn]' in r, f'macro arguments ({r})')
    r = op.run('function flinttest:macro')
    expect(any('Missing arguments to function flinttest:macro' in x for x in r), f'macros need arguments ({r})')
    op.run('function flinttest:rec', 1.0)
    r = op.run('scoreboard players get #depth fn')
    expect('#depth has 10000 [fn]' in r, f'10000 nested function calls ({r})')
    r = op.run('execute if function flinttest:cond run say cond passed')
    expect('[CmdOp] cond passed' in r, f'execute if function ({r})')
    op.run('execute store result score #r fn run function flinttest:retrun')
    r = op.run('scoreboard players get #r fn')
    expect('#r has 1 [fn]' in r, f'return run hands back a result ({r})')
    r = op.run('schedule function flinttest:sched 2t', 0.6)
    expect(any(x.startswith("Scheduled function 'flinttest:sched' in 2 tick(s) at gametime") for x in r), f'/schedule ({r})')
    r = op.run('scoreboard players get #sched fn')
    expect('#sched has 7 [fn]' in r, f'the scheduled function ran ({r})')
    r = op.run('datapack list enabled')
    expect('There are 3 data pack(s) enabled: [vanilla (built-in)], [file/flinttest (world)], [file/ziptest.zip (world)]' in r, f'/datapack list ({r})')
    op.run('function ziptest:hello')
    r = op.run('scoreboard players get #zip fn')
    expect('#zip has 3 [fn]' in r, f'functions load from zipped packs ({r})')
    r = op.run('datapack disable "file/ziptest.zip"')
    expect('Disabling data pack [file/ziptest.zip (world)]' in r, f'/datapack disable ({r})')
    r = op.run('function ziptest:hello')
    expect(any("Unknown function 'ziptest:hello'" in x for x in r), f'a disabled pack has no functions ({r})')
    r = op.run('datapack enable "file/ziptest.zip"')
    expect('Enabling data pack [file/ziptest.zip (world)]' in r, f'/datapack enable ({r})')
    r = op.run('reload')
    expect('Reloading!' in r, f'/reload ({r})')

    # Mobs as command targets.
    r = op.run(f'summon pig 3 {y + 1} 3')
    expect('Summoned new Pig' in r, f'/summon ({r})')
    r = op.run(f'summon minecraft:pig 4 {y + 1} 4 {{CustomName:"Bob",Tags:["t1"],NoAI:1b}}')
    expect('Summoned new Bob' in r, f'/summon with data ({r})')
    r = op.run('say @e[type=pig]')
    expect(any('Pig, Bob' in x for x in r), f'@e[type=pig] lists mobs in order ({r})')
    r = op.run('data get entity @e[tag=t1,limit=1] NoAI')
    expect('Bob has the following entity data: 1b' in r, f'/data get entity on a mob ({r})')
    r = op.run(f'tp @e[name=Bob] 6 {y + 1} 6')
    expect(f'Teleported Bob to 6.500000, {y + 1}.000000, 6.500000' in r, f'/tp a mob, centred like vanilla ({r})')
    r = op.run('data get entity @e[name=Bob,limit=1] Pos[0]')
    expect('Bob has the following entity data: 6.5d' in r, f'the mob moved ({r})')
    r = op.run('effect give @e[name=Bob] speed 10 1')
    expect('Applied 1 effect(s) to Bob' in r, f'/effect on a mob (vanilla prints the effect count) ({r})')
    # /ride and `execute on` relations.
    r = op.run('ride CmdOp mount @e[name=Bob,limit=1]')
    expect('CmdOp started riding Bob' in r, f'/ride mount ({r})')
    r = op.run('execute as CmdOp on vehicle if entity @s[name=Bob]')
    expect(any(x.startswith('Test passed') for x in r), f'execute on vehicle ({r})')
    r = op.run('execute as @e[name=Bob] on passengers if entity @s[type=player]')
    expect(any(x.startswith('Test passed') for x in r), f'execute on passengers ({r})')
    r = op.run('ride @e[name=Bob,limit=1] mount CmdOp')
    expect(any("Players can't be ridden" in x for x in r), f'/ride refuses players as vehicles ({r})')
    r = op.run('ride CmdOp dismount')
    expect('CmdOp stopped riding Bob' in r, f'/ride dismount ({r})')
    r = op.run('ride CmdOp dismount')
    expect(any('CmdOp is not riding any vehicle' in x for x in r), f'/ride dismount when not riding ({r})')
    r = op.run('tag @e[type=pig] add pigs')
    expect("Added tag 'pigs' to 2 entities" in r, f'/tag on mobs ({r})')
    op.run('team add pigteam')
    r = op.run('team join pigteam @e[name=Bob]')
    expect('Added Bob to team [pigteam]' in r, f'/team join a mob ({r})')
    r = op.run('execute if entity @e[team=pigteam,type=pig]')
    expect(any(x.startswith('Test passed') for x in r), f'team= matches the mob ({r})')
    r = op.run('damage @e[name=Bob,limit=1] 2')
    expect('Applied 2.0 damage to Bob' in r, f'/damage a mob ({r})')
    r = op.run('data get entity @e[name=Bob,limit=1] Health')
    expect('Bob has the following entity data: 8.0f' in r, f'the mob lost health ({r})')
    r = op.run('data merge entity @e[name=Bob,limit=1] {CustomName:"Rob"}')
    expect(any('Modified entity data of' in x for x in r), f'/data merge entity on a mob ({r})')
    r = op.run('execute if entity @e[name=Rob]')
    expect(any(x.startswith('Test passed') for x in r), f'the merged name shows ({r})')
    r = op.run('kill @e[type=pig]')
    expect('Killed 2 entities' in r, f'/kill mobs ({r})')
    r = op.run('execute if entity @e[type=pig]', 0.8)
    expect('Test failed' in r, f'killed mobs are gone ({r})')
    r = op.run(f'summon item 3 {y + 1} 3')
    expect('Summoned new Air' in r, f'/summon item with no item, like vanilla ({r})')
    r = op.run(f'summon item 3 {y + 1} 3 {{Item:{{id:"minecraft:stone",count:3}}}}')
    expect('Summoned new Stone' in r, f'/summon item ({r})')
    op.run('kill @e[type=item]')
    op.run('team remove pigteam')

    r = op.run('particle minecraft:flame ~ ~1 ~ 0.5 0.5 0.5 0.1 10')
    expect('Displaying particle minecraft:flame' in r and op.got(49), f'/particle sends particles ({r})')
    r = op.run('particle dust{color:[1.0,0.0,0.0],scale:1.5} ~ ~1 ~ 0 0 0 0 5 force')
    expect('Displaying particle minecraft:dust' in r and op.got(49), f'/particle with options ({r})')
    r = op.run('particle block{block_state:{id:"minecraft:oak_stairs",properties:{facing:"east"}}} ~ ~1 ~')
    expect('Displaying particle minecraft:block' in r, f'/particle with a block state ({r})')
    r = op.run('particle item{item:{id:"minecraft:diamond",count:2}} ~ ~1 ~')
    expect('Displaying particle minecraft:item' in r, f'/particle with an item ({r})')
    r = op.run('particle dust ~ ~ ~')
    expect(any("Can't parse particle options: No key scale in MapLike[{}]; No key color" in x for x in r), f'/particle checks options ({r})')
    r = op.run('particle minecraft:nope')
    expect(any("Unknown particle 'minecraft:nope'" in x for x in r), f'/particle unknown type ({r})')
    r = op.run('particle flame 1000 100 1000')
    expect('The particle was not visible for anybody' in r, f'/particle out of range ({r})')

    def gametime():
        r = op.run('time query gametime', 0.3)
        return int(next(x for x in r if x.startswith('The game time is')).split()[-2])
    r = op.run('tick query')
    expect('The game is running normally' in r and any(x.startswith('Target tick rate: 20.0 per second.') for x in r) and any(x.startswith('Percentiles: P50: ') and x.endswith('Sample: 100') for x in r), f'/tick query ({r})')
    r = op.run('tick step')
    expect('Unable to step the game - the game must be frozen first' in r, f'/tick step needs a frozen game ({r})')
    r = op.run('tick freeze')
    expect('The game is frozen' in r and op.got(131), f'/tick freeze ({r})')
    t0 = gametime(); op.pump(0.5); t1 = gametime()
    expect(t0 == t1, f'a frozen game keeps its game time ({t0}, {t1})')
    r = list(op.run('tick step 5', 0.8))
    stepped = op.got(132)
    t2 = gametime()
    expect('Stepping 5 tick(s)' in r and stepped and t2 == t1 + 5, f'/tick step 5 ({r}, {t1} -> {t2})')
    r = op.run('tick unfreeze')
    expect('The game is running normally' in r, f'/tick unfreeze ({r})')
    r = op.run('tick rate 40')
    expect('Set the target tick rate to 40.0 per second' in r and op.got(131), f'/tick rate ({r})')
    t0 = gametime(); op.pump(1.0); t1 = gametime()
    expect(t1 - t0 >= 30, f'ticks run faster at rate 40 ({t1 - t0} ticks in about 1 s)')
    op.run('tick rate 20')
    t0 = gametime()
    r = list(op.run('tick sprint 400', 1.5))
    t1 = gametime()
    expect('The game is sprinting' in r and any('Sprint completed with' in x for x in r) and t1 - t0 >= 400, f'/tick sprint ({r}, {t1 - t0} ticks)')

    r = op.run('attribute CmdOp minecraft:max_health get')
    expect('The value of attribute Max Health for entity CmdOp is 20.0' in r, f'/attribute get ({r})')
    r = list(op.run('attribute CmdOp scale base set 2'))
    expect('The base value for attribute Scale for entity CmdOp set to 2.0' in r and op.got(135), f'/attribute base set ({r})')
    r = op.run('attribute CmdOp scale get')
    expect('The value of attribute Scale for entity CmdOp is 2.0' in r, f'the new base value counts ({r})')
    r = op.run('attribute CmdOp scale base reset')
    expect('The base value for attribute Scale for entity CmdOp reset to default 1.0' in r, f'/attribute base reset ({r})')
    r = op.run('attribute CmdOp movement_speed modifier add flint:fast 0.5 add_multiplied_base')
    expect('Added modifier flint:fast to attribute Speed for entity CmdOp' in r, f'/attribute modifier add ({r})')
    r = op.run('attribute CmdOp movement_speed get')
    expect(any(x.startswith('The value of attribute Speed for entity CmdOp is 0.15') for x in r), f'the modifier counts ({r})')
    r = op.run('attribute CmdOp movement_speed modifier add flint:fast 1 add_value')
    expect(any('Modifier flint:fast is already present on attribute Speed for entity CmdOp' in x for x in r), f'/attribute refuses a second modifier with the same id ({r})')
    r = op.run('attribute CmdOp movement_speed modifier value get flint:fast')
    expect('The value of modifier flint:fast on attribute Speed for entity CmdOp is 0.5' in r, f'/attribute modifier value get ({r})')
    r = op.run('attribute CmdOp movement_speed modifier remove flint:fast')
    expect('Removed modifier flint:fast from attribute Speed for entity CmdOp' in r, f'/attribute modifier remove ({r})')
    op.run(f'summon pig 3 {y + 1} 3')
    r = op.run('attribute @e[type=pig,limit=1] luck get')
    expect(any('Entity Pig has no attribute Luck' in x for x in r), f'/attribute on a mob without it ({r})')
    r = op.run('attribute @e[type=pig,limit=1] max_health base set 30')
    expect('The base value for attribute Max Health for entity Pig set to 30.0' in r, f'/attribute on a mob ({r})')

    # /item (26.x: replace puts each item once, fill cycles, override empties the rest).
    r = list(op.run('item replace entity CmdOp armor.head with minecraft:diamond_helmet'))
    expect('Replaced 1 slot(s) on CmdOp with [Diamond Helmet]' in r, f'/item replace on a player ({r})')
    r = list(op.run('item replace entity CmdOp armor.feet with minecraft:stone'))
    expect(any('No targets accepted item 1 minecraft:stone into the specified slots' in x for x in r), f'armor slots refuse other items ({r})')
    r = list(op.run('item replace entity CmdOp armor.body with minecraft:stone'))
    expect(any('No targets accepted item 1 minecraft:stone into the specified slots' in x for x in r), f'a slot that takes horse armour ({r})')
    r = list(op.run('item replace entity CmdOp hotbar.1 with minecraft:ender_pearl 20'))
    expect(any('minecraft:ender_pearl can only stack up to 16' in x for x in r), f'/item refuses oversized stacks ({r})')
    r = list(op.run('item replace entity CmdOp hotbar.0 with minecraft:stone 5'))
    r2 = op.run('execute if items entity CmdOp hotbar.0 minecraft:stone')
    expect('Replaced 1 slot(s) on CmdOp with [Stone]' in r and any('5' in x for x in r2 if x.startswith('Test passed')), f'/item puts the stack in the hotbar ({r}, {r2})')
    cy = y + 1
    op.run(f'setblock 12 {cy} 12 minecraft:chest')
    r = list(op.run(f'item replace block 12 {cy} 12 container.* with minecraft:dirt'))
    expect(f'Replaced 1 slot(s) at 12, {cy}, 12 with [Dirt]' in r, f'/item replace fills one slot with one item ({r})')
    r = list(op.run(f'item fill block 12 {cy} 12 container.* with minecraft:dirt'))
    expect(f'Replaced 27 slot(s) at 12, {cy}, 12 with [Dirt]' in r, f'/item fill fills every slot ({r})')
    r = list(op.run(f'item modify block 12 {cy} 12 container.0 {{type:"set_count",count:3}}'))
    r2 = op.run(f'data get block 12 {cy} 12 Items[0].count')
    expect(f'Modified 1 slot(s) at 12, {cy}, 12' in r and any(x.endswith('3') for x in r2), f'/item modify applies the item modifier ({r}, {r2})')
    r = list(op.run(f'item replace entity CmdOp hotbar.2 from block 12 {cy} 12 container.0'))
    r2 = op.run('execute if items entity CmdOp hotbar.2 minecraft:dirt')
    expect('Replaced 1 slot(s) on CmdOp' in r and any('3' in x for x in r2 if x.startswith('Test passed')), f'/item replace from a container ({r}, {r2})')
    r = list(op.run(f'item replace entity CmdOp hotbar.0 from block 12 {cy} 12 container.30'))
    expect(any('The source does not have slot container.30' in x for x in r), f'/item replace needs source items ({r})')
    r = list(op.run(f'item override entity CmdOp hotbar.0 from block 12 {cy} 12 container.30'))
    r2 = op.run('execute if items entity CmdOp hotbar.0 minecraft:stone')
    expect('Replaced 1 slot(s) on CmdOp' in r and not any(x.startswith('Test passed') for x in r2), f'/item override empties slots without items ({r}, {r2})')
    r = list(op.run(f'item replace block 3 {y} 3 container.0 with minecraft:stone'))
    expect(any(f'Target position 3, {y}, 3 is not a container' in x for x in r), f'/item on a block without items ({r})')
    r = list(op.run('item fill entity CmdOp [{type:"slot_range",slots:"hotbar.3"},{type:"slot_range",slots:"hotbar.4"}] with minecraft:stone'))
    expect('Replaced 2 slot(s) on CmdOp with [Stone]' in r, f'/item with an inline group slot source ({r})')
    r = list(op.run('item replace entity CmdOp {type:"empty"} with minecraft:stone'))
    expect(any('The target does not have the specified slots' in x for x in r), f'an inline slot source without slots ({r})')
    r = list(op.run('item replace entity @e[type=pig,limit=1] armor.head with minecraft:carved_pumpkin'))
    r2 = op.run('execute if items entity @e[type=pig,limit=1] armor.head minecraft:carved_pumpkin')
    expect('Replaced 1 slot(s) on Pig with [Carved Pumpkin]' in r and any(x.startswith('Test passed') for x in r2), f'/item on a mob ({r}, {r2})')
    op.run('kill @e[type=pig]')

    # /loot
    dia = '{pools:[{rolls:1,entries:[{type:"minecraft:item",name:"minecraft:diamond",modifier:{type:"minecraft:set_count",count:3}}]}]}'
    r = list(op.run(f'loot replace entity CmdOp hotbar.5 loot {dia}'))
    r2 = list(op.run('execute if items entity CmdOp hotbar.5 minecraft:diamond'))
    expect('Dropped 3 [Diamond]' in r and any('3' in x for x in r2 if x.startswith('Test passed')), f'/loot replace entity from an inline table ({r}, {r2})')
    r = list(op.run('loot give CmdOp loot minecraft:nope'))
    expect(any("Can't find element 'minecraft:nope' in registry 'minecraft:loot_table'" in x for x in r), f'/loot with an unknown table ({r})')
    op.run(f'setblock 15 {cy} 15 minecraft:chest')
    r = list(op.run(f'loot insert 15 {cy} 15 loot {dia}'))
    r2 = list(op.run(f'data get block 15 {cy} 15 Items[0].count'))
    expect('Dropped 3 [Diamond]' in r and any(x.endswith('3') for x in r2), f'/loot insert ({r}, {r2})')
    r = list(op.run(f'loot replace block 15 {cy} 15 container.5 2 loot {dia}'))
    expect('Dropped 2 items' in r, f'/loot replace block with a count empties the extra slots ({r})')
    r = list(op.run(f'loot insert 3 {y} 3 loot {dia}'))
    expect(any(f'Target position 3, {y}, 3 is not a container' in x for x in r), f'/loot insert into a block without items ({r})')
    op.run(f'setblock 14 {cy} 14 minecraft:stone')
    r = list(op.run(f'loot give CmdOp mine 14 {cy} 14'))
    expect('Dropped 1 [Cobblestone] from loot table minecraft:blocks/stone' in r, f'/loot mine ({r})')
    r = list(op.run(f'loot give CmdOp mine 14 {cy} 14 minecraft:diamond_pickaxe[enchantments={{silk_touch:1}}]'))
    expect('Dropped 1 [Stone] from loot table minecraft:blocks/stone' in r, f'/loot mine with a silk touch tool ({r})')
    r = list(op.run(f'loot spawn 14 {cy + 1} 14 mine 3 {y} 3'))
    expect('Dropped 1 [Block of Gold] from loot table minecraft:blocks/gold_block' in r, f'/loot spawn ({r})')
    op.run(f'summon minecraft:chicken 16 {cy} 16 {{NoAI:1b}}')
    r = list(op.run('loot spawn ~ ~ ~ kill @e[type=chicken,limit=1]'))
    expect(any('from loot table minecraft:entities/chicken' in x for x in r), f'/loot kill ({r})')
    op.run('kill @e[type=chicken]')
    r = list(op.run('loot give CmdOp kill CmdOp'))
    expect(any('Dropped 0 items from loot table minecraft:entities/player' in x for x in r), f'the loot table of players is empty ({r})')
    r = list(op.run('loot give CmdOp fish minecraft:gameplay/fishing ~ ~ ~'))
    # Fishing junk can be 10 ink sacs.
    expect(any(re.match(r'Dropped (1|10) \[', x) for x in r), f'/loot fish ({r})')
    op.run('kill @e[type=item]')

    # /recipe
    op.run('recipe take CmdOp *')
    r = list(op.run('recipe give CmdOp minecraft:oak_planks'))
    expect('Unlocked 1 recipe(s) for CmdOp' in r and op.got(76), f'/recipe give ({r})')
    r = list(op.run('recipe give CmdOp minecraft:oak_planks'))
    expect(any('No new recipes were learned' in x for x in r), f'/recipe give of a known recipe ({r})')
    r = list(op.run('recipe take CmdOp minecraft:oak_planks'))
    expect('Took 1 recipe(s) from CmdOp' in r and op.got(77), f'/recipe take sends recipe_book_remove ({r})')
    r = list(op.run('recipe give CmdOp minecraft:repair_item'))
    expect(any("Can't find element 'minecraft:repair_item' of type 'minecraft:recipe'" in x for x in r), f'special recipes cannot be learned ({r})')
    r = list(op.run('recipe give CmdOp *', 1.0))
    expect('Unlocked 1798 recipe(s) for CmdOp' in r, f'/recipe give * learns every vanilla learnable recipe ({r})')

    # /forceload
    ow = 'minecraft:overworld'
    r = list(op.run('forceload add 0 0'))
    expect(f'Marked chunk [0, 0] in {ow} to be force loaded' in r, f'/forceload add ({r})')
    r = list(op.run('forceload add 0 0 40 20'))
    expect(f'Marked 5 chunks in {ow} from [0, 0] to [2, 1] to be force loaded' in r, f'/forceload add an area ({r})')
    r = list(op.run('forceload add 0 0'))
    expect(any('No chunks were marked for force loading' in x for x in r), f'/forceload add twice ({r})')
    r = list(op.run('forceload query 5 5'))
    expect(f'Chunk at [0, 0] in {ow} is marked for force loading' in r, f'/forceload query a chunk ({r})')
    r = list(op.run('forceload query 100 100'))
    expect(any(f'Chunk at [6, 6] in {ow} is not marked for force loading' in x for x in r), f'/forceload query an unmarked chunk ({r})')
    r = list(op.run('forceload query'))
    expect(f'6 force loaded chunks were found in {ow} at: [0, 0], [1, 0], [2, 0], [0, 1], [1, 1], [2, 1]' in r, f'/forceload query lists chunks in vanilla order ({r})')
    r = list(op.run('forceload add 0 0 1000 1000'))
    expect(any('Too many chunks in the specified area (maximum 256, but specified 3969)' in x for x in r), f'/forceload limit ({r})')
    r = list(op.run('forceload remove 16 0'))
    expect(f'Unmarked chunk [1, 0] in {ow} for force loading' in r, f'/forceload remove ({r})')
    op.run('save-all')
    r = list(op.run('forceload remove all'))
    r2 = list(op.run('forceload query'))
    expect(f'Unmarked all force loaded chunks in {ow}' in r and any(f'No force loaded chunks were found in {ow}' in x for x in r2), f'/forceload remove all ({r}, {r2})')

    # /spectate
    r = list(op.run(f'spectate CmdOp'))
    expect(any('Cannot spectate yourself' in x for x in r), f'/spectate yourself ({r})')
    op.run(f'summon minecraft:chicken 20 {cy} 20 {{NoAI:1b}}')
    r = list(op.run('spectate @e[type=chicken,limit=1]'))
    expect(any('CmdOp is not in spectator mode' in x for x in r), f'/spectate needs spectator mode ({r})')
    op.run('gamemode spectator')
    r = list(op.run('spectate @e[type=chicken,limit=1]', 0.8))
    cam = op.got(96)
    expect('Now spectating Chicken' in r and cam and javabot.rvi(cam[-1], 0)[0] != op.id, f'/spectate starts spectating ({r}, {cam})')
    op.run(f'tp @e[type=chicken] 24 {cy} 20', 0.5)
    r = list(op.run('data get entity CmdOp Pos[0]'))
    expect(any('24.5d' in x for x in r), f'a spectator follows the camera ({r})')
    r = list(op.run('spectate', 0.8))
    cam = op.got(96)
    expect('No longer spectating an entity' in r and cam and javabot.rvi(cam[-1], 0)[0] == op.id, f'/spectate with no target stops ({r}, {cam})')
    op.run('spectate @e[type=chicken,limit=1]')
    op.pk.clear(); op.sneak(True); op.pump(0.5); op.sneak(False)
    cam = op.got(96)
    expect(cam and javabot.rvi(cam[-1], 0)[0] == op.id, f'sneaking stops spectating ({cam})')
    op.run('spectate @e[type=chicken,limit=1]')
    op.run('gamemode creative', 0.8)
    cam = op.got(96)
    expect(cam and javabot.rvi(cam[-1], 0)[0] == op.id, f'leaving spectator mode stops spectating ({cam})')
    op.run('kill @e[type=chicken]')

    # /place
    r = list(op.run(f'place feature minecraft:oak 40 {cy} 40', 0.8))
    r2 = list(op.run(f'execute if block 40 {cy} 40 minecraft:oak_log'))
    expect(f'Placed "minecraft:oak" at 40, {cy}, 40' in r and 'Test passed' in r2, f'/place feature grows a tree ({r}, {r2})')
    r = list(op.run(f'place feature {{type:"minecraft:simple_block",to_place:{{id:"minecraft:diamond_block"}}}} 44 {cy} 40'))
    r2 = list(op.run(f'execute if block 44 {cy} 40 minecraft:diamond_block'))
    expect(f'Placed feature at 44, {cy}, 40' in r and 'Test passed' in r2, f'/place feature with an inline feature ({r}, {r2})')
    r = list(op.run('place feature minecraft:no_such_tree'))
    expect(any("Can't find element 'minecraft:no_such_tree' in registry 'minecraft:worldgen/feature'" in x for x in r), f'/place feature with an unknown feature ({r})')
    r = list(op.run('place feature minecraft:oak 46 318 40'))
    expect(any('Failed to place feature' in x for x in r), f'/place feature that cannot grow ({r})')
    r = list(op.run(f'place template minecraft:igloo/top 50 {cy} 50', 0.8))
    r2 = list(op.run(f'execute if block 52 {cy} 50 minecraft:snow_block'))
    expect(f'Loaded template "minecraft:igloo/top" at 50, {cy}, 50' in r and 'Test passed' in r2, f'/place template ({r}, {r2})')
    op.run(f'place template minecraft:igloo/top 60 {cy} 50 clockwise_90', 0.8)
    r2 = list(op.run(f'execute if block 60 {cy} 52 minecraft:snow_block'))
    expect('Test passed' in r2, f'/place template rotated ({r2})')
    r = list(op.run('place template minecraft:nothing_here'))
    expect(any('There is no template with ID "minecraft:nothing_here"' in x for x in r), f'/place template with an unknown template ({r})')
    r = list(op.run('place structure minecraft:no_such_structure'))
    expect(any("Can't find element 'minecraft:no_such_structure' of type 'minecraft:worldgen/structure'" in x for x in r), f'/place structure with an unknown structure ({r})')
    r = list(op.run('place feature minecraft:oak 100000 70 100000'))
    expect(any('That position is not loaded' in x for x in r), f'/place in unloaded chunks ({r})')
    r = list(op.run('place jigsaw minecraft:no_such_pool minecraft:street 3'))
    expect(any("Can't find element 'minecraft:no_such_pool' of type 'minecraft:worldgen/template_pool'" in x for x in r), f'/place jigsaw with an unknown pool ({r})')
    r = list(op.run('place jigsaw minecraft:village/plains/town_centers minecraft:no_such_jigsaw 3'))
    expect('Failed to generate jigsaw' in r, f'/place jigsaw with no such start jigsaw ({r})')

    # /locate
    r = list(op.run('locate biome minecraft:plains'))
    expect(any(x.startswith('The nearest minecraft:plains is at [') and x.endswith('(0 blocks away)') for x in r), f'/locate biome in a superflat world ({r})')
    r = list(op.run('locate biome #minecraft:is_ocean'))
    expect(any('Could not find a biome of type "#minecraft:is_ocean" within a reasonable distance' in x for x in r), f'/locate biome not found ({r})')
    r = list(op.run('locate biome minecraft:nope'))
    expect(any("Can't find element 'minecraft:nope' of type 'minecraft:worldgen/biome'" in x for x in r) and any(x.endswith('craft:nope<--[HERE]') for x in r), f'/locate biome with an unknown biome fails while parsing ({r})')
    op.run(f'setblock 30 {cy} 9 minecraft:bell')
    r = list(op.run('execute positioned 30 70 1 run locate poi minecraft:meeting'))
    expect(f'The nearest minecraft:meeting is at [30, ~, 9] (8 blocks away)' in r, f'/locate poi ({r})')
    r = list(op.run('execute positioned 30 70 1 run locate poi #minecraft:village'))
    expect(f'The nearest #minecraft:village (minecraft:meeting) is at [30, ~, 9] (8 blocks away)' in r, f'/locate poi with a tag ({r})')
    r = list(op.run('locate poi minecraft:lodestone'))
    expect(any('Could not find a point of interest of type "minecraft:lodestone" within a reasonable distance' in x for x in r), f'/locate poi not found ({r})')
    r = list(op.run('locate structure #minecraft:village'))
    expect(any('Could not find a structure of type "#minecraft:village" nearby' in x for x in r), f'/locate structure in a superflat world ({r})')

    # /fillbiome
    r = list(op.run(f'fillbiome 0 {y - 2} 0 3 {y} 3 minecraft:desert', 0.8))
    bio = op.got(14)
    expect(f'48 biome entry/entries set between 0, {y - 2}, 0 and 3, {y}, 3' in r and bio, f'/fillbiome sets biomes and sends them ({r}, {len(bio)})')
    r = list(op.run(f'execute if biome 2 {y} 2 minecraft:desert'))
    expect('Test passed' in r, f'/fillbiome changed the biome ({r})')
    r = list(op.run(f'fillbiome 0 {y - 2} 0 3 {y} 3 minecraft:desert'))
    expect(any('No biome entries were changed' in x for x in r), f'/fillbiome with nothing to change ({r})')
    r = list(op.run(f'fillbiome 0 {y - 2} 0 5 {y} 5 minecraft:snowy_plains replace minecraft:plains'))
    expect(f'60 biome entry/entries set between 0, {y - 2}, 0 and 5, {y}, 5' in r, f'/fillbiome replace ({r})')
    r = list(op.run('fillbiome 0 -64 0 100 319 100 minecraft:desert'))
    expect(any('Too many blocks in the specified volume (maximum 32768, but specified 3917184)' in x for x in r), f'/fillbiome volume limit ({r})')

    # /advancement (mining a stone for /loot above gave this one already)
    op.run('advancement revoke CmdOp only minecraft:story/mine_stone')
    r = list(op.run('advancement grant CmdOp only minecraft:story/mine_stone get_stone'))
    adv = op.got(134)
    expect("Granted criterion 'get_stone' of advancement [Stone Age] to CmdOp" in r and 'CmdOp has made the advancement [Stone Age]' in r and adv,
           f'/advancement grant a criterion announces it and sends progress ({r}, {len(adv)})')
    r = list(op.run('execute if entity @s[advancements={minecraft:story/mine_stone=true}]'))
    expect('Test passed. Count: 1' in r, f'advancements= selector sees the grant ({r})')
    r = list(op.run('advancement grant CmdOp only minecraft:story/mine_stone'))
    expect(any("Couldn't grant advancement [Stone Age] to CmdOp as they already have it" in x for x in r), f'/advancement grant twice fails ({r})')
    r = list(op.run('advancement grant CmdOp only minecraft:story/root nope'))
    expect(any("does not contain the criterion 'nope'" in x for x in r), f'/advancement with an unknown criterion ({r})')
    r = list(op.run('advancement grant CmdOp until minecraft:story/iron_tools'))
    expect('Granted 5 advancements to CmdOp' in r and "CmdOp has made the advancement [Isn't It Iron Pick?]" in r, f'/advancement grant until grants the parents ({r})')
    op.run('experience set CmdOp 0 levels'); op.run('experience set CmdOp 0 points')
    r = list(op.run('advancement grant CmdOp only flinttest:custom a'))
    r2 = list(op.run('execute if entity @s[advancements={flinttest:custom=false}]'))
    expect("Granted criterion 'a' of advancement [Flint Test] to CmdOp" in r and 'Test passed. Count: 1' in r2, f'a data pack advancement needs every requirement ({r}, {r2})')
    r = list(op.run('advancement grant CmdOp only flinttest:custom b'))
    r2 = list(op.run('scoreboard players get #reward fn'))
    r3 = list(op.run('experience query CmdOp levels'))
    expect('CmdOp has reached the goal [Flint Test]' in r and '#reward has 1 [fn]' in r2 and 'CmdOp has 1 experience levels' in r3,
           f'finishing an advancement gives its rewards ({r}, {r2}, {r3})')
    r = list(op.run('advancement revoke CmdOp everything'))
    expect(any(x.startswith('Revoked ') and x.endswith(' advancements from CmdOp') for x in r), f'/advancement revoke everything ({r})')
    r = list(op.run('execute if entity @s[advancements={minecraft:story/mine_stone=false}]'))
    expect('Test passed. Count: 1' in r, f'revoke everything cleared the progress ({r})')

    # /stopwatch
    r = list(op.run('stopwatch create lap'))
    r2 = list(op.run('stopwatch create lap'))
    expect("Created stopwatch 'minecraft:lap'" in r and any("Stopwatch 'minecraft:lap' already exists" in x for x in r2), f'/stopwatch create ({r}, {r2})')
    r = list(op.run('stopwatch query lap'))
    expect(any(re.fullmatch(r"Stopwatch 'minecraft:lap' has run for \d+\.\d+(E-\d+)?s", x) for x in r), f'/stopwatch query ({r})')
    r = list(op.run('execute if stopwatch lap 0..'))
    r2 = list(op.run('execute if stopwatch nope 0..'))
    expect('Test passed' in r and any("Stopwatch 'minecraft:nope' does not exist" in x for x in r2), f'execute if stopwatch ({r}, {r2})')
    r = list(op.run('stopwatch restart lap'))
    r2 = list(op.run('stopwatch remove lap'))
    r3 = list(op.run('stopwatch remove lap'))
    expect("Restarted stopwatch 'minecraft:lap'" in r and "Removed stopwatch 'minecraft:lap'" in r2 and any('does not exist' in x for x in r3), f'/stopwatch restart and remove ({r}, {r2}, {r3})')

    # /swing and /dialog
    r = list(op.run('swing CmdOp mainhand stab 20'))
    sw = op.got(124)
    expect('Made CmdOp swing an arm' in r and sw and sw[-1].endswith(bytes([0, 2, 20])), f'/swing sends the animation to the player too ({r}, {sw})')
    r = list(op.run('swing @e[type=item]'))
    expect(any('No living entities were found to swing' in x for x in r) or any('No entity was found' in x for x in r), f'/swing without living targets ({r})')
    list(op.run('execute at CmdOp run summon pig ~2 ~ ~ {NoAI:1b,Tags:["swinging"]}'))
    r = list(op.run('swing @e[tag=swinging] offhand whack 9'))
    sw = op.got(124)
    expect('Made Pig swing an arm' in r and sw and sw[-1].endswith(bytes([1, 1, 9])), f'/swing shows a mob swing ({r}, {sw})')
    list(op.run('kill @e[tag=swinging]'))
    r = list(op.run('dialog show CmdOp minecraft:server_links'))
    dl = op.got(144)
    expect('Displayed dialog to CmdOp' in r and dl and dl[-1] == bytes([3]), f'/dialog show a registered dialog ({r}, {dl})')
    r = list(op.run('dialog show CmdOp {type:"minecraft:notice",title:"Hi"}'))
    dl = op.got(144)
    expect('Displayed dialog to CmdOp' in r and dl and dl[-1][0] == 0, f'/dialog show an inline dialog ({r}, {dl})')
    r = list(op.run('dialog show CmdOp {type:"minecraft:notice"}'))
    expect(any('Failed to parse structure: No key title in MapLike[{type:"minecraft:notice"}]' in x for x in r), f'/dialog checks inline dialogs ({r})')
    r = list(op.run('dialog show CmdOp minecraft:nope'))
    expect(any("Can't find element 'minecraft:nope' in registry 'minecraft:dialog'" in x for x in r), f'/dialog with an unknown dialog ({r})')
    r = list(op.run('dialog clear CmdOp'))
    expect('Cleared dialog for CmdOp' in r and op.got(143), f'/dialog clear ({r})')

    # /posteffect (Java packet 84 lists the shader ids).
    r = list(op.run('posteffect list CmdOp'))
    expect('Player CmdOp does not have any post effects' in r, f'/posteffect list with none ({r})')
    r = list(op.run('posteffect add CmdOp creeper'))
    pe = op.got(84)
    expect('Added post effect minecraft:creeper to CmdOp' in r and pe and pe[-1] == b'\x01\x11minecraft:creeper', f'/posteffect add ({r}, {pe})')
    r = list(op.run('posteffect add CmdOp minecraft:creeper'))
    expect(any('Player already has the specified post effect' in x for x in r), f'/posteffect add twice fails ({r})')
    r = list(op.run('posteffect list CmdOp'))
    expect('Player CmdOp has 1 post effect(s): minecraft:creeper' in r, f'/posteffect list ({r})')
    r = list(op.run('posteffect remove CmdOp spider'))
    expect(any('Player does not have the specified post effect' in x for x in r), f'/posteffect remove a missing effect ({r})')
    r = list(op.run('posteffect clear CmdOp'))
    pe = op.got(84)
    expect('Removed all post effects from CmdOp' in r and pe and pe[-1] == b'\x00', f'/posteffect clear ({r}, {pe})')

    # Predicates (26.x condition codecs) and /compute (number providers).
    r = list(op.run('compute default integer {type:"minecraft:pow",base:{type:"minecraft:constant",value:2},exponent:{type:"minecraft:constant",value:10}}'))
    expect('Number provider returned value 1024' in r, f'/compute integer ({r})')
    r = list(op.run('compute default float {type:"minecraft:constant",value:0.1} 3'))
    expect('Number provider returned value 0.1 (rounded to 0)' in r, f'/compute float with a scale ({r})')
    r = list(op.run('compute default integer {type:"minecraft:div",left:1,right:0}'))
    expect('Number provider returned an invalid value (/ by zero)' in r, f'/compute invalid value ({r})')
    r = list(op.run('compute default integer minecraft:cooking/time_coal'))
    expect('minecraft:cooking/time_coal returned value 1600' in r, f'/compute registry entry ({r})')
    r = list(op.run('compute default float {type:"minecraft:enchantment_level",amount:3}'))
    expect(any('Argument validation failed' in x for x in r), f'/compute validates the context ({r})')
    r = list(op.run('execute if predicate {type:"minecraft:random_chance",chance:1}'))
    expect('Test passed' in r, f'execute if predicate inline ({r})')
    r = list(op.run('execute if predicate minecraft:nope'))
    expect(any("Can't find element 'minecraft:nope' in registry 'minecraft:predicate'" in x for x in r), f'execute if predicate unknown id ({r})')
    r = list(op.run('execute if predicate {type:"minecraft:nope"}'))
    expect(any('Failed to parse structure: Unknown registry key in ResourceKey[minecraft:root / minecraft:loot_condition_type]: minecraft:nope' in x for x in r), f'execute if predicate bad type ({r})')
    r = list(op.run('execute as CmdOp if predicate {type:"minecraft:entity_properties",entity:"this",predicate:{"minecraft:entity_type":"minecraft:player"}}'))
    expect('Test passed' in r, f'entity_properties predicate ({r})')
    r = list(op.run('execute as CmdOp if predicate {type:"minecraft:entity_properties",entity:"this",predicate:{"minecraft:entity_type":"#minecraft:undead"}}'))
    expect(r == [], f'a failing forked condition is silent ({r})')
    r = list(op.run('execute if entity @a[predicate=!minecraft:tool/can_shear]'))
    expect('Test passed. Count: 1' in r, f'selector predicate (negated) ({r})')
    r = list(op.run('execute if entity @a[predicate=minecraft:nope]'))
    expect('Test failed' in r, f'selector with an unknown predicate ({r})')

    # /debug, /perf, /jfr and /fetchprofile.
    r = list(op.run('debug stop'))
    expect(any("The tick profiler hasn't started" in x for x in r), f'/debug stop when idle ({r})')
    r = list(op.run('debug start'))
    expect('Started tick profiling' in r, f'/debug start ({r})')
    r = list(op.run('debug start'))
    expect(any('The tick profiler is already started' in x for x in r), f'/debug start twice ({r})')
    r = list(op.run('debug stop', 1.0))
    expect(any(re.fullmatch(r'Stopped tick profiling after \d+\.\d\d second\(s\) and \d+ tick\(s\) \(\d+\.\d\d tick\(s\) per second\)', x) for x in r), f'/debug stop ({r})')
    r = list(op.run('debug function flinttest:ret'))
    expect(any(re.fullmatch(r"Traced 2 command\(s\) from function 'flinttest:ret' to output file debug-trace-\d{4}-\d\d-\d\d_\d\d\.\d\d\.\d\d\.txt", x) for x in r), f'/debug function ({r})')
    r = list(op.run('perf stop'))
    expect(any("The performance profiler hasn't started" in x for x in r), f'/perf stop when idle ({r})')
    r = list(op.run('jfr stop'))
    expect(any('Failed to dump JFR recording: Not currently profiling' in x for x in r), f'/jfr stop when idle ({r})')
    r = list(op.run('jfr start'))
    expect('JFR profiling started' in r, f'/jfr start ({r})')
    r = list(op.run('jfr stop'))
    expect(any(x.startswith('JFR profiling stopped and dumped to debug/server-') for x in r), f'/jfr stop ({r})')
    r = list(op.run('fetchprofile entity CmdOp'))
    expect('Resolved profile for entity CmdOp: [Copy Component] [Give Item] [Summon Mannequin] [Copy [CmdOp head]]' in r, f'/fetchprofile entity ({r})')
    r = list(op.run('fetchprofile name a b', 1.0))
    expect('Failed to resolve profile for name a b' in r, f'/fetchprofile with an invalid name ({r})')

    r = op.run(f'tp CmdOp 8 {y + 1} 8', 0.8)
    expect(any('Teleported CmdOp' in x for x in r) and op.pos and abs(op.pos[0] - 8.5) < 0.01, f'/tp moves the player ({r}, {op.pos})')

    user = Bot('CmdUser', f'{out}/CmdUser')
    for _ in range(80):
        user.pump(0.05)
        if user.pos and user.id: break
    utrees = [d for p, d in user.pk if p == 17]
    expect(utrees and trees and len(utrees[-1]) < len(trees[-1]), 'a regular player gets a smaller command tree')
    r = user.run('gamemode creative')
    expect(any('Unknown or incomplete command' in x for x in r), f'a regular player cannot use /gamemode ({r})')
    r = user.run('trigger nothing')
    expect(any('Unknown scoreboard objective' in x for x in r), f'/trigger is open to everyone ({r})')

    # The locator bar and /waypoint: CmdUser shows on CmdOp's bar.
    op.run('tp CmdUser ~5 ~ ~', 0.8)
    wp = op.got(142)
    user.pump(0.3)  # accept the teleport
    # (Who is there already is only told to move: that message names no icon.)
    expect(wp and wp[0][0] == 0 and b'default' in wp[0] and wp[-1][0] in (0, 2), f'a nearby player shows on the locator bar ({wp})')
    r = list(op.run('waypoint list'))
    expect(any(x.startswith('2 waypoint(s) in minecraft:overworld: ') and 'CmdUser' in x for x in r), f'/waypoint list ({r})')
    r = list(op.run('waypoint modify CmdUser color red', 0.8))
    wp = op.got(142)
    expect('Waypoint color is now red' in r and len(wp) >= 2 and wp[0][0] == 1 and wp[-1][0] == 0 and b'\x01\xff\x55\x55' in wp[-1],
           f'/waypoint modify color untracks, then tracks with the colour ({r}, {wp})')
    r = list(op.run('waypoint modify CmdUser style set minecraft:bowtie', 0.8))
    expect('Waypoint style changed' in r and any(b'bowtie' in d for d in op.got(142)), f'/waypoint modify style ({r})')
    r = list(op.run('waypoint modify @e[type=item,limit=1] color reset'))
    expect(any('No entity was found' in x or 'Selected entity is not a waypoint' in x for x in r), f'/waypoint needs a living target ({r})')
    op.run('gamerule locator_bar false', 0.8)
    expect(any(d[0] == 1 for d in op.got(142)), 'turning the locator bar off untracks everyone')
    op.run('gamerule locator_bar true')

    op.run('kick CmdUser Bye')
    try:
        user.pump(0.6)
    except (EOFError, OSError):
        pass
    expect(user.kicked is not None and 'Bye' in user.kicked, f'/kick disconnects with the reason ({user.kicked})')

    r = op.run('list')
    expect(any('There are 1 of a max of' in x and 'CmdOp' in x for x in r), f'/list ({r})')

if __name__ == '__main__':
    main()
