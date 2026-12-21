# Java plugin test: two bots play on a server running the showcase plugin
# (plugin-sdk/examples/showcase) and check that what it does reaches them: welcome message
# and title, its commands in the command tree, replies, tab completion, the chat filter,
# protected gold blocks, no TNT, timers, saved data, /plugins and reload.
# With the warden plugin (plugin-sdk/examples/warden) in plugins/ as well, it also checks
# the world side of the API: refused logins, mobs, rich items, containers, explosions,
# water that will not flow over gold, the plugin's store and messages between plugins.
#
# The server runs in offline mode on a flat creative world with the plugin in plugins/ and
# ops.json naming PlugOp at level 4:
#   python3 tools/plugin_bot.py ops > <server folder>/ops.json
#   python3 tools/plugin_bot.py host port outdir <server folder>
import sys, os, json, struct, time
sys.path.insert(0, os.path.dirname(__file__))
import javabot
from javabot import vi, rvi, st
from command_bot import Bot, offline_uuid, text

RESULTS = []

def expect(cond, what):
    RESULTS.append(bool(cond))
    return javabot.expect(cond, what)

def join(name, out):
    b = Bot(name, f'{out}/{name}')
    for _ in range(80):
        b.pump(0.05)
        if b.pos and b.id: break
    b.pump(0.6)
    return b

def suggestions(bot, line, tr=9):
    bot.pk.clear()
    bot.send(15, vi(tr) + st(line))
    bot.pump(0.5)
    sug = bot.got(16)
    if not sug: return None
    d = sug[-1]; t, j = rvi(d, 0); start, j = rvi(d, j); ln, j = rvi(d, j); n, j = rvi(d, j)
    names = []
    for _ in range(n):
        k, j = rvi(d, j); names.append(d[j:j+k].decode()); j += k
        if d[j]: _, j = text(d, j + 1)
        else: j += 1
    return start, names

def bars(bot):
    """Action bar lines since the last clear."""
    return [text(d, 0)[0] for p, d in bot.pk if p == 125 and d[-1] == 1]

def wait(bot, what, secs=3.0):
    """Pump until a chat line holding `what` arrives (a bot that was not listening for a
    while has a backlog to read first)."""
    end = time.time() + secs
    while time.time() < end and not any(what in c for c in bot.chat):
        bot.pump(0.1)
    return any(what in c for c in bot.chat)

def passed(bot, test):
    r = bot.run('execute ' + test)
    return any('Test passed' in x for x in r)

def warden(op, user, out, folder):
    """The warden plugin (plugin-sdk/examples/warden): entities, blocks changing by
    themselves, explosions, rich items, containers, effects, storage, plugin messages."""
    op.run('kill @e[type=!player]')
    op.run('tp PlugOp 40.5 ~ 40.5', 0.5)
    x, fy, z = 40, int(round(op.pos[1])), 40   # feet level; the ground block is fy - 1
    gy = fy - 1

    # Logins a plugin refuses, with its reason.
    griefer = Bot('Griefer7', f'{out}/Griefer7')
    try:
        for _ in range(40):
            griefer.pump(0.05)
            if griefer.kicked: break
    except (EOFError, OSError):
        pass
    expect(griefer.kicked and 'does not let griefers in' in griefer.kicked and griefer.id is None, f'a plugin refuses a login with its reason ({griefer.kicked})')
    try: griefer.sock.close()
    except OSError: pass

    # Any command a player types can be stopped, vanilla ones too.
    user.pump(0.5); user.chat.clear()
    r = list(op.run('me sells spam'))
    user.pump(0.3)
    expect(any('frowns at spam' in c for c in r) and not any('sells spam' in c for c in user.chat), f'a plugin stops a vanilla command (op {r}, user {user.chat})')
    user.chat.clear()
    op.run('me waves')
    expect(wait(user, 'PlugOp waves'), f'other commands still run ({user.chat})')

    # Storage: a home, kept in the plugin's own store.
    r = op.run('sethome')
    expect(any('Home set' in c for c in r), f'/sethome saves to the plugin store ({r})')
    op.run(f'tp PlugOp 60.5 {fy + 8} 60.5', 0.4)
    r = op.run('home', 0.8)
    expect(any('Welcome home' in c for c in r) and abs(op.pos[0] - 40.5) < 1 and abs(op.pos[2] - 40.5) < 1, f'/home teleports back ({r}, {op.pos})')
    expect(any(n == 'minecraft:entity.enderman.teleport' for n, *_ in op.sounds), f'the plugin plays a sound ({[n for n, *_ in op.sounds][-3:]})')

    # Entities: spawn one with data, find it, protect it, remove it.
    r = list(op.run('pet minecraft:cow', 0.8))
    expect(any('Spawned minecraft:cow #' in c for c in r) and any(e[0] == 'add_entity' for e in op.events), f'/pet spawns a mob ({r})')
    expect(passed(op, 'if entity @e[type=cow,name="PlugOp\'s pet"]'), 'the mob carries the name the plugin gave it')
    r = list(op.run('nearby'))
    expect(any('minecraft:cow' in c for c in r), f'the plugin lists nearby entities ({r})')
    op.run('damage @e[type=cow,name="PlugOp\'s pet",limit=1] 6 minecraft:player_attack by PlugOp', 0.6)
    hurt_bar = bars(op)
    r = list(op.run('data get entity @e[type=cow,name="PlugOp\'s pet",limit=1] Health'))
    expect(any('10.0f' in c for c in r) and any('Pets cannot be hurt' in b for b in hurt_bar), f'a plugin cancels damage to a mob ({r}, {hurt_bar})')
    r = list(op.run('summon minecraft:creeper'))
    expect(passed(op, 'unless entity @e[type=creeper]'), f'a plugin stops a mob from spawning ({r})')
    op.run(f'summon minecraft:zombie {x + 3} {fy} {z} {{NoAI:1b,CustomName:"Target"}}', 0.4)
    op.run('damage @e[type=zombie,name=Target,limit=1] 100 minecraft:player_attack by PlugOp', 1.0)
    bounty = [c for c in op.chat if 'Bounty for the zombie' in c]
    expect(bounty and passed(op, 'if entity @e[type=item,nbt={Item:{id:"minecraft:emerald"}}]'), f'a mob death reaches the plugin, which drops an item ({op.chat})')
    r = list(op.run('unpet', 0.6))
    expect(any('Sent 1 pet(s) away' in c for c in r) and passed(op, 'unless entity @e[type=cow,name="PlugOp\'s pet"]'), f'the plugin removes an entity ({r})')
    op.run('kill @e[type=!player]')

    # Items with a name, lore, enchantments and the plugin's own data.
    op.run('clear')
    r = list(op.run('excalibur', 0.8))
    expect(any('Excalibur: sharpness 5, 1 line(s) of lore' in c and 'warden:1b' in c for c in r), f'a rich item goes in and reads back ({r})')
    r = list(op.run('data get entity PlugOp Inventory[0].components'))
    line = ''.join(r)
    expect('Excalibur' in line and 'minecraft:sharpness' in line and 'Forged by a plugin' in line and 'warden' in line, f'the game holds the item as vanilla data ({r})')

    # Health, food, effects and experience.
    r = list(op.run('heal', 0.8))
    expect(any('Healed to 20 with 1 effect(s), level 1' in c for c in r), f'/heal sets health, effects and experience ({r})')
    r = list(op.run('effect clear PlugOp minecraft:regeneration'))
    expect(any('Removed' in c and 'effect' in c for c in r), f'the effect is a real one ({r})')
    op.run('xp set PlugOp 0 levels'); op.run('xp set PlugOp 0 points')

    # Containers.
    op.run(f'setblock {x} {gy} {z} minecraft:chest')
    r = list(op.run('fill-chest', 0.8))
    expect(any('holds 6 item(s)' in c for c in r), f'the plugin fills a container ({r})')
    r = list(op.run(f'data get block {x} {gy} {z} Items'))
    expect(''.join(r).count('minecraft:emerald') == 3, f'the chest holds the items ({r})')
    op.run(f'setblock {x} {gy} {z} minecraft:grass_block')

    # World facts and plugin-to-plugin messages.
    r = list(op.run('report'))
    line = ''.join(r)
    expect('for Java 26.4.1 and Bedrock' in line and 'biome minecraft:' in line and f'top y={gy}' in line and 'plugins: showcase,warden' in line and 'keep_inventory=false' in line, f'/report reads the server and the world ({r})')
    user.chat.clear()
    r = list(op.run('ping-plugins', 0.8))
    expect(wait(user, 'Pong from showcase to warden (PlugOp)'), f'plugins send each other messages ({r}, {user.chat})')

    # Sounds, particles and lightning the plugin makes.
    op.events.clear()
    r = list(op.run('zap', 0.8))
    expect(any('Zap!' in c for c in r) and any(e[0] == 'add_entity' for e in op.events), f'/zap strikes lightning ({r})')

    # Explosions: the plugin's own breaks nothing; TNT explodes but keeps the blocks.
    op.run('boom', 0.8)
    expect(passed(op, f'if block {x} {gy} {z + 4} minecraft:grass_block'), 'an explosion made by the plugin leaves blocks alone')
    op.run(f'summon minecraft:tnt {x + 8}.5 {fy} {z}.5 {{fuse:8}}', 1.6)
    expect(passed(op, f'if block {x + 8} {gy} {z} minecraft:grass_block') and passed(op, 'unless entity @e[type=tnt]'), 'TNT goes off without breaking blocks')

    # Blocks changing by themselves: water does not flow over gold.
    wx = x + 28
    op.run(f'fill {wx - 1} {gy} {z} {wx - 1} {gy} {z} minecraft:gold_block')
    op.run(f'setblock {wx} {fy} {z} minecraft:water', 2.5)
    expect(passed(op, f'if block {wx - 1} {fy} {z} minecraft:air') and passed(op, f'if block {wx + 1} {fy} {z} minecraft:water'), 'water flows, but not over the gold block')
    op.run(f'fill {wx - 8} {fy} {z - 8} {wx + 8} {fy} {z + 8} minecraft:air')
    op.run(f'setblock {wx - 1} {gy} {z} minecraft:grass_block')
    r = list(op.run('counters'))
    expect(any('fluid=' in c and 'spawns=' in c for c in r), f'the plugin heard about block changes ({r})')

    # What players do: dropping, picking up, sneaking, swapping hands.
    op.run('kill @e[type=item]')
    op.run('clear')
    op.run('item replace entity PlugOp hotbar.0 with minecraft:bedrock', 0.3)
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.pk.clear()
    op.drop_one(); op.pump(0.5)
    drop_bar = bars(op)
    expect(any('Bedrock stays with you' in b for b in drop_bar), f'a plugin stops an item being dropped ({drop_bar})')
    expect(passed(op, 'if items entity PlugOp hotbar.0 minecraft:bedrock') and passed(op, 'unless entity @e[type=item]'), 'the item stays in the inventory')
    op.run('item replace entity PlugOp hotbar.0 with minecraft:dirt', 0.3)
    op.drop_one(); op.pump(0.5)
    expect(passed(op, 'if entity @e[type=item,nbt={Item:{id:"minecraft:dirt"}}]'), 'other items still drop')
    op.run('kill @e[type=item]')
    op.run('clear')
    op.run(f'summon minecraft:item {x}.5 {fy} {z}.5 {{Item:{{id:"minecraft:barrier",count:1}},PickupDelay:0}}', 1.5)
    expect(passed(op, 'if entity @e[type=item]'), 'a plugin stops an item being picked up')
    op.run('kill @e[type=item]')
    op.pk.clear()
    op.sneak(True); op.pump(0.4)
    sneak_bar = bars(op)
    op.sneak(False); op.pump(0.2)
    expect(any('Sneaking' in b for b in sneak_bar), f'the plugin hears about sneaking ({sneak_bar})')
    op.run('item replace entity PlugOp hotbar.0 with minecraft:stick', 0.3)
    op.chat.clear()
    op.send(41, vi(8) + javabot.pos_long(0, 0, 0) + bytes([0]) + vi(0)); op.pump(0.5)
    menu = [c for c in op.chat if 'Warden menu' in c]
    expect(menu and passed(op, 'if items entity PlugOp hotbar.0 minecraft:stick') and passed(op, 'unless items entity PlugOp weapon.offhand *'), f'swapping hands opens the plugin menu instead ({menu})')

    # Game modes: only operators may spectate.
    user.pump(0.5); user.chat.clear()
    op.run('gamemode spectator PlugUser', 0.5)
    expect(wait(user, 'Only operators may spectate') and passed(op, 'unless entity @a[name=PlugUser,gamemode=spectator]'), f'a plugin refuses a game mode change ({user.chat})')
    op.run('gamemode spectator PlugOp', 0.4)
    expect(passed(op, 'if entity @a[name=PlugOp,gamemode=spectator]'), 'an operator may spectate')
    op.run('gamemode creative PlugOp', 0.4)
    op.run('home', 0.6)

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid('PlugOp'), 'name': 'PlugOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
        return
    host, port, out, folder = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
    javabot.setup(host, port, out, {})
    joins_file = os.path.join(folder, 'plugins', 'showcase', 'joins.txt')
    joins_before = int(open(joins_file).read().strip() or 0) if os.path.exists(joins_file) else 0

    op = join('PlugOp', out)
    welcome = [c for c in op.chat if 'Welcome, PlugOp!' in c]
    expect(welcome and 'Java Edition' in welcome[0], f'the plugin welcomes a Java player ({op.chat})')
    titles = [d for p, d in op.pk if p == 117]
    expect(titles and 'Hi PlugOp' in text(titles[-1], 0)[0], 'the welcome title shows')
    trees = [d for p, d in op.pk if p == 17]
    tree = trees[-1] if trees else b''
    expect(all(st(n) in tree for n in ['hello', 'spawn', 'kit', 'later', 'where', 'whereami', 'setblock-here', 'plugins']), 'plugin commands are in the command tree')

    r = op.run('hello')
    expect('Hello, PlugOp!' in ''.join(r), f'/hello replies ({r})')
    r = op.run('hello Steve')
    expect('Hello, Steve!' in ''.join(r), f'/hello takes an argument ({r})')

    user = join('PlugUser', out)
    expect(any('Welcome, PlugUser!' in c for c in user.chat), f'a second player is welcomed ({user.chat})')
    utree = ([d for p, d in user.pk if p == 17] or [b''])[-1]
    expect(st('hello') in utree and st('setblock-here') not in utree, 'a regular player sees the open commands but not the operator one')
    r = user.run('setblock-here minecraft:stone')
    expect(any('Unknown or incomplete command' in x for x in r), f'a regular player cannot use the operator command ({r})')

    s = suggestions(op, '/hello Plug')
    expect(s and s[0] == 7 and s[1] == ['PlugOp', 'PlugUser'], f'tab completion asks the plugin ({s})')
    s = suggestions(op, '/plugins ')
    expect(s and s[1] == ['list', 'reload'], f'/plugins completes its subcommands ({s})')

    r = op.run('where')
    expect(any(x.startswith('You are at ') and 'Creative' in x for x in r), f'/where reads the player ({r})')
    r = op.run('whereami')
    expect(any(x.startswith('You are at ') for x in r), f'aliases work ({r})')

    op.chat.clear(); user.chat.clear()
    op.send(9, st('oh darn it'))
    op.pump(0.5); user.pump(0.2)
    expect(any('<PlugOp> oh d*rn it' in c for c in user.chat), f'the plugin rewrites chat ({user.chat})')
    op.chat.clear(); user.chat.clear()
    op.send(9, st('!just me'))
    op.pump(0.5); user.pump(0.2)
    expect(any('(only you can see this) just me' in c for c in op.chat) and not any('just me' in c for c in user.chat), f'the plugin keeps a message private (op {op.chat}, user {user.chat})')

    r = op.run('kit', 0.8)
    expect(any('You now have 3 diamonds' in x for x in r), f'/kit gives items ({r})')
    slots = [d for p, d in op.pk if p == 21]
    expect(len(slots) >= 2, f'/kit updates inventory slots ({len(slots)})')

    r = op.run('later', 1.2)
    expect(any('See you in half a second' in x for x in r) and any('Later!' in x for x in r), f'a plugin timer fires ({r})')

    # Protected gold block: break it in creative, the server puts it back.
    y = int(op.pos[1]) - 1
    op.run(f'setblock 4 {y} 4 minecraft:gold_block')
    op.pk.clear()
    op.dig(4, y, 4)
    op.pump(0.6)
    back = [d for d in op.got(9) if javabot.unpos(struct.unpack('>q', d[:8])[0]) == (4, y, 4)]
    bar = [text(d, 0)[0] for p, d in op.pk if p == 125 and d[-1] == 1]
    expect(back and any('Gold blocks are protected' in b for b in bar), f'breaking a gold block is cancelled (updates {len(back)}, action bar {bar})')
    r = op.run(f'execute if block 4 {y} 4 minecraft:gold_block')
    expect(any('Test passed' in x for x in r), f'the gold block is still there ({r})')
    op.run(f'setblock 5 {y} 5 minecraft:stone')
    op.pk.clear()
    op.dig(5, y, 5)
    op.pump(0.6)
    r = op.run(f'execute if block 5 {y} 5 minecraft:air')
    expect(any('Test passed' in x for x in r), f'other blocks still break ({r})')

    # No TNT: placing it is cancelled and the item stays.
    op.run('clear')
    op.run('give PlugOp minecraft:tnt')
    op.pump(0.3)
    op.chat.clear()
    op.use_on(1, y, 2, 1)
    op.pump(0.6)
    tnt_msg = list(op.chat)
    r = op.run(f'execute if block 1 {y + 1} 2 minecraft:air')
    expect(any('No TNT here!' in c for c in tnt_msg) and any('Test passed' in x for x in r), f'placing TNT is cancelled ({tnt_msg} {r})')
    r = op.run('clear PlugOp minecraft:tnt')
    expect(any('Removed 1 item' in x for x in r), f'the TNT stays in the inventory ({r})')

    r = op.run('setblock-here minecraft:glass')
    expect(any('Now minecraft:glass' in x for x in r), f'the plugin sets and reads blocks ({r})')

    r = op.run('plugins')
    expect(any('showcase 0.1.0' in x for x in r), f'/plugins lists the plugin ({r})')
    has_warden = any('warden' in x for x in r)
    count = 2 if has_warden else 1

    op.run(f'tp PlugOp 20 {y + 5} 20', 0.4)
    r = op.run('spawn', 0.8)
    expect(any('Whoosh!' in x for x in r) and op.pos and abs(op.pos[0] - 20) > 5, f'/spawn teleports ({r}, {op.pos})')

    if has_warden:
        warden(op, user, out, folder)

    # Fall damage is cancelled (after spawn protection runs out): fall ten blocks.
    op.run('gamemode survival')
    op.pump(3.2)
    x, y0, z = op.pos
    op.run(f'tp PlugOp {x} {y0 + 10} {z}', 0.5)
    op.chat.clear()
    for k in range(1, 11):
        op.move(x, y0 + 10 - k, z, ground=(k == 10)); op.pump(0.06)
    op.pump(0.5)
    saved = [c for c in op.chat if 'No fall damage here' in c]
    expect(saved and getattr(op, 'health', 20.0) == 20.0, f'the plugin cancels fall damage ({saved}, health {getattr(op, "health", None)})')
    op.run('gamemode creative')
    # Other damage still happens: /kill reaches the plugin's death event.
    op.run('kill PlugUser', 0.6)
    log = open(os.path.join(folder, 'flint.log')).read() if os.path.exists(os.path.join(folder, 'flint.log')) else ''
    expect('[showcase] PlugUser died: PlugUser was killed' in log, 'the plugin hears about deaths')

    joins_now = int(open(joins_file).read().strip()) if os.path.exists(joins_file) else -1
    expect(joins_now == joins_before + 2, f'the plugin saves data in its folder ({joins_before} -> {joins_now})')

    r = op.run('plugins reload', 1.0)
    expect(any(f'Reloaded {count} plugin(s)' in x for x in r), f'/plugins reload ({r})')
    r = op.run('hello')
    expect('Hello, PlugOp!' in ''.join(r), f'commands work after a reload ({r})')
    r = user.run('plugins reload')
    expect(not any('Reloaded' in x for x in r), f'a regular player cannot reload ({r})')
    if has_warden:
        # The plugin's store was saved when it was switched off and read back.
        op.run('tp PlugOp 0 200 0', 0.4)
        r = op.run('home', 0.8)
        expect(any('Welcome home' in x for x in r) and op.pos and abs(op.pos[0] - 40.5) < 1 and op.pos[1] < 100, f'the saved home survives a reload ({r}, {op.pos})')
        r = op.run('report')
        starts = [int(x.rsplit('#', 1)[1]) for x in r if 'start #' in x]
        expect(starts and starts[0] >= 2, f'the plugin counts its starts in its store ({r})')

    op.sock.close(); user.sock.close()

if __name__ == '__main__':
    main()
    if RESULTS:
        print(f'{sum(RESULTS)}/{len(RESULTS)} passed')
        sys.exit(0 if all(RESULTS) else 1)
