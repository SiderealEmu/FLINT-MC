# Java plugin test: two bots play on a server running the showcase plugin
# (plugin-sdk/examples/showcase) and check that what it does reaches them: welcome message
# and title, its commands in the command tree, replies, tab completion, the chat filter,
# protected gold blocks, no TNT, timers, saved data, /plugins and reload.
# With the warden plugin (plugin-sdk/examples/warden) in plugins/ as well, it also checks
# the world side of the API: refused logins, mobs, rich items, containers, explosions,
# water that will not flow over gold, the plugin's store and messages between plugins,
# then the world events: pistons, dispensers, projectile hits, mobs hurt by a fall,
# signs, books, portals and chunks.
# With the gems plugin (plugin-sdk/examples/gems) too, it checks items of a plugin's own:
# the resource pack Flint builds is offered while joining and downloads from the game
# port, the items arrive with their look and name, and the plugin works with them by id.
# Its blocks (ruby ore, block of ruby) are checked too: their models ride on spare note
# block states in the pack (a block that turns, the gem cutter or the ruby pillar, on one
# for each way, its model turned), they are placed with their items, a Java client is sent a
# state it knows, digging them in survival is done by the server at their own speed, and
# they drop what the plugin said. Blocks light goes through ride on spare leaf states: the
# ruby grate with its own picture, and the drive shaft with nothing at all, in whose place
# a rod turns. The gem cutter runs on redstone: powered, it cuts a ruby
# and its own signal lights a lamp for a second; with a block in front of it, it digs that
# into the chest behind it and shows the cracks. Its loot changes (rubies from zombies instead of rotten
# flesh, a block of ruby in buried treasure), its smithing recipe (at a smithing table) and
# its brewing recipe (at a brewing stand) are checked as well. Its helmet is trimmed, its
# shield stops a blow, and it holds a player still who steers a cog.
# With the menus plugin (plugin-sdk/examples/menus) too, it checks what plugins put on a
# player's screen: forms arrive as dialogs whose buttons answer with a custom click (the
# bot presses them as the game does), a form that is closed or replaced is answered so,
# and the boss bar, the sidebar and the text around the player list arrive and change.
# Toasts arrive as an advancement made and removed, a book as a written book the hand is
# shown for a moment, and the gems plugin's icon as a character the pack's fonts picture.
# With the atlas plugin (plugin-sdk/examples/atlas) too, it checks what plugins draw: a map
# of the land on the screen, in the title of a boss bar that is always the client's first,
# and the same map as an item in the hand.
# With the staff plugin (plugin-sdk/examples/staff) too, it checks what a plugin does to one
# player: flying in survival, hiding from everyone but the staff, another player's inventory
# open and editable, workstations and a trash chest with no block, a sky of one's own, fire
# and frost, names in the player list, and its own words for joining, leaving and dying.
# With the herald plugin (plugin-sdk/examples/herald) too, it does what players do (sleep,
# craft, trade, ride, tame, starve...) and checks that the plugin hears of it and can stop it.
# With the bridge plugin (plugin-sdk/examples/bridge) too, it is the service at the other end of
# the plugin's web socket.
# With the hunt plugin (plugin-sdk/examples/hunt) too, it looks for gold that only it is shown.
# With the scout plugin (plugin-sdk/examples/scout) too, it looks for places, is led there by
# marks on its locator bar, makes a camp and
# gets a world border of its own.
# With the arena plugin (plugin-sdk/examples/arena) too, it goes into worlds made and thrown
# away on the spot, and back.
# With the bakery plugin (plugin-sdk/examples/bakery) too, it looks after the plugins as an
# owner does: what needs what, /plugins check, off and on, and, when FLINT_RESTART holds a
# command that starts the server again with the same world, a plugin that is away for a while.
# With the fortune plugin (plugin-sdk/js/examples/fortune), which is written in JavaScript, it
# eats a cookie, reads the paper in it and writes one.
# With the quiz plugin (plugin-sdk/python/examples/quiz), which is written in Python, it answers
# a question in the chat, guesses how high the land is and writes a question.
# With the graves plugin (plugin-sdk/examples/graves) it dies, finds its gravestone and gets back
# what is in it, and what the showcase plugin has blocks and mobs drop is looked at too.
# With the tongues plugin (plugin-sdk/examples/tongues) a player whose game is in German joins, is
# spoken to in German and chooses Spanish then.
# With the almanac plugin (plugin-sdk/examples/almanac) it asks where things come from.
# With the sheriff plugin (plugin-sdk/examples/sheriff) somebody is warned, banned and let in again.
# With the gallery plugin (plugin-sdk/examples/gallery) there is a disc to play, a horn to blow and paintings to hang.
# With the wardrobe plugin (plugin-sdk/examples/wardrobe) players wear other skins; with the settings that
# `skin_bot.py config <port>` prints in the server's flint.toml it is Mojang and MineSkin, too.
# With the votes plugin (plugin-sdk/examples/votes) it is a list of servers that tells of votes.
# With the board plugin (plugin-sdk/examples/board) the owner writes the sidebar and the lines of chat.
# With the hub plugin (plugin-sdk/examples/hub) it is sent to other servers, but does not go.
# With the afk plugin (plugin-sdk/examples/afk) there is something in the server's menu, on Java's pause screen too.
# With the quarry plugin (plugin-sdk/examples/quarry) land is put back as it was generated, and the view shakes.
# With the quests plugin (plugin-sdk/examples/quests) it walks, strikes down a zombie and brings iron.
# With the agenda plugin (plugin-sdk/examples/agenda) something happens at the next full minute, by the clock on the wall.
# With the wagon plugin (plugin-sdk/examples/wagon) it loads a freight wagon with hoppers, shoots at it and pulls
# the arrow out.
# The optional companion mod (companion/) is played by a bot too: every client is sent the
# table of plugin blocks while it joins, the mod answers it, and then digs them itself.
#
# The server runs in offline mode on a flat creative world with the plugin in plugins/ and
# ops.json naming PlugOp at level 4:
#   python3 tools/plugin_bot.py ops > <server folder>/ops.json
#   python3 tools/plugin_bot.py host port outdir <server folder> [part ...]
# The parts are warden, gems, permissions, items, menus, bank, bridge, staff, names, news, hunt, scout, worlds, fortune, quiz, graves and care;
# all of them when none is named (beetle and cart are pieces of gems). Each needs only what it names, so with a server each they can run at the same time.
import sys, os, io, re, json, gzip, math, base64, select, struct, time, uuid, hashlib, zipfile, urllib.request, urllib.error, http.server, threading
sys.path.insert(0, os.path.dirname(__file__))
import javabot
from javabot import vi, rvi, st
from combat_bot import lp_vec3
from command_bot import Bot as CommandBot, offline_uuid, text, nbt

RESULTS = []
# The spare states of vanilla blocks the pack gives plugin blocks light goes through:
# {vanilla block: {(model, x, y): state}}; and the ones in water, for blocks that can stand
# in some.
SPARE, WET = {}, {}
# Every state that shows a plugin block: by the vanilla block, the state and the model.
SHOWN = {}
# The blocks whose looks the stairs and the slab of the example plugin have.
CUTS = ('waxed_cut_copper_stairs', 'waxed_cut_copper_slab')
# And what is told apart by its redstone power only: a door that opens like copper, a trapdoor
# that opens like iron and a gate. Those with power carry the plugin's.
SWINGS = {'gems:ruby_door': 'waxed_copper_door', 'gems:ruby_gate': 'oak_fence_gate', 'gems:ruby_trapdoor': 'iron_trapdoor'}
# The vanilla walls a fence and a wall of the plugin share (each has too few states no real one
# is ever in), and the bars its pane has the states of.
BARRIERS = ('prismarine_wall', 'red_nether_brick_wall', 'red_sandstone_wall')
BARS = 'waxed_copper_bars'
# What carries the blocks that lie flat, and the last of them in water.
FLATS = ('light_weighted_pressure_plate', 'heavy_weighted_pressure_plate', 'tripwire', 'kelp')
# Joins the showcase plugin counts beyond PlugOp and PlugUser.
EXTRA_JOINS = 0

class Bot(CommandBot):
    """A bot that answers the resource pack a server with plugin items offers during
    configuration, as the vanilla client does: accepted then loaded, or declined."""
    # Every bot that is connected, so a bot that has nothing to do for a while still
    # answers the server's keep-alives (it is dropped after 15 seconds without an answer).
    online = []

    def __init__(self, name, out, decline=False, mod=False, language=None):
        self.pack = None; self.decline = decline; self.pumped = time.time()
        # The language of its game, which it tells the server as the vanilla client does.
        self.language = language
        # The table of plugin blocks the server sent while joining, and whether the bot
        # answers it as the companion mod does.
        self.table = None; self.mod = mod
        # The plugins' animations for players' bodies, of which the mod says that it plays them.
        self.moves = 0
        # The registries it was told of while joining, as they came.
        self.registries = []
        # The tags it was told of while joining, as they came.
        self.tags = None
        self.dialog_tags = None  # the numbers of the dialogs on the pause screen
        # How often it was told of the team of what shoves nobody (`aboard`): once is enough.
        self.still = 0
        # Whether it answers pings while it plays, as the vanilla client does.
        self.pongs, self.pinged = False, None
        super().__init__(name, out)
        Bot.online.append(self)

    def pump(self, secs):
        while secs > 2:   # a long wait lets the others answer too
            self.pumped = time.time()
            super().pump(1)
            if self.state == 'play':
                for _ in range(20): self.send(13)
            secs -= 1
            self.others()
        self.pumped = time.time()
        super().pump(secs)
        # A game says at the end of each of its ticks that it is over, which is how the anti-cheat knows
        # how long something took.
        if self.state == 'play':
            for _ in range(round(secs * 20)): self.send(13)

    def others(self):
        for other in list(Bot.online):
            if other is not self and time.time() - other.pumped > 5:
                try: other.catch_up()
                except (EOFError, OSError): Bot.online.remove(other)

    def catch_up(self, limit=3.0):
        """Read what the server has sent so far (a busy world sends an idle player
        thousands of packets), which also answers its keep-alives."""
        end = time.time() + limit
        while time.time() < end:
            before = self.seq
            self.pump(0.05)
            if self.seq - before < 50 and not select.select([self.sock], [], [], 0)[0]: break

    def run(self, cmd, secs=0.5):
        self.others()
        return super().run(cmd, secs)

    def on_packet(self, pid, data):
        if self.state == 'play' and pid == SET_TEAM and b'flint.still' in data: self.still += 1
        if self.state == 'play' and pid == 63:
            self.pinged = data[:4]
            if self.pongs: self.send(45, data[:4])
        if self.state == 'config' and data[1:].startswith(b'minecraft:'): self.registries.append(data)
        if pid == (14 if self.state == 'config' else 138):
            # (A second one may tell of dialogs alone: which of them the pause screen shows.)
            if self.tags is None: self.tags = data
            self.dialog_tags = tag_blocks(data, 'minecraft:pause_screen_additions', 'minecraft:dialog') or []
        if self.state == 'config' and pid == 1:
            t = blocks_table(data)
            if t is not None:
                self.table = t
                if self.mod: self.send(2, st('flint:hello') + vi(t['version']))
            n, j = rvi(data, 0)
            if data[j:j+n] == b'flint:animations':
                version, j = rvi(data, j + n); self.moves = rvi(data, j)[0]
                if self.mod: self.send(2, st('flint:animated') + vi(version))
        if self.state == 'config' and pid == 9:
            uid = data[:16]
            n, j = rvi(data, 16); url = data[j:j+n].decode(); j += n
            n, j = rvi(data, j); sha = data[j:j+n].decode(); j += n
            forced = bool(data[j]); j += 1
            prompt = text(data, j + 1)[0] if data[j] else None
            self.pack = {'id': uid, 'url': url, 'sha1': sha, 'forced': forced, 'prompt': prompt}
            if self.decline:
                self.send(6, uid + vi(1))
            else:
                self.send(6, uid + vi(3))
                self.send(6, uid + vi(0))
            return
        if self.state == 'play' and pid == 67:
            # A player's chat (unsigned, as from an offline-mode server): shown the way
            # the chat type decorates it, `<name> message`.
            j = rvi(data, 0)[1] + 16
            j = rvi(data, j)[1] + 1
            n, j = rvi(data, j); body = data[j:j+n].decode(); j += n + 16
            j = rvi(data, j)[1] + 1
            j = rvi(data, j)[1]
            ty, j = rvi(data, j)
            # (A line that a plugin made up whole says itself how it is shown: 0, and
            # `command_bot` reads that.)
            if ty: self.chat.append('<%s> %s' % (text(data, j)[0], body))
        if self.state == 'play' and pid == 34:
            # What a command says (/me, /say, /msg): its text, the chat type and the
            # sender's name; kept as `name text`, as /me shows it.
            content, j = text(data, 0)
            j = rvi(data, j)[1]
            self.chat.append('%s %s' % (text(data, j)[0], content))
        # Refused at the door: the reason as JSON.
        if self.state == 'login' and pid == 0: self.kicked = data[rvi(data, 0)[1]:].decode()
        before = self.state
        super().on_packet(pid, data)
        if before == 'login' and self.state == 'config':
            self.send(2, st('minecraft:brand') + st('plugin_bot'))
            if self.language: self.speak(self.language)

    def speak(self, language):
        """Tell the server the game's settings, with this language: while joining and, when a
        player chooses another one, while playing."""
        self.language = language
        # (Language, view distance, chat mode, chat colours, skin parts, main hand, text
        # filtering, listing, particles.)
        self.send(14 if self.state == 'play' else 0, st(language) + bytes([8]) + vi(0) + b'\x01\x7f' + vi(1) + b'\x00\x01' + vi(0))

    def say(self, msg):
        """Chat as the vanilla client does: the message, its time and salt, no signature,
        and no messages seen."""
        self.send(9, st(msg) + struct.pack('>qq', int(time.time() * 1000), 0) + b'\x00' + vi(0) + bytes(3) + b'\x00')

def blocks_table(data):
    """The table of plugin blocks a configuration custom payload holds (flint:blocks,
    all its versions are laid out the same), or None for any other channel."""
    n, j = rvi(data, 0)
    if data[j:j+n] != b'flint:blocks': return None
    j += n
    version, j = rvi(data, j); count, j = rvi(data, j); blocks = []
    for _ in range(count):
        n, j = rvi(data, j); bid = data[j:j+n].decode(); j += n
        carrier, j = rvi(data, j); template, j = rvi(data, j)
        hardness = struct.unpack('>f', data[j:j+4])[0]; light = data[j + 4]; j += 5
        n, j = rvi(data, j); tool = data[j:j+n].decode(); j += n
        witness, j = rvi(data, j); requires = bool(data[j]); j += 1
        blocks.append({'id': bid, 'carrier': carrier, 'template': template, 'hardness': hardness, 'light': light, 'tool': tool, 'witness': witness, 'requires': requires})
    return {'version': version, 'blocks': blocks, 'rest': len(data) - j}

def item_id(name):
    """A Java item's network id (its place in Flint's item table)."""
    src = open(os.path.join(os.path.dirname(__file__), '..', 'src', 'data', 'items_gen.rs')).read()
    return re.findall(r'ItemInfo \{ name: "([a-z0-9_]+)"', src).index(name)

def patch(raw):
    """A stack's component patch as the client receives it, for the components plugin
    items are made of: {name: value}."""
    add, j = rvi(raw, 0); rem, j = rvi(raw, j); out = {}
    for _ in range(add):
        t, j = rvi(raw, j)
        if t == 10:
            n, j = rvi(raw, j); out['item_model'] = raw[j:j+n].decode(); j += n
        elif t == 9: out['item_name'], j = text(raw, j)
        elif t == 6: out['custom_name'], j = text(raw, j)
        elif t == 1: out['max_stack_size'], j = rvi(raw, j)
        elif t == 21: out['glint'] = bool(raw[j]); j += 1
        elif t == 0: out['custom_data'], j = nbt(raw, j + 1, raw[j])
        elif t == 26: out['use_cooldown'], j = use_cooldown(raw, j)
        else:
            known = good_for(raw, j, t, out)
            if known is None: out['?'] = t; break
            j = known
    return out

def good_for(d, j, t, out):
    """The components that say what an item is good for and how rare it is, into `out`; the
    index after it, or None for any other component."""
    if t == 12: r, j = rvi(d, j); out['rarity'] = ('common', 'uncommon', 'rare', 'epic')[r]
    elif t == 25:   # what is left after eating it: an item, how many, and no components
        item, j = rvi(d, j); n, j = rvi(d, j); add, j = rvi(d, j); rem, j = rvi(d, j)
        if add or rem: raise ValueError('a remainder with components')
        out['use_remainder'] = (item, n)
    elif t == 27: out['damage_resistant'], j = holder_set(d, j)
    elif t == 85: out['compostable'] = struct.unpack('>i', d[j+1:j+5])[0]; j += 5
    elif t == 86: out['cooking_fuel'] = (struct.unpack('>i', d[j+1:j+5])[0], struct.unpack('>f', d[j+6:j+10])[0]); j += 10
    else: return None
    return j

def use_cooldown(d, j):
    """Seconds, and the cooldown group an item shares with others of its kind."""
    secs = struct.unpack('>f', d[j:j+4])[0]; j += 4; group = None
    if d[j]:
        n, j = rvi(d, j + 1); group = d[j:j+n].decode(); j += n
    else: j += 1
    return (round(secs, 4), group), j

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

    # Damage a plugin changes: iron golems take a quarter.
    op.run(f'summon minecraft:iron_golem {x + 3} {fy} {z} {{NoAI:1b}}', 0.4)
    op.run('damage @e[type=iron_golem,limit=1] 8 minecraft:generic', 0.4)
    r = list(op.run('data get entity @e[type=iron_golem,limit=1] Health'))
    expect(any('98.0f' in c for c in r), f'a plugin changes how much a mob is hurt ({r})')
    op.run('kill @e[type=!player]')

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
    expect('for Java 26.4.1 and Bedrock' in line and 'biome minecraft:' in line and f'top y={gy}' in line and re.search(r'plugins: (\w+,)*showcase,(\w+,)*warden', line) and 'keep_inventory=false' in line, f'/report reads the server and the world ({r})')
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

def fishing(op):
    """The showcase plugin and a fishing rod: cod comes up cooked, two at a time."""
    back = tuple(op.pos)
    op.run('tp PlugOp 80.5 ~ 80.5', 0.6)
    fy = int(round(op.pos[1]))
    op.run(f'fill 77 {fy - 2} 82 83 {fy - 1} 88 minecraft:water', 0.5)
    op.run('clear'); op.run('weather clear')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.run('item replace entity PlugOp hotbar.0 with minecraft:fishing_rod[enchantments={lure:5}]', 0.3)
    count = lambda item: sum(int(n) for c in op.run(f'clear PlugOp minecraft:{item} 0') for n in re.findall(r'Found (\d+)', c))
    casts = 0
    # Half of all catches are cod: twenty casts without one are a chance in a million.
    while casts < 20 and not count('cooked_cod') and not count('cod'):
        casts += 1
        yaw, pitch = op.look_at(80.5, fy + 1.0, 85.5)
        op.events.clear()
        op.use_item(yaw, pitch)
        end = time.time() + 20
        while time.time() < end and not any('fishing_bobber.splash' in str(e[1]) for e in op.events if e[0] == 'sound'):
            op.pump(0.05)
            op.others()
        op.use_item(yaw, pitch); op.pump(1.2)
    cooked, raw = count('cooked_cod'), count('cod')
    expect(cooked == 2 and raw == 0, f'a plugin changes what is on the hook ({cooked} cooked and {raw} raw cod after {casts} cast(s))')
    op.run(f'fill 77 {fy - 2} 82 83 {fy - 2} 88 minecraft:dirt')
    op.run(f'fill 77 {fy - 1} 82 83 {fy - 1} 88 minecraft:grass_block')
    op.run('clear'); op.run('kill @e[type=item]')
    op.run(f'tp PlugOp {back[0]} {back[1]} {back[2]}', 0.5)

def server_log(folder):
    p = os.path.join(folder, 'flint.log')
    return open(p, errors='replace').read() if os.path.exists(p) else ''

def warden_events(op, folder):
    """The warden plugin's world events (API 0.12): pistons, dispensers, projectile hits,
    mobs hurt by the world, signs, books, portals and chunks."""
    op.run('kill @e[type=!player]')
    op.run('tp PlugOp 40.5 ~ 40.5', 0.5)
    x, fy, z = 40, int(round(op.pos[1])), 40
    gy = fy - 1
    start = len(server_log(folder))
    log = lambda: server_log(folder)[start:]

    # Pistons: nothing pushes an emerald block; other blocks are pushed as usual.
    px, pz = x + 6, z - 6
    op.run(f'setblock {px} {fy} {pz} minecraft:piston[facing=east]')
    op.run(f'setblock {px + 1} {fy} {pz} minecraft:emerald_block')
    op.run(f'setblock {px} {fy} {pz + 3} minecraft:piston[facing=east]')
    op.run(f'setblock {px + 1} {fy} {pz + 3} minecraft:stone')
    op.run(f'setblock {px - 1} {fy} {pz} minecraft:redstone_block')
    op.run(f'setblock {px - 1} {fy} {pz + 3} minecraft:redstone_block', 1.0)
    expect(passed(op, f'if block {px + 1} {fy} {pz} minecraft:emerald_block') and passed(op, f'if block {px} {fy} {pz} minecraft:piston[extended=false]'),
           'a plugin stops a piston pushing an emerald block')
    expect(passed(op, f'if block {px + 2} {fy} {pz + 3} minecraft:stone') and passed(op, f'if block {px} {fy} {pz + 3} minecraft:piston[extended=true]'),
           'other blocks are still pushed')

    # Dispensers: no TNT; an arrow still flies, and its hit reaches the plugin.
    dx, dz = x + 6, z + 6
    op.run(f'fill {dx + 5} {fy} {dz - 1} {dx + 5} {fy + 2} {dz + 1} minecraft:stone')
    op.run(f'setblock {dx} {fy} {dz} minecraft:dispenser[facing=east]')
    op.run(f'item replace block {dx} {fy} {dz} container.0 with minecraft:tnt')
    op.run(f'setblock {dx - 1} {fy} {dz} minecraft:redstone_block', 1.0)
    expect(passed(op, 'unless entity @e[type=tnt]') and passed(op, f'if items block {dx} {fy} {dz} container.0 minecraft:tnt'),
           'a plugin stops a dispenser firing TNT')
    op.run(f'setblock {dx - 1} {fy} {dz} minecraft:air', 0.3)
    op.run(f'item replace block {dx} {fy} {dz} container.0 with minecraft:arrow')
    op.run(f'setblock {dx - 1} {fy} {dz} minecraft:redstone_block', 1.5)
    hits = [l for l in log().splitlines() if 'arrow hit the block at' in l]
    expect(passed(op, 'if entity @e[type=arrow]') and hits, f'other items are dispensed, and a projectile hitting a block reaches the plugin ({hits})')

    # Mobs hurt by the world: a pet takes no fall damage, another pig does.
    op.run('kill @e[type=slime]')
    op.run(f'summon minecraft:pig {x + 3}.5 {fy + 10} {z - 3}.5 {{CustomName:"Bob\'s pet"}}')
    op.run(f'summon minecraft:pig {x - 3}.5 {fy + 10} {z - 3}.5 {{CustomName:"Plain"}}', 2.5)
    pet = ''.join(op.run('data get entity @e[type=pig,name="Bob\'s pet",limit=1] Health'))
    plain = ''.join(op.run('data get entity @e[type=pig,name=Plain,limit=1] Health'))
    expect('10.0f' in pet and re.search(r'[0-9.]+f', plain) and '10.0f' not in plain, f'a plugin cancels fall damage to a mob ({pet} / {plain})')

    # Signs: the plugin rewrites what a player writes.
    op.run(f'tp PlugOp {x}.5 {fy} {z}.5', 0.4)
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    sx, sz = x + 2, z
    op.run('item replace entity PlugOp hotbar.0 with minecraft:oak_sign', 0.3)
    op.use_on(sx, gy, sz, 1); op.pump(0.5)
    op.send(62, javabot.pos_long(sx, fy, sz) + b''.join(st(l) for l in ['oh darn', 'it rains', '', '']) + b'\x01'); op.pump(0.5)
    r = ''.join(op.run(f'data get block {sx} {fy} {sz} front_text.messages'))
    expect('oh d*rn' in r and 'it rains' in r, f'a plugin rewrites the text of a sign ({r})')

    # Books: a plugin may refuse to sign one.
    op.run('item replace entity PlugOp hotbar.0 with minecraft:writable_book', 0.3)
    op.chat.clear()
    op.send(24, vi(0) + vi(1) + st('The vault code is 1234') + b'\x01' + st('Secret plans')); op.pump(0.5)
    expect(wait(op, 'Secrets stay unsigned') and passed(op, 'if items entity PlugOp hotbar.0 minecraft:writable_book'),
           f'a plugin refuses to sign a book, which stays a book and quill ({op.chat})')
    op.send(24, vi(0) + vi(1) + st('Once upon a time') + b'\x01' + st('Stories')); op.pump(0.5)
    expect(passed(op, 'if items entity PlugOp hotbar.0 minecraft:written_book'), 'other books are signed')
    op.run('item replace entity PlugOp hotbar.0 with minecraft:air')

    # Portals: items stay on this side.
    nx, nz = x - 6, z + 6
    op.run(f'setblock {nx} {fy} {nz} minecraft:nether_portal[axis=x]')
    op.run(f'summon minecraft:item {nx}.5 {fy + 0.2} {nz}.5 {{Item:{{id:"minecraft:stick",count:1}},PickupDelay:32767}}', 1.5)
    # (A busy machine may take a while to get there, and once more would have come by the end.)
    kept = []
    for _ in range(10):
        kept = [l for l in log().splitlines() if 'kept an item on this side of a portal' in l]
        if kept: break
        op.pump(0.5)
    expect(passed(op, 'if entity @e[type=item,nbt={Item:{id:"minecraft:stick"}}]') and len(kept) == 1, f'a plugin keeps an entity from going through a portal, asked once ({kept})')
    op.run(f'setblock {nx} {fy} {nz} minecraft:air')

    # Chunks: loading and unloading reach the plugin.
    count = lambda r: re.search(r'chunks=(\d+)/(\d+)', ''.join(r))
    before = count(op.run('counters'))
    op.run(f'tp PlugOp 3000.5 {fy + 20} 3000.5', 2.5)
    op.run(f'tp PlugOp {x}.5 {fy} {z}.5', 3.0)
    after = count(op.run('counters'))
    expect(before and int(before[1]) > 0 and after and int(after[1]) > int(before[1]) and int(after[2]) > int(before[2]),
           f'chunks loading and unloading reach the plugin ({before and before[0]} then {after and after[0]})')

    op.run(f'fill {x - 7} {fy} {z - 7} {x + 12} {fy + 2} {z + 8} minecraft:air')
    op.run('kill @e[type=!player]')

def http(url, method='GET'):
    """Status and body of a plain HTTP request (never through a proxy: it is this machine)."""
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with opener.open(urllib.request.Request(url, method=method), timeout=5) as r:
            return r.status, r.read(), dict(r.headers)
    except urllib.error.HTTPError as e:
        return e.code, b'', {}

def gems(op, user, out, host, port):
    """The gems plugin (plugin-sdk/examples/gems): a ruby and a magic wand, items of the
    plugin's own. The server builds a resource pack from them and offers it while a player
    joins; the items themselves are a vanilla item with components the client understands."""
    global EXTRA_JOINS
    # The pack is offered in configuration, at the address the client dialled.
    p = op.pack or {}
    sha = p.get('sha1', '')
    expect(p and p['url'] == f'http://{host}:{port}/flint-pack/{sha}.zip' and re.fullmatch('[0-9a-f]{40}', sha) and not p['forced'] and p['prompt'],
           f'the server offers its resource pack while a Java player joins ({ {k: v for k, v in p.items() if k != "id"} })')
    expect(user.pack and user.pack['sha1'] == sha and user.pack['id'] == p.get('id'), 'every player is offered the same pack')

    # It downloads from the game port itself and is what the hash says.
    status, body, headers = http(p.get('url', f'http://{host}:{port}/none'))
    expect(status == 200 and hashlib.sha1(body).hexdigest() == sha and headers.get('Content-Type') == 'application/zip',
           f'the pack downloads from the game port and matches its hash (status {status}, {len(body)} bytes)')
    size = len(body)
    names, meta, item, model = set(), {}, {}, {}
    try:
        z = zipfile.ZipFile(io.BytesIO(body))
        bad = z.testzip()
        names = set(z.namelist())
        meta = json.loads(z.read('pack.mcmeta'))
        item = json.loads(z.read('assets/gems/items/ruby.json'))
        model = json.loads(z.read('assets/gems/models/item/wand.json'))
        png = z.read('assets/gems/textures/item/ruby.png')
    except Exception as e:
        bad, png = repr(e), b''
    expect(bad is None and meta.get('pack', {}).get('min_format', 105) <= 104 == meta['pack'].get('max_format'), f'the pack is a sound zip made for this game version ({bad}, {meta})')
    want = {f'assets/gems/{kind}/{name}' for name in ('ruby', 'wand') for kind in ('items', 'models/item')}
    expect({f'{w}.json' for w in want} <= names and {'assets/gems/textures/item/ruby.png', 'assets/gems/textures/item/wand.png'} <= names,
           f'each item has its definition, model and texture in the pack ({sorted(names)})')
    expect(item == {'model': {'type': 'minecraft:model', 'model': 'gems:item/ruby'}} and model == {'parent': 'minecraft:item/handheld', 'textures': {'layer0': 'gems:item/wand'}}
           and png[:8] == b'\x89PNG\r\n\x1a\n', f'the definitions point at the models and the models at the textures ({item}, {model})')
    # Blocks: a cube model each, shown on a note block state no real note block uses.
    try:
        states = json.loads(z.read('assets/minecraft/blockstates/note_block.json')).get('variants', {})
        cubes = [json.loads(z.read(f'assets/gems/models/block/{n}.json')) for n in ('ruby_ore', 'ruby_block')]
        block_item = json.loads(z.read('assets/gems/items/ruby_block.json'))
    except Exception as e:
        states, cubes, block_item = {}, [repr(e), None], {}
    own = {k: v.get('model') for k, v in states.items() if v.get('model') != 'minecraft:block/note_block'}
    # One state for each way a block turns (the gem cutter six, the ruby pillar and log three), in
    # the order of the blocks' ids, turned as vanilla turns a dispenser's or a log's model.
    spare = lambda n: f'instrument=harp,note={n},powered=true'
    cutter, log, pillar = 'gems:block/gem_cutter', 'gems:block/ruby_log', 'gems:block/ruby_pillar'
    turns = [{}, {'y': 90}, {'y': 180}, {'y': 270}, {'x': 270}, {'x': 90}]
    # (The crusher has two, dark and lit, with a model each.)
    want = {spare(0): {'model': 'gems:block/crusher'}, spare(1): {'model': 'gems:block/crusher-1'}}
    want.update({spare(2 + k): {'model': cutter, **t} for k, t in enumerate(turns)})
    want.update({spare(8): {'model': 'gems:block/ruby_block'}, spare(9): {'model': 'gems:block/ruby_bricks'}, spare(13): {'model': 'gems:block/ruby_ore'}})
    for first, lies in ((10, log), (14, pillar)):
        want.update({spare(first): {'model': lies, 'x': 90, 'y': 90}, spare(first + 1): {'model': lies}, spare(first + 2): {'model': lies, 'x': 90}})
    # (The wind rose has eight: dark and lit for each way it points, which look the same.)
    want.update({spare(17 + k): {'model': 'gems:block/wind_rose' + ('' if k < 2 else f'-{k // 2 * 2}')} for k in range(8)})
    got = {k: v for k, v in states.items() if v.get('model') != 'minecraft:block/note_block'}
    expect(len(states) == 1350 and got == want,
           f'each block state has a note block state of its own in the pack, turned the way it faces; the others stay note blocks ({len(states)} states, {got})')
    try:
        turned = [json.loads(z.read(f'assets/gems/models/block/{n}.json')) for n in ('gem_cutter', 'ruby_pillar')]
    except Exception as e:
        turned = [repr(e)]
    expect(turned == [{'parent': 'minecraft:block/orientable_with_bottom', 'textures': {'side': 'gems:block/gem_cutter', 'front': 'gems:block/gem_cutter_front', 'top': 'gems:block/gem_cutter', 'bottom': 'gems:block/gem_cutter'}},
                      {'parent': 'minecraft:block/cube_bottom_top', 'textures': {'side': 'gems:block/ruby_pillar', 'top': 'gems:block/ruby_pillar_top', 'bottom': 'gems:block/ruby_pillar_bottom'}}]
           and 'assets/gems/textures/block/gem_cutter_front.png' in names,
           f'a block that faces a way has vanilla\'s furnace model with its front on the north, a pillar the log\'s ({turned})')
    expect(cubes == [{'parent': 'minecraft:block/cube_all', 'textures': {'all': 'gems:block/ruby_ore'}},
                     {'parent': 'minecraft:block/cube_bottom_top', 'textures': {'side': 'gems:block/ruby_block', 'top': 'gems:block/ruby_block_top', 'bottom': 'gems:block/ruby_block'}}]
           and block_item == {'model': {'type': 'minecraft:model', 'model': 'gems:block/ruby_block'}}
           and {f'assets/gems/textures/block/{n}.png' for n in ('ruby_ore', 'ruby_block', 'ruby_block_top')} <= names,
           f'the blocks have cube models and textures, and their items show the block ({cubes}, {block_item})')
    # The wind rose has a picture on each side: north, south, east and west by its letters.
    try:
        rose = json.loads(z.read('assets/gems/models/block/wind_rose-2.json'))
    except Exception as e:
        rose = repr(e)
    at = lambda end='': f'gems:block/wind_rose{end}'
    expect(rose == {'parent': 'minecraft:block/cube', 'textures': {'particle': at(), 'down': at(), 'up': at('-1_top'), 'north': at('_front'), 'south': at('_back'), 'east': at('_left'), 'west': at('_right')}}
           and {f'assets/gems/textures/block/wind_rose{e}.png' for e in ('', '-0_top', '-1_top', '-2_top', '-3_top', '_front', '_back', '_left', '_right')} <= names,
           f'a block can have a picture for each of its sides ({rose})')
    # Blocks light goes through are on spare states of vanilla blocks of their shape: the
    # grate on leaves, with its own picture (its holes are holes on any client); thin rods on
    # waxed lightning rods, turned as a log is; the pedestal, half a block high, on a sculk
    # sensor. Every other state looks as the game has it.
    game = {'sugar_cane': {'sugar_cane'}, 'spruce_leaves': {'spruce_leaves'}, 'waxed_lightning_rod': {'lightning_rod'}, 'sculk_sensor': {'sculk_sensor_active', 'sculk_sensor_inactive'}}
    sizes, others = {}, {}
    try:
        model = lambda n: json.loads(z.read(f'assets/gems/{n}.json'))
        for block in game:
            all_ = json.loads(z.read(f'assets/minecraft/blockstates/{block}.json')).get('variants', {})
            for table, water in ((SPARE, False), (WET, True)):
                table[block] = {(v['model'], v.get('x', 0), v.get('y', 0)): k for k, v in all_.items() if v['model'].startswith('gems:') and ('waterlogged=true' in k) == water}
            sizes[block] = len(all_)
            SHOWN[block] = {k: v['model'] for k, v in all_.items() if v['model'].startswith('gems:')}
            others[block] = {v['model'].split('/')[1] for v in all_.values() if not v['model'].startswith('gems:')}
        rose, seeds = model('models/block/ruby_rose'), (model('items/ruby_wheat'), model('models/item/ruby_wheat'))
        nothing, grate, item, drawn, box, stand = (model(n) for n in ('models/block/unseen/drive_shaft', 'models/block/ruby_grate', 'items/drive_shaft', 'models/block/drive_shaft', 'models/block/ruby_rod', 'models/block/pedestal'))
    except Exception as e:
        rose = seeds = nothing = grate = item = drawn = box = stand = repr(e)
    lies = lambda m: [(m, 0, 0), (m, 90, 0), (m, 90, 90)]
    want = {'sugar_cane': [(f'gems:block/{n}', 0, 0) for n in ('plant_top/ruby_rose_bush', 'ruby_rose', 'ruby_rose_bush', 'ruby_sapling', 'ruby_wheat', 'ruby_wheat-1', 'ruby_wheat-2')], 'spruce_leaves': [('gems:block/ruby_grate', 0, 0), ('gems:block/ruby_leaves', 0, 0)], 'waxed_lightning_rod': lies('gems:block/ruby_rod') + [('gems:block/unseen/drive_shaft', 0, 0)],
            'sculk_sensor': [('gems:block/pedestal', 0, y) for y in (0, 90, 180, 270)]}
    # (A fence and a wall that join nothing are posts, on rods that stand.)
    posts = [('gems:block/fence_post/ruby_fence', 0, 0), ('gems:block/wall_post/ruby_brick_wall', 0, 0)]
    want['waxed_lightning_rod'] = sorted(want['waxed_lightning_rod'] + posts)
    wet = {**want, 'sugar_cane': [], 'spruce_leaves': [('gems:block/ruby_grate', 0, 0)], 'waxed_lightning_rod': sorted(lies('gems:block/ruby_rod') + posts)}
    expect({b: sorted(v) for b, v in WET.items()} == wet, f'those that can stand in water are on as many states that are in water, and look the same ({WET})')
    expect({b: sorted(v) for b, v in SPARE.items()} == want and sizes == {'sugar_cane': 16, 'spruce_leaves': 28, 'waxed_lightning_rod': 24, 'sculk_sensor': 96} and others == game
           and grate == {'parent': 'minecraft:block/cube_all', 'textures': {'all': 'gems:block/ruby_grate'}}
           and sorted(n for n in names if n.startswith('assets/minecraft/blockstates/') and n.endswith('.json')) == sorted(f'assets/minecraft/blockstates/{n}.json' for n in ('note_block', *game, *CUTS, *SWINGS.values(), *BARRIERS, BARS, 'light_weighted_pressure_plate', 'heavy_weighted_pressure_plate', 'kelp')),
           f'blocks light goes through are on spare states of vanilla blocks of their shape ({SPARE}, {sizes}, {others}, {grate})')
    expect(nothing == {'textures': {'particle': 'gems:block/drive_shaft'}} and item == {'model': {'type': 'minecraft:model', 'model': 'gems:block/drive_shaft'}}
           and drawn == {'parent': 'gems:model/shaft', 'textures': {'particle': 'gems:block/drive_shaft'}},
           f'a block that is not drawn has an empty model, and its item the plugin\'s model ({nothing}, {item}, {drawn})')
    expect(rose == {'parent': 'minecraft:block/cross', 'textures': {'cross': 'gems:block/ruby_rose'}} and seeds[1] == {'parent': 'minecraft:item/generated', 'textures': {'layer0': 'gems:item/ruby_wheat'}},
           f'a plant is drawn as two pictures that cross, and its item as a flat picture ({rose}, {seeds})')
    faces = lambda m: [(e['from'], e['to'], len(e['faces'])) for e in m.get('elements', [])] if isinstance(m, dict) else m
    expect(faces(box) == [([6, 0, 6], [10, 16, 10], 6)] and all(box['textures'][s] == 'gems:block/ruby_rod' for s in ('front', 'back', 'left', 'right')) and stand == {'parent': 'gems:model/pedestal', 'textures': {'particle': 'gems:block/pedestal'}}
           and len(json.loads(z.read('assets/gems/models/model/pedestal.json')).get('elements', [])) == 4,
           f'a smaller block without a model is a box with its pictures, one with a model is that ({box}, {stand})')
    # Stairs and slabs are on waxed copper ones, each state with the model and the turn the
    # game gives its own (`uvlock` keeps the bricks level), and the wet ones look the same.
    try:
        cut = {b: json.loads(z.read(f'assets/minecraft/blockstates/{b}.json'))['variants'] for b in CUTS}
        forms = {n: model(f'models/block/{n}') for n in ('ruby_brick_stairs', 'inner_stairs/ruby_brick_stairs', 'outer_stairs/ruby_brick_stairs', 'ruby_brick_slab', 'slab_top/ruby_brick_slab', 'double_slab/ruby_brick_slab')}
    except Exception as e:
        cut, forms = {b: {} for b in CUTS}, repr(e)
    of = lambda folder='', **turn: {'model': f'gems:block/{folder}ruby_brick_stairs', **turn, **({'uvlock': True} if turn else {})}
    stairs, slab = (cut[b] for b in CUTS)
    known = {'facing=east,half=bottom,shape=straight': of(), 'facing=north,half=bottom,shape=straight': of(y=270), 'facing=east,half=top,shape=straight': of(x=180),
             'facing=east,half=bottom,shape=inner_left': of('inner_stairs/', y=270), 'facing=east,half=bottom,shape=outer_right': of('outer_stairs/'),
             'facing=south,half=top,shape=outer_right': of('outer_stairs/', x=180, y=180)}
    got = {k: [stairs.get(f'{k},waterlogged={w}') for w in ('false', 'true')] for k in known}
    halves = {k: v.get('model') for k, v in slab.items()}
    expect(got == {k: [v, v] for k, v in known.items()} and len(stairs) == 80 and all(v['model'].startswith('gems:') for v in stairs.values())
           and halves == {f'type={t},waterlogged={w}': f'gems:block/{f}ruby_brick_slab' for t, f in (('bottom', ''), ('top', 'slab_top/'), ('double', 'double_slab/')) for w in ('true', 'false')},
           f'stairs and slabs are on the states of waxed copper ones, turned as the game turns those ({got}, {len(stairs)}, {halves})')
    parents = {'ruby_brick_stairs': 'stairs', 'inner_stairs/ruby_brick_stairs': 'inner_stairs', 'outer_stairs/ruby_brick_stairs': 'outer_stairs', 'ruby_brick_slab': 'slab', 'slab_top/ruby_brick_slab': 'slab_top', 'double_slab/ruby_brick_slab': 'cube_bottom_top'}
    expect(isinstance(forms, dict) and {n: m['parent'] for n, m in forms.items()} == {n: f'minecraft:block/{m}' for n, m in parents.items()}
           and all(set(m['textures'].values()) <= {t for t in m['textures'].values() if f"assets/gems/textures/{t.split(':')[1]}.png" in names} for m in forms.values()),
           f'their models are the game\'s with the plugin\'s pictures ({forms})')
    # Doors and the like are on the states with redstone power of vanilla ones; the states
    # without look as the game has them.
    try:
        swings = {n: json.loads(z.read(f'assets/minecraft/blockstates/{b}.json'))['variants'] for n, b in SWINGS.items()}
        forms = {n: model(f'models/block/{n}') for n in ('door_bottom_left/ruby_door', 'door_top_right_open/ruby_door', 'ruby_trapdoor', 'trapdoor_open/ruby_trapdoor', 'ruby_gate', 'gate_wall_open/ruby_gate')}
        icons = {n: (model(f'items/{n}'), f'assets/gems/textures/item/{n}.png' in names) for n in ('ruby_door', 'ruby_trapdoor', 'ruby_gate')}
    except Exception as e:
        swings, forms, icons = {n: {} for n in SWINGS}, repr(e), None
    ours = {n: {k for k, v in s.items() if v['model'].startswith('gems:')} for n, s in swings.items()}
    expect(ours == {n: {k for k in states_of(b) if 'powered=true' in k} for n, b in SWINGS.items()} and all(set(swings[n]) == set(states_of(b)) for n, b in SWINGS.items()),
           f'a door, a trapdoor and a gate are on the states with redstone power of vanilla ones ({ {n: len(k) for n, k in ours.items()} })')
    known = {('gems:ruby_door', 'facing=east,half=lower,hinge=left,open=false,powered=true'): {'model': 'gems:block/door_bottom_left/ruby_door'},
             ('gems:ruby_door', 'facing=north,half=upper,hinge=right,open=true,powered=true'): {'model': 'gems:block/door_top_right_open/ruby_door', 'y': 180},
             ('gems:ruby_door', 'facing=north,half=upper,hinge=right,open=true,powered=false'): {'model': 'minecraft:block/copper_door_top_right_open', 'y': 180},
             ('gems:ruby_trapdoor', 'facing=south,half=bottom,open=true,powered=true,waterlogged=true'): {'model': 'gems:block/trapdoor_open/ruby_trapdoor', 'y': 180},
             ('gems:ruby_trapdoor', 'facing=south,half=bottom,open=true,powered=false,waterlogged=true'): {'model': 'minecraft:block/iron_trapdoor_open', 'y': 180},
             ('gems:ruby_gate', 'facing=west,in_wall=true,open=true,powered=true'): {'model': 'gems:block/gate_wall_open/ruby_gate', 'y': 90, 'uvlock': True},
             ('gems:ruby_gate', 'facing=west,in_wall=false,open=false,powered=false'): {'model': 'minecraft:block/oak_fence_gate', 'y': 90, 'uvlock': True}}
    got = {k: swings[k[0]].get(k[1]) for k in known}
    expect(got == known, f'each state has the model and the turn the game gives its own ({ {k: v for k, v in got.items() if v != known[k]} })')
    parents = {'door_bottom_left/ruby_door': 'door_bottom_left', 'door_top_right_open/ruby_door': 'door_top_right_open', 'ruby_trapdoor': 'template_orientable_trapdoor_bottom',
               'trapdoor_open/ruby_trapdoor': 'template_orientable_trapdoor_open', 'ruby_gate': 'template_fence_gate', 'gate_wall_open/ruby_gate': 'template_fence_gate_wall_open'}
    expect(isinstance(forms, dict) and {n: m['parent'] for n, m in forms.items()} == {n: f'minecraft:block/{m}' for n, m in parents.items()}
           and all({f"assets/gems/textures/{t.split(':')[1]}.png" for t in m['textures'].values()} <= names for m in forms.values()),
           f'their models are the game\'s with the plugin\'s pictures ({forms})')
    expect(icons and icons['ruby_door'][1] and [i['model']['model'] for i, _ in icons.values()] == ['gems:item/ruby_door', 'gems:block/ruby_trapdoor', 'gems:block/ruby_gate'],
           f'the door\'s item is a flat picture, the others look like the block ({icons})')
    # A fence, a wall and a pane are put together from the game's models with the plugin's pictures.
    try:
        kinds = {n: model(f'models/block/{n}') for n in ('ruby_fence', 'fence_post/ruby_fence', 'fence_side/ruby_fence', 'ruby_brick_wall', 'wall_post/ruby_brick_wall', 'wall_side/ruby_brick_wall', 'wall_side_tall/ruby_brick_wall',
                                                         'pane_post/ruby_pane', 'pane_side/ruby_pane', 'pane_side_alt/ruby_pane', 'pane_noside/ruby_pane', 'pane_noside_alt/ruby_pane')}
        icons = [model(f'items/{n}')['model']['model'] for n in ('ruby_fence', 'ruby_brick_wall', 'ruby_pane')]
    except Exception as e:
        kinds, icons = repr(e), None
    parents = {'ruby_fence': 'fence_inventory', 'fence_post/ruby_fence': 'fence_post', 'fence_side/ruby_fence': 'fence_side', 'ruby_brick_wall': 'wall_inventory',
               'wall_post/ruby_brick_wall': 'template_wall_post', 'wall_side/ruby_brick_wall': 'template_wall_side', 'wall_side_tall/ruby_brick_wall': 'template_wall_side_tall',
               **{f'pane_{n}/ruby_pane': f'template_glass_pane_{n}' for n in ('post', 'side', 'side_alt', 'noside', 'noside_alt')}}
    expect(isinstance(kinds, dict) and {n: m['parent'] for n, m in kinds.items()} == {n: f'minecraft:block/{m}' for n, m in parents.items()}
           and all({f"assets/gems/textures/{t.split(':')[1]}.png" for t in m['textures'].values()} <= names for m in kinds.values()) and icons == ['gems:block/ruby_fence', 'gems:block/ruby_brick_wall', 'gems:item/ruby_pane'],
           f'fences, walls and panes are the game\'s models with the plugin\'s pictures, and the pane\'s item is flat ({kinds}, {icons})')
    status, body, headers = http(p.get('url', ''), 'HEAD') if p else (0, b'', {})
    expect(status == 200 and body == b'' and headers.get('Content-Length') == str(size), f'a HEAD request gets the size without the file ({status}, {headers})')
    status, _, _ = http(f'http://{host}:{port}/flint-pack/{"0" * 40}.zip')
    other, _, _ = http(f'http://{host}:{port}/ops.json')
    expect(status == 404 and other == 404, f'nothing else is served on the game port ({status}, {other})')

    # A player may decline the pack and still plays.
    loner = Bot('NoPack', f'{out}/NoPack', decline=True)
    try:
        for _ in range(80):
            loner.pump(0.05)
            if loner.pos and loner.id: break
    except (EOFError, OSError):
        pass
    expect(loner.pack and loner.id and loner.pos, f'a player who declines the pack still joins ({loner.pack and loner.pack["url"]}, entity {loner.id})')
    EXTRA_JOINS += 1 if loner.id else 0
    try: loner.sock.close()
    except OSError: pass
    op.pump(0.3)

    # The plugin hands out its items by id; the client receives a vanilla item with the
    # components that give it its look, name and stack size.
    op.run('clear')
    op.pump(0.3)
    r = list(op.run('gems', 0.8))
    expect(any('A magic wand, 8 rubies' in x for x in r), f'/gems gives the plugin\'s items ({r})')
    carrier = item_id('recovery_compass')
    wand, ruby = op.slots.get((0, 36)), op.slots.get((0, 37))
    wp, rp = patch(op.comps.get((0, 36), b'\0\0')), patch(op.comps.get((0, 37), b'\0\0'))
    expect(wand == (carrier, 1) and wp == {'item_model': 'gems:wand', 'item_name': 'Magic Wand', 'max_stack_size': 1, 'glint': True, 'custom_data': {'flint:item': 'gems:wand'}, 'use_cooldown': (0.05, 'gems:wand'), 'rarity': 'common'},
           f'the wand arrives with its model, name, stack size of 1 and glint ({wand}, {wp})')
    expect(ruby == (carrier, 8) and rp == {'item_model': 'gems:ruby', 'item_name': 'Ruby', 'custom_data': {'flint:item': 'gems:ruby'}, 'use_cooldown': (0.05, 'gems:ruby'), 'rarity': 'common'}, f'the rubies arrive as one stack with their model and name ({ruby}, {rp})')
    ore, block = op.slots.get((0, 38)), op.slots.get((0, 39))
    op_, bp = patch(op.comps.get((0, 38), b'\0\0')), patch(op.comps.get((0, 39), b'\0\0'))
    expect(ore == (carrier, 4) and op_ == {'item_model': 'gems:ruby_ore', 'item_name': 'Ruby Ore', 'custom_data': {'flint:item': 'gems:ruby_ore'}, 'use_cooldown': (0.05, 'gems:ruby_ore'), 'rarity': 'common'}
           and block == (carrier, 4) and bp == {'item_model': 'gems:ruby_block', 'item_name': 'Block of Ruby', 'custom_data': {'flint:item': 'gems:ruby_block'}, 'use_cooldown': (0.05, 'gems:ruby_block'), 'rarity': 'common'},
           f'the blocks arrive as items with their model and name ({ore}, {op_}, {block}, {bp})')
    r = list(op.run('gems count'))
    expect(any('You hold 8 rubies' in x for x in r), f'the plugin finds its items in an inventory by id ({r})')
    # An icon: a private-use character the pack's fonts give a picture, in a chat line.
    try:
        fonts = [json.loads(z.read(f'assets/minecraft/font/{f}.json')).get('providers') for f in ('default', 'uniform')]
        glyph = z.read('assets/gems/textures/font/gem.png')
    except Exception as e:
        fonts, glyph = [repr(e)], b''
    want = [{'type': 'bitmap', 'file': 'gems:font/gem.png', 'ascent': 7, 'height': 8, 'chars': ['\ue300']}]
    expect(fonts == [want, want] and glyph == png, f'the pack\'s fonts show the plugin\'s icon for a character of its own ({fonts}, {len(glyph)} bytes)')
    expect(any(x == 'You hold 8 rubies \ue300' or x == '§dYou hold 8 rubies §f\ue300' for x in r), f'the plugin puts its icon into a chat line ({r})')
    expect(passed(op, 'if items entity @s hotbar.1 minecraft:recovery_compass[minecraft:custom_data~{"flint:item":"gems:ruby"}]'), 'vanilla commands see the item with its mark')

    # Stack sizes: a second wand takes its own slot, more rubies join the stack.
    op.run('gems', 0.8)
    expect(op.slots.get((0, 37)) == (carrier, 16) and op.slots.get((0, 36)) == (carrier, 1) and op.slots.get((0, 40)) == (carrier, 1)
           and patch(op.comps.get((0, 40), b'\0\0')).get('item_model') == 'gems:wand' and op.slots.get((0, 38)) == (carrier, 8),
           f'wands do not stack, rubies and blocks do ({[op.slots.get((0, k)) for k in (36, 37, 38, 39, 40)]})')

    # Using the wand reaches the plugin as the wand: it spends a ruby for speed.
    op.send(54, struct.pack('>h', 0))
    op.pump(0.2); op.pk.clear(); op.sounds.clear()
    op.use_item(0.0, 0.0)
    op.pump(0.8)
    used = bars(op)
    expect(any('Rubies left: 15' in b for b in used) and op.slots.get((0, 37)) == (carrier, 15), f'using the wand spends a ruby ({used}, {op.slots.get((0, 37))})')
    expect(passed(op, 'if entity @s[nbt={active_effects:[{id:"minecraft:speed"}]}]') and any(n == 'gems:chime' for n, *_ in op.sounds),
           f'the wand gives its effect and sound ({[n for n, *_ in op.sounds][-3:]})')
    # That sound is the plugin's own: its recording is in the pack, under the name that is
    # sent, and it goes by the slider and as far as the plugin says.
    status, body, _ = http(op.pack['url']) if op.pack else (0, b'', {})
    listed, recording = {}, b''
    try:
        z = zipfile.ZipFile(io.BytesIO(body))
        listed = json.loads(z.read('assets/gems/sounds.json'))['chime']
        recording = z.read('assets/gems/sounds/%s.ogg' % listed['sounds'][0]['name'].split(':')[1])
    except Exception as e:
        print('ERR sounds', repr(e))
    expect(listed.get('subtitle') == 'A gem rings' and listed['sounds'][0]['attenuation_distance'] == 24 and recording[:4] == b'OggS' and recording[28:35] == b'\x01vorbis',
           f'the pack has the sound and its recording ({listed}, {len(recording)} bytes)')
    user.catch_up(); op.sounds.clear(); user.sounds.clear()
    here = op.pos
    for off, near in ((20, True), (30, False)):
        op.run(f'tp PlugUser {here[0] + off} {here[1]} {here[2]}', 0.3)
        user.pump(0.3); user.sounds.clear()
        op.run('gems chime', 0.3); user.pump(0.3)
        heard = [(n, src) for n, src, *_ in user.sounds if n == 'gems:chime']
        expect(heard == ([('gems:chime', 7)] if near else []), f'a sound that carries 24 blocks is {"heard" if near else "not heard"} {off} blocks away ({user.sounds})')
    op.run('tp PlugUser PlugOp', 0.3)
    op.pk.clear()
    op.run('gems hush', 0.3)
    expect([d for p, d in op.pk if p == 122] == [b'\x02' + st('gems:chime')], f'and a plugin can stop it ({[d for p, d in op.pk if p == 122]})')
    # A ruby in the hand is not a wand.
    op.send(54, struct.pack('>h', 1))
    op.pump(0.2); op.pk.clear()
    op.use_item(0.0, 0.0)
    op.pump(0.5)
    expect(not any('Rubies' in b or 'wand' in b for b in bars(op)) and op.slots.get((0, 37)) == (carrier, 15), f'another item does not act as the wand ({bars(op)})')

    # Dropped, the item is still the plugin's item (and so when picked up again).
    op.drop_one()
    op.pump(0.5)
    expect(passed(op, 'if entity @e[type=item,nbt={Item:{components:{"minecraft:custom_data":{"flint:item":"gems:ruby"}}}}]'), 'a dropped ruby is still a ruby')
    op.run('kill @e[type=item]')

    # A creative client sends the item back as it knows it (moving it in its inventory):
    # the server reads it as the plugin's item.
    javabot.ITEM['recovery_compass'] = carrier
    data = b'\x0a' + b'\x08' + struct.pack('>H', 10) + b'flint:item' + struct.pack('>H', 9) + b'gems:ruby' + b'\0'
    name = b'\x08' + struct.pack('>H', 4) + b'Ruby'
    op.creative(42, 'recovery_compass', 5, [(10, st('gems:ruby')), (9, name), (0, data)])
    op.pump(0.4)
    r = list(op.run('gems count'))
    expect(any('You hold 19 rubies' in x for x in r), f'a stack a creative client sends back is still the plugin\'s item ({r})')
    # Vanilla commands take the plugin's ids.
    op.run('give PlugOp gems:ruby 3')
    r = list(op.run('gems count'))
    left = list(op.run('clear PlugOp gems:ruby 2')) + list(op.run('gems count'))
    expect(any('You hold 22 rubies' in x for x in r) and any('You hold 20 rubies' in x for x in left), f'/give and /clear know the plugin\'s items by id ({r}, {left})')

    # (Nothing decays or grows by itself meanwhile: real leaves, half a door on grass.)
    op.run('gamerule random_tick_speed 0', 0.2)
    states = gem_blocks(op, carrier, own, states) + see_through(op)
    shaped = {**shapes(op), **cuts(op), **swinging(op)}
    op.run('gamerule random_tick_speed 3', 0.2)
    companion(op, out, *states, shaped, joining(op), flat(op))
    machines(op)
    crusher(op)
    wet_blocks(op, states[2], shaped)
    structure(op)
    land(op)
    notes(op)
    holders(op)
    taps(op)
    wind_rose(op)
    plants(op)
    trees(op)
    used_up(op)

    # Players without the operator level get the plugin's answer, not its items...
    user.catch_up()  # with what happened while the operator played
    r = list(user.run('gems', 1.0))
    expect(any('You may not hand out gems' in x for x in r), f'the plugin decides who gets items ({r})')
    # ...until the server's owner gives them the plugin's permission.
    r = list(op.run('perm player PlugUser add gems.give', 0.5))
    got = list(user.run('gems', 1.0))
    check = list(op.run('perm check PlugUser gems.give'))
    expect('§aGave PlugUser gems.give' in r and any('A magic wand' in x for x in got) and '§aPlugUser has gems.give' in check,
           f'/perm gives a player a plugin\'s permission ({r}, {got}, {check})')
    r = list(op.run('perm player PlugUser remove gems.give', 0.5))
    check = list(op.run('perm check PlugUser gems.give'))
    expect('§aTook gems.give from PlugUser' in r and '§cPlugUser does not have gems.give' in check, f'/perm takes it away again ({r}, {check})')
    nodes = list(op.run('perm nodes'))
    expect('§egems.give§r (gems, level 2): Get a magic wand and gems with /gems' in nodes, f'/perm nodes lists what plugins declare ({nodes})')
    op.run('clear PlugUser')
    op.run('clear')
    op.run('effect clear PlugOp')
    op.send(54, struct.pack('>h', 0))
    op.pump(0.3)

SET_ENTITY_DATA = 102
ITEM_DISPLAY = 75
REMOVE_ENTITIES = 79

def display_values(d, last=14):
    """The display values (index 8 to 14) of a SET_ENTITY_DATA body: interpolation
    start and length, translation, scale and the two rotations, {index: value}."""
    eid, j = rvi(d, 0)
    out = {}
    while j < len(d) and d[j] != 0xff and d[j] <= last:
        idx = d[j]; ser, j = rvi(d, j + 1)
        if ser in (1, 14, 20): v, j = rvi(d, j)
        elif ser in (0, 8): v = d[j]; j += 1
        elif ser == 3: v = struct.unpack('>f', d[j:j+4])[0]; j += 4
        elif ser == 39: v = struct.unpack('>fff', d[j:j+12]); j += 12
        elif ser == 40: v = struct.unpack('>ffff', d[j:j+16]); j += 16
        else: break
        out[idx] = v
    return eid, out

def gem_cog(op, host, port):
    """A model of the plugin's own (API 0.16): /gems cog puts a spinning ruby cog over the
    player's head. Java gets an item display holding the carrier item with the cog as its
    item model, turned to stand on its edge; the spin is sent ahead as a rotation the
    client glides to (a turn a second: a quarter turn every five ticks)."""
    status, body, _ = http(op.pack['url']) if op.pack else (0, b'', {})
    names = set()
    try: names = set(zipfile.ZipFile(io.BytesIO(body)).namelist())
    except zipfile.BadZipFile: pass
    want = {'assets/gems/items/model/cog.json', 'assets/gems/models/model/cog.json', 'assets/gems/textures/block/model/cog/ruby.png', 'assets/gems/textures/block/model/cog/axle.png'}
    expect(want <= names, f'the Java pack holds the cog model and its pictures ({sorted(n for n in names if "cog" in n)})')
    x, y, z = op.pos
    op.pk.clear()
    r = op.run('gems cog', 0.2)
    m = [re.search(r'entity (\d+)', t) for t in r]
    eid = next((int(k.group(1)) for k in m if k), None)
    expect(eid is not None, f'/gems cog spawns a cog ({r})')
    op.pump(1.3)
    added = [d for p, d in op.pk if p == 1 and rvi(d, 0)[0] == eid]
    ty, j = rvi(added[0], rvi(added[0], 0)[1] + 16) if added else (None, 0)
    at = struct.unpack('>ddd', added[0][j:j+24]) if added else None
    expect(ty == ITEM_DISPLAY and at and abs(at[0] - (math.floor(x) + 0.5)) < 1e-6 and abs(at[1] - (math.floor(y) + 2.5)) < 1e-6,
           f'the cog is an item display at the middle of the block two over the head (type {ty} at {at})')
    values = [v for e, v in (display_values(d) for p, d in op.pk if p == SET_ENTITY_DATA) if e == eid]
    lefts = [v[13] for v in values if 13 in v]
    # A glide is sent when it changes (the client keeps the last one).
    glides = [v[9] for v in values if 9 in v]
    right = [v[14] for v in values if 14 in v]
    turns = [abs(sum(a * b for a, b in zip(lefts[k], lefts[k + 1]))) for k in range(len(lefts) - 1)]
    expect(right and max(abs(a - b) for a, b in zip(right[0], (0.0, 1.0, 0.0, 0.0))) < 1e-6, f'its right rotation turns the client\'s half turn back ({right[:1]})')
    expect(len(lefts) >= 5 and glides and glides[-1] == 5 and all(abs(t - math.cos(math.radians(45))) < 0.01 for t in turns[-3:]),
           f'it spins: a quarter turn further every five ticks, glided (glides {glides}, steps {[round(t, 3) for t in turns]})')
    there = f'@e[type=item_display,x={at[0]},y={at[1]},z={at[2]},distance=..0.01,limit=1]' if at else '@e[type=item_display,limit=1]'
    r = op.run(f'data get entity {there} item')
    expect(any('"minecraft:item_model": "gems:model/cog"' in t and '"flint:spin": 18.0f' in t for t in r), f'the server keeps the model and its spin in the display\'s item ({r})')
    op.run(f'kill {there}')

def gem_ride(op):
    """Riding (API 0.24): /gems ride seats the player on a cog the plugin moves by the keys
    its rider holds. The client is told who sits where, the rider goes where the cog is
    put, and getting off leaves no key held and no cog behind."""
    SET_PASSENGERS, PLAYER_INPUT = 110, 43
    FORWARD, JUMP, SHIFT, SPRINT = 1, 16, 32, 64
    op.run('tp PlugOp 72.5 ~ 100.5 0 0', 0.6)
    op.pk.clear()
    r = op.run('gems ride', 0.6)
    eid = next((int(m.group(1)) for m in (re.search(r'entity (\d+)', t) for t in r) if m), None)
    seats = []
    for p, d in op.pk:
        if p == SET_PASSENGERS:
            v, j = rvi(d, 0); n, j = rvi(d, j)
            who = []
            for _ in range(n):
                k, j = rvi(d, j); who.append(k)
            seats.append((v, who))
    expect(eid is not None and (eid, [op.id]) in seats, f'/gems ride seats the player on a cog ({r}, {seats})')
    def where(sel):
        t = ' '.join(op.run(f'data get entity {sel} Pos', 0.3))
        return [float(v) for v in re.findall(r'(-?[\d.]+(?:E-?\d+)?)d', t)]
    cog = '@e[type=item_display,x=72.5,z=100.5,distance=..40,sort=nearest,limit=1]'
    a = where(cog)
    op.send(PLAYER_INPUT, bytes([FORWARD | JUMP | SPRINT]))
    r = op.run('gems keys', 0.3)
    expect(any('Keys: forward jump sprint' in t for t in r), f'the plugin reads the keys a rider holds ({r})')
    op.send(PLAYER_INPUT, bytes([FORWARD | JUMP]))
    op.pump(1.0)
    op.send(PLAYER_INPUT, b'\0')
    op.pump(0.3)
    b, me = where(cog), where('PlugOp')
    expect(len(a) == 3 and len(b) == 3 and b[2] > a[2] + 2 and b[1] > a[1] + 2 and abs(b[0] - a[0]) < 0.01, f'and moves the cog by them, ahead and up ({a} -> {b})')
    expect(len(me) == 3 and len(b) == 3 and max(abs(me[k] - b[k]) for k in (0, 2)) < 0.01 and abs(me[1] - b[1]) < 1, f'its rider goes along ({me})')
    op.send(PLAYER_INPUT, bytes([SHIFT]))
    op.pump(0.4)
    op.send(PLAYER_INPUT, b'\0')
    op.pump(0.2)
    r = list(op.run('gems keys', 0.3))
    gone = op.run('execute unless entity ' + cog, 0.3)
    expect(any('Keys: none' in t for t in r) and any('Test passed' in t for t in gone), f'sneaking gets off, and the cog goes ({r} {gone})')

def gem_steer(op):
    """Holding a player still (API 0.56): /gems steer has the player steer a cog from where
    they stand. Their client is told that they walk, jump and fly at no speed (and does not
    zoom in for it), and still tells which keys are down, by which the plugin moves the cog."""
    PLAYER_INPUT, ABILITIES = 43, 66
    FORWARD, JUMP = 1, 16
    op.run('tp PlugOp 72.5 ~ 100.5 0 0', 0.6)
    def speeds():
        """Flying and walking speed, and what holds them: movement, jump, water."""
        sent = [tuple(round(v, 3) for v in struct.unpack('>ff', d[1:9])) for d in op.got(ABILITIES)]
        held = [[m for m in own_attributes(op, a) or [] if m[0] == 'flint:held_still'] for a in (STILL_SPEED, STILL_JUMP, STILL_WATER)]
        return sent[-1:], held
    r = list(op.run('gems steer', 0.6))
    eid = next((int(m.group(1)) for m in (re.search(r'entity (\d+)', t) for t in r) if m), None)
    sent, held = speeds()
    expect(eid is not None and sent == [(0.0, 0.0)] and held == [[('flint:held_still', v)] for v in (-1.0, -1.0, 1.0)], f'/gems steer holds the player still ({r}, {sent}, {held})')
    cog = '@e[type=item_display,x=72.5,z=103.5,distance=..40,sort=nearest,limit=1]'
    def where(): return [float(v) for v in re.findall(r'(-?[\d.]+(?:E-?\d+)?)d', ' '.join(op.run(f'data get entity {cog} Pos', 0.3)))]
    a = where()
    op.send(PLAYER_INPUT, bytes([FORWARD | JUMP])); op.pump(1.0)
    op.send(PLAYER_INPUT, b'\0'); op.pump(0.3)
    b = where()
    expect(len(a) == 3 and len(b) == 3 and b[2] > a[2] + 2 and b[1] > a[1] + 2, f'and their keys move the cog ({a} -> {b})')
    r = list(op.run('gems steer', 0.6))
    sent, held = speeds()
    gone = passed(op, 'unless entity ' + cog)
    expect(sent == [(0.05, 0.1)] and held == [[], [], []] and gone, f'once more lets them go, and the cog goes ({r}, {sent}, {held}, {gone})')

# The numbers of the attributes that hold a player still, as the client is told them.
STILL_SPEED, STILL_JUMP, STILL_WATER = 26, 19, 37

# The properties of the blocks that carry plugin blocks, in the order that numbers states.
FLAG = ['true', 'false']
PROPS = {
    'sugar_cane': [('age', [str(i) for i in range(16)])],
    'spruce_leaves': [('distance', list('1234567')), ('persistent', FLAG), ('waterlogged', FLAG)],
    'waxed_lightning_rod': [('facing', ['north', 'east', 'south', 'west', 'up', 'down']), ('powered', FLAG), ('waterlogged', FLAG)],
    'sculk_sensor': [('power', [str(i) for i in range(16)]), ('sculk_sensor_phase', ['inactive', 'active', 'cooldown']), ('waterlogged', FLAG)],
    'waxed_cut_copper_stairs': [('facing', ['north', 'south', 'west', 'east']), ('half', ['top', 'bottom']), ('shape', ['straight', 'inner_left', 'inner_right', 'outer_left', 'outer_right']), ('waterlogged', FLAG)],
    'waxed_cut_copper_slab': [('type', ['top', 'bottom', 'double']), ('waterlogged', FLAG)],
    'waxed_copper_door': [('facing', ['north', 'south', 'west', 'east']), ('half', ['upper', 'lower']), ('hinge', ['left', 'right']), ('open', FLAG), ('powered', FLAG)],
    'iron_trapdoor': [('facing', ['north', 'south', 'west', 'east']), ('half', ['top', 'bottom']), ('open', FLAG), ('powered', FLAG), ('waterlogged', FLAG)],
    'oak_fence_gate': [('facing', ['north', 'south', 'west', 'east']), ('in_wall', FLAG), ('open', FLAG), ('powered', FLAG)],
}

for _wall in (*BARRIERS, 'cobblestone_wall'):
    PROPS[_wall] = [('east', ['none', 'low', 'tall']), ('north', ['none', 'low', 'tall']), ('south', ['none', 'low', 'tall']), ('up', FLAG), ('waterlogged', FLAG), ('west', ['none', 'low', 'tall'])]
for _bars in (BARS, 'iron_bars', 'oak_fence'):
    PROPS[_bars] = [(n, FLAG) for n in ('east', 'north', 'south', 'waterlogged', 'west')]
for _plate in FLATS[:2]:
    PROPS[_plate] = [('power', [str(i) for i in range(16)])]
PROPS['tripwire'] = [(n, FLAG) for n in ('attached', 'disarmed', 'east', 'north', 'powered', 'south', 'west')]
PROPS['kelp'] = [('age', [str(i) for i in range(26)])]
# And what carries what hangs and what one climbs.
PROPS['waxed_copper_chain'] = [('axis', ['x', 'y', 'z']), ('waterlogged', FLAG)]
PROPS['waxed_copper_lantern'] = [('hanging', FLAG), ('waterlogged', FLAG)]
PROPS['cave_vines'] = [('age', [str(i) for i in range(26)]), ('berries', FLAG)]
PROPS['polished_blackstone_button'] = [('face', ['floor', 'wall', 'ceiling']), ('facing', ['north', 'south', 'west', 'east']), ('powered', FLAG)]
PROPS['tripwire_hook'] = [('attached', FLAG), ('facing', ['north', 'south', 'west', 'east']), ('powered', FLAG)]
PROPS['weeping_vines'] = [('age', [str(i) for i in range(26)])]
PROPS['sugar_cane'] = [('age', [str(i) for i in range(16)])]
PROPS['crimson_shelf'] = PROPS['warped_shelf'] = [('facing', ['north', 'south', 'west', 'east']), ('powered', FLAG), ('side_chain', ['unconnected', 'right', 'center', 'left']), ('waterlogged', FLAG)]

def states_of(block):
    """Every state of a block, as commands and packs write it, in the game's order."""
    out = ['']
    for name, values in PROPS[block]:
        out = [f'{s},{name}={v}'.strip(',') for s in out for v in values]
    return out

def offset(block, state):
    """A state's place among its block's states."""
    p, n = dict(kv.split('=') for kv in state.split(',')), 0
    for name, values in PROPS[block]:
        n = n * len(values) + values.index(p[name])
    return n

def see_through(op):
    """Plugin blocks light goes through (API 0.17). The ruby grate is sent as the leaf
    state whose model the pack replaced, real leaves never as that one. The drive shaft, a
    thin rod, is a state of nothing, and a rod (a model) turns in its place until the block
    is broken. Returns the states the grate and the shaft (lying along x and y) are sent as."""
    op.run('kill @e[type=item_display]')
    op.run('tp PlugOp 72.5 ~ 88.5', 0.6)
    x, fy, z = 72, int(round(op.pos[1])), 88
    real, grate, side = (x + 2, fy, z), (x + 2, fy, z + 1), (x - 3, fy, z + 1)
    op.events.clear()
    op.run('setblock %d %d %d minecraft:spruce_leaves' % real)
    first = updates(op, real)
    plain = first[-1] if first else -1000
    base = plain - 27
    want = {m: base + offset('spruce_leaves', s) for (m, _, _), s in SPARE['spruce_leaves'].items()}
    shown = []
    for s in SPARE['spruce_leaves'].values():
        op.run('setblock %d %d %d minecraft:air' % real)
        op.events.clear()
        op.run('setblock %d %d %d minecraft:spruce_leaves[%s]' % (real + (s,)))
        shown += updates(op, real)
    expect(shown and set(shown) == {plain} and plain not in want.values(), f'real leaves are never sent as a state that shows a plugin block ({shown}, {plain}, {want})')
    op.run('setblock %d %d %d minecraft:air' % real)

    op.run('item replace entity PlugOp hotbar.7 with gems:ruby_grate 4')
    op.run('item replace entity PlugOp hotbar.8 with gems:drive_shaft 4')
    op.send(54, struct.pack('>h', 7)); op.pump(0.2)
    op.events.clear(); op.sounds.clear()
    op.use_on(grate[0], fy - 1, grate[2], 1); op.pump(0.4)
    sent, placed = updates(op, grate), [n for n, *_ in op.sounds if n.endswith('.place')]
    expect(sent and set(sent) == {want.get('gems:block/ruby_grate')} and placed == ['minecraft:block.iron.place'] and passed(op, 'if block %d %d %d gems:ruby_grate' % grate),
           f'the grate is sent as the leaf state the pack shows it on, and sounds like metal ({sent}, {want}, {placed})')

    # The drive shaft against the east face of a stone lies east to west, and its rod with
    # it: an item display at the block's middle that keeps turning.
    op.run('setblock %d %d %d minecraft:stone' % side)
    op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    lying = (side[0] + 1, side[1], side[2])
    op.events.clear(); op.pk.clear()
    op.use_on(*side, 5); op.pump(1.0)
    sent, rods = updates(op, lying), []
    for p, d in op.pk:
        if p != 1: continue
        eid, j = rvi(d, 0); ty, j = rvi(d, j + 16)
        at = struct.unpack('>ddd', d[j:j+24])
        if ty == ITEM_DISPLAY and all(abs(a - (b + 0.5)) < 1e-6 for a, b in zip(at, lying)): rods.append(eid)
    lefts = [v[13] for e, v in (display_values(d) for p, d in op.pk if p == SET_ENTITY_DATA) if e in rods and 13 in v]
    expect(len(set(sent)) == 1 and passed(op, 'if block %d %d %d gems:drive_shaft[axis=x]' % lying), f'the drive shaft lies along the face it is placed against ({sent})')
    r = op.run('data get entity @e[type=item_display,x=%.1f,y=%.1f,z=%.1f,distance=..0.01,limit=1] item' % tuple(v + 0.5 for v in lying))
    expect(len(rods) == 1 and len(set(lefts)) >= 2 and any('"minecraft:item_model": "gems:model/shaft"' in t for t in r),
           f'a rod turns in the drive shaft\'s place ({rods}, {len(lefts)} rotations, {r})')
    # Standing up it is another rod to walk against, so another state of a lightning rod.
    op.events.clear()
    op.use_on(lying[0] + 1, fy - 1, lying[2] + 2, 1); op.pump(0.4)
    up = (lying[0] + 1, fy, lying[2] + 2)
    stands = updates(op, up)
    # (The pack names all the ways it lies alike, so ask for each what the client is shown.)
    expect(len(set(stands)) == 1 and stands[0] - sent[0] == offset('waxed_lightning_rod', 'facing=up,powered=true,waterlogged=false') - offset('waxed_lightning_rod', 'facing=east,powered=true,waterlogged=false')
           and passed(op, 'if block %d %d %d gems:drive_shaft[axis=y]' % up), f'each way it lies is a rod that way ({stands}, {sent})')
    op.pk.clear()
    # (With an empty hand: the wand in the first slot digs nothing.)
    op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    op.dig(*lying); op.pump(0.5)
    op.send(54, struct.pack('>h', 0))
    gone = []
    for d in op.got(REMOVE_ENTITIES):
        n, j = rvi(d, 0)
        for _ in range(n):
            e, j = rvi(d, j); gone.append(e)
    expect(rods and rods[0] in gone and passed(op, 'if block %d %d %d minecraft:air' % lying), f'breaking the drive shaft takes its rod away ({rods}, {gone})')
    for at in (side, grate, up):
        op.run('setblock %d %d %d minecraft:air' % at)
    op.run('kill @e[type=item_display]')
    op.run('item replace entity PlugOp hotbar.7 with minecraft:air')
    op.run('item replace entity PlugOp hotbar.8 with minecraft:air')
    wet = {m: base + offset('spruce_leaves', s) for (m, _, _), s in WET['spruce_leaves'].items()}
    return [wet.get('gems:block/ruby_grate'), want.get('gems:block/ruby_grate')], (sent[0], stands[0])

def shapes(op):
    """Plugin blocks that are not full cubes (API 0.18): sent as the states of a lightning
    rod and of a sculk sensor whose models the pack replaced, which real ones never are.
    Returns the states each of them is sent as, dry and in water."""
    op.run('tp PlugOp 72.5 ~ 88.5', 0.6)
    x, fy, z = 72, int(round(op.pos[1])), 88
    at = (x + 2, fy, z)
    def sent(block, hears=False):
        op.run('setblock %d %d %d minecraft:air' % at)
        op.events.clear()
        op.run('setblock %d %d %d %s' % (at + (block,)))
        got = list(updates(op, at))
        # A real sensor that hears a slime land goes on to other states: how it was put there
        # is what counts.
        return got[0] if got and (hears or len(set(got)) == 1) else -100000
    # A resting sculk sensor is what it is, which says where its states begin; waxed rods
    # are sent as bare ones, so the plugin's say where theirs begin.
    sensors = sent('minecraft:sculk_sensor', True) - offset('sculk_sensor', 'power=0,sculk_sensor_phase=inactive,waterlogged=false')
    turns = {(m, rx, ry): sensors + offset('sculk_sensor', s) for (m, rx, ry), s in SPARE['sculk_sensor'].items()}
    pedestals = {y: sent('gems:pedestal[facing=%s]' % f) for f, y in (('north', 0), ('east', 90), ('south', 180), ('west', 270))}
    expect({('gems:block/pedestal', 0, y): s for y, s in pedestals.items()} == turns, f'the pedestal is sent as the sculk sensor states the pack shows it on ({pedestals}, {turns})')
    real = [sent('minecraft:sculk_sensor[power=%d]' % n, True) for n in range(1, 5)]
    expect(set(real) == {sensors + offset('sculk_sensor', 'power=0,sculk_sensor_phase=inactive,waterlogged=false')}, f'real sculk sensors are never sent as those ({real}, {turns})')
    rods = {a: sent('gems:ruby_rod[axis=%s]' % a) for a in 'xyz'}
    lies = {'x': (90, 90), 'y': (0, 0), 'z': (90, 0)}
    bases = {rods[a] - offset('waxed_lightning_rod', SPARE['waxed_lightning_rod'][('gems:block/ruby_rod', *lies[a])]) for a in 'xyz'}
    bare = [sent('minecraft:lightning_rod[facing=%s]' % f) for f in ('north', 'up')]
    waxed = [sent('minecraft:waxed_lightning_rod[facing=%s]' % f) for f in ('north', 'up')]
    expect(len(bases) == 1 and bare == waxed and not any(min(bases) <= s < min(bases) + 24 for s in waxed),
           f'the ruby rod is sent as the waxed lightning rod states the pack shows it on, and real waxed rods as bare ones, which look the same ({rods}, {bases}, {bare}, {waxed})')
    op.run('setblock %d %d %d minecraft:air' % at)
    # Its item lies the rod along the face it is put against, and a pedestal's front faces
    # the player.
    op.run('item replace entity PlugOp hotbar.8 with gems:pedestal 4')
    op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    op.use_on(at[0], fy - 1, at[2], 1); op.pump(0.4)
    expect(any(passed(op, 'if block %d %d %d gems:pedestal[facing=%s]' % (at + (f,))) for f in ('north', 'east', 'south', 'west')), 'a pedestal is placed with its item')
    # Things lie on it half a block up.
    op.run('summon item %d.5 %d %d.5 {Item:{id:"minecraft:stone",count:1},PickupDelay:32767}' % (at[0], fy + 1, at[2]), 1.0)
    r = op.run('execute positioned %.1f %.1f %.1f run data get entity @e[type=item,distance=..0.3,limit=1] Pos' % (at[0] + 0.5, fy + 0.5, at[2] + 0.5))
    expect(any(f'{fy + 0.5:.1f}d' in t for t in r), f'an item lies on it half a block up ({r})')
    op.run('kill @e[type=item]')
    op.run('setblock %d %d %d minecraft:air' % at)
    op.run('item replace entity PlugOp hotbar.8 with minecraft:air')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    wet = [sensors + offset('sculk_sensor', s) for s in WET['sculk_sensor'].values()], [min(bases) + offset('waxed_lightning_rod', s) for (m, _, _), s in WET['waxed_lightning_rod'].items() if m == 'gems:block/ruby_rod']
    return {'gems:pedestal': sorted([*pedestals.values(), *wet[0]]), 'gems:ruby_rod': sorted([*rods.values(), *wet[1]])}

def cuts(op):
    """Stairs and slabs of a plugin (API 0.51), sent as waxed copper ones whose models the pack
    replaced; real waxed ones are sent as those without wax, which look the same. They are
    placed, make corners and fill a place as vanilla's do. Returns the states each is sent as."""
    op.run('tp PlugOp 72.5 ~ 88.5 180 20', 0.6)
    x, fy, z = 72, int(round(op.pos[1])), 88
    at, behind = (x, fy, z - 2), (x, fy, z - 3)
    def put(block, pos=at):
        op.run('setblock %d %d %d minecraft:air' % pos, 0.1)
        op.events.clear()
        op.run('setblock %d %d %d %s' % (pos + (block,)))
        got = list(updates(op, pos))
        return got[-1] if got else -100000
    def states(carrier, own):
        """Where the carrier's states begin, by each of the states asked for."""
        # (A corner put down alone goes straight, so these are the ones that stay.)
        return {k: put(f'{own}[{k}]') - offset(carrier, k) for k in kinds[carrier]}
    kinds = {CUTS[0]: [f'facing={f},half={h},shape=straight,waterlogged={w}' for f in ('north', 'east') for h in ('top', 'bottom') for w in ('true', 'false')],
             CUTS[1]: ['type=top,waterlogged=false', 'type=bottom,waterlogged=true', 'type=double,waterlogged=false']}
    first = {}
    for carrier, own in zip(CUTS, ('gems:ruby_brick_stairs', 'gems:ruby_brick_slab')):
        at_ = states(carrier, own)
        first[carrier] = base = min(at_.values())
        size = 80 if 'stairs' in carrier else 6
        waxed, bare = ([put(f'minecraft:{b}[{k}]') for k in kinds[carrier]] for b in (carrier, carrier.replace('waxed_', '')))
        expect(set(at_.values()) == {base} and base > 0 and waxed == bare and not any(base <= s < base + size for s in waxed),
               f'{own} is sent as the states of {carrier}, and the real ones as those without wax ({at_}, {waxed}, {bare})')
    op.run('setblock %d %d %d minecraft:air' % at)

    # Placed with the item: they go up away from the player, and join vanilla's in a corner.
    held = lambda slot: (op.send(54, struct.pack('>h', slot)), op.pump(0.2))
    op.run('item replace entity PlugOp hotbar.7 with gems:ruby_brick_stairs 4')
    op.run('item replace entity PlugOp hotbar.8 with gems:ruby_brick_slab 4')
    held(7)
    op.events.clear(); op.sounds.clear()
    op.use_on(at[0], fy - 1, at[2], 1); op.pump(0.4)
    sent, placed = list(updates(op, at)), [n for n, *_ in op.sounds if n.endswith('.place')]
    straight = first[CUTS[0]] + offset(CUTS[0], 'facing=north,half=bottom,shape=straight,waterlogged=false')
    expect(sent and set(sent) == {straight} and placed == ['minecraft:block.stone.place'] and passed(op, 'if block %d %d %d gems:ruby_brick_stairs[facing=north,half=bottom,shape=straight]' % at),
           f'stairs are placed with their item and go up away from the player ({sent}, {straight}, {placed})')
    op.events.clear()
    op.run('setblock %d %d %d minecraft:oak_stairs[facing=west,half=bottom]' % behind, 0.6)
    corner, want = list(updates(op, at)), first[CUTS[0]] + offset(CUTS[0], 'facing=north,half=bottom,shape=outer_left,waterlogged=false')
    expect(corner and corner[-1] == want and passed(op, 'if block %d %d %d #minecraft:stairs[shape=outer_left]' % at), f'they make a corner with vanilla\'s stairs ({corner}, {want})')
    op.run('setblock %d %d %d minecraft:air' % behind, 0.4)
    # Things lie on the step half a block up.
    op.run('summon item %d.5 %d %.2f {Item:{id:"minecraft:stone",count:1},PickupDelay:32767}' % (at[0], fy + 1, at[2] + 0.8), 1.0)
    r = list(op.run('execute positioned %.1f %.1f %.2f run data get entity @e[type=item,distance=..0.3,limit=1] Pos' % (at[0] + 0.5, fy + 0.5, at[2] + 0.8)))
    expect(any(f'{fy + 0.5:.1f}d' in t for t in r), f'an item lies on the step half a block up ({r})')
    op.run('kill @e[type=item]')
    op.run('setblock %d %d %d minecraft:air' % at)

    # Two slabs fill a place, and dug by hand in survival each drops.
    held(8)
    op.use_on(at[0], fy - 1, at[2], 1); op.pump(0.4)
    one = passed(op, 'if block %d %d %d gems:ruby_brick_slab[type=bottom]' % at)
    op.events.clear()
    op.use_on(*at, 1); op.pump(0.4)
    sent, want = list(updates(op, at)), first[CUTS[1]] + offset(CUTS[1], 'type=double,waterlogged=false')
    expect(one and sent and sent[-1] == want and passed(op, 'if block %d %d %d #minecraft:slabs[type=double]' % at), f'a second slab in the same place fills it ({one}, {sent}, {want})')
    before = lying_or_held(op, 'gems:ruby_brick_slab')
    op.run('setblock %d %d %d minecraft:air destroy' % at, 0.6)
    drops = lying_or_held(op, 'gems:ruby_brick_slab') - before
    expect(drops == 2, f'and both drop when it breaks ({drops} besides {before})')
    op.run('kill @e[type=item]')
    r = list(op.run('recipe give PlugOp gems:ruby_brick_stairs')) + list(op.run('recipe give PlugOp gems:ruby_brick_slab'))
    expect(not any('nknown' in t for t in r), f'they have recipes ({r})')
    op.run('item replace entity PlugOp hotbar.7 with minecraft:air')
    op.run('item replace entity PlugOp hotbar.8 with minecraft:air')
    held(0)
    return {own: list(range(first[c], first[c] + n)) for c, own, n in ((CUTS[0], 'gems:ruby_brick_stairs', 80), (CUTS[1], 'gems:ruby_brick_slab', 6))}

def swinging(op):
    """A door, a trapdoor and a fence gate of a plugin (API 0.52), sent as the states with redstone
    power of vanilla ones, whose models the pack replaced; real ones are sent as those without,
    which look the same. They are placed, opened by hand or by redstone and dug as vanilla's
    are. Returns the states each is sent as."""
    op.run('tp PlugOp 72.5 ~ 88.5 180 20', 0.6)
    x, fy, z = 72, int(round(op.pos[1])), 88
    at, over, ground = (x, fy, z - 2), (x, fy + 1, z - 2), (x, fy - 1, z - 2)
    clear = lambda: op.run('fill %d %d %d %d %d %d minecraft:air' % (x - 1, fy, z - 3, x + 1, fy + 2, z - 2), 0.3)
    def put(block):
        op.run('setblock %d %d %d minecraft:air' % at, 0.1)
        op.events.clear()
        op.run('setblock %d %d %d %s' % (at + (block,)))
        got = list(updates(op, at))
        return got[-1] if got else -100000
    is_ = lambda pos, state: passed(op, 'if block %d %d %d %s' % (pos + (state,)))
    turn = lambda slot: (op.send(54, struct.pack('>h', slot)), op.pump(0.2))
    asked = {'gems:ruby_door': ['facing=north,half=lower,hinge=right,open=false', 'facing=east,half=upper,hinge=left,open=true'],
             'gems:ruby_trapdoor': ['facing=south,half=top,waterlogged=false,open=true', 'facing=west,half=bottom,waterlogged=true,open=false'],
             'gems:ruby_gate': ['facing=west,in_wall=false,open=true', 'facing=north,in_wall=false,open=false']}
    first = {}
    clear()
    for own, carrier in SWINGS.items():
        starts, real, bare = {}, {}, {}
        for k in asked[own]:
            for power in ('true', 'false'):
                # (Whether it has power is not to be seen, so both are sent as the one that has.)
                starts[k, power] = put(f'{own}[{k},powered={power}]') - offset(carrier, f'{k},powered=true')
                real[k, power] = put(f'minecraft:{carrier}[{k},powered={power}]')
            # (Copper with wax is sent as copper without, which has all its states to itself.)
            bare[k] = put(f'minecraft:{carrier.replace("waxed_", "")}[{k},powered=false]')
        first[own] = base = min(starts.values())
        taken = {base + i for i, s in enumerate(states_of(carrier)) if 'powered=true' in s}
        expect(set(starts.values()) == {base} and base > 0 and all(real[k, 'false'] == bare[k] > 0 and real[k, 'true'] == bare[k] - (carrier != carrier.replace('waxed_', '')) for k in asked[own]) and not taken & set(real.values()),
               f'{own} is sent as the states of {carrier} with redstone power, and the real ones as those without ({starts}, {real}, {bare})')
    state = lambda own, k: first[own] + offset(SWINGS[own], f'{k},powered=true')

    # The door: placed in two blocks by its item, opened by a click on either half. (The water
    # that stood in a trapdoor has to run off first.)
    clear(); op.pump(2.0)
    for slot, own in ((6, 'gems:ruby_door'), (7, 'gems:ruby_trapdoor'), (8, 'gems:ruby_gate')):
        op.run(f'item replace entity PlugOp hotbar.{slot} with {own} 4')
    turn(6)
    op.events.clear(); op.sounds.clear()
    op.use_on(*ground, 1); op.pump(0.4)
    halves, placed = [list(updates(op, p)) for p in (at, over)], [n for n, *_ in op.sounds if n.endswith('.place')]
    hinge = 'left' if is_(at, 'gems:ruby_door[hinge=left]') else 'right'
    want = [state('gems:ruby_door', f'facing=north,half={h},hinge={hinge},open=false') for h in ('lower', 'upper')]
    expect([set(h) for h in halves] == [{w} for w in want] and placed == ['minecraft:block.iron.place'] and is_(over, 'gems:ruby_door[facing=north,half=upper,open=false]') and is_(at, '#minecraft:doors'),
           f'a door is placed in two blocks with its item ({halves}, {want}, {placed})')
    turn(0)
    op.run('item replace entity PlugOp hotbar.5 with minecraft:air'); turn(5)
    for pos, open_, what in ((over, 'true', 'opens'), (at, 'false', 'shuts')):
        op.events.clear(); op.sounds.clear()
        op.use_on(*pos, 3); op.pump(0.4)
        halves = [list(updates(op, p)) for p in (at, over)]
        want = [state('gems:ruby_door', f'facing=north,half={h},hinge={hinge},open={open_}') for h in ('lower', 'upper')]
        heard = [n for n, *_ in op.sounds if 'door' in n]
        expect([h[-1:] for h in halves] == [[w] for w in want] and heard == [], f'a click {what} both halves; the player\'s own game plays the sound ({halves}, {want}, {heard})')
    op.sounds.clear()
    op.run('setblock %d %d %d minecraft:redstone_block' % (x + 1, fy, z - 2), 0.5)
    heard = [n for n, *_ in op.sounds if 'door' in n]
    expect(is_(at, 'gems:ruby_door[open=true,powered=true]') and is_(over, 'gems:ruby_door[open=true]') and heard == ['minecraft:block.copper_door.open'], f'redstone opens it, with the sound of a copper door ({heard})')
    before = lying_or_held(op, 'gems:ruby_door')
    op.run('setblock %d %d %d minecraft:air destroy' % over, 0.6)
    drops = lying_or_held(op, 'gems:ruby_door') - before
    expect(drops == 1 and is_(at, 'minecraft:air'), f'both halves go, and drop one door ({drops} besides {before})')
    op.run('kill @e[type=item]')

    # The trapdoor opens by redstone only.
    clear(); turn(7)
    op.use_on(*ground, 1); op.pump(0.4)
    shut = is_(at, 'gems:ruby_trapdoor[facing=south,half=bottom,open=false]')
    turn(5); op.events.clear()
    op.use_on(*at, 1); op.pump(0.4)
    still = list(updates(op, at))
    op.events.clear(); op.sounds.clear()
    op.run('setblock %d %d %d minecraft:redstone_block' % (x + 1, fy, z - 2), 0.5)
    got, want = list(updates(op, at)), state('gems:ruby_trapdoor', 'facing=south,half=bottom,open=true,waterlogged=false')
    heard = [n for n, *_ in op.sounds if 'door' in n]
    expect(shut and is_(at, 'gems:ruby_trapdoor[open=true]') and set(still) <= {state('gems:ruby_trapdoor', 'facing=south,half=bottom,open=false,waterlogged=false')} and got[-1:] == [want] and heard == ['minecraft:block.iron_trapdoor.open'],
           f'a trapdoor of the kind only redstone opens stays shut for a hand ({shut}, {still}, {got}, {want}, {heard})')

    # The gate joins a fence, and opens away from the player.
    clear(); turn(8)
    op.use_on(*ground, 1); op.pump(0.4)
    op.run('setblock %d %d %d minecraft:oak_fence' % (x + 1, fy, z - 2), 0.3)
    joined = passed(op, 'if block %d %d %d minecraft:oak_fence[west=true]' % (x + 1, fy, z - 2))
    turn(5); op.events.clear()
    op.use_on(*at, 3); op.pump(0.4)
    got, want = list(updates(op, at)), state('gems:ruby_gate', 'facing=north,in_wall=false,open=true')
    expect(joined and got[-1:] == [want] and is_(at, '#minecraft:fence_gates[open=true]'), f'a gate joins a fence and opens by hand ({joined}, {got}, {want})')
    op.run('setblock %d %d %d minecraft:cobblestone_wall' % (x + 1, fy, z - 2), 0.4)
    expect(is_(at, 'gems:ruby_gate[in_wall=true]'), 'and sits lower beside a wall')
    r = [t for own in SWINGS for t in op.run(f'recipe give PlugOp {own}')]
    expect(not any('nknown' in t for t in r), f'they have recipes ({r})')
    clear()
    for slot in (6, 7, 8): op.run(f'item replace entity PlugOp hotbar.{slot} with minecraft:air')
    turn(0)
    return {own: [first[own] + i for i, s in enumerate(states_of(c)) if 'powered=true' in s] for own, c in SWINGS.items()}

def joining(op):
    """A fence, a wall and a pane of a plugin (API 0.54). The fence and the wall are sent as
    states of vanilla walls that no wall gets by itself, the pane as waxed copper bars. In every
    way they can stand among full blocks, what the pack draws for the state the client is told is
    held to vanilla's of the kind in the same place. Returns the states each was seen as."""
    TURN = {'north': 0, 'east': 90, 'south': 180, 'west': 270}
    z = zipfile.ZipFile(io.BytesIO(http(op.pack['url'])[1]))
    files = {b: json.loads(z.read(f'assets/minecraft/blockstates/{b}.json')) for b in (*BARRIERS, BARS, 'waxed_lightning_rod')}
    op.run('tp PlugOp 72.5 ~ 168.5 180 20', 1.0)
    fy = int(round(op.pos[1]))
    spots = [(66 + 4 * (i % 4), fy, 148 + 4 * (i // 4)) for i in range(16)]
    area = [f'fill 64 {fy + h} 146 80 {fy + h} 167 minecraft:air' for h in range(3)]
    for cmd in area: op.run(cmd, 0.1)
    def put(block, where):
        """What the client is told of a block put down at each of these places."""
        op.events.clear()
        for at in where: op.run('setblock %d %d %d %s' % (at + (block,)), 0.02)
        op.pump(0.4)
        return [(updates(op, at) or [-100000])[-1] for at in where]
    first = {}
    for b in (*BARRIERS, 'cobblestone_wall', 'iron_bars', 'oak_fence'):
        lone = ','.join(f'{n}={ {"up": "true"}.get(n, "none" if "none" in v else "false") }' for n, v in PROPS[b])
        first[b] = put(f'minecraft:{b}', spots[:1])[0] - offset(b, lone)
        put('minecraft:air', spots[:1])
    rod = put('gems:ruby_rod[axis=y]', spots[:1])[0]
    first['waxed_lightning_rod'] = rod - offset('waxed_lightning_rod', SPARE['waxed_lightning_rod'][('gems:block/ruby_rod', 0, 0)])
    first[BARS] = min(b['carrier'] for b in op.table['blocks'] if b['id'] == 'gems:ruby_pane')
    put('minecraft:air', spots[:1])
    def read(state):
        """The block and the properties of a state the client was told."""
        for b, base in first.items():
            if base <= state < base + len(states_of(b)): return b, dict(kv.split('=') for kv in states_of(b)[state - base].split(','))
        return None, {}
    def drawn(state):
        """The models the pack draws a state with, and how each is turned."""
        b, p = read(state)
        if b not in files: return [(b, p)]
        if 'variants' in files[b]:
            v = files[b]['variants'][','.join(f'{n}={p[n]}' for n, _ in PROPS[b])]
            return [(v['model'], v.get('y', 0))]
        holds = lambda one: all(p[k] in v.split('|') for k, v in one.items())
        return sorted((part['apply']['model'], part['apply'].get('y', 0)) for part in files[b]['multipart'] if 'when' not in part or any(map(holds, part['when']['OR'])))
    def wall(name):
        """The parts of a wall in the state of a vanilla one."""
        def parts(p):
            low, tall, post = (f'{name[0]}{n}' for n in name[1:])
            return sorted([(post, 0)] * (p['up'] == 'true') + [({'low': low, 'tall': tall}[p[s]], y) for s, y in TURN.items() if p[s] != 'none'])
        return parts
    fence = lambda p: sorted([('gems:block/fence_post/ruby_fence', 0)] + [('gems:block/fence_side/ruby_fence', y) for s, y in TURN.items() if p[s] == 'true'])
    # (The game's own way to put a pane together: glass_pane.json.)
    glass = {'north': (('side', 0), ('noside', 0)), 'east': (('side', 90), ('noside_alt', 0)), 'south': (('side_alt', 0), ('noside_alt', 90)), 'west': (('side_alt', 90), ('noside', 270))}
    pane = lambda p: sorted([('gems:block/pane_post/ruby_pane', 0)] + [(f'gems:block/pane_{n}/ruby_pane', y) for s, both in glass.items() for n, y in [both[p[s] != 'true']]])
    ours = wall(('gems:block/', 'wall_side/ruby_brick_wall', 'wall_side_tall/ruby_brick_wall', 'wall_post/ruby_brick_wall'))
    # Full blocks on each choice of sides, and for walls above them too, which makes sides tall.
    for i, (x, y, z_) in enumerate(spots):
        for k, (dx, dz) in enumerate(((0, -1), (1, 0), (0, 1), (-1, 0))):
            if i >> k & 1: op.run(f'setblock {x + dx} {y} {z_ + dz} minecraft:stone', 0.02)
    seen, real = {}, set()
    def compare(own, vanilla, parts, times=1):
        got, want = [], []
        for above in ('minecraft:air', 'minecraft:stone')[:times]:
            put(above, [(x, y + 1, z_) for x, y, z_ in spots])
            like, sent = put(vanilla, spots), put(own, spots)
            want += [parts(read(s)[1]) for s in like]
            got += [drawn(s) for s in sent]
            (seen.setdefault(own, set()) if own.startswith('gems:') else real).update(sent)
            put('minecraft:air', [(x, y + 1, z_) for x, y, z_ in spots])
        wrong = [(g, w) for g, w in zip(got, want) if g != w]
        expect(not wrong and len(set(map(str, want))) >= 16, f'{own} is drawn as {vanilla} would be in each of {len(got)} places among full blocks ({len(set(map(str, want)))} looks, {wrong[:3]})')
    compare('gems:ruby_fence', 'minecraft:oak_fence', fence)
    compare('gems:ruby_pane', 'minecraft:iron_bars', pane)
    compare('gems:ruby_brick_wall', 'minecraft:cobblestone_wall', ours, 2)
    for b in BARRIERS:
        compare(f'minecraft:{b}', 'minecraft:cobblestone_wall', wall((f'minecraft:block/{b}', '_side', '_side_tall', '_post')), 2)
    expect(not real & (seen['gems:ruby_fence'] | seen['gems:ruby_brick_wall']), 'and no real wall is sent as one of the plugin\'s')
    for cmd in area: op.run(cmd, 0.1)

    # Placed with its item: beside a fence of wood it joins it, and one of nether bricks it does not.
    at, east, west, ground = (72, fy, 166), (73, fy, 166), (71, fy, 166), (72, fy - 1, 166)
    is_ = lambda pos, state: passed(op, 'if block %d %d %d %s' % (pos + (state,)))
    put('minecraft:oak_fence', [east]); put('minecraft:nether_brick_fence', [west])
    op.run('item replace entity PlugOp hotbar.8 with gems:ruby_fence 4')
    op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    op.events.clear(); op.sounds.clear()
    op.use_on(*ground, 1); op.pump(0.4)
    sent, told, placed = updates(op, at), updates(op, east), [n for n, *_ in op.sounds if n.endswith('.place')]
    expect(sent and {str(drawn(s)) for s in sent} == {str(fence({'north': 'false', 'east': 'true', 'south': 'false', 'west': 'false'}))} and told and read(told[-1])[1].get('west') == 'true' and placed == ['minecraft:block.wood.place']
           and is_(at, 'gems:ruby_fence[east=true,west=false]') and is_(at, '#minecraft:wooden_fences') and is_(west, 'minecraft:nether_brick_fence[east=false]'),
           f'a fence placed with its item joins the fence of oak beside it, not the one of nether bricks ({[drawn(s) for s in sent]}, {told}, {placed})')
    put('gems:ruby_gate[facing=north]', [west])
    expect(is_(at, 'gems:ruby_fence[east=true,west=true]'), 'and a gate')
    wet = put('gems:ruby_fence[waterlogged=true]', [at])[0]
    expect(read(wet)[1].get('waterlogged') == 'true' and drawn(wet) == fence({'north': 'false', 'east': 'true', 'south': 'false', 'west': 'true'}) and is_(at, 'gems:ruby_fence[waterlogged=true,east=true]'), f'one in water is sent as a state in water ({read(wet)})')
    put('gems:ruby_fence', [at])
    before = lying_or_held(op, 'gems:ruby_fence')
    op.run('setblock %d %d %d minecraft:air destroy' % at, 0.6)
    drops = lying_or_held(op, 'gems:ruby_fence') - before
    expect(drops == 1 and is_(east, 'minecraft:oak_fence[west=false]'), f'dug it drops, and its neighbour lets go ({drops} besides {before})')
    op.run('kill @e[type=item]')
    r = [t for own in seen for t in op.run(f'recipe give PlugOp {own}')]
    expect(not any('nknown' in t for t in r), f'they have recipes ({r})')
    for cmd in area: op.run(cmd, 0.1)
    op.run('item replace entity PlugOp hotbar.8 with minecraft:air')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    return seen

def flat_looks(files, put):
    """How to read the states that what lies flat and liquids are sent as: `put` places a block and says which
    state the client is told of. Returns what says which block's state one is, and with which model of the
    pack (its block state files are `files`) it is drawn."""
    none = ','.join(f'{n}=false' for n, _ in PROPS['tripwire'])
    first = {b: put(f'minecraft:{b}') - offset(b, none if b == 'tripwire' else 'power=0' if b != 'kelp' else 'age=0') for b in FLATS}
    def read(state):
        for b, base in first.items():
            if base <= state < base + len(states_of(b)): return b, states_of(b)[state - base]
        return None, ''
    def drawn(state):
        """The model the pack draws a state with, and how it is turned."""
        b, props = read(state)
        # (The pack's files name what matters to the look only.)
        have = set(props.split(','))
        v = [v for k, v in files.get(b, {}).items() if k == '' or set(k.split(',')) <= have]
        return (v[0]['model'], v[0].get('y', 0)) if len(v) == 1 else (b, props, len(v))
    return read, drawn

def flat(op):
    """What lies flat, of a plugin (API 0.57): a rug, a pressure plate and two rails. They are sent
    as weighted plates that are pressed harder than a real one is ever sent as, as tripwires that
    are tied and tripped, and in water as old kelp. Returns the states each was seen as."""
    z = zipfile.ZipFile(io.BytesIO(http(op.pack['url'])[1]))
    # (Tripwires are for more of them than the example has.)
    name = 'assets/minecraft/blockstates/%s.json'
    files = {b: json.loads(z.read(name % b))['variants'] for b in FLATS if name % b in z.namelist()}
    x, zz = 88, 150
    op.run('gamemode creative'); op.run('tp PlugOp %d.5 ~ %d.5 180 40' % (x, zz + 6), 1.0)
    fy = int(round(op.pos[1]))
    at = (x, fy, zz)
    area = lambda what='minecraft:air': [op.run(f'fill {x - 8} {y} {zz - 5} {x + 8} {y} {zz + 5} {b}', 0.1) for y, b in ((fy + 1, 'minecraft:air'), (fy, what), (fy - 1, 'minecraft:grass_block'))]
    area()
    def put(block):
        """The state the client is told of a block put there as it is."""
        op.run('setblock %d %d %d minecraft:air strict' % at, 0.02); op.events.clear()
        op.run('setblock %d %d %d %s strict' % (at + (block,)), 0.12)
        # (The first after the air: water that ran on from a rail before can switch a powered one off.)
        return next((s for s in updates(op, at) if s), -100000)
    read, drawn = flat_looks(files, put)
    ways = {'north_south': ('rail', 0), 'east_west': ('rail', 90), 'ascending_north': ('rail_north', 0), 'ascending_east': ('rail_north', 90),
            'ascending_south': ('rail_south', 0), 'ascending_west': ('rail_south', 90), 'south_east': ('rail_corner', 0), 'south_west': ('rail_corner', 90),
            'north_west': ('rail_corner', 180), 'north_east': ('rail_corner', 270)}
    want = {f'gems:ruby_rug[facing={f}]': ('gems:block/ruby_rug', y) for f, y in (('north', 0), ('east', 90), ('south', 180), ('west', 270))}
    want.update({'gems:ruby_plate[powered=false]': ('gems:block/ruby_plate', 0), 'gems:ruby_plate[powered=true]': ('gems:block/plate_pressed/ruby_plate', 0)})
    for wet in FLAG:
        for shape, (model, y) in ways.items():
            want[f'gems:ruby_rail[shape={shape},waterlogged={wet}]'] = (f'gems:block/{model}/ruby_rail', y)
            for on in FLAG if 'corner' not in model else ():
                want[f'gems:ruby_booster[powered={on},shape={shape},waterlogged={wet}]'] = (f'gems:block/{model}{"_on" if on == "true" else ""}/ruby_booster', y)
    seen, wrong = {}, []
    for block, look in want.items():
        s = put(block)
        seen.setdefault(block.split('[')[0], set()).add(s)
        if drawn(s) != look or (read(s)[0] == 'kelp') != ('waterlogged=true' in block): wrong.append((block, read(s), drawn(s), look))
    sent = [s for l in seen.values() for s in l]
    expect(not wrong and len(want) == 50 and len(sent) == len(set(sent)) == 50, f'each look of a rug, a plate and two rails has a state of its own, drawn as it stands ({len(want)}, {len(sent)}, {wrong[:3]})')
    real = {b: read(put(b)) for b in ('minecraft:light_weighted_pressure_plate[power=9]', 'minecraft:heavy_weighted_pressure_plate[power=0]', 'minecraft:kelp[age=12]', 'minecraft:tripwire[attached=true,powered=true,north=true]')}
    expect(list(real.values()) == [('light_weighted_pressure_plate', 'power=1'), ('heavy_weighted_pressure_plate', 'power=0'), ('kelp', 'age=0'), ('tripwire', 'attached=true,disarmed=false,east=false,north=true,powered=true,south=false,west=false')]
           and [drawn(put(b)) for b in list(real)[:3]] == [('minecraft:block/light_weighted_pressure_plate_down', 0), ('minecraft:block/heavy_weighted_pressure_plate', 0), ('minecraft:block/kelp', 0)],
           f'and the real ones look as they did ({real})')
    area()

    # The plate gives way to who carries a ruby. Its sound is that of stone, as it is of bricks.
    is_ = lambda pos, state: passed(op, 'if block %d %d %d %s' % (tuple(pos) + (state,)))
    op.run('clear'); op.run('setblock %d %d %d gems:ruby_plate' % at); op.run('setblock %d %d %d minecraft:redstone_wire' % (x + 1, fy, zz))
    op.run('summon minecraft:pig %d.5 %d %d.5 {NoAI:1b,Tags:["flat"]}' % (x, fy, zz), 0.8)
    up = is_(at, 'gems:ruby_plate[powered=false]')
    op.run('kill @e[tag=flat]', 0.2)
    def stand(on): op.run('tp PlugOp %d.5 %d %d.5 180 40' % (x, fy, zz if on else zz + 6), 0.3); op.move(*op.pos); op.pump(0.6)
    stand(True)
    kept = is_(at, 'gems:ruby_plate[powered=false]')
    stand(False)
    op.run('give PlugOp gems:ruby 1', 1.0)
    op.events.clear(); op.sounds.clear()
    stand(True)
    down, power = updates(op, at), is_((x + 1, fy, zz), 'minecraft:redstone_wire[power=15]')
    stand(False); op.pump(1.4)
    after, sounds = updates(op, at), [n for n, *_ in op.sounds if 'plate' in n]
    expect(up and kept and [drawn(s) for s in after] == [('gems:block/plate_pressed/ruby_plate', 0), ('gems:block/ruby_plate', 0)] and down == after[:1] and power
           and sounds == ['minecraft:block.stone_pressure_plate.click_on', 'minecraft:block.stone_pressure_plate.click_off'],
           f'the plate stays up under a pig and under who has no ruby, and goes down under who has one ({up}, {kept}, {[drawn(s) for s in after]}, {power}, {sounds})')

    # Rails go on to vanilla's, and a cart placed with its item runs down them.
    area()
    op.run('setblock %d %d %d minecraft:stone' % (x - 2, fy, zz))
    for i, block in enumerate(('minecraft:rail', 'gems:ruby_rail', 'gems:ruby_booster', 'minecraft:rail', 'gems:ruby_rail')):
        op.run('setblock %d %d %d %s[shape=north_south]' % (x - 2 + i, fy + (i == 0), zz, block))
    op.run('setblock %d %d %d gems:ruby_rail' % (x + 2, fy, zz + 1)); op.run('setblock %d %d %d minecraft:redstone_block' % (x, fy, zz + 1), 0.3)
    r = [is_((x - 2 + i, fy + (i == 0), zz), s) for i, s in enumerate(('minecraft:rail[shape=east_west]', 'gems:ruby_rail[shape=ascending_west]', 'gems:ruby_booster[powered=true,shape=east_west]', 'minecraft:rail[shape=east_west]', 'gems:ruby_rail[shape=south_west]'))]
    op.run('summon minecraft:minecart %d.5 %d %d.5 {Tags:["flat"],Motion:[0.2d,0.0d,0.0d]}' % (x - 2, fy + 1, zz), 2.5)
    end = [float(v) for v in re.findall(r'(-?[\d.]+(?:E-?\d+)?)d', ' '.join(op.run('data get entity @e[tag=flat,limit=1] Pos', 0.3)))]
    expect(all(r) and len(end) == 3 and abs(end[0] - x - 2.5) < 0.01 and end[2] > zz + 1, f'rails of the plugin and vanilla\'s join, and a cart runs over them and round the corner ({r}, {end})')
    op.run('kill @e[tag=flat]')

    # A rail in water is a kelp to the client, which takes it for gone at the first tap: it goes on
    # with what is below until it hears better, and then digs as long as a rail takes.
    area()
    rail, below = (x, fy - 1, zz), (x, fy - 2, zz)
    op.run('setblock %d %d %d gems:ruby_rail[waterlogged=true]' % rail)
    op.run('clear'); op.run('tp PlugOp %d.5 %d %d.5 180 60' % (x, fy, zz + 2), 0.4); op.move(*op.pos)
    def hit(what, where):
        op.dig_seq += 1; op.send(41, vi(what) + javabot.pos_long(*where) + bytes([1]) + vi(op.dig_seq))
    op.run('gamemode survival', 0.4)
    op.pk.clear(); op.events.clear()
    hit(0, rail); op.send(46, b''); op.pump(1.5)
    tapped = (break_speeds(op), [read(s)[0] for s in updates(op, rail)], is_(rail, 'gems:ruby_rail'))
    op.pk.clear(); op.events.clear()
    start = time.time()
    hit(0, rail); op.send(46, b''); op.pump(0.05)
    hit(0, below); op.send(46, b''); op.pump(0.05)
    hit(2, below); hit(0, rail)
    took = None
    while time.time() - start < 4.0 and took is None:
        op.send(46, b''); op.pump(0.05)
        if any(read(s)[0] != 'kelp' for s in updates(op, rail)): took = time.time() - start
    op.pump(0.3)
    speeds = break_speeds(op)
    expect(tapped[0] == [0.0, 1.0] and tapped[2] and set(tapped[1]) <= {'kelp'}, f'a rail in water that is tapped once is still there ({tapped})')
    expect(took and 0.9 < took < 1.6 and speeds == [0.0, 1.0] and is_(rail, 'minecraft:water[level=0]') and not is_(below, 'minecraft:air'), f'and one that is dug takes as long as a rail does, and what is below it stays ({took}, {speeds})')
    op.run('gamemode creative')
    op.run('kill @e[type=item]')
    r = [t for own in seen for t in op.run(f'recipe give PlugOp {own}')]
    expect(not any('nknown' in t for t in r), f'they have recipes ({r})')
    area(); op.run('clear')
    return seen

def wet_blocks(op, grate, shaped):
    """Plugin blocks in water, and what a plugin does with water (API 0.22). PlugOp stands on a
    pedestal and looks at a source of water in the ground: /gems pump brings it to them, and
    so into the pedestal. `grate` and `shaped` are the states the blocks are sent as."""
    x, fy, z = 72, int(round(op.pos[1])), 114
    stand, hole = (x, fy, z), (x + 4, fy - 1, z)
    look = lambda at, h, pitch: op.run('tp PlugOp %.1f %.1f %.1f -90 %d' % (at + 0.5, fy + h, z + 0.5, pitch), 0.4)
    # (Four stones round the pedestal keep its water in.)
    sides = [(x + 1, fy, z), (x - 1, fy, z), (x, fy, z + 1), (x, fy, z - 1)]
    look(x - 2, 0, 0)
    for at in sides:
        op.run('setblock %d %d %d minecraft:stone' % at, 0.1)
    op.run('setblock %d %d %d gems:pedestal[facing=north]' % stand)
    op.run('setblock %d %d %d minecraft:water' % hole)
    look(x, 0.5, 29)
    dry = list(op.run('gems water'))
    op.events.clear()
    r = list(op.run('gems pump'))
    filled, emptied = updates(op, stand), updates(op, hole)
    wet = passed(op, 'if block %d %d %d gems:pedestal[facing=north,waterlogged=true]' % stand)
    expect(any('dry ground' in t for t in dry) and any('Pumped minecraft:water' in t for t in r) and wet and emptied == [0] and len(set(filled)) == 1 and filled[0] in shaped['gems:pedestal'],
           f'a plugin takes water from one place and pours it into a block in another ({dry}, {r}, {wet}, {emptied}, {filled}, {shaped})')
    r = op.run('gems water')
    expect(any('minecraft:water, 0.89 high' in t and ', a source' in t for t in r), f'and reads the water that is there ({r})')
    op.run('setblock %d %d %d minecraft:water' % hole)
    r = list(op.run('gems pump'))
    expect(any('no room' in t for t in r) and passed(op, 'if block %d %d %d minecraft:water[level=0]' % hole), f'a full place takes no more, and nothing is lost ({r})')
    op.run('setblock %d %d %d minecraft:grass_block' % hole)
    # Broken it leaves its water, which flows away from there.
    look(x - 2, 0, 0)
    for at in sides:
        op.run('setblock %d %d %d minecraft:air' % at, 0.1)
    op.events.clear()
    op.dig(*stand); op.pump(1.2)
    left = passed(op, 'if block %d %d %d minecraft:water[level=0]' % stand)
    look(x + 2, 0, 0)
    r = op.run('gems water')
    expect(left and any('minecraft:water, 0.67 high, flowing 1.0 ' in t and 'a source' not in t for t in r), f'a block that breaks leaves its water, which flows ({left}, {r})')
    # A block placed into water is in it, and flowing water stays out of a full cube.
    op.run('item replace entity PlugOp hotbar.8 with gems:ruby_grate 4')
    op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    look(x - 1, 0, 0)
    op.events.clear()
    op.use_on(stand[0], fy - 1, stand[2], 1); op.pump(0.4)
    sent = updates(op, stand)
    expect(sent and set(sent) == {grate[0]} and passed(op, 'if block %d %d %d gems:ruby_grate[waterlogged=true]' % stand), f'a block placed into water stands in it, and is sent as a state that does ({sent}, {grate})')
    # Real leaves in water are shown as real ones in water.
    at = (x + 1, fy + 3, z)
    op.events.clear()
    op.run('setblock %d %d %d minecraft:spruce_leaves[distance=1,persistent=true,waterlogged=true]' % at)
    real = sorted(set(updates(op, at)))
    expect(len(real) == 1 and real[0] not in grate and real[0] - grate[0] == offset('spruce_leaves', 'distance=7,persistent=false,waterlogged=true') - offset('spruce_leaves', WET['spruce_leaves'][('gems:block/ruby_grate', 0, 0)]),
           f'real leaves in water are never sent as that one ({real}, {grate})')
    for kind in ('gems:ruby_grate', 'minecraft:spruce_leaves', 'minecraft:water'):
        op.run('fill %d %d %d %d %d %d minecraft:air replace %s' % (x - 9, fy, z - 9, x + 9, fy + 3, z + 9, kind))
    op.run('item replace entity PlugOp hotbar.8 with minecraft:air')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)

def taps(op):
    """The wand hits a log and digs nothing, in both game modes, and tells a sneaking player
    where on a block they clicked."""
    x, fy, z = 90, int(round(op.pos[1])), 114
    log = (x + 2, fy, z)
    op.run('tp PlugOp %d.5 %d %d.5 -90 37' % (x, fy, z), 0.6)
    op.run('setblock %d %d %d minecraft:oak_log' % log)
    op.run('item replace entity PlugOp weapon.mainhand with gems:wand')
    def hit(mode, secs):
        op.run(f'gamemode {mode}'); op.chat.clear(); op.dig(*log); op.pump(secs)
        if mode == 'survival':
            op.dig_seq += 1; op.send(41, vi(2) + javabot.pos_long(*log) + bytes([1]) + vi(op.dig_seq)); op.pump(0.3)
        said = [c for c in op.chat if 'taps' in c]
        return said, passed(op, 'if block %d %d %d minecraft:oak_log' % log)
    r = [hit('creative', 0.5), hit('survival', 3.6)]
    expect(all(len(s) == 1 and 'the up side of minecraft:oak_log[axis=y], a log' in s[0] and there for s, there in r), f'a plugin hears a block being hit, and on which side, and keeps it whole ({r})')
    op.sneak(True); op.pump(0.2); op.chat.clear(); op.use_on(*log, 4); op.pump(0.4)
    said = [c for c in op.chat if 'points at' in c]
    op.sneak(False); op.pump(0.2)
    expect(len(said) == 1 and 'the west side, 0.50 1.00 0.50 into' in said[0], f'and which side a player clicked, and where on it ({said})')
    op.run('gamemode creative'); op.run('setblock %d %d %d minecraft:air' % log); op.run('clear')

def wind_rose(op):
    """A block with two properties of its own (API 0.35): a click on a side turns its arrow
    there, a click on the top lights it, and neither changes what the other says."""
    x, fy, z = 90, int(round(op.pos[1])), 118
    at = (x + 2, fy, z)
    op.run('tp PlugOp %d.5 %d %d.5 -90 30' % (x, fy, z), 0.5); op.run('clear')
    op.events.clear(); op.run('setblock %d %d %d minecraft:note_block' % at)
    harp = (updates(op, at) or [0])[-1]
    op.run('setblock %d %d %d gems:wind_rose' % at)
    # (Its eight states are on the powered harp's notes 17 to 24.)
    state = lambda points, lit: harp + 2 * (17 + ['north', 'east', 'south', 'west'].index(points) * 2 + lit) - 1
    seen = []
    # (Standing where that side is in sight: the anti-cheat minds others.)
    see = lambda dx, dz: op.run('tp PlugOp %d.5 %d %d.5' % (at[0] + dx, fy, at[2] + dz), 0.4)
    for face in (4, 1, 3, 1):
        see(0, 2) if face == 3 else see(-2, 0)
        op.events.clear(); op.use_on(*at, face); op.pump(0.4); seen.append(updates(op, at)[-1:])
    want = [[state('west', 0)], [state('west', 1)], [state('south', 1)], [state('south', 0)]]
    see(2, 0); op.use_on(*at, 5); op.pump(0.2); op.use_on(*at, 1); op.pump(0.2)
    there = passed(op, 'if block %d %d %d gems:wind_rose[points=east,lit=true]' % at) and not passed(op, 'if block %d %d %d gems:wind_rose[lit=false]' % at)
    expect(seen == want and there, f'a block has several properties of its own, each changed alone ({seen}, {want}, {there})')
    op.run('setblock %d %d %d minecraft:air' % at)

def plants(op):
    """Plants of a plugin's own (API 0.41): the ruby rose stands where flowers do, ruby seeds
    go on farmland only, grow with bone meal, and a ripe one gives rubies and seeds."""
    x, fy, z = 90, int(round(op.pos[1])), 122
    rose, crop, cane, stone = (x + 2, fy, z), (x + 2, fy, z + 1), (x + 2, fy, z - 1), (x + 1, fy, z + 1)
    op.run('tp PlugOp %d.5 %d %d.5 -90 30' % (x, fy, z), 0.5); op.run('clear'); op.run('kill @e[type=item]')
    op.events.clear()
    for age in (0, 5, 1):
        op.run('setblock %d %d %d minecraft:sugar_cane[age=%d]' % (*cane, age))
    # (0: without water next to it a cane does not stay)
    real = [s for s in updates(op, cane) if s]
    plain = real[0] if real else -1000
    want = {m: plain + offset('sugar_cane', s) for (m, _, _), s in SPARE['sugar_cane'].items()}
    expect(set(real) == {plain} and plain not in want.values(), f'real sugar canes are never sent as a state that shows a plugin\'s plant ({real}, {want})')
    op.run('setblock %d %d %d minecraft:air' % cane)

    here = lambda at, block: passed(op, 'if block %d %d %d %s' % (*at, block))
    def plant(at, sounds=True):
        op.events.clear(); op.sounds.clear()
        op.use_on(at[0], at[1] - 1, at[2], 1); op.pump(0.4)
        return updates(op, at), [n for n, *_ in op.sounds if n.endswith(('.place', '.plant'))]
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_rose 4')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    sent, placed = plant(rose)
    expect(set(sent) == {want.get('gems:block/ruby_rose')} and placed == ['minecraft:block.grass.place'] and here(rose, 'gems:ruby_rose'),
           f'a plant of a plugin is sent as the cane state the pack shows it on, and sounds like one ({sent}, {want}, {placed})')
    op.run('setblock %d %d %d minecraft:stone' % (stone[0], stone[1] - 1, stone[2]))
    bare = plant(stone)
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_wheat 4')
    grass = plant(crop)
    none = here(stone, 'minecraft:air') and here(crop, 'minecraft:air')
    op.run('setblock %d %d %d minecraft:farmland[moisture=7]' % (crop[0], crop[1] - 1, crop[2]))
    sent, _ = plant(crop)
    expect(none and set(sent) == {want.get('gems:block/ruby_wheat')} and here(crop, 'gems:ruby_wheat[age=0]'),
           f'a flower does not stand on stone nor seeds on grass, and seeds do on farmland ({bare}, {grass}, {sent})')

    # Bone meal, until it is ripe; then no more.
    op.run('item replace entity PlugOp hotbar.0 with minecraft:bone_meal 16')
    op.events.clear(); grew = []
    for _ in range(4):
        op.use_on(*crop, 1); op.pump(0.3); grew.append([k for k in range(3) if here(crop, 'gems:ruby_wheat[age=%d]' % k)])
    seen, ages = updates(op, crop), [want.get('gems:block/ruby_wheat' + end) for end in ('', '-1', '-2')]
    expect(grew[-1] == [2] and seen and seen[-1] == ages[2] and set(seen) <= set(ages[1:]) and here((crop[0], crop[1] - 1, crop[2]), 'minecraft:farmland'),
           f'bone meal ripens the crop, and its farmland stays farmland ({grew}, {seen}, {ages})')

    # A ripe one gives its harvest at once, by hand; a rose falls when its ground goes.
    # (Flat worlds are full of slimes: nothing may hurt who picks them.)
    op.run('effect give PlugOp minecraft:resistance 60 4 true')
    op.run('gamemode survival'); op.run('item replace entity PlugOp hotbar.0 with minecraft:stick')
    lies = lambda item: passed(op, 'if entity @e[type=item,nbt={Item:{components:{"minecraft:custom_data":{"flint:item":"%s"}}}}]' % item)
    op.run('tp PlugOp %d.5 %d %d.5 -90 30' % (x - 1, fy, z), 0.3)
    op.dig(*crop); op.pump(0.5)
    gone = here(crop, 'minecraft:air')
    harvest = [lies(n) for n in ('gems:ruby', 'gems:ruby_wheat', 'gems:ruby_rose')]
    op.run('setblock %d %d %d minecraft:air' % (rose[0], rose[1] - 1, rose[2])); op.pump(0.5)
    fell = here(rose, 'minecraft:air') and lies('gems:ruby_rose')
    expect(gone and harvest == [True, True, False] and fell, f'a ripe crop breaks at a touch and gives rubies and seeds, and a rose without ground falls ({gone}, {harvest}, {fell})')

    # Two blocks high (API 0.69): bone meal makes the rose a bush, and the bush drop another one; its
    # halves go together, and its item puts both there.
    for at in (rose, crop):
        op.run('setblock %d %d %d minecraft:grass_block' % (at[0], at[1] - 1, at[2]))
    top = (rose[0], rose[1] + 1, rose[2])
    halves = [want.get('gems:block/ruby_rose_bush'), want.get('gems:block/plant_top/ruby_rose_bush')]
    both = lambda: [updates(op, at)[-1:] for at in (rose, top)]
    bush = lambda: [here(rose, 'gems:ruby_rose_bush[half=lower]'), here(top, 'gems:ruby_rose_bush[half=upper]')]
    op.run('kill @e[type=item]'); op.run('setblock %d %d %d gems:ruby_rose' % rose)
    op.run('item replace entity PlugOp hotbar.0 with minecraft:bone_meal 16')
    op.events.clear()
    op.use_on(*rose, 1); op.pump(0.4)
    became, more = (both(), bush()), [lies('gems:ruby_rose_bush')]
    op.use_on(*top, 1); op.pump(0.4)
    more += [lies('gems:ruby_rose_bush'), all(bush()), passed(op, 'if items entity PlugOp hotbar.0 minecraft:bone_meal[count=14]')]
    expect(None not in halves and became == ([[h] for h in halves], [True, True]) and more == [False, True, True, True],
           f'bone meal makes the rose a bush of two halves, each sent as the state the pack shows it on, and then the bush drop another ({became}, {halves}, {more})')
    op.run('kill @e[type=item]'); op.run('item replace entity PlugOp hotbar.0 with minecraft:stick')
    op.dig(*top); op.pump(0.5)
    cut = here(rose, 'minecraft:air') and here(top, 'minecraft:air') and lies('gems:ruby_rose_bush')
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_rose_bush 4'); plant(rose)
    stands = bush()
    op.run('setblock %d %d %d minecraft:stone' % top)
    op.run('setblock %d %d %d minecraft:air' % rose); plant(rose)
    expect(cut and stands == [True, True] and here(rose, 'minecraft:air'), f'its halves go together, with one drop, its item puts both there, and not under a stone ({cut}, {stands})')
    op.run('gamemode creative'); op.run('kill @e[type=item]'); op.run('clear')
    for at in (top, rose, crop, stone):
        op.run('setblock %d %d %d minecraft:air' % at)
        if at != top: op.run('setblock %d %d %d minecraft:grass_block' % (at[0], at[1] - 1, at[2]))

def trees(op):
    """Trees of a plugin's own (API 0.68): a ruby sapling is planted, bone meal makes it a tree of
    ruby logs and leaves, four in a square a large one. Leaves go away when the trunk is gone,
    those a player placed stay."""
    x, fy, z = 110, int(round(op.pos[1])), 150
    sapling, four, mine = (x + 2, fy, z), (x + 2, fy, z + 3), (x + 2, fy, z - 3)
    op.run('fill %d %d %d %d %d %d minecraft:air' % (x - 6, fy, z - 9, x + 9, fy + 20, z + 10))
    op.run('tp PlugOp %d.5 %d %d.5 -90 30' % (x, fy, z), 0.6); op.run('clear'); op.run('kill @e[type=item]')
    here = lambda at, block: passed(op, 'if block %d %d %d %s' % (*at, block))
    op.events.clear()
    op.run('setblock %d %d %d minecraft:sugar_cane' % (x + 1, fy, z + 1))
    op.run('setblock %d %d %d minecraft:spruce_leaves' % (x + 1, fy, z - 1))
    cane, leaf = [s for s in updates(op, (x + 1, fy, z + 1)) if s], updates(op, (x + 1, fy, z - 1))
    cane, leaf = cane[0] if cane else -1000, (leaf[-1] if leaf else -1000) - 27
    canes = {cane + offset('sugar_cane', s) for s, m in SHOWN['sugar_cane'].items() if m == 'gems:block/ruby_sapling'}
    looks = {leaf + offset('spruce_leaves', s) for s, m in SHOWN['spruce_leaves'].items() if m == 'gems:block/ruby_leaves'}
    for side in (1, -1):
        op.run('setblock %d %d %d minecraft:air' % (x + 1, fy, z + side))

    # The plugin's log is in the game's tags of logs, beside those that were there.
    for id, there in (('gems:ruby_log', True), ('minecraft:oak_log', True), ('gems:ruby_leaves', False)):
        op.run('item replace entity PlugOp hotbar.0 with ' + id)
        op.run('setblock %d %d %d %s' % (*sapling, id))
        tagged = [passed(op, 'if items entity PlugOp hotbar.0 #minecraft:logs'), here(sapling, '#minecraft:logs')]
        expect(tagged == [there] * 2, f'{id} is {"" if there else "not "}in the tags of logs, as an item and as a block ({tagged})')
    op.run('setblock %d %d %d minecraft:air' % sapling)
    # So the game's recipes that ask for logs take it: a campfire of ruby and oak logs, and charcoal
    # (which is ready at the end of this part).
    desk, oven = (x + 2, fy, z - 6), (x + 2, fy, z - 7)
    op.run('setblock %d %d %d minecraft:crafting_table' % desk); op.run('setblock %d %d %d minecraft:furnace' % oven)
    op.run('item replace block %d %d %d container.0 with gems:ruby_log' % oven)
    op.run('item replace block %d %d %d container.1 with minecraft:coal' % oven); lit = time.time()
    for i, what in enumerate(('gems:ruby_log 2', 'minecraft:oak_log 1', 'minecraft:coal 1', 'minecraft:stick 3')):
        op.run('item replace entity PlugOp hotbar.%d with %s' % (i, what))
    op.run('tp PlugOp %d.5 %d %d.5 -90 30' % (x, fy, z - 6), 0.4)
    op.use_on(*desk, 1); op.pump(0.5); w = op.window
    for held, cells in ((37, (7, 9)), (38, (8,)), (39, (5,)), (40, (2, 4, 6))):
        op.click(held)
        for cell in cells: op.click(cell, 1)
    op.pump(0.4); made = op.slot(0)
    expect(w and made == (item_id('campfire'), 1), f'and it makes a campfire along with an oak log ({w}, {made})')
    op.close(); op.run('clear'); op.run('setblock %d %d %d minecraft:air' % desk)
    op.run('tp PlugOp %d.5 %d %d.5 -90 30' % (x, fy, z), 0.4)
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_sapling 16')
    op.run('item replace entity PlugOp hotbar.1 with minecraft:bone_meal 64')
    op.run('item replace entity PlugOp hotbar.2 with gems:ruby_leaves 16')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.events.clear()
    op.use_on(sapling[0], fy - 1, sapling[2], 1); op.pump(0.4)
    sent = updates(op, sapling)
    expect(len(canes) == 1 and set(sent) == canes and here(sapling, 'gems:ruby_sapling') and len(looks) == 2, f'a ruby sapling is planted, and sent as the cane state the pack shows it on ({sent}, {canes}, {looks})')

    def meal(at, tries=40):
        op.send(54, struct.pack('>h', 1)); op.pump(0.1)
        for n in range(tries):
            op.use_on(*at, 1); op.pump(0.15)
            if not here(at, 'gems:ruby_sapling'): return n + 1
        return None
    op.events.clear()
    took = meal(sapling); op.pump(0.5)
    top = next((y for y in range(fy, fy + 12) if not here((sapling[0], y, sapling[2]), 'gems:ruby_log[axis=y]')), None)
    leaves = lambda state='': [(sapling[0] + a, y, sapling[2] + b) for y in range(fy + 2, fy + 8) for a, b in ((1, 0), (-1, 0), (0, 1), (0, -1)) if here((sapling[0] + a, y, sapling[2] + b), 'gems:ruby_leaves' + state)]
    grown = leaves('[persistent=false]')
    seen = {s for at in grown for s in updates(op, at)}
    expect(took and top and 4 <= top - fy <= 6 and len(grown) >= 10 and seen and seen <= looks, f'bone meal makes it a tree of ruby logs and leaves ({took}, {top}, {len(grown)}, {seen}, {looks})')

    # What a player puts down stays. Then the trunk goes, and the leaves after it.
    op.send(54, struct.pack('>h', 2)); op.pump(0.2)
    op.use_on(mine[0], fy - 1, mine[2], 1); op.pump(0.3)
    kept = here(mine, 'gems:ruby_leaves[persistent=true]')
    op.run('gamerule random_tick_speed 0', 0.2)
    op.run('fill %d %d %d %d %d %d minecraft:air' % (*sapling, sapling[0], fy + 8, sapling[2]))
    before = len(leaves())
    op.run('gamerule random_tick_speed 500', 0.1); op.pump(4.0)
    op.run('gamerule random_tick_speed 3', 0.2)
    after = len(leaves())
    expect(kept and before == len(grown) and after == 0 and here(mine, 'gems:ruby_leaves[persistent=true]'), f'without the trunk the leaves go away, but not those a player put there ({kept}, {before}, {after})')

    # Four in a square.
    square = [(four[0] + a, fy, four[2] + b) for a in (0, 1) for b in (0, 1)]
    for at in square:
        op.run('setblock %d %d %d gems:ruby_sapling' % at)
    took = meal(square[0])
    high = [all(here((at[0], fy + y, at[2]), 'gems:ruby_log[axis=y]') for y in range(8)) for at in square]
    expect(took and all(high), f'four saplings in a square become one large tree ({took}, {high})')
    op.pump(max(0, lit + 11 - time.time()))
    expect(passed(op, 'if items block %d %d %d container.2 minecraft:charcoal' % oven), 'and a furnace makes charcoal of a ruby log')
    op.run('fill %d %d %d %d %d %d minecraft:air' % (x - 6, fy, z - 9, x + 9, fy + 20, z + 10))
    op.run('kill @e[type=item]'); op.run('clear')

def used_up(op):
    """What a plugin's items are good for (API 0.70): the ruby crown says what it is and lava
    spares it, a ruby sapling burns, ruby leaves go into a composter, the ruby pickaxe stays in
    the crafting grid and wears, and the tonic leaves its bottle."""
    x, fy, z = 110, int(round(op.pos[1])), 150
    here = lambda at, block: passed(op, 'if block %d %d %d %s' % (*at, block))
    at = (x + 2, fy, z)
    op.run('gamemode survival'); op.run('tp PlugOp %d.5 %d %d.5 -90 30' % (x, fy, z), 0.5); op.run('clear')
    op.run('give PlugOp gems:ruby_crown', 0.4)
    got = [item_at(op, 0, k) for k in range(36, 45)]
    crown = next((s[2] for s in got if s[2].get('item_model') == 'gems:ruby_crown'), {})
    expect(crown.get('rarity') == 'epic' and crown.get('damage_resistant') == 'minecraft:is_fire' and crown.get('lore') == ['Fit for a king of the hill.', '§cOpen at the top: no shade.'],
           f'the crown comes with two lines, a rare name and nothing to fear from fire ({crown})')

    # Shift-clicked, a sapling goes where fuel goes, and the furnace lights.
    op.run('clear'); op.run('setblock %d %d %d minecraft:furnace' % at)
    op.run('item replace block %d %d %d container.0 with minecraft:raw_iron 4' % at)
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_sapling 2')
    op.use_on(*at, 1); op.pump(0.4); op.click(30, 0, 1); op.pump(0.4); op.close()
    lit = here(at, 'minecraft:furnace[lit=true]')
    left = passed(op, 'if items block %d %d %d container.1 gems:ruby_sapling' % at)
    expect(lit and left, f'a ruby sapling is fuel: the furnace burns one of two ({lit}, {left})')

    op.run('setblock %d %d %d minecraft:composter' % at)
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_leaves 3')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2); op.use_on(*at, 1); op.pump(0.4)
    layer, said = here(at, 'minecraft:composter[level=1]'), list(op.run('clear PlugOp gems:ruby_leaves 0'))
    expect(layer and any('Found 2 matching' in t for t in said), f'ruby leaves go into a composter ({layer}, {said})')

    # Two lots of ore split with one pickaxe: it stays in its place and is worn by eight each time.
    op.run('clear'); op.run('setblock %d %d %d minecraft:crafting_table' % at)
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_pickaxe'); op.run('item replace entity PlugOp hotbar.1 with gems:ruby_ore 2')
    op.use_on(*at, 1); op.pump(0.4)
    for slot in (37, 1, 38, 2): op.click(slot)
    op.pump(0.3); makes = op.slot(0)
    op.click(0, 0, 1); op.pump(0.4); grid = [op.slot(k) for k in (0, 1, 2)]
    op.close()
    worn = passed(op, 'if items entity PlugOp container.* minecraft:recovery_compass[minecraft:damage=16]')
    said = list(op.run('clear PlugOp gems:ruby 0'))
    carrier = item_id('recovery_compass')
    expect(makes == (carrier, 2) and grid[1] == (carrier, 1) and not grid[0][1] and not grid[2][1] and worn and any('Found 4 matching' in t for t in said),
           f'the ruby pickaxe splits ore in the grid, stays there and wears ({makes}, {grid}, {worn}, {said})')

    op.run('clear'); op.run('item replace entity PlugOp hotbar.0 with gems:ruby_tonic')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2); op.use_item(0, 0); op.pump(2.2)
    expect(passed(op, 'if items entity PlugOp hotbar.0 minecraft:glass_bottle'), 'the bottle is left of the tonic')
    op.run('setblock %d %d %d minecraft:air' % at); op.run('clear'); op.run('effect clear PlugOp'); op.run('gamemode creative')

def land(op):
    """Newly made land has the plugin's ore in it, where the plugin says."""
    home = op.pos
    op.run('gamemode spectator')
    op.run('execute in minecraft:the_nether run tp PlugOp 300 70 300', 0.6)
    found = []
    for _ in range(40):
        found = [t for t in op.run('gems ore') if 'ruby ore in this chunk' in t]
        if found:
            break
        op.pump(0.25)
    m = re.search(r'(\d+) ruby ore in this chunk, the nearest at (-?\d+) (-?\d+) (-?\d+)', ''.join(found))
    there = m and passed(op, 'in minecraft:the_nether if block %s %s %s gems:ruby_ore' % m.groups()[1:])
    # Six veins of size 9 in a chunk, some cut short by caves and lava.
    expect(m and 5 <= int(m[1]) <= 90 and 5 <= int(m[3]) <= 122 and there, f"newly made Nether land has the plugin's ore in it ({found})")
    op.run('execute in minecraft:overworld run tp PlugOp %.2f %.2f %.2f' % tuple(home), 0.8)
    op.run('gamemode creative')

def holders(op):
    """What holds items without being a chest: /gems serve puts what PlugOp holds into the block
    they look at, as a machine would, and /gems take takes it out again."""
    x, fy, z = 90, int(round(op.pos[1])), 114
    at = (x + 2, fy, z)
    op.run('tp PlugOp %d.5 %d %d.5 -90 37' % (x, fy, z), 0.6)
    def turn(block, item, count, reads):
        op.run('setblock %d %d %d %s' % (*at, block))
        op.run(f'item replace entity PlugOp weapon.mainhand with minecraft:{item} {count}')
        op.events.clear()
        put = list(op.run('gems serve')); events = [e[1] for e in op.events if e[0] == 'level_event' and e[2] == at]
        there = passed(op, 'if %s' % (reads % at)); op.events.clear()
        out = list(op.run('gems take')); events += [e[1] for e in op.events if e[0] == 'level_event' and e[2] == at]
        gone = not passed(op, 'if %s' % (reads % at))
        op.run('clear PlugOp')
        return put, there, out, gone, events
    r = turn('minecraft:campfire', 'beef', 5, 'data block %d %d %d Items[{Slot:3b,id:"minecraft:beef"}]')
    expect(any('Put 4 minecraft:beef into minecraft:campfire' in t for t in r[0]) and r[1] and any('Took 4 minecraft:beef out' in t for t in r[2]) and r[3],
           f'a plugin puts food on a campfire, one in each place, and takes it off ({r})')
    r = turn('minecraft:jukebox', 'music_disc_cat', 1, 'block %d %d %d minecraft:jukebox[has_record=true]')
    expect(any('Put 1 minecraft:music_disc_cat' in t for t in r[0]) and r[1] and any('Took 1 minecraft:music_disc_cat' in t for t in r[2]) and r[3] and r[4] == [1010, 1011],
           f'a disc a plugin puts into a jukebox plays until it is taken out ({r})')
    r = turn('minecraft:lectern', 'writable_book', 1, 'block %d %d %d minecraft:lectern[has_book=true]')
    expect(any('Put 1 minecraft:writable_book' in t for t in r[0]) and r[1] and any('Took 1 minecraft:writable_book' in t for t in r[2]) and r[3], f'and a book goes on a lectern ({r})')
    r = turn('minecraft:jukebox', 'stick', 1, 'block %d %d %d minecraft:jukebox[has_record=true]')
    expect(any('Put 0 minecraft:stick' in t for t in r[0]) and not r[1] and any('nothing in minecraft:jukebox' in t for t in r[2]), f'what does not belong stays in the hand ({r})')
    op.run('setblock %d %d %d minecraft:air' % at)

def gem_crown(op, host, port):
    """Armour with a look of its own on a mob: /gems crown calls a zombie that wears the ruby
    crown. The client is told it wears an item whose equipment asset is the plugin's, and
    the pack holds that asset with its picture."""
    status, body, _ = http(op.pack['url']) if op.pack else (0, b'', {})
    files = {}
    try:
        pack = zipfile.ZipFile(io.BytesIO(body))
        files = {n: pack.read(n) for n in pack.namelist() if 'ruby_crown' in n}
    except zipfile.BadZipFile: pass
    layers = json.loads(files.get('assets/gems/equipment/ruby_crown.json', b'{}')).get('layers', {})
    picture = (layers.get('humanoid') or [{}])[0].get('texture', ':')
    path = 'assets/%s/textures/entity/equipment/humanoid/%s.png' % tuple(picture.split(':', 1))
    expect(picture.startswith('gems:') and files.get(path, b'')[:4] == b'\x89PNG', f'the Java pack holds the crown as it is worn ({layers}, {sorted(files)})')
    r = op.run('gems crown', 0.8)
    m = [re.search(r'entity (\d+)', t) for t in r]
    eid = next((int(k.group(1)) for k in m if k), None)
    worn = {}
    for d in op.got(105):
        e, j = rvi(d, 0)
        while e == eid:
            at = d[j]; one, j = stack_at(d, j + 1)
            worn[at & 0x7f] = one
            if not at & 0x80: break
    crown = worn.get(5, (0, 0, {}))[2]
    eq = crown.get('equippable')
    expect(crown.get('custom_data', {}).get('flint:item') == 'gems:ruby_crown' and eq and eq[0] == 4 and eq[2] == 'gems:ruby_crown',
           f'a zombie shows the ruby crown on its head ({r}, {worn})')
    op.run('kill @e[type=zombie]')

def gem_knight(op, host, port):
    """A mob of the plugin's own, a zombie underneath: the client is shown a mannequin with the
    skin out of the pack. /gems knight calls one that walks to the player, /gems duel sets
    it on another mob with twice its strength."""
    KNIGHT, MANNEQUIN = 'gems:ruby_knight', 86
    status, body, _ = http(op.pack['url']) if op.pack else (0, b'', {})
    skin = b''
    try: skin = zipfile.ZipFile(io.BytesIO(body)).read('assets/gems/textures/entity/ruby_knight.png')
    except (zipfile.BadZipFile, KeyError): pass
    expect(skin[:4] == b'\x89PNG' and struct.unpack('>II', skin[16:24]) == (64, 64), f"the Java pack holds the knight's skin ({len(skin)} bytes)")
    # On the ground, with nothing in the way.
    op.run('tp PlugOp 72.5 -60 100.5 0 0', 0.5)
    op.pk.clear()
    r = list(op.run('gems knight', 0.8))
    m = [re.search(r'entity (\d+)\) is on the way', t) for t in r]
    eid = next((int(k.group(1)) for k in m if k), None)
    spawned = [rvi(d, rvi(d, 0)[1] + 16)[0] for d in op.got(1) if rvi(d, 0)[0] == eid]
    told = [d for p, d in op.pk if b'gems:entity/ruby_knight' in d and rvi(d, 0)[0] == eid]
    expect(spawned == [MANNEQUIN] and told, f'the ruby knight is a person with the skin of the pack ({r}, {spawned}, {len(told)})')
    worn = {}
    for d in op.got(105):
        e, j = rvi(d, 0)
        while e == eid:
            at = d[j]; one, j = stack_at(d, j + 1)
            worn[at & 0x7f] = one
            if not at & 0x80: break
    expect(worn.get(0, (0, 0, {}))[2].get('custom_data', {}).get('flint:item') == 'gems:ruby_sword', f'and holds the ruby sword its plugin gives it ({worn})')
    for _ in range(24):
        if passed(op, f'if entity @e[type={KNIGHT},distance=..1.2]'): break
        op.pump(0.5)
    expect(passed(op, f'if entity @e[type={KNIGHT},distance=..1.2]') and passed(op, 'unless entity @e[type=zombie]'), 'it walks to the player, and is no plain zombie to commands')
    health = op.run(f'attribute @e[type={KNIGHT},limit=1] max_health get')
    expect(any('Ruby Knight is 40' in t for t in health), f'its name and strength are its own ({health})')
    op.run('summon pig ~5 ~ ~ {PersistenceRequired:1b,Tags:["foe"]}', 0.5)   # tagged: the land has pigs of its own
    r = list(op.run('gems duel', 0.3))
    for _ in range(24):
        if passed(op, 'unless entity @e[tag=foe]'): break
        op.pump(0.5)
    expect(any('goes after minecraft:pig' in t for t in r) and passed(op, 'unless entity @e[tag=foe]'), f'set on a pig, it strikes it down ({r})')
    op.sounds.clear()
    op.run(f'damage @e[type={KNIGHT},limit=1] 1', 0.4)
    expect(any(n.endswith('entity.iron_golem.hurt') for n, *_ in op.sounds), f'it sounds as its plugin says ({op.sounds})')
    op.run('kill @e[type=item]', 0.3)
    # (It may fall beside the player, who then picks up what it leaves.)
    before = lying_or_held(op, 'gems:ruby')
    r = list(op.run(f'kill @e[type={KNIGHT}]', 1.5))
    expect(any('Ruby Knight' in t for t in r) and lying_or_held(op, 'gems:ruby') > before and passed(op, 'unless entity @e[type=item,nbt={Item:{id:"minecraft:rotten_flesh"}}]'), f'it leaves rubies and no rotten flesh ({r})')
    op.run('kill @e[type=item]', 0.3)
    r = list(op.run(f'summon {KNIGHT} ~3 ~ ~', 0.4))
    listed = suggestions(op, 'summon gems:')
    expect(any('Summoned new Ruby Knight' in t for t in r) and KNIGHT in str(listed), f'/summon knows it ({r}, {listed})')
    op.run('give @s gems:ruby_knight_spawn_egg', 0.3)
    expect(holds(op, 'gems:ruby_knight_spawn_egg'), 'it has a spawn egg')
    op.run('clear @s gems:ruby_knight_spawn_egg', 0.2)
    op.run(f'kill @e[type={KNIGHT}]', 0.3); op.run('kill @e[type=item]', 0.2)

def gem_beetle(op, host, port):
    """A mob with a shape and movements of its own (API 0.49), a spider underneath: the client
    is told of a mob nobody sees and of an item display riding it for every bone, which glide
    from one pose to the next. A ruby makes it flutter, and the beetle has it below its horn from
    then on, in one more display; a blow dyes it red."""
    BEETLE, SILVERFISH, BONES, SET_EQUIPMENT = 'gems:ruby_beetle', 119, 13, 105
    status, body, _ = http(op.pack['url']) if op.pack else (0, b'', {})
    names, head = set(), {}
    try:
        pack = zipfile.ZipFile(io.BytesIO(body)); names = set(pack.namelist())
        head = json.loads(pack.read('assets/gems/models/mob/ruby_beetle/5.json'))
    except (zipfile.BadZipFile, KeyError): pass
    want = {'assets/gems/textures/item/mob/ruby_beetle.png'} | {'assets/gems/%s/mob/ruby_beetle/%d.json' % (k, n) for k in ('items', 'models') for n in range(BONES)}
    expect(want <= names and head.get('elements'), f"the Java pack holds a model for each of the beetle's bones ({sorted(n for n in names if 'beetle' in n)})")
    op.run('tp PlugOp 72.5 -60 140.5 0 0', 0.5)
    op.run('fill 66 -60 134 80 -57 146 air', 0.3)
    op.run(f'kill @e[type={BEETLE}]', 0.2)
    op.pk.clear()
    r = list(op.run('gems beetle', 0.6))
    eid = next((int(m.group(1)) for m in (re.search(r'entity (\d+)', t) for t in r) if m), None)
    if eid is None: return expect(False, f'/gems beetle calls one ({r})')
    bones, hand = list(range(eid + 1, eid + 1 + BONES)), eid + 1 + BONES
    # Its shadow: that of a display, which rides an interaction entity on the beetle.
    seat, shadow = hand + 1, hand + 2
    added = {rvi(d, 0)[0]: rvi(d, rvi(d, 0)[1] + 16)[0] for d in op.got(1)}
    # (A spider's eyes glow even when it is not to be seen: the client is told of a silverfish.)
    expect(added.get(eid) == SILVERFISH and all(added.get(b) == ITEM_DISPLAY for b in [*bones, hand, shadow]), f'the beetle is a mob with a display for each bone (and for what it holds: {r}, {added})')
    def riders(of=eid):
        out = None
        for d in op.got(SET_PASSENGERS):
            v, j = rvi(d, 0)
            if v == of:
                n, j = rvi(d, j); out = []
                for _ in range(n): k, j = rvi(d, j); out.append(k)
        return out
    def data(): return [(e, v, d) for e, v, d in ((*display_values(d), d) for p, d in op.pk if p == SET_ENTITY_DATA) if eid <= e <= eid + BONES]
    first = data()
    unseen = [v.get(0, 0) & 0x20 for e, v, _ in first if e == eid]
    models = {e for e, _, d in first if b'gems:mob/ruby_beetle/%d' % (e - eid - 1) in d}
    expect(riders() == [*bones, hand, seat] and riders(seat) == [shadow] and unseen[:1] == [0x20] and models == set(bones), f'they ride it, and it is not to be seen itself ({riders()}, {unseen}, {sorted(models)})')
    # Every pose is glided to from the moment it comes. (It stays where it is for this.)
    op.run(f'data merge entity @e[type={BEETLE},limit=1] {{NoAI:1b}}', 0.4)
    op.pk.clear()
    op.pump(3)
    idle = data()
    poses = [v for _, v, _ in idle if 11 in v or 13 in v]
    expect(poses and all(v.get(8) == 0 for v in poses) and len(poses) < 150, f'its bones move as it stands, with few packets ({len(poses)} in three seconds, {poses[:2]})')
    op.pk.clear()
    r = list(op.run('gems beetle', 1.5))
    wings = [e for e, v, _ in data() if 13 in v]
    busy = max(set(wings), key=wings.count) if wings else None
    expect(any('spreads its wings' in t for t in r) and busy and wings.count(busy) >= 6, f'/gems beetle again has it flutter ({r}, {[(b, wings.count(b)) for b in sorted(set(wings))]})')
    # A ruby has it flutter too; it keeps the ruby.
    op.run('effect give PlugOp minecraft:resistance 60 4 true', 0.2)
    op.run('clear', 0.2); op.run('gamemode survival', 0.2)
    op.run('item replace entity @s weapon.mainhand with gems:ruby 3', 0.4)
    op.run(f'tp @e[type={BEETLE},limit=1] 72.5 -60 142.5', 0.4)
    op.pump(1.5)
    op.pk.clear()
    op.send(26, vi(eid) + vi(0) + b'\0' + b'\0')
    op.pump(1.2)
    wings = [e for e, v, _ in data() if e == busy and 13 in v]
    held = [d for p, d in op.pk if p == SET_ENTITY_DATA and rvi(d, 0)[0] == hand and b'gems:ruby' in d]
    worn = [d for d in op.got(SET_EQUIPMENT) if rvi(d, 0)[0] == eid]
    r = list(op.run('clear @s gems:ruby 0', 0.3))
    expect(len(wings) >= 3 and any('Found 2 matching' in t for t in r), f'given a ruby it flutters and keeps it ({len(wings)}, {r})')
    expect(held and not worn, f'the ruby is in the display of what it holds, not in the hand of the mob nobody sees ({len(held)}, {worn})')
    op.run('gamemode creative', 0.2)
    op.run(f'damage @e[type={BEETLE},limit=1] 1', 0.3)
    r = list(op.chat)
    dyed = {e for e, _, d in data() if struct.pack('>i', 0xff7070) in d}
    op.pump(1.0)
    pale = [d for e, _, d in data() if e == bones[0] and b'gems:mob/ruby_beetle/0' in d]
    expect(dyed == set(bones) and pale and struct.pack('>i', 0xff7070) not in pale[-1], f'hurt, it is red for a moment ({sorted(dyed)}, {len(pale)})')
    op.pk.clear()
    r = list(op.run(f'kill @e[type={BEETLE}]', 2.0))
    gone = set()
    for d in op.got(REMOVE_ENTITIES):
        n, j = rvi(d, 0)
        for _ in range(n): v, j = rvi(d, j); gone.add(v)
    expect(any('Ruby Beetle' in t for t in r) and {eid, *bones, hand} <= gone, f'it dies with all its bones ({r}, {sorted(gone)})')
    op.run('kill @e[type=item]', 0.2); op.run('clear', 0.2); op.run('effect clear PlugOp', 0.2)

SET_PASSENGERS, MOVE_POS, MOVE_POS_ROT, POSITION_SYNC, BLOCK_DISPLAY = 110, 55, 56, 36, 15
TEXT_DISPLAY = 137

def notes(op):
    """Data a plugin keeps on a block or a mob (API 0.33): /gems note leaves words on what PlugOp
    looks at and reads them again, also after /gems lift took the block elsewhere."""
    x, fy, z = 90, int(round(op.pos[1])), 122
    at = (x + 2, fy, z)
    def look(pitch): op.run('tp PlugOp %d.5 %d %d.5 -90 %s' % (x, fy, z, pitch), 0.5)
    def said(*words): return ''.join(op.run(' '.join(('gems note',) + words)))
    op.run('setblock %d %d %d gems:pedestal[facing=west]' % at)
    look(35)
    op.pk.clear()
    first, put, read = said(), said('made', 'by', 'hand'), said()
    data = ''.join(op.run('data get block %d %d %d components' % at))
    expect('No note' in first and 'Noted' in put and 'It says: made by hand' in read and 'made by hand' in data, f'a pedestal keeps a note ({first}, {put}, {read}, {data})')
    op.run('gems lift', 3.0)
    up = passed(op, 'if block %d %d %d gems:pedestal[facing=west]' % (at[0], fy + 5, z))
    op.run('setblock %d %d %d gems:pedestal' % at)
    below = said()
    op.run('fill %d %d %d %d %d %d minecraft:air' % (at + at))
    look(-65)
    above = said()
    expect(up and 'No note' in below and 'It says: made by hand' in above, f'it takes the note along when it moves ({up}, {below}, {above})')
    op.run('setblock %d %d %d minecraft:air' % (at[0], fy + 5, z))
    look(35)
    op.run('setblock %d %d %d minecraft:chest' % at)
    said('mine'); chest = said()
    op.run('setblock %d %d %d minecraft:stone' % at)
    stone = said('mine'), said()
    op.run('setblock %d %d %d minecraft:air' % at)
    op.run('summon minecraft:pig %d.5 %d %d.5 {NoAI:1b,Tags:["noted"]}' % at, 0.5)
    look(30)
    said('good', 'pig'); pig = said()
    kept = ''.join(op.run('data get entity @e[tag=noted,limit=1] data'))
    op.run('kill @e[tag=noted]')
    expect('It says: mine' in chest and 'keeps no data' in stone[0] and 'No note' in stone[1] and 'It says: good pig' in pig and 'good pig' in kept,
           f'so do a chest and a pig, and a stone does not ({chest}, {stone}, {pig}, {kept})')

def structure(op):
    """Blocks that move as one (API 0.23): /gems lift takes three logs five blocks up, /gems
    swing tips them over, and back when something is in the way. Java gets an entity that
    shows nothing with a block display riding it for each log: one packet moves them all."""
    op.run('tp PlugOp 72.5 ~ 126.5 -90 0', 0.8)
    x, fy, z = 72, int(round(op.pos[1])), 126
    logs = [(x + 4, fy + k, z) for k in range(3)]
    op.run('fill %d %d %d %d %d %d minecraft:oak_log' % (logs[0] + logs[2]))
    op.pk.clear(); op.events.clear()
    r = list(op.run('gems lift', 3.0))
    expect(any('3 blocks are on their way' in t for t in r), f'/gems lift picks up the logs that hang together ({r})')
    added = {}
    for p, d in op.pk:
        if p == 1:
            eid, j = rvi(d, 0); ty, j = rvi(d, j + 16)
            if ty == BLOCK_DISPLAY: added[eid] = (ty, struct.unpack('>ddd', d[j:j+24])) # slimes come and go here too
    lists = [(rvi(d, 0)[0], d) for p, d in op.pk if p == SET_PASSENGERS]
    root = next((e for e, _ in lists if e in added), None)
    riders = []
    for e, d in lists:
        if e == root:
            n, j = rvi(d, rvi(d, 0)[1]); riders = []
            for _ in range(n): v, j = rvi(d, j); riders.append(v)
    values = {e: v for e, v in reversed([display_values(d) for p, d in op.pk if p == SET_ENTITY_DATA]) if e in added}
    offsets = sorted(tuple(round(c, 3) for c in values.get(e, {}).get(11, ())) for e in riders)
    expect(len(added) == 4 and riders == [root + k for k in (1, 2, 3)] and values.get(root, {}).get(10) == 5 and offsets == [(-0.5, h, -0.5) for h in (-1.5, -0.5, 0.5)],
           f'the logs are block displays riding one entity that glides ({added}, {root}: {riders}, {values.get(root)}, {offsets})')
    moves = [rvi(d, 0)[0] for p, d in op.pk if p == MOVE_POS]
    synced = [e for p, d in op.pk if p == POSITION_SYNC for e in [rvi(d, 0)[0]] if e in added]
    expect(set(moves) & set(added) == {root} and 6 <= moves.count(root) <= 10 and not synced, f'one packet every five ticks moves them all ({[m for m in moves if m in added]}, {synced})')
    gone = set()
    for d in op.got(REMOVE_ENTITIES):
        n, j = rvi(d, 0)
        for _ in range(n): v, j = rvi(d, j); gone.add(v)
    up = [passed(op, 'if block %d %d %d minecraft:oak_log[axis=y]' % (a, b + 5, c)) for a, b, c in logs]
    left = [passed(op, 'if block %d %d %d minecraft:air' % at) for at in logs]
    expect(set(added) <= gone and all(up) and all(left), f'five blocks up they are blocks again, and the entities are gone ({up}, {left}, {sorted(gone)})')
    op.run('fill %d %d %d %d %d %d minecraft:air' % (x + 4, fy, z, x + 4, fy + 9, z))
    # Over, away from the player: the top log ends up farthest from them.
    def swing(wait):
        op.run('fill %d %d %d %d %d %d minecraft:oak_log' % (logs[0] + logs[2]))
        op.pk.clear()
        r = list(op.run('gems swing', wait))
        turns = {}
        for p, d in op.pk:
            if p == SET_ENTITY_DATA:
                e, v = display_values(d)
                if 13 in v: turns.setdefault(e, []).append(v[13])
        lying = [passed(op, 'if block %d %d %d minecraft:oak_log[axis=x]' % (x + 3 + k, fy + 1, z)) for k in range(3)]
        standing = [passed(op, 'if block %d %d %d minecraft:oak_log[axis=y]' % at) for at in logs]
        return r, turns, lying, standing
    r, turns, lying, standing = swing(3.0)
    ends = [t[-1] for t in turns.values()]
    half = math.sqrt(0.5)
    steps = [2 * math.degrees(math.acos(min(1, abs(sum(a * b for a, b in zip(t[k], t[k + 1])))))) for t in turns.values() for k in range(len(t) - 1)]
    expect(len(turns) == 3 and all(max(abs(a - b) for a, b in zip(q, (0, 0, -half, half))) < 1e-4 for q in ends) and steps and max(steps) < 15.1,
           f'the logs tip over a quarter turn in small steps ({ends}, {[round(s, 1) for s in steps]})')
    expect(all(lying) and not any(standing), f'and lie there as logs that lie that way ({lying}, {standing}, {r})')
    op.run('fill %d %d %d %d %d %d minecraft:air' % (x + 3, fy, z, x + 5, fy + 2, z))
    op.run('setblock %d %d %d minecraft:gold_block' % (x + 5, fy + 1, z))
    r, turns, lying, standing = swing(5.2)
    expect(all(standing) and passed(op, 'if block %d %d %d minecraft:gold_block' % (x + 5, fy + 1, z)), f'with something in the way they go back to where they came from ({lying}, {standing}, {r})')
    op.run('fill %d %d %d %d %d %d minecraft:air' % (x + 3, fy, z, x + 5, fy + 2, z))

INTERACTION, BLOCK_STATE = 72, 23

def cart(op):
    """Clicks on blocks of a moving structure (API 0.50): /gems cart makes a cart with a lever
    that sets it off and a barrel that takes what one holds. Each of the two has an unseen box
    to click on, where a client that points at the block finds it within its reach."""
    op.run('gamemode creative'); op.run('fill 66 -60 114 80 -57 128 air')
    op.run('tp PlugOp 72.5 -60 122.5 0 0', 0.8); op.run('clear')
    x, y, z = 72.5, -59.5, 124.5
    op.pk.clear()
    r = list(op.run('gems cart', 0.6))
    root = next((int(m.group(1)) for m in (re.search(r'entity (\d+)', t) for t in r) if m), None)
    boxes = {}
    def heard():
        """Where the boxes are now, how big they are, and which are gone."""
        for p, d in op.pk:
            if p == 1:
                eid, j = rvi(d, 0); ty, j = rvi(d, j + 16)
                if ty == INTERACTION: boxes[eid] = [struct.unpack('>ddd', d[j:j+24]), None]
            elif p == SET_ENTITY_DATA:
                e, v = display_values(d)
                if e in boxes and 8 in v and 9 in v: boxes[e][1] = (v[8], v[9])
                if v.get(8) == 0: boxes.pop(e, None)  # what carries a solid block (`aboard`)
            elif p == POSITION_SYNC:
                e, j = rvi(d, 0); _, j = rvi(d, j)
                if e in boxes: boxes[e][0] = struct.unpack('>ddd', d[j:j+24])
            elif p == MOVE_POS:
                e, j = rvi(d, 0); _, j = rvi(d, j)
                if e in boxes: boxes[e][0] = tuple(a + b / 4096 for a, b in zip(boxes[e][0], struct.unpack('>hhh', d[j:j+6])))
            elif p == REMOVE_ENTITIES:
                n, j = rvi(d, 0)
                for _ in range(n):
                    v, j = rvi(d, j); boxes.pop(v, None)
    def pointed_at(at):
        """The box a client finds that looks at a place: the first on the line, up to 3 blocks off."""
        eye = (op.pos[0], op.pos[1] + 1.62, op.pos[2])
        way = [b - a for a, b in zip(eye, at)]
        size = math.sqrt(sum(v * v for v in way))
        best = None
        for e, (p, s) in boxes.items():
            if not s: continue
            low, high = (p[0] - s[0] / 2, p[1], p[2] - s[0] / 2), (p[0] + s[0] / 2, p[1] + s[1], p[2] + s[0] / 2)
            into, out = 0.0, 3.0
            for a, w, l, h in zip(eye, way, low, high):
                w /= size
                if abs(w) < 1e-9:
                    if not l <= a <= h: out = -1
                    continue
                t = sorted(((l - a) / w, (h - a) / w)); into, out = max(into, t[0]), min(out, t[1])
            if into <= out and (best is None or into < best[0]): best = (into, e)
        return best and best[1]
    heard()
    lever, barrel = pointed_at((x + 1, y + 0.7, z)), pointed_at((x - 1, y + 1, z))
    expect(root is not None and len(boxes) == 2 and None not in (lever, barrel) and lever != barrel, f'the lever and the barrel of a cart have a box each to click on ({r}, {boxes}, {lever}, {barrel})')
    def click(eid, attack=False, secs=0.4):
        op.pk.clear(); op.chat.clear()
        if eid is not None: op.send(*((1, vi(eid)) if attack else (26, vi(eid) + vi(0) + b'\0' + b'\0')))
        op.pump(secs)
        said = list(op.chat); heard()
        return said
    was = {e: b[0] for e, b in boxes.items()}
    r = click(lever, secs=1.2)
    states = [v[BLOCK_STATE] for p, d in op.pk if p == SET_ENTITY_DATA for _, v in [display_values(d, BLOCK_STATE)] if BLOCK_STATE in v]
    moved = [e for p, d in op.pk if p in (MOVE_POS, POSITION_SYNC) for e in [rvi(d, 0)[0]]]
    expect(any('Off it goes' in t for t in r) and len(states) == 1 and moved.count(root) >= 3 and moved.count(lever) >= 10 and moved.count(barrel) >= 10,
           f'a click on the lever flips it and sets the cart off, and the boxes go along ({r}, {states}, {[(e, moved.count(e)) for e in (root, lever, barrel)]})')
    r = click(lever, secs=0.6)
    at = [float(v) for v in re.findall(r'(-?[\d.]+)d', ' '.join(op.run(f'data get entity @e[type=block_display,x=72,z=124,distance=..40,sort=nearest,limit=1] Pos', 0.3)))]
    heard()
    expect(any('It stops' in t for t in r) and len(at) == 3 and 1.5 < at[0] - x < 4 and abs(at[2] - z) < 1e-6, f'and another stops it ({r}, {at})')
    # Up to it again, at the barrel this time.
    op.run('tp PlugOp %.3f ~ 122.5 0 0' % (at[0] - 1), 0.5); heard()
    op.run('item replace entity PlugOp weapon.mainhand with minecraft:bread 3', 0.3); heard()
    barrel = pointed_at((at[0] - 1, y + 1, z))
    r = [click(barrel), click(barrel), click(barrel, attack=True)]
    held = ' '.join(op.run('data get entity PlugOp SelectedItem', 0.3))
    expect('In goes one minecraft:bread' in ''.join(r[1]) and any('In the barrel: 2 minecraft:bread' in t for t in r[2]) and 'count: 1' in held, f'the barrel takes what one holds, and a blow tells what is in it ({r}, {held})')
    op.run('clear', 0.3); r = click(barrel)
    held = ' '.join(op.run('data get entity PlugOp SelectedItem', 0.3))
    expect(any('Out comes one minecraft:bread' in t for t in r) and 'minecraft:bread' in held, f'and gives it to an empty hand ({r}, {held})')
    op.run('tp PlugOp %.3f ~ 114.5 0 0' % (at[0] - 1), 0.6); heard()
    expect(not boxes, f'out of reach the boxes are gone ({boxes})')
    op.run('kill @e[type=block_display,x=72,z=124,distance=..40]'); op.run('clear')

PING, PONG, ADD_MOTION, SET_TEAM = 63, 45, 2, 112

def lp_vec3(d, j):
    """A 26.x LpVec3: one zero byte, or three 15-bit numbers and a scale."""
    if d[j] == 0:
        return (0.0, 0.0, 0.0)
    v = d[j] | d[j + 1] << 8 | struct.unpack('>I', d[j + 2:j + 6])[0] << 16
    scale = v & 3
    if v & 4:
        more, _ = rvi(d, j + 6)
        scale |= more << 2
    part = lambda sh: (((v >> sh) & 32767) / 32766.0 * 2.0 - 1.0) * scale
    return (part(3), part(18), part(33))

def aboard(op):
    """A structure one can stand on (API 0.55), here the cart of /gems cart. Java's game gets
    unseen shulkers in the places of its blocks, on entities that ride along, and is pushed by
    as much as the friction of the ground takes off: the bot lets itself be pushed as the game
    does, and stays where it stands on the cart."""
    op.run('gamemode creative'); op.run('fill 66 -60 114 84 -57 128 air')
    op.run('tp PlugOp 72.5 -60 122.5 0 0', 0.8)
    x, top, z = 72.5, -59.0, 124.5
    op.pk.clear()
    said = list(op.run('gems cart', 0.6))
    root = next((int(m.group(1)) for m in (re.search(r'entity (\d+)', t) for t in said) if m), None)
    at, sizes, riding, push, bundles, asked = {}, {}, {}, [0.0, 0.0], [0], []
    def heard():
        """Take in what came, in its order. The pushes add to the speed the bot has."""
        news, op.pk[:] = list(op.pk), []
        for p, d in news:
            if p == 0: bundles[0] += 1
            elif p == 1:
                e, j = rvi(d, 0); ty, j = rvi(d, j + 16); at[e] = [ty, *struct.unpack('>ddd', d[j:j+24])]
            elif p == SET_PASSENGERS:
                e, j = rvi(d, 0); n, j = rvi(d, j)
                for _ in range(n):
                    v, j = rvi(d, j); riding[v] = e
            elif p == POSITION_SYNC:
                e, j = rvi(d, 0); _, j = rvi(d, j)
                if e in at: at[e][1:] = struct.unpack('>ddd', d[j:j+24])
            elif p == MOVE_POS:
                e, j = rvi(d, 0)
                if e in at: at[e][1:] = [a + b for a, b in zip(at[e][1:], javabot.read_delta(d, j)[0])]
            elif p == SET_ENTITY_DATA:
                e, v = display_values(d)
                if 8 in v and 9 in v and e in at and at[e][0] == INTERACTION: sizes[e] = (v[8], v[9])
            elif p == REMOVE_ENTITIES:
                n, j = rvi(d, 0)
                for _ in range(n):
                    v, j = rvi(d, j); at.pop(v, None)
            elif p == ADD_MOTION:
                e, j = rvi(d, 0)
                if e == op.id:
                    v = lp_vec3(d, j)
                    push[0] += v[0]; push[1] += v[2]
            elif p == PING: asked.append(d); op.send(PONG, d)
    def carried(ticks):
        """So many ticks of the game, standing still."""
        ends = time.time()
        for _ in range(ticks):
            ends += 0.05
            op.pump(max(0.001, ends - time.time())); heard()
            op.move(op.pos[0] + push[0], op.pos[1], op.pos[2] + push[1])
            push[:] = [v * 0.546 for v in push]
    heard()
    op.send(7, st('tp PlugOp %.1f %.1f %.1f 0 0' % (x, top, z))); op.pump(0.5); heard(); carried(6)
    # (An interaction of no size carries each; the lever's and the barrel's have one.)
    unseen = [e for e, cart in riding.items() if e in at and cart in at and sizes.get(cart) == (0.0, 0.0)]
    under = [at[riding[e]] for e in unseen if abs(at[riding[e]][1] - x) < 0.01 and abs(at[riding[e]][3] - z) < 0.01 and abs(at[riding[e]][2] - (top - 1)) < 0.01]
    expect(root is not None and len(unseen) >= 4 and len(under) == 1 and op.still == 1, f'a cart to stand on has something solid under the feet, that shoves nobody ({said}, {len(unseen)}, {under}, {op.still})')
    lever = next((e for e, s in sizes.items() if s[0] > 0 and e in at and at[e][1] > x + 0.3), None)
    bundles[0] = 0; asked.clear()
    def click():
        op.chat.clear(); op.send(26, vi(lever) + vi(0) + b'\0' + b'\0')
    if lever is None: expect(False, f'it has a lever ({sizes}, {at})'); return
    click(); carried(60)
    gone, off = op.pos[0] - x, list(op.chat)
    click(); carried(10)
    cart = [float(v) for v in re.findall(r'(-?[\d.]+)d', ' '.join(op.run('data get entity @e[type=block_display,x=72,z=124,distance=..40,sort=nearest,limit=1] Pos', 0.3)))]
    me = [float(v) for v in re.findall(r'(-?[\d.]+)d', ' '.join(op.run('data get entity PlugOp Pos', 0.3)))]
    heard()
    expect(any('Off it goes' in t for t in off) and 4.0 < gone < 6.5 and bundles[0] >= 100 and len(asked) >= 50, f'it takes the player along, a tick at a time ({gone:.3f} blocks, {bundles[0]} bundle marks, {len(asked)} pings)')
    # (A tenth of a block is one tick of its way, by which the player is behind.)
    expect(len(cart) == 3 and len(me) == 3 and abs(me[0] - cart[0]) < 0.16 and abs(me[2] - cart[2]) < 0.01 and me[1] == top and op.kicked is None, f'who stands still on it is where they were on it when it stops ({me}, {cart})')
    op.run('kill @e[type=block_display,x=72,z=124,distance=..40]', 0.5); heard()
    expect(not [e for e in unseen if e in at], f'and nothing solid is left when it is gone ({[at[e] for e in unseen if e in at]})')
    op.run('tp PlugOp 72.5 -60 122.5 0 0', 0.5)

def machines(op):
    """A machine of a plugin (API 0.19): a powered gem cutter digs the block in front of it,
    everyone near sees the cracks, and what it drops goes into the chest behind it. And what
    a player points at (/gems look), and the side a block is put against."""
    op.run('tp PlugOp 72.5 ~ 100.5 -90 0', 0.6)
    x, fy, z = 72, int(round(op.pos[1])), 100
    cutter, front, chest, power = (x + 3, fy, z + 3), (x + 4, fy, z + 3), (x + 2, fy, z + 3), (x + 3, fy + 1, z + 3)
    op.run('setblock %d %d %d gems:gem_cutter[facing=east]' % cutter)
    op.run('setblock %d %d %d minecraft:chest' % chest)
    op.run('setblock %d %d %d minecraft:iron_block' % front)
    op.run('kill @e[type=item]')
    op.pk.clear(); op.events.clear()
    start = time.time()
    op.run('setblock %d %d %d minecraft:redstone_block' % power, 0)
    took = None
    while time.time() - start < 5.0 and took is None:
        op.pump(0.05)
        if updates(op, front): took = time.time() - start
    op.pump(0.3)
    shown = cracks(op, front)
    stages = [stage for _, stage in shown if stage != 255]
    expect(len(stages) >= 5 and stages == sorted(set(stages)) and shown[-1][1] == 255 and len({who for who, _ in shown}) == 1 and shown[0][0] < -1000000,
           f'a machine that digs shows the cracks growing, then none ({shown})')
    expect(took is not None and 1.1 < took < 2.2 and updates(op, front) == [0], f'it breaks the block when it is through ({took}, {updates(op, front)})')
    inside = passed(op, 'if items block %d %d %d container.* minecraft:iron_block' % chest)
    left = passed(op, 'positioned %.1f %d %.1f if entity @e[type=item,distance=..3]' % (front[0] + 0.5, fy, front[2] + 0.5))
    expect(inside and not left, f'what it drops goes into the chest behind it ({inside}, {left})')

    # Eyes 1.62 over the feet, looking east: a block at eye height, then a pig before it.
    op.run('setblock %d %d %d minecraft:stone' % (x + 3, fy + 1, z))
    r = op.run('gems look')
    expect(any('minecraft:stone 2.5 blocks away, its west side, hardness 1.5' in t for t in r), f'the plugin sees the block a player points at, and its side ({r})')
    op.run('summon pig %.2f %.1f %.1f {NoAI:1b,NoGravity:1b}' % (x + 1.95, fy + 1.0, z + 0.5))
    r = op.run('gems look')
    expect(any('minecraft:pig 1.0 blocks away' in t for t in r), f'and a mob that stands before it ({r})')
    op.run('kill @e[type=pig]')
    op.run('setblock %d %d %d minecraft:air' % (x + 3, fy + 1, z))
    op.run('tp PlugOp %.1f ~ %.1f -90 -80' % (x + 0.5, z + 0.5), 0.3)  # up at the sky, where no slime hops by
    r = op.run('gems look')
    expect(any('Nothing within 20 blocks' in t for t in r), f'and nothing when there is nothing ({r})')

    # A block of ruby put against the side of another one: the plugin hears which side.
    ruby = (x + 2, fy, z - 1)
    op.run('setblock %d %d %d gems:ruby_block' % ruby)
    op.run('item replace entity PlugOp hotbar.8 with gems:ruby_block 4')
    op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    op.pk.clear()
    op.use_on(*ruby, 4); op.pump(0.5)
    wall = bars(op)
    op.pk.clear()
    op.use_on(ruby[0], fy - 1, ruby[2] + 1, 1); op.pump(0.5)
    beside = bars(op)
    expect(any('A ruby wall!' in b for b in wall) and not beside and passed(op, 'if block %d %d %d gems:ruby_block' % (ruby[0] - 1, fy, ruby[2])),
           f'the plugin is told the side a block is put against ({wall}, {beside})')
    op.run('fill %d %d %d %d %d %d minecraft:air' % (x + 1, fy, z - 2, x + 5, fy + 1, z + 4))
    op.run('item replace entity PlugOp hotbar.8 with minecraft:air')
    op.run('kill @e[type=item]')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)

def crusher(op):
    """A plugin block that holds items (API 0.20), the gem crusher: it opens like a chest, its
    plugin hears of what goes in, and hoppers fill its upper row and empty its lower one."""
    ore, x, fy, z = item_id('recovery_compass'), 72, int(round(op.pos[1])), 100
    op.run('tp PlugOp 72.5 %d 100.5 -90 0' % fy, 0.4)
    at, above, below = (x + 2, fy + 1, z), (x + 2, fy + 2, z), (x + 2, fy, z)
    op.run('clear'); op.run('kill @e[type=item]')
    op.events.clear()
    op.run('setblock %d %d %d minecraft:note_block' % at)
    harp = (updates(op, at) or [0])[-1]
    op.run('setblock %d %d %d gems:crusher' % at)
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_ore 2')
    op.pk.clear()
    op.use_on(*at, 4); op.pump(0.5)
    opened = [(rvi(d, 0)[0], rvi(d, rvi(d, 0)[1])[0], text(d, rvi(d, rvi(d, 0)[1])[1])[0]) for d in op.got(61)]
    win, stacks, _ = screen(op)
    expect(opened == [(win, 1, 'Gem Crusher')] and len(stacks) == 54 and stacks[45][1] == 2 and not any(s[1] for s in stacks[:18]),
           f'a block that holds items opens as a chest of its two rows with its name ({opened}, {len(stacks)}, {stacks[45:46]})')
    op.pk.clear(); op.events.clear()
    op.click(45, 0, 1); op.pump(2.6)                    # shift-click the ore in; a second for each
    rows = {i: (s[1], s[2].get('custom_data', {}).get('flint:item')) for i, s in slot_updates(op, win)}
    # It is `lit=true` while it works. (The pack shows it on the powered harp's first two
    # notes, which come just before the same notes unpowered.)
    dark, glow = harp - 1, harp + 1
    seen, still = updates(op, at), passed(op, 'if block %d %d %d gems:crusher[lit=false]' % at)
    expect(seen == [glow, dark] and still, f'the block glows while it works and keeps its items ({seen}, {[glow, dark]}, {still})')
    expect(rows.get(0, (0, None))[0] == 0 and rows.get(9) == (6, 'gems:ruby'), f'the plugin crushes what is put in, seen on the open screen ({rows})')
    op.click(9, 0, 1); op.pump(0.4)
    op.close(); op.pump(0.2)
    expect(holds(op, 'gems:ruby') == 6, 'and its rubies can be taken out')

    # Hoppers: ore from above into the upper row, only rubies out below.
    op.run('setblock %d %d %d minecraft:hopper' % below)
    op.run('setblock %d %d %d minecraft:hopper' % above)
    op.run('item replace block %d %d %d container.0 with gems:ruby_ore 1' % above)
    op.run('item replace block %d %d %d container.1 with minecraft:dirt 1' % above)
    op.pump(4.2)
    ruby = 'minecraft:recovery_compass[minecraft:custom_data~{"flint:item":"gems:ruby"}]'
    out = number(op.run('execute if items block %d %d %d container.* %s' % (*below, ruby)))
    kept = passed(op, 'if items block %d %d %d container.* minecraft:dirt' % at)
    expect(out == 3 and kept, f'hoppers fill it from above and take the rubies out below, and only those ({out}, {kept})')

    # An ore in the works when the plugins stop: the crusher goes on when they are back.
    op.run('item replace block %d %d %d container.4 with gems:ruby_ore 1' % at, 0)
    reload(op)
    op.pump(2.6)
    out = number(op.run('execute if items block %d %d %d container.* %s' % (*below, ruby)))
    expect(out == 6, f'a machine goes on with its work after a reload ({out})')
    op.run('setblock %d %d %d minecraft:air' % above); op.run('setblock %d %d %d minecraft:air' % below)
    op.run('kill @e[type=item]')
    op.run('item replace block %d %d %d container.11 with minecraft:diamond 7' % at)
    op.run('tp PlugOp 68.5 %d 100.5 -90 0' % fy, 0.4)  # out of reach of what falls
    op.run('setblock %d %d %d minecraft:air destroy' % at, 0.4)
    spilt = number(op.run('execute if entity @e[type=item,nbt={Item:{id:"minecraft:diamond",count:7}}]')), lying(op, 'gems:crusher')
    expect(spilt[0] >= 1 and spilt[1] == 1, f'what it holds spills when it breaks ({spilt})')
    op.run('kill @e[type=item]'); op.run('clear')

def java_cuts(body):
    """The stonecutter recipes in an update_recipes body: [(input items, (item, count,
    components))], after the item property sets."""
    n, j = rvi(body, 0)
    for _ in range(n):
        k, j = rvi(body, j); j += k
        m, j = rvi(body, j)
        for _ in range(m):
            _, j = rvi(body, j)
    count, j = rvi(body, j); out = []
    for _ in range(count):
        hs, j = rvi(body, j)
        if hs == 0:
            k, j = rvi(body, j); items = body[j:j+k].decode(); j += k
        else:
            items = []
            for _ in range(hs - 1):
                it, j = rvi(body, j); items.append(it)
        ty, j = rvi(body, j)
        if ty != 5:
            return out  # a display this bot does not read
        item, j = rvi(body, j); cnt, j = rvi(body, j)
        start = j
        add, j = rvi(body, j); rem, j = rvi(body, j)
        comps = patch(body[start:]) if add or rem else {}
        out.append((items, (item, cnt, comps)))
        if add or rem:
            break  # (patch() does not say where a patch ends; plugin cuts come last)
    return out

def slot_display(d, j):
    """A SlotDisplay at d[j:]: (what it shows, the index after it). An item stack comes as
    (item, count, components), a set of items as a list or a tag's name."""
    ty, j = rvi(d, j)
    if ty in (0, 1): return None, j
    if ty == 4: return rvi(d, j)
    if ty == 5:
        item, j = rvi(d, j); count, j = rvi(d, j)
        head = vi(count) + vi(item)  # (a stack has them the other way round)
        one, end = stack_at(head + d[j:], 0)
        return one, j + end - len(head)
    if ty == 6: return holder_set(d, j)
    if ty in (2, 3):
        one, j = slot_display(d, j)
        return one, (rvi(d, j)[1] if ty == 3 else j)
    if ty in (7, 9):
        one, j = slot_display(d, j)
        return one, slot_display(d, j)[1]
    if ty == 10:
        n, j = rvi(d, j); out = []
        for _ in range(n):
            one, j = slot_display(d, j); out.append(one)
        return out, j
    raise ValueError(f'a slot display this bot does not read ({ty})')

def holder_set(d, j):
    n, j = rvi(d, j)
    if n == 0:
        k, j = rvi(d, j)
        return d[j:j+k].decode(), j + k
    out = []
    for _ in range(n - 1):
        it, j = rvi(d, j); out.append(it)
    return out, j

def book_entries(d):
    """The entries of a recipe_book_add packet: [{id, shows, makes, page, takes, flags}]."""
    n, j = rvi(d, 0); out = []
    for _ in range(n):
        e = {}; e['id'], j = rvi(d, j); kind, j = rvi(d, j)
        if kind == 1: _, j = rvi(d, j); _, j = rvi(d, j)
        if kind < 2: slots, j = rvi(d, j)
        else: slots = {2: 2, 3: 1, 4: 3}[kind]
        e['shows'] = []
        for _ in range(slots):
            one, j = slot_display(d, j); e['shows'].append(one)
        e['makes'], j = slot_display(d, j); _, j = slot_display(d, j)
        if kind == 2: _, j = rvi(d, j); j += 4
        _, j = rvi(d, j); e['page'], j = rvi(d, j); e['takes'] = None; j += 1
        if d[j-1]:
            m, j = rvi(d, j); e['takes'] = []
            for _ in range(m):
                one, j = holder_set(d, j); e['takes'].append(one)
        e['flags'] = d[j]; j += 1
        out.append(e)
    return out

def recipe_book(op):
    """Plugin recipes in Java's recipe book: learned from what goes into them, shown as they
    are, and laid out in the grid (or a furnace) by a click; `/gems recipe` forgets one."""
    carrier, stick = item_id('recovery_compass'), item_id('stick')
    made = lambda e: e['makes'][2].get('custom_data', {}).get('flint:item') if isinstance(e['makes'], tuple) else None
    new = lambda: [e for d in op.got(76) for e in book_entries(d)]
    def mark(w, i):
        return item_at(op, w, i)[2].get('custom_data', {}).get('flint:item')
    def place(window, entry, most=False):
        op.pk.clear(); op.send(39, vi(window) + vi(entry['id']) + (b'\x01' if most else b'\x00')); op.pump(0.5)
    op.run('gamemode survival'); op.run('clear'); op.run('recipe take PlugOp *', 0.4); op.pk.clear()
    op.run('give PlugOp minecraft:recovery_compass 5', 0.4)
    ours = [made(e) for e in new() if made(e)]
    # (The game's own come with its advancements, each of them once.)
    op.run('advancement revoke PlugOp everything', 0.4); op.pk.clear(); op.run('give PlugOp gems:ruby_log 1', 0.5)
    learned = [e['makes'] for e in new()]
    expect(any(item_id('charcoal') in (m if isinstance(m, tuple) else (m,)) for m in learned), f'a ruby log teaches what the game makes of logs ({learned})')
    op.pk.clear(); op.run('give PlugOp gems:ruby 3', 0.5)
    book = {}
    for e in new(): book.setdefault(made(e), e)
    wand, block = book.get('gems:wand'), book.get('gems:ruby_block')
    expect(not ours and wand and block and len(book) >= 8, f'the first ruby teaches the recipes it goes into, and what rubies are made of does not ({ours}, {len(book)})')
    if not wand or not block: return
    ruby = [s for s in wand['shows'] if isinstance(s, tuple)]
    expect(len(ruby) == 1 and ruby[0][:2] == (carrier, 1) and ruby[0][2].get('item_model') == 'gems:ruby' and wand['takes'] == [[carrier], [stick]] and wand['flags'] == 3,
           f'the book shows the ruby as itself and tells of the new recipe ({wand})')
    expect((block['page'], book.get('gems:ruby_pickaxe', {}).get('page'), wand['page']) == (0, 2, 3), f'each on its page: blocks, gear and the rest ({block["page"]}, {book.get("gems:ruby_pickaxe")}, {wand["page"]})')
    place(0, wand)
    ghost = op.got(65)
    expect(ghost and op.slot(0, 0) == (0, 0), f'with no stick a click shows what is missing ({ghost})')
    op.run('give PlugOp minecraft:stick 2', 0.4); place(0, wand)
    got = [(op.slot(i, 0), mark(0, i)) for i in range(5)]
    expect(not op.got(65) and got == [((carrier, 1), 'gems:wand'), ((0, 0), None), ((carrier, 1), 'gems:ruby'), ((stick, 1), None), ((0, 0), None)], f'a click lays out the wand in the grid ({got})')
    place(0, wand, True)
    expect(op.slot(2, 0) == (carrier, 2) and op.slot(3, 0) == (stick, 2), f'and with shift as many as there are sticks for ({op.slot(2, 0)}, {op.slot(3, 0)})')
    op.close(); op.pump(0.3); op.pk.clear()
    # Ruby ore into a furnace, from the furnace's own book.
    op.run('clear'); op.pk.clear(); op.run('give PlugOp gems:ruby_ore 5', 0.5)
    smelt = [e for e in new() if made(e) == 'gems:ruby']
    x, y, z = int(op.pos[0] // 1) + 1, int(op.pos[1]), int(op.pos[2] // 1)
    op.run(f'setblock {x} {y} {z} minecraft:furnace', 0.4); op.use_on(x, y, z, 1); op.pump(0.5)
    w = op.window
    in_furnace = next((e for e in smelt if e['page'] in (4, 5, 6)), None)
    if in_furnace: place(w, in_furnace, True)
    # (Smelted, blasted, or broken in the grid with a ruby pickaxe.)
    expect(sorted(e['page'] for e in smelt) == [3, 6, 8] and w and in_furnace and op.slot(0) == (carrier, 5) and mark(w, 0) == 'gems:ruby_ore', f'a click in the furnace\'s book puts the ore in ({smelt}, {op.slot(0)})')
    op.close(); op.run(f'setblock {x} {y} {z} minecraft:air'); op.run('kill @e[type=item]'); op.run('clear'); op.pk.clear()
    said = list(op.run('gems recipe', 0.4)); gone = [rvi(d, rvi(d, 0)[1])[0] for d in op.got(77)]
    op.pk.clear(); again = list(op.run('gems recipe', 0.4)); back = [made(e) for e in new()]
    expect(any('forgot' in t for t in said) and gone == [wand['id']] and any('learned' in t for t in again) and back == ['gems:wand'],
           f'a plugin takes a recipe out of the book and puts it back ({said}, {gone}, {again}, {back})')
    op.run('gamemode creative'); op.pump(0.2)

def item_at(bot, w, i):
    """The stack in slot i of window w as the client was last told, from whole-screen and
    single-slot updates alike: (item, count, components)."""
    last = (0, 0, {})
    for p, d in bot.pk:
        if p == 21:
            win, j = rvi(d, 0); _, j = rvi(d, j); slot = struct.unpack('>h', d[j:j+2])[0]
            if win == w and slot == i:
                last = stack_at(d, j + 2)[0]
        elif p == 19:
            win, j = rvi(d, 0)
            if win == w:
                _, j = rvi(d, j); n, j = rvi(d, j)
                for k in range(n):
                    one, j = stack_at(d, j)
                    if k == i:
                        last = one
    return last

def recipes(op):
    """The gems plugin's recipes: the inventory's crafting grid, a blast furnace and the
    stonecutter work them out on the server, and Java's stonecutter list has the cut."""
    carrier, stick, redstone_block = item_id('recovery_compass'), item_id('stick'), item_id('redstone_block')
    def mark(w, i):
        return item_at(op, w, i)[2].get('custom_data', {}).get('flint:item')
    def rubies():
        r = list(op.run('gems count'))
        m = [re.search(r'You hold (\d+) rubies', x) for x in r]
        return next((int(x.group(1)) for x in m if x), None)
    op.run('gamemode creative'); op.run('clear'); op.pump(0.3)
    op.close(); op.pump(0.2)
    # A ruby on a stick, in the inventory's 2x2 grid (slots 1-4, the result in slot 0).
    op.run('give PlugOp gems:ruby 3', 0.4); op.run('give PlugOp minecraft:stick 2', 0.4)
    op.click(36); op.click(2, 1); op.click(36)          # one ruby top right
    op.click(37); op.click(3, 1); op.click(37)          # one stick bottom left
    op.pump(0.4)
    expect(op.slot(0, 0) == (carrier, 1) and mark(0, 0) == 'gems:wand', f'the server works out a plugin recipe in the inventory grid ({op.slot(0, 0)}, {mark(0, 0)})')
    op.click(0, 0, 1); op.pump(0.4)                     # shift-click the wand out
    wands = [s for (w, i), s in op.slots.items() if w == 0 and 9 <= i <= 44 and s == (carrier, 1) and mark(0, i) == 'gems:wand']
    expect(wands and op.slot(2, 0) == (0, 0) and op.slot(3, 0) == (0, 0), f'and crafting it uses up the grid ({wands}, {op.slot(2, 0)}, {op.slot(3, 0)})')
    # A real recovery compass in the ruby's place makes nothing: it is not the plugin's item.
    op.run('clear PlugOp gems:wand'); op.run('give PlugOp minecraft:recovery_compass 1', 0.4)
    slot = next((i for (w, i), s in op.slots.items() if w == 0 and s == (carrier, 1) and mark(0, i) is None and 36 <= i <= 44), None)
    if slot is not None:
        op.click(slot); op.click(2); op.click(37); op.click(3, 1); op.click(37); op.pump(0.4)
    expect(slot is not None and op.slot(0, 0) == (0, 0), f'the item plugin items are made of does not stand in for one ({slot}, {op.slot(0, 0)})')
    op.click(2, 0, 1); op.click(3, 0, 1); op.pump(0.3)
    # A block of ruby back into nine rubies (shapeless, anywhere in the grid).
    op.run('clear'); op.pump(0.2)
    op.run('give PlugOp gems:ruby_block 1', 0.4)
    op.click(36); op.click(4); op.pump(0.4)
    shown = (op.slot(0, 0), mark(0, 0))
    op.click(0, 0, 1); op.pump(0.4)
    expect(shown == ((carrier, 9), 'gems:ruby') and rubies() == 9, f'a block of ruby makes nine rubies ({shown}, {rubies()})')
    # Ruby ore in a blast furnace: half the furnace's 100 ticks.
    x, y, z = int(op.pos[0] // 1) + 1, int(op.pos[1]), int(op.pos[2] // 1)
    op.run(f'setblock {x} {y} {z} minecraft:blast_furnace')
    r = list(op.run(f'item replace block {x} {y} {z} container.0 with gems:ruby_ore 2')) + list(op.run(f'item replace block {x} {y} {z} container.1 with minecraft:coal 1'))
    time.sleep(3.2); op.pump(0.3)
    cooked = passed(op, f'if items block {x} {y} {z} container.2 minecraft:recovery_compass[minecraft:custom_data~{{"flint:item":"gems:ruby"}}]')
    expect(cooked, f'a blast furnace smelts ruby ore into a ruby ({r})')
    op.run(f'setblock {x} {y} {z} minecraft:air')
    # The stonecutter: Java lists the cut itself, the server makes it.
    cuts = [c for c in java_cuts(op.recipe_list) if c[0] == [redstone_block]]
    expect(cuts and cuts[0][1][:2] == (carrier, 2) and cuts[0][1][2].get('custom_data') == {'flint:item': 'gems:ruby'},
           f'Java\'s stonecutter list has the plugin\'s cut ({cuts})')
    op.run('clear'); op.run(f'setblock {x} {y} {z} minecraft:stonecutter'); op.pump(0.3)
    op.use_on(x, y, z, 1); op.pump(0.5)
    opened = op.window
    op.run('give PlugOp minecraft:redstone_block 1', 0.4)
    op.click(29); op.click(0); op.pump(0.3)
    op.send(17, vi(op.window) + vi(0)); op.pump(0.4)   # the first (only) choice
    expect(opened and op.slot(1) == (carrier, 2) and mark(opened, 1) == 'gems:ruby', f'and the stonecutter cuts it ({opened}, {op.slot(1)}, {mark(opened, 1)})')
    op.close(); op.run('clear'); op.run(f'setblock {x} {y} {z} minecraft:air'); op.pump(0.3)

def java_sets(body):
    """The item property sets of an update_recipes body: {name: [item ids]}."""
    n, j = rvi(body, 0); out = {}
    for _ in range(n):
        k, j = rvi(body, j); name = body[j:j+k].decode(); j += k
        m, j = rvi(body, j); ids = []
        for _ in range(m):
            it, j = rvi(body, j); ids.append(it)
        out[name] = ids
    return out

def loot_smithing_brewing(op):
    """The gems plugin's loot changes, smithing recipe and brewing recipe (API 0.13)."""
    carrier = item_id('recovery_compass')
    def removed(item):
        r = ''.join(op.run(f'clear PlugOp {item}'))
        m = re.search(r'Removed (\d+) item', r)
        return int(m.group(1)) if m else 0
    op.run('gamemode creative'); op.run('clear'); op.close(); op.pump(0.3)
    op.run('kill @e[type=!player]')

    # Loot: buried treasure always holds a block of ruby now; vanilla's loot is still there.
    op.run('loot give PlugOp loot minecraft:chests/buried_treasure', 0.5)
    expect(removed('gems:ruby_block') == 1 and removed('minecraft:heart_of_the_sea') == 1, 'a plugin adds to a chest loot table (buried treasure)')
    op.run('clear')
    # Zombies killed by a player: no rotten flesh any more, rubies half the time.
    x, y, z = int(op.pos[0] // 1) + 3, int(op.pos[1]), int(op.pos[2] // 1)
    op.run(f'summon minecraft:zombie {x}.5 {y} {z}.5 {{NoAI:1b,PersistenceRequired:1b}}', 0.4)
    for _ in range(16):
        op.run('loot give PlugOp kill @e[type=zombie,limit=1]', 0.15)
    flesh, rubies = removed('minecraft:rotten_flesh'), removed('gems:ruby')
    expect(flesh == 0 and rubies > 0, f'a plugin takes items out of a mob\'s loot and adds its own (16 zombies: {flesh} rotten flesh, {rubies} rubies)')
    op.run('kill @e[type=zombie]'); op.run('clear')

    # Java's smithing and brewing slots take plugin items: the carrier is in their sets.
    sets = java_sets(op.recipe_list)
    expect(carrier in sets.get('minecraft:smithing_template', []) and carrier in sets.get('minecraft:smithing_addition', []) and carrier in sets.get('minecraft:brewing_reagent', []),
           f'Java\'s smithing and brewing slots are told to take plugin items ({ {k: carrier in v for k, v in sets.items()} })')

    # The smithing table: a ruby upgrade and a ruby turn an enchanted diamond pickaxe into
    # a ruby pickaxe that keeps its enchantment.
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.run('item replace entity PlugOp hotbar.0 with minecraft:diamond_pickaxe', 0.3)
    op.run('enchant PlugOp minecraft:efficiency 3', 0.3)
    op.run('item replace entity PlugOp hotbar.1 with gems:ruby_upgrade', 0.3)
    op.run('item replace entity PlugOp hotbar.2 with gems:ruby', 0.3)
    op.run(f'setblock {x} {y} {z} minecraft:smithing_table'); op.pump(0.3)
    op.use_on(x, y, z, 1); op.pump(0.5)
    w = op.window
    for hotbar, slot in [(32, 0), (31, 1), (33, 2)]:   # the template, the pickaxe, the ruby
        op.click(hotbar); op.pump(0.2); op.click(slot); op.pump(0.3)
    op.pump(0.3)
    shown = op.slot(3)
    expect(w and shown == (carrier, 1), f'the smithing table shows the result of a plugin smithing recipe ({w}, {shown})')
    op.click(3, 0, 1); op.pump(0.5)
    op.close(); op.pump(0.2)
    inv = ''.join(op.run('data get entity PlugOp Inventory'))
    made = passed(op, 'if items entity PlugOp container.* minecraft:recovery_compass[minecraft:custom_data~{"flint:item":"gems:ruby_pickaxe"}]')
    expect(made and 'gems:ruby_pickaxe' in inv and 'minecraft:efficiency' in inv, f'taking it out makes a ruby pickaxe that keeps the enchantment ({inv[:300]})')
    used = not passed(op, 'if items entity PlugOp container.* minecraft:diamond_pickaxe') and removed('gems:ruby_upgrade') == 0 and removed('gems:ruby') == 0
    expect(used, 'and uses up the template, the pickaxe and the ruby')
    op.run('clear'); op.run(f'setblock {x} {y} {z} minecraft:air')

    # The brewing stand: a ruby brewed into an awkward potion makes a ruby tonic.
    op.run(f'setblock {x} {y} {z} minecraft:brewing_stand')
    op.run(f'item replace block {x} {y} {z} container.0 with minecraft:potion[minecraft:potion_contents={{potion:"minecraft:awkward"}}]')
    op.run(f'item replace block {x} {y} {z} container.1 with minecraft:potion[minecraft:potion_contents={{potion:"minecraft:thick"}}]')
    op.run(f'item replace block {x} {y} {z} container.3 with gems:ruby')
    op.run(f'item replace block {x} {y} {z} container.4 with minecraft:blaze_powder')
    end = time.time() + 21.5
    while time.time() < end:
        op.pump(0.5)
        for other in list(Bot.online):   # a brew takes 20 seconds: keep the others online
            if other is not op:
                try: other.catch_up(0.2)
                except (EOFError, OSError): Bot.online.remove(other)
    tonic = passed(op, f'if items block {x} {y} {z} container.0 minecraft:recovery_compass[minecraft:custom_data~{{"flint:item":"gems:ruby_tonic"}}]')
    thick = passed(op, f'if items block {x} {y} {z} container.1 minecraft:potion')
    spent = not passed(op, f'if items block {x} {y} {z} container.3 *')
    expect(tonic and thick and spent, f'a brewing stand brews a ruby into an awkward potion as a ruby tonic, and leaves a thick potion alone ({tonic}, {thick}, {spent})')
    op.run(f'setblock {x} {y} {z} minecraft:air'); op.run('kill @e[type=item]')

def own_attributes(bot, attr):
    """The modifiers of one of the client's own attributes, from the last update that named
    it: [(modifier id, amount)], or None if it was never sent."""
    last = None
    for d in bot.got(135):
        eid, j = rvi(d, 0); n, j = rvi(d, j)
        for _ in range(n):
            a, j = rvi(d, j); j += 8
            mods, j = rvi(d, j); got = []
            for _ in range(mods):
                k, j = rvi(d, j); mid = d[j:j+k].decode(); j += k
                amount = struct.unpack('>d', d[j:j+8])[0]; j += 8
                _, j = rvi(d, j); got.append((mid, round(amount, 4)))
            if eid == bot.id and a == attr: last = got
    return last

def item_uses(op):
    """The gems plugin's items that do things by themselves, on a Java client with nothing
    installed: the ruby pickaxe digs like an iron one and wears down, the ruby sword hits
    for 9 and spares blocks in creative mode, the ruby helmet is worn with 3 armour points
    and the look of iron, and the candied ruby is eaten even when full and makes you quick."""
    carrier = item_id('recovery_compass')
    op.run('gamemode creative'); op.run('clear'); op.run('effect clear PlugOp'); op.pump(0.3)
    op.close(); op.pump(0.2)
    op.run('tp PlugOp 60.5 ~ 60.5', 0.6)
    x, fy, z = 60, int(round(op.pos[1])), 60
    # (`run` forgets the packets before each command: keep the slot updates of all four.)
    class Seen: pk = []
    for it, n in (('ruby_pickaxe', 1), ('ruby_sword', 1), ('ruby_helmet', 1), ('candied_ruby', 4)):
        op.run(f'give PlugOp gems:{it} {n}', 0.3)
        Seen.pk += op.pk
    own = {}
    for k in range(36, 45):
        st = item_at(Seen, 0, k)
        mark = st[2].get('custom_data', {}).get('flint:item')
        if st[0] == carrier and mark: own[mark] = (k, st[1], st[2])
    expect(sorted(own) == ['gems:candied_ruby', 'gems:ruby_helmet', 'gems:ruby_pickaxe', 'gems:ruby_sword'], f'the four items arrive ({sorted(own)})')
    pick, sword, helmet, sweet = (own.get(f'gems:{n}', (None, 0, {})) for n in ('ruby_pickaxe', 'ruby_sword', 'ruby_helmet', 'candied_ruby'))
    # What the client is told with each stack: the components vanilla's own items carry.
    t = pick[2].get('tool', {})
    expect(('#minecraft:mineable/pickaxe', 6.0, True) in t.get('rules', []) and ('#minecraft:incorrect_for_iron_tool', None, False) in t.get('rules', [])
           and pick[2].get('max_damage') == 800 and pick[2].get('max_stack_size') == 1 and pick[2].get('enchantable') == 14,
           f'the pickaxe comes with an iron pickaxe\'s tool rules and 800 uses ({pick[2]})')
    mods = sword[2].get('attribute_modifiers', [])
    expect((3, 'minecraft:base_attack_damage', 8.0, 0, 1) in mods and sword[2].get('tool', {}).get('creative') is False,
           f'the sword hits for 9 and breaks nothing in creative mode ({sword[2]})')
    eq = helmet[2].get('equippable')
    expect(eq and eq[0] == 4 and eq[1] == 'minecraft:item.armor.equip_iron' and eq[2] == 'minecraft:iron' and (1, 'minecraft:armor.helmet', 3.0, 0, 7) in helmet[2].get('attribute_modifiers', []),
           f'the helmet is worn on the head, looks like iron and gives 3 armour points ({helmet[2]})')
    expect(sweet[2].get('food') == (6, 9.6, True) and sweet[2].get('consumable', (0,))[:2] == (1.2, 1) and sweet[1] == 4,
           f'the candied ruby is food that takes 24 ticks to eat ({sweet[1]}, {sweet[2]})')

    stone = (x + 2, fy, z)
    def hold(k):
        op.send(54, struct.pack('>h', k - 36)); op.pump(0.2)
    # Creative mode: the sword breaks nothing, the pickaxe breaks at once.
    op.run('setblock %d %d %d minecraft:stone' % stone)
    if sword[0] is not None: hold(sword[0])
    op.events.clear(); op.dig(*stone); op.pump(0.4)
    # (The client, which took it for gone, is told that it is there.)
    spared = set(updates(op, stone)) <= {1} and passed(op, 'if block %d %d %d minecraft:stone' % stone)
    if pick[0] is not None: hold(pick[0])
    op.events.clear(); op.dig(*stone); op.pump(0.4)
    expect(spared and updates(op, stone) == [0], f'in creative mode the sword spares a block and the pickaxe breaks it ({spared}, {updates(op, stone)})')

    # Survival: the client digs stone with the pickaxe's own speed (6, so 8 ticks); the
    # server agrees and breaks it, and the pickaxe wears down. A plain ruby in the hand
    # digs at hand speed (over 100 ticks), so the server waits.
    op.run('effect give PlugOp minecraft:resistance 60 4 true')
    op.run('gamemode survival'); op.pump(0.3); op.move(*op.pos)
    def dig_for(secs, end):
        op.events.clear()
        op.dig_seq += 1; op.send(41, vi(0) + javabot.pos_long(*stone) + bytes([1]) + vi(op.dig_seq))
        op.pump(secs)
        op.dig_seq += 1; op.send(41, vi(end) + javabot.pos_long(*stone) + bytes([1]) + vi(op.dig_seq))
        op.pump(0.3)
        return updates(op, stone)
    op.run('setblock %d %d %d minecraft:stone' % stone)
    op.run('give PlugOp gems:ruby 1', 0.3)
    ruby = next((k for k in range(36, 45) if item_at(op, 0, k)[2].get('custom_data', {}).get('flint:item') == 'gems:ruby'), None)
    if ruby is not None: hold(ruby)
    slow = dig_for(0.5, 2) # (Its client is not through by then, and lets go.)
    if pick[0] is not None: hold(pick[0])
    fast = dig_for(0.5, 3)
    worn = item_at(op, 0, pick[0])[2].get('damage') if pick[0] is not None else None
    expect(slow == [] and fast == [0] and worn == 1, f'the pickaxe digs stone at an iron pickaxe\'s speed and loses a use; a ruby does not ({slow}, {fast}, {worn})')

    # Wearing the helmet: shift-click puts it on the head; the armour comes with it.
    if helmet[0] is not None:
        op.pk.clear(); op.click(helmet[0], 0, 1); op.pump(0.5)
    worn = op.slot(5, 0)[0] == carrier and item_at(op, 0, 5)[2].get('custom_data', {}).get('flint:item') == 'gems:ruby_helmet'
    armour = own_attributes(op, 1)
    expect(worn and armour == [('minecraft:armor.helmet', 3.0)], f'shift-click puts the helmet on and gives 3 armour points ({worn}, {armour})')

    # Eating a full player: the candied ruby is always edible; it fills saturation and
    # gives speed.
    if sweet[0] is not None: hold(sweet[0])
    op.run('effect clear PlugOp minecraft:speed')
    op.use_item(0, 0); op.pump(1.9)
    left = item_at(op, 0, sweet[0])[1] if sweet[0] is not None else None
    # (The client is told of saturation only along with something it shows, as in vanilla. Of the
    # 9.6 one may be spent again by now, by a player who was hungry from the digging.)
    health = [float(n) for t in op.run('data get entity PlugOp foodSaturationLevel') for n in re.findall(r'(-?[\d.]+)f', t)]
    r = list(op.run('effect clear PlugOp minecraft:speed'))
    expect(health and health[-1] >= 8.6 and left == 3 and any('Removed' in c for c in r), f'a full player eats the candied ruby: saturation up, one fewer, speed ({health}, {left}, {r})')
    op.run('gamemode creative'); op.run('clear'); op.run('effect clear PlugOp')
    op.run('setblock %d %d %d minecraft:air' % stone)
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)  # the first hotbar slot in the hand again

def workshop(op):
    """The gems plugin's tools at the work blocks and on blocks: the enchanting table offers them
    what an iron pickaxe gets, an anvil repairs them with rubies and takes books, a grindstone
    and the crafting grid make one of two, and the ruby axe strips a log."""
    carrier = item_id('recovery_compass')
    op.close(); op.pump(0.2)
    op.run('gamemode creative'); op.run('clear'); op.run('effect clear PlugOp')
    op.run('tp PlugOp 70.5 ~ 70.5 0 30', 0.6)
    x, fy, z = 70, int(round(op.pos[1])), 73
    here = '%d %d %d' % (x, fy, z)
    op.run(f'fill {x - 3} {fy} {z - 1} {x + 3} {fy + 3} {z + 5} minecraft:air')
    def put(slot, item, n=1):
        op.run(f'item replace entity PlugOp hotbar.{slot} with {item} {n}', 0.25)
    def open_block(block):
        op.run(f'setblock {here} {block}'); op.pump(0.2)
        op.events.clear(); op.use_on(x, fy, z, 1); op.pump(0.4)
        return bool(op.opened())
    def move(hotbar, slot, own):
        """Hotbar slot -> slot of the open screen, which has `own` slots of its own."""
        op.click(own + 27 + hotbar); op.pump(0.15); op.click(slot); op.pump(0.3)
    def shows(slot):
        """The plugin item in a slot of the open screen, its wear and its enchantments."""
        it, n, c = item_at(op, op.window, slot)
        return (c.get('custom_data', {}).get('flint:item') if n else None, c.get('damage', 0), c.get('enchantments', {}))
    def ends():
        op.close(); op.pump(0.2); op.run('clear', 0.2); op.run(f'setblock {here} minecraft:air', 0.1)

    # What the client is told, by which it plays an axe's sounds and works an anvil out.
    op.run('clear'); put(0, 'gems:ruby_axe'); op.pump(0.2)
    axe = item_at(op, 0, 36)[2]
    expect(axe.get('max_damage') == 800 and 'block_transformer' in axe and 'repairable' not in axe and axe.get('weapon') == (2, 5.0),
           f'the ruby axe is told to do an axe\'s work ({axe})')

    # The table with fifteen bookshelves.
    op.run(f'fill {x - 2} {fy} {z} {x + 2} {fy + 1} {z + 4} minecraft:bookshelf')
    op.run(f'fill {x - 1} {fy} {z} {x + 1} {fy + 1} {z + 3} minecraft:air')
    here = '%d %d %d' % (x, fy, z + 2); far = z; z += 2
    op.run(f'tp PlugOp {x}.5 {fy} {z - 1}.5 0 40', 0.4)
    put(0, 'gems:ruby_pickaxe'); put(1, 'minecraft:lapis_lazuli', 10); put(2, 'gems:ruby', 5)
    ok = open_block('minecraft:enchanting_table')
    move(0, 0, 2); move(1, 1, 2)
    costs = [op.data.get((op.window, i)) for i in range(3)]
    expect(ok and costs[2] == 30 and all(costs), f'the enchanting table has three offers for a ruby pickaxe ({costs})')
    op.pk.clear(); op.send(17, vi(op.window) + vi(2)); op.pump(0.5)
    what = shows(0)
    op.close(); op.pump(0.3)
    inv = ''.join(op.run('data get entity PlugOp Inventory'))
    got = set(re.findall(r'"minecraft:([a-z_]+)": \d+', inv.split('"minecraft:enchantments": {')[-1].split('}')[0]))
    expect(what[0] == 'gems:ruby_pickaxe' and what[2] and got and got <= {'efficiency', 'unbreaking', 'fortune', 'silk_touch'},
           f'and gives it a pickaxe\'s enchantments ({what}, {got})')
    # The grindstone takes them off again.
    op.run('clear'); op.run(f'setblock {here} minecraft:air')
    op.run(f'fill {x - 2} {fy} {far} {x + 2} {fy + 1} {far + 4} minecraft:air')
    put(0, 'gems:ruby_sword[minecraft:enchantments={"minecraft:sharpness":3}]')
    ok = open_block('minecraft:grindstone'); move(0, 0, 3)
    one = shows(2); ends()
    expect(ok and one == ('gems:ruby_sword', 0, {}), f'a grindstone takes the enchantments off a ruby sword ({one})')
    put(0, 'gems:ruby_sword[minecraft:damage=1200]'); put(1, 'gems:ruby_sword[minecraft:damage=1300]'); put(2, 'gems:ruby_axe')
    open_block('minecraft:grindstone'); move(0, 0, 3); move(1, 1, 3)
    both = shows(2); op.click(1); op.pump(0.2); op.click(3 + 27 + 5); op.pump(0.2); move(2, 1, 3); odd = shows(2); ends()
    expect(both[:2] == ('gems:ruby_sword', 1561 - (361 + 261 + 78)) and odd[0] is None, f'and makes one of two swords, but not of a sword and an axe ({both}, {odd})')

    # The anvil: rubies, not iron; a book; and not what does not fit.
    put(0, 'gems:ruby_sword[minecraft:damage=1200]'); put(1, 'gems:ruby', 5); put(2, 'minecraft:diamond', 5)
    ok = open_block('minecraft:anvil'); move(0, 0, 3); move(2, 1, 3)
    no = shows(2); op.click(1); op.pump(0.2); op.click(3 + 27 + 5); op.pump(0.2); move(1, 1, 3)
    fixed, cost = shows(2), op.data.get((op.window, 0))
    op.pk.clear(); op.click(2); op.pump(0.4); op.click(3 + 27 + 6); op.pump(0.3); ends_with = op.slot(1)
    op.close(); op.pump(0.2)
    kept = passed(op, 'if items entity PlugOp hotbar.6 gems:ruby_sword')
    expect(ok and no[0] is None and fixed[:2] == ('gems:ruby_sword', 0) and cost == 4 and ends_with[1] == 1 and kept,
           f'an anvil repairs a ruby sword with four rubies, and not with diamonds ({no}, {fixed}, {cost}, {ends_with}, {kept})')
    ends()
    put(0, 'gems:ruby_bow'); put(1, 'minecraft:enchanted_book[minecraft:stored_enchantments={"minecraft:power":4}]')
    open_block('minecraft:anvil'); move(0, 0, 3); move(1, 1, 3); bow_ = shows(2); ends()
    put(0, 'gems:ruby_bow'); put(1, 'minecraft:enchanted_book[minecraft:stored_enchantments={"minecraft:sharpness":4}]')
    op.run('gamemode survival'); op.run('experience set PlugOp 100 levels')
    open_block('minecraft:anvil'); move(0, 0, 3); move(1, 1, 3); sharp = shows(2); ends()
    expect(bow_[0] == 'gems:ruby_bow' and len(bow_[2]) == 1 and 4 in bow_[2].values() and sharp[0] is None, f'the ruby bow takes a Power book and no Sharpness ({bow_}, {sharp})')
    op.run('experience set PlugOp 0 levels')

    # Two in the crafting grid.
    put(0, 'gems:ruby_axe[minecraft:damage=700]'); put(1, 'gems:ruby_axe[minecraft:damage=600]')
    op.pk.clear()
    for hot, cell in ((36, 1), (37, 2)):
        op.click(hot); op.pump(0.15); op.click(cell); op.pump(0.3)
    crafted = shows(0); op.close(); op.pump(0.2); op.run('clear')
    expect(crafted[:2] == ('gems:ruby_axe', 800 - (100 + 200 + 40)), f'two worn ruby axes make one in the crafting grid ({crafted})')

    # The axe on a log, and commands.
    op.run('effect give PlugOp minecraft:resistance 60 4 true')
    put(0, 'gems:ruby_axe'); op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.run(f'setblock {here} minecraft:oak_log'); op.use_on(x, fy, z, 1); op.pump(0.4)
    stripped = passed(op, f'if block {here} minecraft:stripped_oak_log')
    wear = item_at(op, 0, 36)[2].get('damage') or ''.join(op.run('data get entity PlugOp SelectedItem'))
    worn = passed(op, 'if items entity PlugOp hotbar.0 gems:ruby_axe[minecraft:damage=1]')
    expect(stripped and worn, f'the ruby axe strips a log and wears down ({stripped}, {wear})')
    tagged = [passed(op, f'if items entity PlugOp hotbar.0 {t}') for t in ('#minecraft:axes', '#minecraft:swords', '#minecraft:compasses', 'minecraft:iron_axe')]
    expect(tagged == [True, False, False, False], f'commands find it among the axes, and it is no iron one ({tagged})')
    said = ' '.join(op.run('enchant PlugOp minecraft:efficiency 2'))
    expect(passed(op, 'if items entity PlugOp hotbar.0 gems:ruby_axe[minecraft:enchantments~[{enchantments:"minecraft:efficiency",levels:2}]]'), f'and /enchant takes it ({said})')
    # A whole trunk at one blow while sneaking (`break-block-as`): five logs and a branch, not the
    # birch beside them. The five that the player's own game has not broken are shown to them.
    op.run(f'fill {x} {fy} {z} {x} {fy + 4} {z} minecraft:oak_log'); op.run(f'setblock {x + 1} {fy + 3} {z} minecraft:oak_log[axis=x]')
    op.run(f'setblock {x - 1} {fy + 1} {z} minecraft:birch_log'); op.run('kill @e[type=item]')
    put(0, 'gems:ruby_axe'); op.sneak(True); op.pump(0.3); op.events.clear()
    op.dig_seq += 1; op.send(41, vi(0) + javabot.pos_long(x, fy, z) + bytes([1]) + vi(op.dig_seq)); op.pump(0.8)
    op.dig_seq += 1; op.send(41, vi(3) + javabot.pos_long(x, fy, z) + bytes([1]) + vi(op.dig_seq)); op.pump(0.4)
    # (Only those of the trunk: a sheep far off may eat grass meanwhile.)
    shown = sorted(e[2] for e in op.events if e[0] == 'level_event' and e[1] == 2001 and abs(e[2][0] - x) < 9 and abs(e[2][2] - z) < 9)
    op.sneak(False); op.pump(0.1)
    gone = passed(op, f'if blocks {x} {fy} {z} {x} {fy + 4} {z} {x + 3} {fy} {z} all') and passed(op, f'if block {x + 1} {fy + 3} {z} minecraft:air')
    left = passed(op, f'if block {x - 1} {fy + 1} {z} minecraft:birch_log')
    worn = passed(op, 'if items entity PlugOp hotbar.0 gems:ruby_axe[minecraft:damage=6]')
    lying = len([e for e in op.run('execute as @e[type=item,distance=..12] run data get entity @s Item.id') if 'oak_log' in e])
    held = ''.join(op.run('clear PlugOp minecraft:oak_log 0'))
    expect(gone and left and worn and len(shown) == 5 and (x, fy, z) not in map(tuple, shown),
           f'sneaking with the ruby axe takes the whole trunk, a use for each log ({gone}, {left}, {worn}, {shown}, {lying}, {held})')
    op.run(f'fill {x - 1} {fy} {z} {x + 1} {fy + 4} {z} minecraft:air')
    op.run(f'setblock {here} minecraft:air'); op.run('gamemode creative'); op.run('clear'); op.run('effect clear PlugOp'); op.run('kill @e[type=item]')

def no_slimes(op):
    """Take away the slimes a flat world is full of, and have no more of them come. The difficulty."""
    op.run('gamerule spawn_mobs false', 0.2)
    # (One that is killed leaves small ones. Peace takes them all.)
    was = ''.join(op.run('difficulty')).split()[-1].strip('.§r').lower()
    op.run('difficulty peaceful', 0.4); op.run(f'difficulty {was}', 0.2)
    return was

def shield(op, host):
    """The gems plugin's ruby shield (API 0.56): the client is told that it blocks and how much
    of what, the pack has it to hold (lowered and raised) and flat for a slot, and it stops a
    zombie's blow from ahead, for which the zombie burns."""
    op.run('gamemode survival'); op.run('clear'); op.run('tp PlugOp 60.5 ~ 80.5 0 0', 0.6)
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_shield', 0.4)
    comps = item_at(op, 0, 36)[2]
    expect(comps.get('blocks_attacks') == (0.25, 0.6, [(75.0, 0.0, 1.0)], (3.0, 1.0, 1.0), 'minecraft:bypasses_shield')
           and comps.get('max_damage') == 500 and comps.get('equippable', (0,))[0] == 5 and comps['equippable'][3][1] is False,
           f'the shield comes as something to block with ({comps})')
    with urllib.request.urlopen(op.pack['url'].replace('localhost', host)) as r:
        pack = zipfile.ZipFile(io.BytesIO(r.read()))
    model = json.loads(pack.read('assets/gems/items/ruby_shield.json'))['model']
    hand = model.get('fallback', {})
    names = [hand.get(k, {}).get('model', '')[5:] for k in ('on_false', 'on_true')]
    models = [json.loads(pack.read(f'assets/gems/models/{n}.json')) for n in names]
    expect(model.get('property') == 'minecraft:display_context' and 'gui' in model['cases'][0]['when'] and hand.get('property') == 'minecraft:using_item'
           and [m['parent'] for m in models] == ['minecraft:item/shield', 'minecraft:item/shield_blocking']
           and all(len(m['elements']) == 2 and f"assets/gems/textures/{m['textures']['shield'][5:]}.png" in pack.namelist() for m in models),
           f'and the pack has it lowered and raised ({model})')

    # (Slimes would get in the way, and kill a player who only stands there.)
    zombie = '@e[type=zombie,tag=foe,limit=1]'
    no_slimes(op)
    op.run('summon minecraft:zombie 60.5 ~ 82.5 {NoAI:1b,Tags:["foe"],equipment:{head:{id:"minecraft:stone_button"}}}', 0.3)
    op.pump(3.0)   # (nobody hurts a player who just arrived)
    def struck(by=zombie):
        op.run('effect give PlugOp minecraft:instant_health 1 10 true', 0.6)
        said = op.run(f'damage PlugOp 6 minecraft:mob_attack by {by}', 0.4)
        n = re.findall(r'(-?[\d.]+)f', ' '.join(op.run('data get entity PlugOp Health', 0.2)))
        return float(n[0]) if n else said
    def worn(): return [n for n in range(0, 40) if passed(op, f'if items entity PlugOp hotbar.0 gems:ruby_shield[minecraft:damage={n}]')][:1]
    before = struck()
    op.pk.clear(); op.use_item(0, 0); op.pump(0.6)
    ahead = struck()
    fire = ' '.join(op.run(f'data get entity {zombie} Fire', 0.2))
    wear = worn()
    burns = re.search(r': (\d+)s', fire)
    expect(isinstance(before, float) and before < 20 and ahead == 20.0 and wear and wear[0] >= 4 and burns and int(burns[1]) > 0,
           f'raised, it stops a blow from ahead, wears, and the zombie burns for it ({before}, {ahead}, {wear}, {fire})')
    op.run('tp PlugOp 60.5 ~ 80.5 180 0', 0.3)
    behind = struck()
    expect(isinstance(behind, float) and 0 < behind < 20, f'and does nothing for the back ({behind})')
    op.send(41, vi(6) + javabot.pos_long(0, 0, 0) + b'\x00' + vi(0)); op.pump(0.2)
    op.run('kill ' + zombie); op.run('clear'); op.run('effect clear PlugOp'); op.run('gamemode creative'); op.run('kill @e[type=item]')
    op.run('gamerule spawn_mobs true')

def trims(op):
    """Trims on a plugin's armour (API 0.56): the smithing table's slot takes the ruby helmet,
    whose client item is the one all plugin items share, and puts a trim on it."""
    x, fy, z = 70, int(round(op.pos[1])), 73
    op.run('clear'); op.run(f'tp PlugOp {x}.5 {fy} {z - 1}.5 0 40', 0.4)
    carrier = item_id('recovery_compass')
    expect(carrier in java_sets(op.recipe_list).get('minecraft:smithing_base', []), 'the smithing table\'s middle slot takes plugin items')
    for k, it in enumerate(('minecraft:coast_armor_trim_smithing_template', 'gems:ruby_helmet[minecraft:damage=7]', 'minecraft:gold_ingot', 'gems:ruby')):
        op.run(f'item replace entity PlugOp hotbar.{k} with {it}', 0.25)
    op.run(f'setblock {x} {fy} {z} minecraft:smithing_table'); op.pump(0.2)
    op.use_on(x, fy, z, 1); op.pump(0.5)
    w = op.window
    for hot, slot in ((0, 0), (1, 1), (2, 2)):
        op.click(4 + 27 + hot); op.pump(0.2); op.click(slot); op.pump(0.3)
    it, n, c = item_at(op, w, 3)
    expect(w and it == carrier and n == 1 and c.get('custom_data', {}).get('flint:item') == 'gems:ruby_helmet' and c.get('damage') == 7 and c.get('trim'),
           f'it puts a trim on a ruby helmet ({w}, {it}, {n}, {c})')
    op.click(3, 0, 1); op.pump(0.5); op.close(); op.pump(0.2)
    inv = ''.join(op.run('data get entity PlugOp Inventory'))
    expect('"minecraft:coast"' in inv and 'gems:ruby_helmet' in inv and 'smithing_template' not in inv and 'gold_ingot' not in inv, f'which is there when it is taken out ({inv[:400]})')
    op.run('clear'); op.run(f'setblock {x} {fy} {z} minecraft:air')

def bow(op, host, port):
    """The gems plugin's ruby bow (API 0.34): it comes as something to hold in a bow's pose,
    the pack has a picture for each part of the draw, and letting go of it shoots."""
    op.run('gamemode survival'); op.run('clear'); op.run('tp PlugOp 60.5 ~ 80.5 0 0', 0.6)
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.run('item replace entity PlugOp hotbar.0 with gems:ruby_bow', 0.4)
    comps = item_at(op, 0, 36)[2]
    expect(comps.get('consumable') == (3600.0, 4, 'minecraft:intentionally_empty', False) and comps.get('use_effects') == (False, True, 0.2)
           and comps.get('max_damage') == 500 and comps.get('use_cooldown') == (0.05, 'gems:ruby_bow') and 'food' not in comps, f'the bow comes as something to hold like one ({comps})')
    with urllib.request.urlopen(op.pack['url'].replace('localhost', host)) as r:
        pack = zipfile.ZipFile(io.BytesIO(r.read()))
    model = json.loads(pack.read('assets/gems/items/ruby_bow.json'))['model']
    draw = model.get('on_true', {})
    shown = [(e['threshold'], e['model']['model']) for e in draw.get('entries', [])]
    expect(model.get('property') == 'minecraft:using_item' and draw.get('property') == 'minecraft:use_duration' and [t for t, _ in shown] == [0, 13, 18]
           and all(f'assets/gems/textures/{m[5:]}.png' in pack.namelist() and json.loads(pack.read(f'assets/gems/models/{m[5:]}.json'))['parent'] == 'minecraft:item/bow' for _, m in shown),
           f'and the pack has its pictures by how far it is drawn ({model})')

    def flags():
        """The player's own living entity flags as last told: 1 is using an item."""
        out = [d[j+2] for p, d in op.pk if p == 102 for e, j in [rvi(d, 0)] if e == op.id and d[j] == 8]
        return out
    def let_go():
        op.send(41, vi(6) + javabot.pos_long(0, 0, 0) + b'\x00' + vi(0))
    def cooldowns():
        out = []
        for p, d in op.pk:
            if p == 23:
                n, j = rvi(d, 0); out.append((d[j:j+n].decode(), rvi(d, j + n)[0]))
        return out
    op.run('fill 58 ~1 88 63 ~5 88 minecraft:target'); op.run('kill @e[type=slime]')
    op.pk.clear(); op.sounds.clear(); op.events.clear()
    op.use_item(0, 0); op.pump(0.3)
    began = flags()
    mid = ''.join(op.run('gems bow', 0.9))
    op.pk.clear(); op.sounds.clear(); let_go(); op.pump(1.0)
    ended, rest, heard = flags(), cooldowns(), [n for n, *_ in op.sounds]
    worn = item_at(op, 0, 36)[2].get('damage')
    ticks = re.search(r'In use: gems:ruby_bow for (\d+) ticks', mid)
    expect(began[:1] == [1] and ended[-1:] == [0] and ticks and 2 <= int(ticks[1]) <= 20 and 'rests for 0 ticks' in mid, f'it is in use while the button is down ({began}, {mid}, {ended})')
    expect('minecraft:entity.arrow.shoot' in heard and rest[:1] == [('gems:ruby_bow', 20)] and worn == 1, f'letting go shoots, wears it and makes it rest ({len(heard)} sounds, {rest}, {worn})')
    expect('minecraft:block.amethyst_block.break' in heard, f'an arrow from a full draw is known by its mark when it hits ({set(heard)})')
    # Again at once: it rests. Then a tug, which shoots nothing.
    op.pump(0.3); op.use_item(0, 0); op.pump(1.2); let_go(); op.pump(0.2)
    op.pk.clear(); op.sounds.clear(); op.use_item(0, 0); op.pump(0.15)
    resting = flags(); let_go(); op.pump(1.5)
    op.pk.clear(); op.sounds.clear(); op.use_item(0, 0); op.pump(0.03); let_go(); op.pump(0.4)
    shots = [n for n, *_ in op.sounds if 'arrow' in n]
    expect(resting == [] and flags()[:1] == [1] and not shots, f'it cannot be drawn while it rests, and a short tug shoots nothing ({resting}, {flags()}, {shots})')
    # Another plugin item does not rest with it.
    op.use_item(0, 0); op.pump(1.2); let_go(); op.pump(0.1)
    said = ''.join(op.run('gems bow', 0.3))
    n = re.search(r'rests for (\d+) ticks', said)
    expect(n and 0 < int(n[1]) < 20 and 'In use: nothing' in said, f'the plugin knows how long it rests ({said})')
    op.run('fill 58 ~1 88 63 ~5 88 minecraft:air'); op.run('kill @e[type=arrow]'); op.run('clear'); op.run('gamemode creative')

def permissions(op, user, folder):
    """/perm: a group gives a player a command that names a permission, and a refusal
    takes one from an operator; each gets a command list of their own."""
    def tree(b):
        b.pump(0.3)
        return ([d for p, d in b.pk if p == 17] or [b''])[-1]
    r = list(op.run('perm group builders add showcase.setblock', 0.3)) + list(op.run('perm player PlugUser group add builders', 0.6))
    expect(r == ['§aGave group builders showcase.setblock', '§aGave PlugUser group builders'] and st('setblock-here') in tree(user),
           f'a group\'s permission puts the command in a player\'s list ({r})')
    r = list(user.run('setblock-here minecraft:oak_planks', 0.6))
    expect(any(x.startswith('Now minecraft:oak_planks') for x in r), f'and they may use it ({r})')
    r = list(op.run('perm player PlugOp add -showcase.setblock', 0.6))
    t = tree(op)
    expect(r == ['§aGave PlugOp a refusal of showcase.setblock'] and st('setblock-here') not in t and st('hello') in t,
           f'a refusal takes the command from an operator\'s list ({r})')
    r = list(op.run('setblock-here minecraft:stone'))
    expect(any('Unknown or incomplete command' in x for x in r), f'and from their hands ({r})')
    r = list(user.run('perm groups'))
    expect(any('Unknown or incomplete command' in x for x in r), f'only the owner may use /perm ({r})')
    path = os.path.join(folder, 'permissions.json')
    saved = json.load(open(path)) if os.path.exists(path) else {}
    players = saved.get('players', {}).values()
    expect(saved.get('groups', {}).get('builders', {}).get('permissions') == ['showcase.setblock']
           and any(m.get('name') == 'PlugUser' and m.get('groups') == ['builders'] for m in players)
           and any(m.get('name') == 'PlugOp' and m.get('permissions') == ['-showcase.setblock'] for m in players),
           f'permissions.json keeps it all ({saved})')
    r = list(op.run('perm player PlugUser'))
    expect(r == ['§ePlugUser§r (operator level 0): groups builders, default; own permissions: none'], f'/perm shows a player ({r})')
    op.run('perm player PlugOp remove -showcase.setblock', 0.3)
    op.run('perm player PlugUser group remove builders', 0.3)
    r = list(op.run('perm group builders remove showcase.setblock', 0.6))
    saved = json.load(open(path)) if os.path.exists(path) else None
    expect(r == ['§aTook showcase.setblock from group builders'] and st('setblock-here') in tree(op) and st('setblock-here') not in tree(user)
           and saved == {'groups': {}, 'players': {}}, f'all back as it was ({r}, {saved})')

def vanilla_permissions(op, user, folder):
    """Vanilla commands have permission nodes too (minecraft.command.<name>): one gives a
    player /time, a refusal takes /difficulty from an operator, each sees it in their list."""
    def tree(b):
        b.pump(0.3)
        return ([d for p, d in b.pk if p == 17] or [b''])[-1]
    expect(st('time') not in tree(user), 'a player of level 0 has no /time')
    r = list(op.run('perm player PlugUser add minecraft.command.time', 0.6))
    expect(r == ['§aGave PlugUser minecraft.command.time'] and st('time') in tree(user), f'its node puts it in their list ({r})')
    r = list(user.run('time set day', 0.4))
    expect(any(x.startswith('Set minecraft:overworld to time marker') for x in r), f'and they may use it ({r})')
    r = list(user.run('difficulty'))
    expect(any('Unknown or incomplete command' in x for x in r), f'but no other command of level 2 ({r})')
    r = list(op.run('perm player PlugOp add -minecraft.command.difficulty', 0.6))
    t = tree(op)
    expect('§aGave PlugOp a refusal of minecraft.command.difficulty' in r and st('difficulty') not in t and st('time') in t,
           f'a refusal takes a vanilla command from an operator\'s list ({r})')
    r = list(op.run('difficulty'))
    expect(any('Unknown or incomplete command' in x for x in r), f'and from their hands ({r})')
    r = list(op.run('execute run difficulty'))
    expect(any('Incorrect argument for command' in x for x in r), f'also through /execute ({r})')
    r = list(op.run('perm nodes'))
    expect(any('minecraft.command.<command>' in x for x in r), f'/perm nodes names the vanilla nodes ({r})')
    op.run('perm player PlugOp remove -minecraft.command.difficulty', 0.3)
    # For a while: over a time that is running it is counted anew, and then it goes by itself.
    r = list(op.run('perm player PlugUser add minecraft.command.time for 30d', 0.3))
    expect(any('for good' in x for x in r), f'what they have for good is not made shorter ({r})')
    op.run('perm player PlugUser remove minecraft.command.time', 0.6)
    r = list(op.run('perm player PlugUser add minecraft.command.time for 1h', 0.6)) + list(op.run('perm player PlugUser', 0.3))
    expect('has minecraft.command.time for 60 minutes (until 20' in r[0] and re.search('for (59|60) minutes more', r[1]) and st('time') in tree(user), f'a command for an hour ({r})')
    r = list(op.run('perm player PlugUser add minecraft.command.time for 2s', 0.3)); user.pk.clear()
    user.pump(3.5)
    expect('now has' in r[0] and st('time') not in tree(user) and tree(user), f'or for two seconds, and then it is gone ({r})')
    op.run('perm player PlugUser add minecraft.command.time', 0.3)
    r = list(op.run('perm player PlugUser remove minecraft.command.time', 0.6))
    path = os.path.join(folder, 'permissions.json')
    saved = json.load(open(path)) if os.path.exists(path) else None
    expect(r == ['§aTook minecraft.command.time from PlugUser'] and st('difficulty') in tree(op) and st('time') not in tree(user)
           and saved == {'groups': {}, 'players': {}}, f'all back as it was ({r}, {saved})')

def updates(bot, pos):
    """The states a block changed to, as the client was told (since the events were cleared)."""
    return [e[2] for e in bot.events if e[0] == 'block_update' and e[1] == pos]

def break_speeds(bot):
    """The block breaking speeds the client was given for itself (attribute 7), in order."""
    out = []
    for d in bot.got(135):
        eid, j = rvi(d, 0); n, j = rvi(d, j)
        for _ in range(n):
            attr, j = rvi(d, j); base = struct.unpack('>d', d[j:j+8])[0]; j += 8
            mods, j = rvi(d, j)
            for _ in range(mods):
                k, j = rvi(d, j); j += k + 8
                _, j = rvi(d, j)
            if eid == bot.id and attr == 7: out.append(base)
    return out

def cracks(bot, pos):
    """(breaker id, stage) of the cracks the client was shown on a block."""
    out = []
    for d in bot.got(6):
        who, j = rvi(d, 0)
        if javabot.unpos(struct.unpack('>q', d[j:j+8])[0]) == pos: out.append((who, d[j + 8]))
    return out

def number(lines):
    """The number a command's answer gives (0 when it found nothing)."""
    found = [int(n) for l in lines for n in re.findall(r'(?:Count: |Found |Removed )(\d+)', l)]
    return found[0] if found else 0

def holds(op, item):
    """How many of a plugin item the operator holds."""
    return number(op.run(f'clear PlugOp {item} 0'))

def lying(op, item):
    """How many of a plugin item lie on the ground (in all stacks together)."""
    stacks = [m for l in op.run('execute as @e[type=item,nbt={Item:{components:{"minecraft:custom_data":{"flint:item":"%s"}}}}] run data get entity @s Item.count' % item) for m in re.findall(r'data: (\d+)', l)]
    return sum(int(n) for n in stacks)

def lying_or_held(op, item):
    """How many of a plugin item lie on the ground or are the operator's, who may pick some up
    while they are being counted."""
    for _ in range(5):
        before, held, after = lying(op, item), holds(op, item), lying(op, item)
        if before == after: break
    return after + held

def gem_blocks(op, carrier, own, pack_states):
    """The gems plugin's blocks, as a Java client without anything installed meets them:
    ruby ore (stone, hardness 3, needs an iron pickaxe, drops rubies) and the block of
    ruby (metal, hardness 5, needs a stone pickaxe, drops itself). The operator holds the
    wand, rubies, 8 ruby ore and 8 blocks of ruby in hotbar slots 0 to 3. `own` is the
    pack's word on which note block state shows which of the blocks, `pack_states` the
    pack's note block variants as they are."""
    op.run('kill @e[type=item]')
    op.run('tp PlugOp 80.5 ~ 80.5', 0.6)
    x, fy, z = 80, int(round(op.pos[1])), 80
    gy = fy - 1
    ore_at, block_at, note_at = (x + 2, fy, z), (x + 2, fy, z + 2), (x + 2, fy, z - 2)

    # What a real note block is sent as: the harp, unpowered, with its note. The spare
    # states carry the plugin's blocks, the first two of them here.
    op.events.clear()
    op.run('setblock %d %d %d minecraft:note_block' % note_at)
    op.run('setblock %d %d %d minecraft:note_block[instrument=banjo,note=7,powered=true]' % note_at)
    notes = updates(op, note_at)
    harp0 = notes[0] if notes else -1000
    expect(len(notes) >= 2 and set(notes[1:]) == {harp0 + 14}, f'a real note block is sent as the harp with its note, whatever its state ({notes})')
    # The state the pack gives each block's model to: the powered harp of some note, one
    # below the unpowered one (states go instrument, note, powered true then false).
    shows = {model: harp0 - 1 + 2 * int(re.search(r'note=(\d+)', key).group(1)) for key, model in own.items() if key.startswith('instrument=harp,') and key.endswith(',powered=true')}
    ore_state, block_state = shows.get('gems:block/ruby_ore'), shows.get('gems:block/ruby_block')

    # Placing: the client holds an item that places nothing as far as it knows, so the
    # server shows the block and plays the sound.
    op.send(54, struct.pack('>h', 2)); op.pump(0.2)
    op.events.clear(); op.sounds.clear(); op.pk.clear()
    op.use_on(ore_at[0], gy, ore_at[2], 1); op.pump(0.5)
    sent, dark = updates(op, ore_at), not op.got(50)
    expect(sent and set(sent) == {ore_state} and passed(op, 'if block %d %d %d gems:ruby_ore' % ore_at), f'ruby ore is placed with its item and sent as the state the pack shows it on ({sent}, {ore_state}, harp {harp0})')
    placed = [n for n, *_ in op.sounds if n.endswith('.place')]
    expect(placed == ['minecraft:block.stone.place'], f'the server plays the sound of placing it ({placed})')
    op.send(54, struct.pack('>h', 3)); op.pump(0.2)
    op.events.clear(); op.sounds.clear(); op.pk.clear()
    op.use_on(block_at[0], gy, block_at[2], 1); op.pump(0.4)
    sent, quiet = updates(op, block_at), bars(op)
    # The block of ruby glows. The client lights its world itself and takes the block for
    # a note block, so the server sends the block light of the chunks the block lights
    # (level 6 reaches 5 blocks: four chunks here), after the block itself.
    order = [p if p == 50 else javabot.unpos(struct.unpack('>q', d[:8])[0]) == block_at for p, d in op.pk if p in (9, 50)]
    lit = sorted({(rvi(d, 0)[0], rvi(d, rvi(d, 0)[1])[0]) for d in op.got(50)})
    cx, cz = block_at[0] >> 4, block_at[2] >> 4
    # a second one on top of it: the plugin hears of the place, with the block's name
    op.use_on(*block_at, 1); op.pump(0.5)
    loud = bars(op)
    placed = [n for n, *_ in op.sounds if n.endswith('.place')]
    expect(sent and set(sent) == {block_state} and block_state != ore_state and placed == ['minecraft:block.iron.place'] * 2 and passed(op, 'if block %d %d %d gems:ruby_block' % block_at),
           f'the block of ruby has its own state and sounds like metal ({sent}, {block_state}, {placed})')
    pillar = (block_at[0], fy + 1, block_at[2])
    expect(not any('pillar' in b for b in quiet) and any('A ruby pillar!' in b for b in loud) and passed(op, 'if block %d %d %d gems:ruby_block' % pillar),
           f'the plugin hears its block being placed by name ({quiet}, {loud})')
    expect(dark and lit == [(cx - 1, cz - 1), (cx - 1, cz), (cx, cz - 1), (cx, cz)] and True in order and 50 in order and order.index(True) < order.index(50),
           f'a glowing plugin block comes with the light it gives, after the block itself; a plain one with none ({dark}, {lit}, {order})')
    # The client would take that light away again whenever it works out the light around
    # a change close by, because it knows no source for it. So the server sends the light
    # again after such a change, and not after one too far away to matter (light 6 can
    # be wiped from at most 9 blocks away).
    near, far = (pillar[0], pillar[1] + 2, pillar[2] + 1), (pillar[0], pillar[1] + 11, pillar[2])
    again = []
    for at in (near, far):
        op.pk.clear()
        op.run('setblock %d %d %d minecraft:stone' % at)
        again.append(sorted({(rvi(d, 0)[0], rvi(d, rvi(d, 0)[1])[0]) for d in op.got(50)}))
        # (That it goes sends the light too, which may come after the command's answer.)
        op.run('setblock %d %d %d minecraft:air' % at); op.pump(0.3)
    expect(again == [lit, []], f'its light is sent again when a block changes close to it, and only then ({again})')
    op.run('setblock %d %d %d minecraft:air' % pillar)
    op.run('setblock %d %d %d minecraft:air' % (pillar[0], pillar[1] + 1, pillar[2]))
    slots = [op.slots.get((0, k)) for k in (38, 39)]
    expect(slots == [(carrier, 8), (carrier, 8)], f'creative players keep their blocks ({slots})')

    # Blocks that turn: the gem cutter's front faces the player who places it, as a
    # dispenser's does, and the ruby pillar lies along the face it is placed against, as a
    # log does. Each way is a state of its own, sent as the note block state that the pack
    # turns that way.
    def variant(state):
        note = (state - (harp0 - 1)) // 2
        return pack_states.get(f'instrument=harp,note={note},powered=true', {})
    op.run('item replace entity PlugOp hotbar.7 with gems:gem_cutter 4')
    op.run('item replace entity PlugOp hotbar.8 with gems:ruby_pillar 4')
    op.send(54, struct.pack('>h', 7)); op.pump(0.2)
    cutter_at = (x - 2, fy, z)
    faced = []
    for yaw, pitch, way in ((0.0, 20.0, 'north'), (90.0, 20.0, 'east'), (0.0, 85.0, 'up')):
        op.look(yaw, pitch); op.pump(0.15)
        op.events.clear()
        op.use_on(cutter_at[0], gy, cutter_at[2], 1); op.pump(0.4)
        sent = updates(op, cutter_at)
        faced.append((way, passed(op, 'if block %d %d %d gems:gem_cutter[facing=%s]' % (cutter_at + (way,))), {k: v for k, v in variant(sent[-1]).items() if k != 'model'} if sent else None))
        op.run('setblock %d %d %d minecraft:air' % cutter_at)
    expect(faced == [('north', True, {}), ('east', True, {'y': 90}), ('up', True, {'x': 270})],
           f'a block that faces a way faces the player who placed it, and is shown turned that way ({faced})')
    op.look(0.0, 20.0); op.pump(0.1)
    side_of = (x - 4, fy, z + 3)
    op.run('setblock %d %d %d minecraft:stone' % side_of)
    op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    op.events.clear()
    op.use_on(*side_of, 5); op.pump(0.4)
    lying_at = (side_of[0] + 1, side_of[1], side_of[2])
    sent = updates(op, lying_at)
    shown_as = variant(sent[-1]) if sent else {}
    expect(passed(op, 'if block %d %d %d gems:ruby_pillar[axis=x]' % lying_at) and shown_as == {'model': 'gems:block/ruby_pillar', 'x': 90, 'y': 90},
           f'a pillar placed against the east face of a block lies east to west ({sent}, {shown_as})')
    op.run('setblock %d %d %d minecraft:air' % side_of)
    op.run('setblock %d %d %d minecraft:air' % lying_at)
    op.run('item replace entity PlugOp hotbar.7 with minecraft:air')
    op.run('item replace entity PlugOp hotbar.8 with minecraft:air')
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)

    # Redstone: the gem cutter hears the power it gets. Powered from above, it cuts a ruby
    # out in front of it and gives off a signal for a second, which lights the lamp behind
    # it; power that stays on cuts nothing more.
    cut_at = (x - 6, fy, z + 6)
    lamp_at, power_at = (cut_at[0] - 1, fy, cut_at[2]), (cut_at[0], fy + 1, cut_at[2])
    ruby_near = 'positioned %.1f %d %.1f if entity @e[type=item,distance=..1.5,nbt={Item:{components:{"minecraft:custom_data":{"flint:item":"gems:ruby"}}}}]' % (cut_at[0] + 1.5, fy, cut_at[2] + 0.5)
    op.run('kill @e[type=item]')
    op.run('setblock %d %d %d gems:gem_cutter[facing=east]' % cut_at)
    op.run('setblock %d %d %d minecraft:redstone_lamp' % lamp_at)
    before = (passed(op, ruby_near), passed(op, 'if block %d %d %d minecraft:redstone_lamp[lit=false]' % lamp_at))
    op.sounds.clear()
    op.run('setblock %d %d %d minecraft:redstone_block' % power_at, 0.4)
    cut, lit = passed(op, ruby_near), passed(op, 'if block %d %d %d minecraft:redstone_lamp[lit=true]' % lamp_at)
    heard = [n for n, *_ in op.sounds if 'stonecutter' in n]
    expect(before == (False, True) and cut and lit and heard == ['minecraft:ui.stonecutter.take_result'],
           f'a powered gem cutter cuts a ruby in front of it, and the signal it gives off lights a lamp ({before}, {cut}, {lit}, {heard})')
    op.pump(1.5)
    off = passed(op, 'if block %d %d %d minecraft:redstone_lamp[lit=false]' % lamp_at)
    cut = lying(op, 'gems:ruby')
    expect(off and cut == 1, f'its signal stops after a second, and power that stays on cuts nothing more ({off}, {cut} rubies)')
    for at in (power_at, cut_at, lamp_at):
        op.run('setblock %d %d %d minecraft:air' % at)
    op.run('kill @e[type=item]')

    # Vanilla commands know the blocks by id.
    spare = (x + 4, fy, z)
    op.events.clear()
    op.run('setblock %d %d %d gems:ruby_block' % spare)
    op.run('fill %d %d %d %d %d %d minecraft:air replace gems:ruby_block' % (spare + spare))
    sent = updates(op, spare)
    expect(sent == [block_state, 0], f'/setblock and /fill take the block by id ({sent})')

    # Pick block (the middle mouse button) finds the block's item in the hotbar.
    op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.pk.clear()
    op.send(36, javabot.pos_long(*ore_at) + b'\0'); op.pump(0.4)
    held = [d[0] for d in op.got(108)]
    expect(held == [2], f'pick block selects the block\'s item ({held})')

    # Digging in survival. To the client the block is a note block (hardness 0.8), so
    # the server does the digging: it stops the client's own (block breaking speed 0),
    # shows the cracks, and breaks the block when its real hardness says so.
    # (Flat worlds are full of slimes: nothing may hurt the digger meanwhile.)
    op.run('effect give PlugOp minecraft:resistance 60 4 true')
    op.run('gamemode survival')
    op.run('item replace entity PlugOp hotbar.5 with minecraft:iron_pickaxe')
    op.run('item replace entity PlugOp hotbar.6 with minecraft:wooden_pickaxe')
    op.send(54, struct.pack('>h', 6)); op.pump(0.3)
    op.pk.clear(); op.events.clear()
    op.dig_seq += 1
    op.send(41, vi(0) + javabot.pos_long(*ore_at) + bytes([1]) + vi(op.dig_seq)); op.pump(1.2)
    speeds, shown = break_speeds(op), cracks(op, ore_at)
    expect(speeds == [0.0] and shown and all(who == -1 - op.id for who, _ in shown) and not updates(op, ore_at),
           f'while a plugin block is dug the client\'s own digging is stopped and the server shows the cracks ({speeds}, {shown})')
    # A wooden pickaxe is the wrong tool for ruby ore: after a second it has hardly begun.
    expect(shown and max(stage for _, stage in shown) <= 2, f'the wrong tool is slow ({shown})')
    op.pk.clear()
    op.dig_seq += 1
    op.send(41, vi(2) + javabot.pos_long(*ore_at) + bytes([1]) + vi(op.dig_seq)); op.pump(0.4)
    speeds, shown = break_speeds(op), cracks(op, ore_at)
    expect(speeds == [1.0] and shown and shown[-1][1] == 255 and passed(op, 'if block %d %d %d gems:ruby_ore' % ore_at),
           f'giving up gives the client its digging back and clears the cracks ({speeds}, {shown})')

    # The right tool: an iron pickaxe is through hardness 3 in 15 ticks.
    rubies = holds(op, 'gems:ruby')
    op.send(54, struct.pack('>h', 5)); op.pump(0.3)
    op.pk.clear(); op.events.clear(); op.sounds.clear()
    start = time.time()
    op.dig_seq += 1
    op.send(41, vi(0) + javabot.pos_long(*ore_at) + bytes([1]) + vi(op.dig_seq))
    took = None
    while time.time() - start < 3.0 and took is None:
        op.pump(0.05)
        if updates(op, ore_at): took = time.time() - start
    op.pump(0.4)
    speeds, shown = break_speeds(op), cracks(op, ore_at)
    stages = [stage for _, stage in shown if stage != 255]
    expect(took is not None and 0.5 < took < 1.3 and updates(op, ore_at) == [0], f'the server breaks ruby ore after its own digging time ({took})')
    expect(speeds == [0.0, 1.0] and stages == sorted(stages) and len(set(stages)) >= 5 and shown[-1][1] == 255, f'the cracks grow, then the client digs by itself again ({speeds}, {shown})')
    # The game's own break effect would sound like a note block (wood), so the server
    # sends the block's particles (drawn from the state's model) and its own sound.
    # While it is dug, bits fly off (2019), with the block's own sound of a blow every fourth tick.
    effects = [(ev, data) for kind, ev, pos, data in (e for e in op.events if e[0] == 'level_event') if pos == ore_at]
    bits, effects = effects.count((2019, 1)), [e for e in effects if e != (2019, 1)]
    blows = [n for n, *_ in op.sounds if n.endswith('.hit')]
    expect(12 <= bits <= 16 and blows and set(blows) == {'minecraft:block.stone.hit'} and len(blows) in (3, 4), f'bits fly off the block while it is dug, and the blows sound like its own ({bits}, {blows})')
    dust = [rvi(d, rvi(d, 0)[1])[0] for d in op.got(49)]
    broke = [n for n, *_ in op.sounds if n.endswith('.break')]
    expect(not effects and dust == [ore_state] and broke == ['minecraft:block.stone.break'], f'the digger sees the block\'s own particles and hears its own break sound ({effects}, {dust}, {broke})')
    # (A drop lies on the ground, or the digger standing next to it has picked it up.)
    drops = lying_or_held(op, 'gems:ruby') - rubies
    expect(drops in (1, 2) and lying(op, 'gems:ruby_ore') == 0 and holds(op, 'gems:ruby_ore') == 8, f'ruby ore drops one or two rubies, not itself ({drops})')
    op.run('kill @e[type=item]')

    # The block of ruby (hardness 5) takes the same pickaxe 25 ticks and drops itself.
    op.pk.clear(); op.events.clear()
    start = time.time()
    op.dig_seq += 1
    op.send(41, vi(0) + javabot.pos_long(*block_at) + bytes([1]) + vi(op.dig_seq))
    took = None
    while time.time() - start < 4.0 and took is None:
        op.pump(0.05)
        if updates(op, block_at): took = time.time() - start
    op.pump(0.4)
    drops = lying_or_held(op, 'gems:ruby_block') - 8
    expect(took is not None and 1.0 < took < 1.9 and drops == 1, f'the block of ruby takes longer and drops itself ({took}, {drops})')
    op.run('kill @e[type=item]')

    # A creative player breaks it at once like any block: no slow dig and no drops.
    op.run('gamemode creative')
    op.run('setblock %d %d %d gems:ruby_ore' % ore_at)
    op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    op.pk.clear(); op.events.clear()
    op.dig(*ore_at); op.pump(0.5)
    op.send(54, struct.pack('>h', 0))
    # Only near the block: mobs of the flat world (slimes) may drop things elsewhere.
    expect(updates(op, ore_at) == [0] and not break_speeds(op) and passed(op, 'at PlugOp unless entity @e[type=item,distance=..8]'),
           f'a creative player breaks it at once and nothing drops ({updates(op, ore_at)}, {op.run("execute as @e[type=item] run data get entity @s Item.id")})')
    op.run('setblock %d %d %d minecraft:air' % note_at)
    op.run('item replace entity PlugOp hotbar.5 with minecraft:air')
    op.run('item replace entity PlugOp hotbar.6 with minecraft:air')
    return ore_state, block_state

def companion(op, out, ore_state, block_state, grate_state, shaft_states, shaped, joined, flat):
    """The optional companion mod (companion/ in the repository), as a bot plays it. Every
    Java client is sent the table of plugin blocks while it joins: a plain one leaves it
    unread (PlugOp here), the mod reads it and answers. From then on the server leaves the
    digging of plugin blocks to that client, which knows their real hardness and tools, and
    only checks the time a dig took, as for any block."""
    global EXTRA_JOINS
    t = op.table
    rows = {b['id']: b for b in t['blocks']} if t else {}
    ore, blk = rows.get('gems:ruby_ore'), rows.get('gems:ruby_block')
    expect(t and t['version'] == 8 and t['rest'] == 0 and ore and blk and (ore['carrier'], blk['carrier']) == (ore_state, block_state),
           f'every Java client is sent a table of the plugin blocks and the note block states that carry them ({t}, {ore_state}, {block_state})')
    # Stone (state 1) and a block of iron; an iron pickaxe for the ore (its tool material is
    # diamond ore's), a stone one for the block (iron ore's).
    cutters = [b['carrier'] for b in (t['blocks'] if t else []) if b['id'] == 'gems:gem_cutter']
    expect(len(cutters) == 6 and len(set(cutters)) == 6, f'a block that turns has a row for each way it stands ({cutters})')
    # Version 8 of the table: leaves, lightning rods, sculk sensors, plants, waxed copper, doors,
    # trapdoors, gates, walls, bars and pressed plates carry blocks too.
    rows_of = lambda n: sorted(b['carrier'] for b in (t['blocks'] if t else []) if b['id'] == n)
    others = {n: rows_of(n) for n in ('gems:ruby_grate', 'gems:drive_shaft', *shaped)}
    expect(others['gems:ruby_grate'] == sorted(grate_state) and len(others['gems:drive_shaft']) == 3 and set(shaft_states) <= set(others['gems:drive_shaft']) and all(others[n] == v for n, v in shaped.items()) and len(rows_of('gems:ruby_rose')) == 1 and len(set(rows_of('gems:ruby_wheat'))) == 3,
           f'the table has the blocks light goes through with the states that carry them ({others}, {grate_state}, {shaft_states}, {shaped})')
    carried = {n: rows_of(n) for n in joined}
    expect({n: len(set(r)) for n, r in carried.items()} == {'gems:ruby_fence': 32, 'gems:ruby_brick_wall': 146, 'gems:ruby_pane': 32} and all(joined[n] <= set(r) for n, r in carried.items())
           and not set(carried['gems:ruby_fence']) & set(carried['gems:ruby_brick_wall']), f'and those of the fence, the wall and the pane, each look with a state of its own ({carried}, {joined})')
    expect({n: set(rows_of(n)) for n in flat} == flat and sum(len(rows_of(n)) for n in flat) == 50, f'and those of what lies flat ({ {n: rows_of(n) for n in flat} }, {flat})')
    expect(ore and blk and (ore['hardness'], ore['light'], ore['tool'], ore['requires'], ore['template']) == (3.0, 0, 'pickaxe', True, 1)
           and (blk['hardness'], blk['light'], blk['tool'], blk['requires']) == (5.0, 6, 'pickaxe', True) and blk['template'] not in (1, ore_state)
           and ore['witness'] > 0 and blk['witness'] > 0 and ore['witness'] != blk['witness'],
           f'the table says what the server digs by: hardness, light, tool, tool material, sounds ({ore}, {blk})')

    mod = Bot('PlugMod', f'{out}/PlugMod', mod=True)
    for _ in range(80):
        mod.pump(0.05)
        if mod.pos and mod.id: break
    EXTRA_JOINS += 1 if mod.id else 0
    x, fy, z = 80, int(round(op.pos[1])), 84
    ore_at = (x + 2, fy, z)
    for cmd in ('tp PlugMod %d.5 %d %d.5' % (x, fy, z), 'gamemode survival PlugMod', 'effect give PlugMod minecraft:resistance 60 4 true',
                'item replace entity PlugMod hotbar.0 with minecraft:iron_pickaxe', 'setblock %d %d %d gems:ruby_ore' % ore_at):
        op.run(cmd)
    # (Who does not say so stands nowhere after a teleport, and digs slowly.)
    mod.pump(0.6); mod.move(*mod.pos)

    # A dig that takes its time: the client is neither stopped nor helped, and the block
    # breaks when the client says it is through (15 ticks for an iron pickaxe).
    mod.pk.clear(); mod.events.clear(); mod.sounds.clear()
    mod.dig_seq += 1
    mod.send(41, vi(0) + javabot.pos_long(*ore_at) + bytes([1]) + vi(mod.dig_seq)); mod.pump(0.85)
    early = (break_speeds(mod), cracks(mod, ore_at), updates(mod, ore_at))
    mod.dig_seq += 1
    mod.send(41, vi(3) + javabot.pos_long(*ore_at) + bytes([1]) + vi(mod.dig_seq)); mod.pump(0.4)
    expect(early == ([], [], []) and updates(mod, ore_at) == [0] and passed(op, 'if block %d %d %d minecraft:air' % ore_at),
           f'a client with the mod digs a plugin block by itself, and it breaks when the client is through ({early}, {updates(mod, ore_at)})')
    # (2019 and 2020 are the bits that fly off while someone digs: the server sends them to all.)
    effects = [e for e in mod.events if e[0] == 'level_event' and e[2] == ore_at and e[1] not in (2019, 2020)]
    dust = [rvi(d, rvi(d, 0)[1])[0] for d in mod.got(49)]
    broke = [n for n, *_ in mod.sounds if n.endswith('.break')]
    expect(not effects and ore_state not in dust and not broke, f'the mod shows its own break (the block\'s particles and sound), so the server sends it none ({effects}, {dust}, {broke})')
    op.run('kill @e[type=item]')

    # A dig that claims to be through too soon breaks the block only when its time is up.
    op.run('setblock %d %d %d gems:ruby_ore' % ore_at)
    mod.pump(0.2); mod.events.clear()
    start = time.time()
    mod.dig_seq += 1
    mod.send(41, vi(0) + javabot.pos_long(*ore_at) + bytes([1]) + vi(mod.dig_seq)); mod.pump(0.1)
    mod.dig_seq += 1
    mod.send(41, vi(3) + javabot.pos_long(*ore_at) + bytes([1]) + vi(mod.dig_seq))
    took = None
    while time.time() - start < 3.0 and took is None:
        mod.pump(0.05)
        if updates(mod, ore_at): took = time.time() - start
    expect(took is not None and took > 0.6, f'the server still times the dig: a finish that comes too soon waits for the block\'s own time ({took})')
    op.run('kill @e[type=item]')
    mod.sock.close()
    Bot.online.remove(mod)

def dialog(bot):
    """The last dialog the bot was shown, when it is an inline definition (else None)."""
    shown = bot.got(144)
    if not shown:
        return None
    d = shown[-1]
    kind, j = rvi(d, 0)
    return nbt(d, j + 1, d[j])[0] if kind == 0 else None

def tag(v):
    """A value as network NBT: bools (bytes), ints, floats, strings and dicts."""
    def body(v):
        if isinstance(v, bool): return 1, struct.pack('>b', v)
        if isinstance(v, int): return 3, struct.pack('>i', v)
        if isinstance(v, float): return 5, struct.pack('>f', v)
        if isinstance(v, str):
            b = v.encode(); return 8, struct.pack('>H', len(b)) + b
        out = b''
        for k, x in v.items():
            t, b = body(x); k = k.encode()
            out += bytes([t]) + struct.pack('>H', len(k)) + k + b
        return 10, out + b'\0'
    t, b = body(v)
    return bytes([t]) + b

def press(bot, payload, secs=0.5):
    """Press a dialog button as the game does: a custom click with the button's payload
    (for the button that sends the inputs: what they hold, each under its key)."""
    data = tag(payload)
    bot.chat.clear(); bot.pk.clear()
    bot.send(68, st('flint:form') + vi(len(data)) + data)
    bot.pump(secs)
    return list(bot.chat)

def boss(bot):
    """The boss bar packets the bot got: (operation, what it carries)."""
    out = []
    for d in bot.got(10):
        op, j = rvi(d, 16)
        if op == 0:
            name, j = text(d, j)
            progress = struct.unpack('>f', d[j:j+4])[0]
            color, j = rvi(d, j + 4); style, j = rvi(d, j)
            out.append((0, name, progress, color, style))
        elif op == 2:
            out.append((2, struct.unpack('>f', d[j:j+4])[0]))
        elif op == 3:
            out.append((3, text(d, j)[0]))
        else:
            out.append((op,))
    return out

# The boss bars that carry plugins' pictures: the small ones, and the one over the whole screen.
PICTURES = bytes.fromhex('f117b1c7ba2500000000000000000000')
FULL_PICTURE = bytes.fromhex('f117b1c7ba2700000000000000000000')

def picture_fonts(bot):
    """The fonts of the server's pack that pictures are written in, as the game reads them:
    {font: {character: (how far it moves the pen, its pixels from there and from the top)}}."""
    from skin_bot import png_decode
    z = zipfile.ZipFile(io.BytesIO(http(bot.pack['url'])[1]))
    def font(name):
        out = {}
        for p in json.loads(z.read(f'assets/flint/font/{name}.json'))['providers']:
            if p['type'] == 'reference':
                out.update(font(p['id'].split(':')[1]))
            elif p['type'] == 'space':
                out.update({c: (d, []) for c, d in p['advances'].items()})
            else:
                w, h, rgba = png_decode(z.read('assets/flint/textures/' + p['file'].split(':')[1]))
                cw, ch = w // len(p['chars'][0]), h // len(p['chars'])
                if p['height'] != ch: continue  # the squares around a full picture
                for j, line in enumerate(p['chars']):
                    for i, c in enumerate(line):
                        ink = [(x, y) for y in range(ch) for x in range(cw) if rgba[((j * ch + y) * w + i * cw + x) * 4 + 3]]
                        out[c] = (max(x for x, _ in ink) + 2, [(x, y + 10 - p['ascent']) for x, y in ink])
        return out
    names = [n[len('assets/flint/font/'):-len('.json')] for n in z.namelist() if n.startswith('assets/flint/font/picture') and n.endswith('.json')]
    return {'flint:' + n: font(n) for n in names}

def picture(bot):
    """The picture the last title of the pictures' boss bar draws, as the client draws it:
    {(x from the middle of the screen, y from the top): colour}, and where the pen ends."""
    line = None
    for d in bot.got(10):
        op, j = rvi(d, 16)
        if d[:16] == PICTURES and op in (0, 3):
            line = nbt(d, j + 1, d[j])[0]
    if not line or line.get('font') != 'flint:picture':
        return None, None
    fonts, out, at = picture_fonts(bot), {}, 0
    def draw(part, font, color):
        nonlocal at
        font, color = part.get('font', font), part.get('color', color)
        for c in part['text']:
            wide, ink = fonts[font][c]
            out.update({(at + x, y): color for x, y in ink})
            at += wide
        for p in part.get('extra', []): draw(p, font, color)
    draw(line, None, None)
    return out, at

def colors_of(part):
    """The colours somewhere in a text."""
    return {part['color']} if 'color' in part else set().union(*map(colors_of, part.get('extra', [])))

def atlas(op, out):
    """The atlas plugin (plugin-sdk/examples/atlas): a map of the land that a plugin draws
    from whole chunks, on the screen and on a map item."""
    global EXTRA_JOINS
    op.run('gamemode creative'); op.run('clear')
    op.run('bossbar add atlas:other "Other"'); op.run('bossbar set atlas:other players PlugOp')
    x, y, z = (math.floor(v) for v in op.pos)
    # One block of gold on the grass, five east and three south of the player.
    op.run(f'setblock {x + 5} {y - 1} {z + 3} minecraft:gold_block')
    r = list(op.run('atlas', 1.0))
    ops = [(d[:16] == PICTURES, rvi(d, 16)[0]) for d in op.got(10)]
    expect(ops == [(False, 1), (True, 0), (False, 0)] and not r,
           f'/atlas puts a picture on the screen, in a boss bar that goes above the one that is there ({ops}, {r})')
    seen, end = picture(op)
    # 64 by 64 pixels, 4 from the corner, one for each block, the player in the middle.
    left = 211 - 4 - 64
    at = lambda dx, dz: (seen or {}).get((left + 32 + dx, 4 + 32 + dz))
    expect(seen and end == 0 and min(seen) == (left, 4) and max(seen) == (left + 63, 67) and at(0, 0) == at(1, 0) == '#ffffff',
           f'the picture is in the top right corner with the player in the middle ({end}, {seen and (min(seen), max(seen))}, {at(0, 0)})')
    expect(at(5, 3) == '#faee4d' and at(5, 5) == '#7fb238', f'its pixels have the colours of the blocks there ({at(5, 3)}, {at(5, 5)})')
    op.run('bossbar add atlas:third "Third"'); op.run('bossbar set atlas:third players PlugOp')
    ops = [(d[:16] == PICTURES, rvi(d, 16)[0]) for d in op.got(10)]
    expect(ops == [(False, 0)], f'a new bar goes below and leaves the picture alone ({ops})')
    op.run('atlas off')
    ops = [(d[:16] == PICTURES, rvi(d, 16)[0]) for d in op.got(10)]
    expect(ops == [(True, 1)], f'/atlas off takes the picture away ({ops})')

    # Over the whole screen: the other bars go meanwhile, the movement keys move the map, and
    # each picture waits until the client has the one before. Sneaking closes it.
    def ops():
        names = {FULL_PICTURE: 'full', PICTURES: 'small'}
        return [(names.get(d[:16], 'other'), rvi(d, 16)[0]) for d in op.got(10)]
    r = list(op.run('atlas full', 1.0))
    colors = {c for d in op.got(10) if d[:16] == FULL_PICTURE for c in colors_of(nbt(d, rvi(d, 16)[1] + 1, d[rvi(d, 16)[1]])[0])}
    seen = ops()
    expect(seen == [('other', 1), ('other', 1), ('full', 0)] and {'#ffffff', '#faee4d', '#7fb238'} <= colors and any('sneak or jump' in t for t in r),
           f'/atlas full covers the screen with the land, and the other bars with it ({seen}, {len(colors)}, {r})')
    op.pk.clear(); op.send(43, bytes([8])); op.pump(1)
    waited = ops()
    op.pongs = True; op.send(45, struct.pack('>i', -1 << 31)); op.pump(1.5)
    seen = ops()
    expect(waited == [('full', 3)][:len(waited)] and len(seen) - len(waited) >= 5 and set(seen) == {('full', 3)},
           f'the keys move it, as fast as the client confirms the pictures ({waited}, {len(seen)})')
    op.send(43, b'\0'); op.pump(0.3); op.pk.clear(); op.sneak(True); op.pump(0.5); op.sneak(False); op.pump(0.2)
    seen = ops()
    expect(seen == [('full', 1), ('other', 0), ('other', 0)], f'sneaking takes it away, and the other bars are back ({seen})')
    op.pongs = False
    op.run('bossbar remove atlas:other'); op.run('bossbar remove atlas:third')

    op.run('atlas item', 1.5)
    drawn = [m for m in map(map_colors, op.got(53)) if m]
    big = {c >> 2 for m in drawn for c in m}
    # Two pixels a block: gold is colour 30 of the game's map colours, grass 1.
    cell = lambda dx, dz: drawn[-1][(64 + dz * 2) * 128 + 64 + dx * 2] >> 2 if drawn and len(drawn[-1]) == 16384 else None
    expect(cell(5, 3) == 30 and cell(5, 5) == 1, f'/atlas item gives a map with the same land drawn on it ({[len(m) for m in drawn]}, {big}, {cell(5, 3)}, {cell(5, 5)})')
    r = op.run('clear PlugOp minecraft:filled_map')
    expect(any('Removed 1 item' in t for t in r), f'the map is an item in the inventory ({r})')
    loner = Bot('NoAtlas', f'{out}/NoAtlas', decline=True)
    for _ in range(80):
        loner.pump(0.05)
        if loner.pos and loner.id: break
    EXTRA_JOINS += 1
    r = list(loner.run('atlas', 1.5))
    expect(not loner.got(10) and loner.got(53), f'a player without the pack gets the map item instead ({r}, {len(loner.got(10))}, {len(loner.got(53))})')
    Bot.online.remove(loner); loner.sock.close()
    op.run(f'setblock {x + 5} {y - 1} {z + 3} minecraft:grass_block')

def map_colors(d):
    """The pixels a map packet draws, when it draws the whole map."""
    j = rvi(d, 0)[1] + 2
    if d[j]:
        n, j = rvi(d, j + 1)
        for _ in range(n):
            j = rvi(d, j)[1] + 3
            j = text(d, j + 1)[1] if d[j] else j + 1
    else:
        j += 1
    if not d[j]:
        return None
    n, j = rvi(d, j + 4)
    return d[j:j+n]

def scores(bot):
    """The scores the bot got: (holder, objective, value, the text shown for it)."""
    out = []
    for d in bot.got(113):
        n, j = rvi(d, 0); holder = d[j:j+n].decode(); j += n
        n, j = rvi(d, j); objective = d[j:j+n].decode(); j += n
        value, j = rvi(d, j)
        shown = text(d, j + 1)[0] if d[j] else None
        out.append((holder, objective, value, shown))
    return out

def pictured(sprite, words):
    """A button's words behind a picture of the game's own."""
    atlas = 'minecraft:blocks' if sprite.startswith('block/') else 'minecraft:items'
    picture = {'object': 'atlas', 'atlas': atlas, 'sprite': 'minecraft:' + sprite, 'color': 'white', 'shadow_color': 0}
    return {'text': '', 'extra': [picture, {'text': ' ' + words}]}


def menus(op):
    """What the menus plugin puts on the screen."""
    op.run('gamemode creative'); op.run('clear')
    # A menu of buttons is a dialog; every button carries the form's number.
    op.run('kits', 0.6)
    d = dialog(op) or {}
    acts = [(a['label'], a['action']) for a in d.get('actions', [])]
    form = acts[0][1]['payload']['form'] if acts else -1
    expect(d.get('type') == 'minecraft:multi_action' and d.get('title') == 'Starter kits' and [b['contents'] for b in d.get('body', [])] == ['Pick the kit you want.']
           and [a[0] for a in acts] == [pictured(*b) for b in (('item/iron_pickaxe', 'Miner'), ('item/wheat_seeds', 'Farmer'), ('block/oak_planks', 'Builder'))]
           and [a[1] for a in acts] == [{'type': 'minecraft:custom', 'id': 'flint:form', 'payload': {'form': form, 'button': k}} for k in range(3)]
           and d.get('exit_action', {}).get('action', {}).get('payload') == {'form': form, 'closed': 1},
           f'/kits opens a dialog with the kits as buttons, each naming the form ({d})')
    wrong = press(op, {'form': form, 'button': 7}, 0.3) + press(op, {'form': form + 100, 'button': 1}, 0.3)
    picked = press(op, {'form': form, 'button': 1})
    again = press(op, {'form': form, 'button': 0}, 0.3)
    seeds = op.run('clear PlugOp minecraft:wheat_seeds 0')
    expect(not wrong and picked == ['§aYou picked the Farmer kit'] and not again and any('Found 16 matching' in x for x in seeds),
           f'the button that was pressed gives its kit, once; presses that fit no open form do nothing ({wrong}, {picked}, {again}, {seeds})')

    # A question is a confirmation dialog.
    op.run('leave-kit', 0.6)
    d = dialog(op) or {}
    form = d.get('yes', {}).get('action', {}).get('payload', {}).get('form', -1)
    yes = press(op, {'form': form, 'confirmed': True})
    expect(d.get('type') == 'minecraft:confirmation' and d.get('title') == 'Leave your kit?' and (d['yes']['label'], d['no']['label']) == ('Yes, take them', 'No, keep them')
           and d['no']['action']['payload'] == {'form': form, 'confirmed': 0} and yes == ['Took 16 kit items back'],
           f'/leave-kit asks a yes-or-no question and hears the answer ({d}, {yes})')

    # Fields to fill in: each input has its key, and one button sends what they hold.
    op.run('profile', 0.6)
    d = dialog(op) or {}
    inputs = [(i.get('key'), i.get('type'), i.get('label')) for i in d.get('inputs', [])]
    send = (d.get('actions') or [{}])[0]
    form = send.get('action', {}).get('additions', {}).get('form', -1)
    expect(d.get('type') == 'minecraft:multi_action' and d.get('title') == 'Your profile' and [b['contents'] for b in d.get('body', [])] == ['Tell the others who you are.']
           and inputs == [('f1', 'minecraft:text', 'Nickname'), ('f2', 'minecraft:boolean', 'Show my nickname'), ('f3', 'minecraft:single_option', 'Favourite colour'), ('f4', 'minecraft:number_range', 'Level')]
           and [(o['id'], o['display'], o['initial']) for o in d['inputs'][2]['options']] == [('0', 'Red', 0), ('1', 'Green', 1), ('2', 'Blue', 0)]
           and (d['inputs'][3]['start'], d['inputs'][3]['end'], d['inputs'][3]['step'], d['inputs'][3]['initial']) == (1.0, 10.0, 1.0, 3.0)
           and send.get('label') == 'Save' and send.get('action') == {'type': 'minecraft:dynamic/custom', 'id': 'flint:form', 'additions': {'form': form}},
           f'/profile opens a dialog with a text line, a switch, a choice and a slider ({d})')
    bad = press(op, {'form': form, 'f1': 'Bot', 'f2': False, 'f3': '9', 'f4': 7.0}, 0.3)
    saved = press(op, {'form': form, 'f1': 'Bot', 'f2': False, 'f3': '2', 'f4': 7.0})
    expect(not bad and saved == ['Saved: Bot, hidden, Blue, level 7'], f'what was filled in reaches the plugin; a choice the form does not have is dropped ({bad}, {saved})')
    op.run('profile', 0.6)
    d = dialog(op) or {}
    form = (d.get('actions') or [{}])[0].get('action', {}).get('additions', {}).get('form', -1)
    kept = (d.get('inputs') or [{}])[0].get('initial')
    closed = press(op, {'form': form, 'closed': True})
    expect(kept == 'Bot' and closed == ['§7Never mind then'], f'the next form starts with what the plugin remembered, and Escape tells the plugin ({kept}, {closed})')

    # One form at a time: a new one closes the one before, which is answered "closed".
    op.run('kits', 0.6)
    r = op.run('kits', 0.6)
    order = [p for p, _ in op.pk if p in (143, 144)]
    form = (dialog(op) or {}).get('exit_action', {}).get('action', {}).get('payload', {}).get('form', -1)
    press(op, {'form': form, 'closed': True}, 0.3)
    expect(order == [143, 144] and '§7Never mind then' in r, f'a new form takes the place of the open one ({order}, {r})')

    # A boss bar, a sidebar and the text around the player list.
    r = op.run('hud', 0.5)
    bars = boss(op)
    objective = [(d[1:1 + d[0]].decode(), d[1 + d[0]]) for d in op.got(109)]
    lines = scores(op)
    shown = [(rvi(d, 0)[0], d[rvi(d, 0)[1] + 1:].decode()) for d in op.got(101)]
    tab = [(text(d, 0)[0], text(d, text(d, 0)[1])[0]) for d in op.got(126)]
    expect(bars == [(0, '§bCharging: 00%', 0.0, 1, 2)] and 'HUD on' in r, f'/hud shows a blue boss bar in ten pieces ({bars}, {r})')
    expect(objective == [('flint.sidebar', 0)] and shown == [(1, 'flint.sidebar')]
           and lines == [('flint.line.00', 'flint.sidebar', 4, 'Player: §aPlugOp'), ('flint.line.01', 'flint.sidebar', 3, 'Charge: 00%'), ('flint.line.02', 'flint.sidebar', 2, ''), ('flint.line.03', 'flint.sidebar', 1, 'play.example.org')],
           f'and a sidebar: an objective of its own with a score for each line, top down ({objective}, {shown}, {lines})')
    expect(tab == [('§6Flint example server', '§7/hud off hides this')], f'and text above and below the player list ({tab})')
    op.pk.clear(); op.pump(1.3)
    bars, lines = boss(op), scores(op)
    expect((2, 0.1) in [(b[0], round(b[1], 3)) for b in bars if b[0] == 2] and (3, '§bCharging: 10%') in bars and ('flint.line.01', 'flint.sidebar', 3, 'Charge: 10%') in lines
           and not any(l[0] == 'flint.line.00' for l in lines) and not op.got(109),
           f'the plugin\'s timer moves them, and only what changed is sent ({bars}, {lines})')
    r = op.run('hud off', 0.5)
    bars = boss(op)
    objective = [(d[1:1 + d[0]].decode(), d[1 + d[0]]) for d in op.got(109)]
    tab = [(text(d, 0)[0], text(d, text(d, 0)[1])[0]) for d in op.got(126)]
    op.pk.clear(); op.pump(1.3)
    # (A timer step may come just before the command.)
    expect(bars and bars[-1] == (1,) and objective == [('flint.sidebar', 1)] and tab == [('', '')] and 'HUD off' in r and not op.got(10) and not op.got(113),
           f'/hud off takes them all away, and they stay away ({bars}, {objective}, {tab}, {r})')

def stack_at(d, j):
    """An item stack at d[j:] as the client receives it: ((item id, count, components),
    the index after it). Reads the components plugin menus are made of."""
    cnt, j = rvi(d, j)
    if not cnt:
        return (0, 0, {}), j
    item, j = rvi(d, j); add, j = rvi(d, j); rem, j = rvi(d, j); out = {}
    for _ in range(add):
        t, j = rvi(d, j)
        if t == 6: out['custom_name'], j = text(d, j)
        elif t == 9: out['item_name'], j = text(d, j)
        elif t == 11:
            n, j = rvi(d, j); out['lore'] = []
            for _ in range(n):
                line, j = text(d, j); out['lore'].append(line)
        elif t == 1: out['max_stack_size'], j = rvi(d, j)
        elif t == 0: out['custom_data'], j = nbt(d, j + 1, d[j])
        elif t == 10:
            n, j = rvi(d, j); out['item_model'] = d[j:j+n].decode(); j += n
        elif t == 21: out['glint'] = bool(d[j]); j += 1
        elif t == 2: out['max_damage'], j = rvi(d, j)
        elif t == 3: out['damage'], j = rvi(d, j)
        elif t == 5: out['use_effects'] = (bool(d[j]), bool(d[j+1]), round(struct.unpack('>f', d[j+2:j+6])[0], 4)); j += 6
        elif t == 26: out['use_cooldown'], j = use_cooldown(d, j)
        elif t == 16:
            # attribute, modifier id, amount, operation, slot group, display
            n, j = rvi(d, j); out['attribute_modifiers'] = []
            for _ in range(n):
                attr, j = rvi(d, j); k, j = rvi(d, j); mid = d[j:j+k].decode(); j += k
                amount = struct.unpack('>d', d[j:j+8])[0]; j += 8
                op_, j = rvi(d, j); group, j = rvi(d, j); disp, j = rvi(d, j)
                if disp == 2: raise ValueError('an attribute display this bot does not read')
                out['attribute_modifiers'].append((attr, mid, round(amount, 4), op_, group))
        elif t == 23:
            nut, j = rvi(d, j); sat = struct.unpack('>f', d[j:j+4])[0]; j += 4
            out['food'] = (nut, round(sat, 4), bool(d[j])); j += 1
        elif t == 24:
            secs = struct.unpack('>f', d[j:j+4])[0]; j += 4; anim, j = rvi(d, j)
            sound = None
            if d[j]: sound, j = holder_sound(d, j + 1)
            else: j += 1
            particles = bool(d[j]); j += 1
            n, j = rvi(d, j)
            if n: raise ValueError('consume effects this bot does not read')
            out['consumable'] = (round(secs, 4), anim, sound, particles)
        elif t == 28:
            n, j = rvi(d, j); rules = []
            for _ in range(n):
                k, j = rvi(d, j)
                if k == 0:
                    m, j = rvi(d, j); blocks = '#' + d[j:j+m].decode(); j += m
                else:
                    blocks = []
                    for _ in range(k - 1):
                        b, j = rvi(d, j); blocks.append(b)
                speed = None
                if d[j]: speed = struct.unpack('>f', d[j+1:j+5])[0]; j += 5
                else: j += 1
                correct = None
                if d[j]: correct = bool(d[j+1]); j += 2
                else: j += 1
                rules.append((blocks, speed, correct))
            default = struct.unpack('>f', d[j:j+4])[0]; j += 4
            per_block, j = rvi(d, j); creative = bool(d[j]); j += 1
            out['tool'] = {'rules': rules, 'default': default, 'per_block': per_block, 'creative': creative}
        elif t == 29:
            per_hit, j = rvi(d, j); out['weapon'] = (per_hit, struct.unpack('>f', d[j:j+4])[0]); j += 4
        elif t == 31: out['enchantable'], j = rvi(d, j)
        elif t == 37: out['blocks_attacks'], j = blocks_attacks(d, j)
        elif t == 59:
            # An armour trim: material and pattern, by registry id.
            a, j = rvi(d, j); b, j = rvi(d, j)
            if not a or not b: raise ValueError('a trim written out in full')
            out['trim'] = (a - 1, b - 1)
        elif t in (13, 46):
            n, j = rvi(d, j); have = {}
            for _ in range(n):
                e, j = rvi(d, j); have[e], j = rvi(d, j)
            out['enchantments' if t == 13 else 'stored_enchantments'] = have
        elif t == 19: out['repair_cost'], j = rvi(d, j)
        elif t == 33: out['repairable'], j = holder_set(d, j)
        elif t in (12, 25, 27, 85, 86): j = good_for(d, j, t, out)
        elif t == 43: out['block_transformer'], j = rvi(d, j)
        elif t == 32:
            slot_, j = rvi(d, j)
            if d[j] != 1: raise ValueError('an equip sound this bot does not read')
            sound, j = holder_sound(d, j + 1)
            asset = None
            if d[j]:
                k, j = rvi(d, j + 1); asset = d[j:j+k].decode(); j += k
            else: j += 1
            if d[j] or d[j + 1]: raise ValueError('an overlay or entity list this bot does not read')
            j += 2
            flags = tuple(bool(x) for x in d[j:j+5]); j += 5
            if d[j] != 1: raise ValueError('a shearing sound this bot does not read')
            _, j = holder_sound(d, j + 1)
            out['equippable'] = (slot_, sound, asset, flags)
        elif t == 58:
            # A written book: title, author, generation, pages (text), resolved.
            def filterable(read, j):
                v, j = read(d, j)
                if d[j]: _, j = read(d, j + 1)
                else: j += 1
                return v, j
            def string(d, j):
                n, j = rvi(d, j); return d[j:j+n].decode(), j + n
            book = {}
            book['title'], j = filterable(string, j)
            book['author'], j = string(d, j)
            book['generation'], j = rvi(d, j)
            n, j = rvi(d, j); book['pages'] = []
            for _ in range(n):
                page, j = filterable(text, j); book['pages'].append(page)
            book['resolved'] = bool(d[j]); j += 1
            out['book'] = book
        else: raise ValueError(f'a component this bot does not read: {t}')
    for _ in range(rem):
        _, j = rvi(d, j)
    return (item, cnt, out), j

def blocks_attacks(d, j):
    """What a shield does: (delay in seconds, times the usual time out of use, what it covers
    [(degrees to each side, base, factor)], when it wears, what goes past it)."""
    f = lambda j: round(struct.unpack('>f', d[j:j+4])[0], 4)
    delay, scale = f(j), f(j + 4); n, j = rvi(d, j + 8); covers = []
    for _ in range(n):
        angle = f(j)
        if d[j + 4]: raise ValueError('a shield for some kinds of damage only')
        covers.append((angle, f(j + 5), f(j + 9))); j += 13
    wear = (f(j), f(j + 4), f(j + 8)); j += 12; past = None
    if d[j]: past, j = holder_set(d, j + 1)
    else: j += 1
    for _ in range(2):
        if d[j]: _, j = holder_sound(d, j + 1)
        else: j += 1
    return (delay, scale, covers, wear, past), j

def holder_sound(d, j):
    """A sound event holder: by registry id (id + 1), or 0 and the sound in full."""
    h, j = rvi(d, j)
    if h:
        return h - 1, j
    n, j = rvi(d, j); name = d[j:j+n].decode(); j += n
    j += 5 if d[j] else 1
    return name, j

def screen(bot):
    """The last whole-screen update: (window, the stacks, the cursor's stack)."""
    sent = bot.got(19)
    if not sent:
        return None, [], None
    d = sent[-1]
    win, j = rvi(d, 0); _, j = rvi(d, j); n, j = rvi(d, j); stacks = []
    for _ in range(n):
        one, j = stack_at(d, j); stacks.append(one)
    cursor, j = stack_at(d, j)
    return win, stacks, cursor

def slot_updates(bot, win):
    """Single slot updates for a window: [(slot, stack)]."""
    out = []
    for d in bot.got(21):
        w, j = rvi(d, 0); _, j = rvi(d, j); slot = struct.unpack('>h', d[j:j+2])[0]
        if w == win:
            out.append((slot, stack_at(d, j + 2)[0]))
    return out

def shop(op):
    """The menus plugin's item menu: a chest-like screen whose items are buttons."""
    bread, torch, clock, barrier, pane = (item_id(n) for n in ('bread', 'torch', 'clock', 'barrier', 'gray_stained_glass_pane'))
    op.run('gamemode creative'); op.run('clear')
    op.run('shop', 0.6)
    opened = [(rvi(d, 0)[0], rvi(d, rvi(d, 0)[1])[0], text(d, rvi(d, rvi(d, 0)[1])[1])[0]) for d in op.got(61)]
    win, stacks, cursor = screen(op)
    look = lambda i: (stacks[i][0], stacks[i][1], stacks[i][2].get('custom_name'), len(stacks[i][2].get('lore', [])))
    expect(opened == [(win, 2, '§8Shop')] and len(stacks) == 63 and cursor == (0, 0, {})
           and [look(i) for i in (11, 13, 15, 26, 0)] == [(bread, 1, '§eFree bread', 2), (torch, 1, '§eFree torches', 2), (clock, 1, '§bClicks: 0', 0), (barrier, 1, '§cClose', 0), (pane, 1, ' ', 0)]
           and stacks[11][2]['lore'] == ['§7Click: take one', '§7Shift-click: take sixteen'] and all(s[0] == pane for i, s in enumerate(stacks[:27]) if i not in (11, 13, 15, 26))
           and all(s == (0, 0, {}) for s in stacks[27:]),
           f'/shop opens a chest of three rows with the plugin\'s title and items ({opened}, {win}, {stacks[:27]}, {cursor})')

    def click(slot, button=0, mode=0, secs=0.5):
        op.chat.clear(); op.pk.clear()
        op.click(slot, button, mode); op.pump(secs)
        w, st_, cur = screen(op)
        return list(op.chat), (st_[slot][:2] if 0 <= slot < len(st_) else None), cur, [(i, s[2].get('custom_name')) for i, s in slot_updates(op, win)]
    chat, still, cur, changed = click(11)
    have = op.run('clear PlugOp minecraft:bread 0')
    expect(chat == ['§aYou took 1 bread'] and still == (bread, 1) and cur == (0, 0, {}) and (15, '§bClicks: 1') in changed and any('Found 1 matching' in x for x in have),
           f'a click reaches the plugin, which hands out the bread; the bread in the menu stays where it is ({chat}, {still}, {cur}, {changed}, {have})')
    chat, still, cur, changed = click(13, 0, 1)
    have = op.run('clear PlugOp minecraft:torch 0')
    expect(chat == ['§aYou took 16 torches'] and still == (torch, 1) and (15, '§bClicks: 2') in changed and any('Found 16 matching' in x for x in have),
           f'a shift-click is told apart from a click ({chat}, {still}, {changed}, {have})')
    chat, still, cur, changed = click(0, 1)
    quiet = click(54)
    have = op.run('clear PlugOp minecraft:bread 0')
    expect(not chat and (15, '§bClicks: 3') in changed and not quiet[0] and quiet[2] == (0, 0, {}) and not any(c[0] == 15 for c in quiet[3]) and any('Found 1 matching' in x for x in have),
           f'every slot of the menu is a button, and the player\'s own items stay put while it is open ({chat}, {changed}, {quiet}, {have})')
    op.chat.clear(); op.pk.clear()
    op.click(26); op.pump(0.5)
    closed = [rvi(d, 0)[0] for d in op.got(18)]
    expect(closed == [win] and '§7Come again (4 clicks)' in op.chat, f'the plugin closes the menu and hears that it closed ({closed}, {op.chat})')

    # The player closes it; a second menu takes the place of the first.
    op.run('shop', 0.6)
    op.chat.clear(); op.pk.clear()
    op.close(); op.pump(0.4)
    left = list(op.chat)
    op.run('shop', 0.6)
    r = list(op.run('shop 6', 0.6))
    order = [(p, rvi(d, 0)[0] if p == 18 else rvi(d, rvi(d, 0)[1])[0]) for p, d in op.pk if p in (18, 61)]
    win6, stacks, _ = screen(op)
    expect(left == ['§7Come again (0 clicks)'] and order == [(61, 5)] and '§7Come again (0 clicks)' in r
           and len(stacks) == 90 and stacks[53][0] == barrier,
           f'closing it tells the plugin, and a new menu (six rows this time) takes the place of the one before, which the game is not told to close first ({left}, {order}, {r}, {len(stacks)})')
    r = list(op.run('shop 9', 0.5))
    r2 = list(op.run('shop 1', 0.5))
    op.chat.clear(); op.pk.clear()
    op.close(); op.pump(0.4)
    expect('§can item menu has 1 to 6 rows, not 9' in r and '§cslot 11 is outside a menu of 1 rows (slots 0 to 8)' in r2 and op.chat == ['§7Come again (0 clicks)'],
           f'a menu with a mistake is refused with the reason, and the open one stays ({r}, {r2}, {op.chat})')

def open_menus(op):
    """The menus plugin's screens to put items into: a backpack, a workbench, a box whose items
    are the plugin's once it closes."""
    diamond, stone, sword, gold = (item_id(n) for n in ('diamond', 'stone', 'iron_sword', 'gold_ingot'))
    op.run('gamemode survival'); op.run('clear')
    for i, what in enumerate(('diamond 5', 'stone 8', 'iron_sword', 'gold_ingot 9')):
        op.run(f'item replace entity PlugOp hotbar.{i} with {what}')

    def click(slot, button=0, mode=0, secs=0.4):
        op.pk.clear(); op.click(slot, button, mode); op.pump(secs)
        return screen(op)
    def full(stacks, a, b):
        return [(i, s[0], s[1]) for i, s in enumerate(stacks[a:b], a) if s[1]]
    op.run('backpack', 0.6)
    _, stacks, _ = screen(op)
    empty = full(stacks, 0, 27)
    _, stacks, _ = click(54, 0, 1)
    moved = full(stacks, 0, 63)
    click(0, 1); _, stacks, cur = click(26, 0)
    expect(empty == [] and (0, diamond, 5) in moved and (54, diamond, 5) not in moved and full(stacks, 0, 27) == [(0, diamond, 2), (26, diamond, 3)] and cur == (0, 0, {}),
           f'/backpack takes what is shift-clicked and what is put down in it ({empty}, {moved}, {full(stacks, 0, 27)}, {cur})')
    op.close(); op.pump(0.4)
    op.run('backpack', 0.6)
    _, stacks, _ = screen(op)
    expect(full(stacks, 0, 27) == [(0, diamond, 2), (26, diamond, 3)], f'and has it the next time ({full(stacks, 0, 27)})')
    click(0, 0, 1); click(26, 0, 1); op.close(); op.pump(0.3)
    have = list(op.run('clear PlugOp minecraft:diamond 0'))
    expect(any('Found 5 matching' in x for x in have), f'and gives it back ({have})')

    # The gilding bench. (The shift-clicks put the diamonds somewhere else: look for the items.)
    op.run('gild', 0.6)
    behind = [d for d in op.got(61) if b'flint:menus' in d and '\u4e00\u5e00\u6e00'.encode() in d]
    _, stacks, _ = screen(op)
    expect(len(behind) == 1 and text(behind[0], 2)[0].endswith('Gilding bench'), f'the gilding bench has a picture of its own: characters of the pack\'s font before its title ({op.got(61)})')
    where = {s[0]: i for i, s in enumerate(stacks) if i >= 27 and s[1]}
    _, stacks, cur = click(where[stone]); _, stacks, cur = click(11)
    kept = cur[:2]; click(where[stone])
    _, stacks, _ = click(where[stone], 0, 1)
    expect(kept == (stone, 8) and not any(s[0] == stone for s in stacks[:27]), f'the gilding bench takes no stone ({kept}, {full(stacks, 0, 27)})')
    click(where[sword], 0, 1); click(where[gold], 0, 1); op.pump(0.3)
    seen = [(i, s[:2], s[2].get('custom_name')) for i, s in slot_updates(op, screen(op)[0]) if i == 15]
    _, stacks, cur = click(15); op.pump(0.3)
    after = dict((i, s[:2]) for i, s in slot_updates(op, screen(op)[0]) if i in (11, 13, 15))
    left = [after.get(i, stacks[i][:2]) for i in (11, 13, 15)]
    expect(seen and seen[-1] == (15, (sword, 1), '§6Gilded iron sword') and cur[:2] == (sword, 1) and cur[2].get('custom_name') == '§6Gilded iron sword' and left == [(0, 0), (gold, 5), (0, 0)],
           f'a sword and gold make a gilded sword to take, for four ingots ({seen}, {cur}, {left})')
    op.close(); op.pump(0.4)
    have = list(op.run('clear PlugOp minecraft:gold_ingot 0')); have += list(op.run('clear PlugOp minecraft:iron_sword 0'))
    expect(any('Found 5 matching' in x for x in have) and any('Found 1 matching' in x for x in have), f'what is left on the bench goes back to the player, and the sword is theirs ({have})')

    # A stall with an awning and two shelves: the other one is the same menu with another title.
    op.run('market', 0.6)
    first = [text(d, 2)[0] for d in op.got(61)]; win, stacks, _ = screen(op); food = [s[0] for s in stacks[9:18] if s[1]]
    op.pk.clear(); op.click(5); op.pump(0.5)
    second = [(d[0], text(d, 2)[0]) for d in op.got(61)]; again, stacks, _ = screen(op); light = [s[0] for s in stacks[9:18] if s[1]]
    expect(len(first) == 1 and first[0].endswith('Market: Food') and [(w, t.endswith('Market: Light')) for w, t in second] == [(win, True)] and first[0][:3] == second[0][1][:3]
           and first[0][3:6] != second[0][1][3:6] and not op.got(18) and again == win and food[0] == item_id('bread') and light[0] == item_id('torch') and len(light) == 4,
           f'another shelf of the stall is the same menu with another title and another picture ({first}, {second}, {food}, {light})')
    op.close(); op.pump(0.3)

    # What is in the box when it closes is the plugin's; everybody may take it.
    op.run('donate', 0.6)
    _, stacks, _ = screen(op)
    at = next(i for i, s in enumerate(stacks) if i >= 9 and s[0] == stone)
    click(at, 0, 1); op.chat.clear(); op.close(); op.pump(0.5)
    said = list(op.chat); have = list(op.run('clear PlugOp minecraft:stone 0'))
    op.run('donations', 0.6)
    _, stacks, _ = screen(op); there = [i for i, s in enumerate(stacks[:54]) if s[:2] == (stone, 8)]
    ok = len(there) == 1
    _, stacks, cur = click(there[0] if ok else 0, 1)
    expect(said == ['§aThank you for 8 items'] and any('No items' in x for x in have) and ok and cur[:2] == (stone, 8) and stacks[there[0]][:2] == (0, 0),
           f'/donate keeps what is put into it, and /donations gives it to whoever takes it, a whole stack at a time ({said}, {have}, {there}, {cur})')
    op.close(); op.pump(0.3); op.run('clear')

def advancements(d):
    """An update_advancements packet as far as a toast uses it: (reset, the advancements
    added, the ids removed, the progress, whether toasts show). An added advancement is
    (id, parent, (title, description, (item, count), frame, flags), requirements,
    telemetry, x, y)."""
    def string(j):
        n, j = rvi(d, j); return d[j:j+n].decode(), j + n
    reset, j = bool(d[0]), 1
    n, j = rvi(d, j); added = []
    for _ in range(n):
        name, j = string(j)
        parent = None
        if d[j]: parent, j = string(j + 1)
        else: j += 1
        display = None
        if d[j]:
            title, j = text(d, j + 1); about, j = text(d, j)
            item, j = rvi(d, j); count, j = rvi(d, j); add, j = rvi(d, j); rem, j = rvi(d, j)
            if add or rem: raise ValueError('an icon with components')
            frame, j = rvi(d, j); flags = struct.unpack('>i', d[j:j+4])[0]; j += 4
            if flags & 1: _, j = string(j)
            display = (title, about, (item, count), frame, flags)
        else: j += 1
        m, j = rvi(d, j); needs = []
        for _ in range(m):
            k, j = rvi(d, j); names = []
            for _ in range(k):
                c, j = string(j); names.append(c)
            needs.append(names)
        telemetry = bool(d[j]); j += 1
        x, y = struct.unpack('>ff', d[j:j+8]); j += 8
        added.append((name, parent, display, needs, telemetry, x, y))
    n, j = rvi(d, j); removed = []
    for _ in range(n):
        name, j = string(j); removed.append(name)
    n, j = rvi(d, j); progress = {}
    for _ in range(n):
        name, j = string(j); m, j = rvi(d, j); done = {}
        for _ in range(m):
            c, j = string(j)
            if d[j]: done[c] = struct.unpack('>q', d[j+1:j+9])[0]; j += 9
            else: done[c] = None; j += 1
        progress[name] = done
    show = bool(d[j]); j += 1
    if j != len(d): raise ValueError(f'{len(d) - j} bytes left over')
    return reset, added, removed, progress, show

def notices(op):
    """The menus plugin's toast and book. Java has no packet for a toast, so it comes as
    an advancement that is made and at once removed again (a goal, for which the pack has
    a heading of its own); a book is opened from the
    hand, which is shown a written book for the moment and then what it really holds."""
    chest, cake, book_id, stick = (item_id(n) for n in ('chest', 'cake', 'written_book', 'stick'))
    op.run('gamemode creative'); op.run('clear')
    op.run('toast', 0.6)
    try: got = [advancements(d) for d in op.got(134)]
    except Exception as e: got = [repr(e)]
    made = (False, [('flint:toast', None, ('§6Kit ready\nType /kits to pick it', '', (chest, 1), 2, 2), [['shown']], False, 0.0, 0.0)], [], {'flint:toast': {'shown': 0}}, True)
    gone = (False, [], ['flint:toast'], {}, False)
    expect(got == [made, gone], f'/toast reaches a Java player as an advancement that is made, with the text and the item, and removed at once ({got})')
    op.run('toast minecraft:cake', 0.6)
    try: got = [advancements(d) for d in op.got(134)]
    except Exception as e: got = [repr(e)]
    r = list(op.run('toast minecraft:nothing', 0.6))
    expect(len(got) == 2 and got[0][1] and got[0][1][0][2][2] == (cake, 1) and r == ['§cunknown item minecraft:nothing'] and not op.got(134),
           f'the plugin picks the item a toast pictures, and a toast with a mistake is refused ({got}, {r})')

    # A book: the hand is the first hotbar slot (window 0, slot 36), holding sticks.
    op.run('give PlugOp minecraft:stick 3', 0.5)
    op.run('rules', 0.6)
    # (Slots of the crafting grid may follow: whatever screen was open is closed first.)
    order = [p for p, _ in op.pk if p in (21, 60)]
    hands = [(slot, st_) for slot, st_ in slot_updates(op, 0) if slot == 36]
    opened = [rvi(d, 0)[0] for d in op.got(60)]
    book = hands[0][1][2].get('book', {}) if hands else {}
    expect(order[:3] == [21, 60, 21] and opened == [0] and len(hands) == 2 and hands[0][1][:2] == (book_id, 1) and hands[1][1][:2] == (stick, 3)
           and book.get('title') == 'Server rules' and book.get('author') == 'Flint' and book.get('resolved') is True and len(book.get('pages', [])) == 3
           and book['pages'][0] == '§lRules§r\n\n1. Be kind.\n2. No griefing.\n3. Have fun.' and book['pages'][2] == 'That is all.\n\n§2Close the book to play.',
           f'/rules shows the hand a written book with the pages, opens it and shows the hand its sticks again ({order}, {opened}, {hands})')
    have = list(op.run('clear PlugOp minecraft:written_book 0'))
    sticks = list(op.run('clear PlugOp minecraft:stick 0'))
    expect(any('No items were found' in x for x in have) and any('Found 3 matching' in x for x in sticks), f'the player was given no book and kept what they held ({have}, {sticks})')
    # A book takes the screen from a form: the form is answered as closed.
    op.run('kits', 0.5)
    op.chat.clear(); op.pk.clear()
    op.run('rules', 0.6)
    cleared = len(op.got(143))
    expect(cleared == 1 and len(op.got(60)) == 1, f'a book closes the form that was open ({cleared} cleared, {len(op.got(60))} opened)')
    op.run('clear')

HOOK_PORT = 25611

def reload(op):
    """Reload the plugins and wait until they are back: compiling five of them can take
    longer than a fixed wait on a busy machine."""
    op.chat.clear()
    op.run('plugins reload', 0.3)
    wait(op, 'Reloaded', 20.0)

def bank(op, user, folder):
    """The bank plugin: coins in its own database, and every payment posted to a web
    address, which only works because the server's flint.toml lists that host for it
    ([plugins.network] bank = ["127.0.0.1:25611"]). A small web server here takes the post."""
    import http.server, threading
    posts = []
    class Hook(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            body = self.rfile.read(int(self.headers.get('Content-Length', 0)))
            posts.append((self.path, self.headers.get('Content-Type'), self.headers.get('User-Agent'), body.decode()))
            self.send_response(204); self.end_headers()
        def log_message(self, *a): pass
    srv = http.server.HTTPServer(('127.0.0.1', HOOK_PORT), Hook)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    try:
        # The plugin reads its config when it starts: point it at the web server, reload.
        with open(os.path.join(folder, 'plugins', 'bank', 'config.toml'), 'w') as f:
            f.write(f'start = 100\nwebhook = "http://127.0.0.1:{HOOK_PORT}/payments"\n')
        reload(op)
        user.catch_up()  # with what happened while the operator played
        r = list(user.run('bank', 1.0))
        expect(r == ['§6You have 100 coins'], f'/bank opens an account with the starting coins ({r})')
        user.chat.clear()
        r = list(op.run('bank pay PlugUser 25', 0.6))
        got = wait(user, 'paid you')
        expect(r and r[0] == '§aYou paid PlugUser 25 coins (payment #1)' and got and '§aPlugOp paid you 25 coins' in user.chat,
               f'/bank pay moves coins and tells both players ({r}, {user.chat})')
        posted = wait(op, 'The payment was posted')
        expect(posted and posts == [('/payments', 'application/json', 'Flint-plugin/bank', '{"content": "PlugOp paid PlugUser 25 coins"}')],
               f'the payment is posted to the web address the owner allowed, and the answer comes back to the plugin ({posts}, {op.chat[-3:]})')
        r = list(op.run('bank pay PlugUser 1000'))
        r2 = list(user.run('bank'))
        expect(r == ['§cYou do not have 1000 coins'] and r2 == ['§6You have 125 coins'], f'a payment that cannot happen changes nothing ({r}, {r2})')
        r = list(op.run('bank top'))
        expect(r == ['§61. §ePlugUser §f125', '§62. §ePlugOp §f75'], f'/bank top reads the database in order ({r})')
        # Another address on the same machine is not on the list: refused before it leaves.
        with open(os.path.join(folder, 'plugins', 'bank', 'config.toml'), 'w') as f:
            f.write(f'start = 100\nwebhook = "http://127.0.0.1:{HOOK_PORT + 1}/payments"\n')
        reload(op)
        op.chat.clear()
        r = list(op.run('bank pay PlugUser 5', 0.6))
        op.pump(1.0)
        log = open(os.path.join(folder, 'flint.log')).read() if os.path.exists(os.path.join(folder, 'flint.log')) else ''
        expect(r == ['§aYou paid PlugUser 5 coins (payment #2)'] and len(posts) == 1 and not any('posted' in c for c in op.chat),
               f'a host the owner did not list is never reached ({r}, {posts}, {op.chat})')
        expect('has not allowed plugin bank to reach 127.0.0.1:25612' in log, 'the plugin learns why, and says so in the log')
    finally:
        srv.shutdown()

class Line:
    """A web socket service for one caller at a time: what it hears is in `heard` (its first line
    is the caller's request), `say` and `hang_up` talk back."""
    def __init__(self, port):
        import base64, socket, threading
        self.heard, self.caller, self.left = [], None, []
        self.l = socket.create_server(('127.0.0.1', port))
        def serve():
            while True:
                try: s, _ = self.l.accept()
                except OSError: return
                f = s.makefile('rb')
                head = [l.decode().strip() for l in iter(f.readline, b'\r\n')]
                key = next(l.split(': ')[1] for l in head if l.lower().startswith('sec-websocket-key'))
                accept = base64.b64encode(hashlib.sha1((key + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').encode()).digest()).decode()
                s.sendall(f'HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n'.encode())
                self.heard.append([head[0]] + sorted(l for l in head if l.lower().startswith(('authorization', 'user-agent')))); self.caller = s
                while True:
                    h = f.read(2)
                    if len(h) < 2: break
                    n = h[1] & 127
                    n = struct.unpack('>H', f.read(2))[0] if n == 126 else struct.unpack('>Q', f.read(8))[0] if n == 127 else n
                    mask = f.read(4); d = bytes(b ^ mask[i % 4] for i, b in enumerate(f.read(n)))
                    if h[0] & 15 == 1: self.heard.append(d.decode())
                    elif h[0] & 15 == 8:
                        self.left.append(struct.unpack('>H', d[:2])[0] if d else None)
                        try: s.sendall(b'\x88' + bytes([len(d)]) + d)
                        except OSError: pass
                        break
                s.close(); self.caller = None
        threading.Thread(target=serve, daemon=True).start()
    def frame(self, op, d):
        self.caller.sendall(bytes([0x80 | op]) + (bytes([len(d)]) if len(d) < 126 else bytes([126]) + struct.pack('>H', len(d))) + d)
    def say(self, words): self.frame(1, words.encode())
    def hang_up(self, code, why): self.frame(8, struct.pack('>H', code) + why.encode())

def bridge(op, user, folder):
    """The bridge plugin: the chat goes out over a web socket and what comes in is chat, to the host
    the server's flint.toml lists for it ([plugins.network] bridge = ["127.0.0.1:25613"])."""
    port = int(os.environ.get('FLINT_BRIDGE_PORT', '25613'))
    line = Line(port)
    def heard(what, secs=8.0):
        end = time.time() + secs
        while time.time() < end and what not in line.heard: op.pump(0.1); user.pump(0.02)
        return what in line.heard
    with open(os.path.join(folder, 'plugins', 'bridge', 'config.toml'), 'w') as f:
        f.write(f'address = "ws://127.0.0.1:{port}/chat?room=1"\ntoken = "s3cret"\n')
    reload(op)
    ok = heard('+ 2 players are here')
    expect(ok and line.heard[0] == ['GET /chat?room=1 HTTP/1.1', 'authorization: Bearer s3cret', 'user-agent: Flint-plugin/bridge'],
           f'a plugin opens a web socket to the host the owner allowed ({line.heard})')
    r = list(op.run('bridge'))
    expect(r == [f'The bridge to ws://127.0.0.1:{port}/chat?room=1 is open'], f'and tells operators so ({r})')
    user.catch_up(); user.say('good evening')
    ok = heard('<PlugUser> good evening')
    expect(ok, f'what players say goes out over it ({line.heard[-3:]})')
    op.run('gamemode survival PlugUser'); op.run('damage PlugUser 1 minecraft:player_attack by PlugOp', 0.6)
    op.run('kill PlugUser')
    dead = next((h for h in line.heard if str(h).startswith('x PlugUser')), None)
    end = time.time() + 5
    while dead is None and time.time() < end:
        op.pump(0.1); dead = next((h for h in line.heard if str(h).startswith('x PlugUser')), None)
    expect(dead and dead.endswith('(the work of PlugOp)'), f'a death goes out, with the player who gets the credit for it ({dead})')
    op.chat.clear(); line.say('hello from outside, ' + 'very ' * 40 + 'far'); got = wait(op, 'hello from outside', 5.0)
    expect(got and any(c.startswith('§b[bridge]§r hello from outside') and c.endswith('very far') for c in op.chat), f'what the service says is chat ({op.chat})')
    n = len(line.heard); line.hang_up(4001, 'tea time'); op.pump(1.0)
    r = list(op.run('bridge'))
    expect(r == ['The bridge broke off (tea time, code 4001). Next try in 5 seconds'], f'the plugin hears why the service hung up ({r})')
    end = time.time() + 9
    while time.time() < end and len(line.heard) < n + 2: op.pump(0.1)
    expect(line.heard[n:n + 1] and line.heard[n][0].startswith('GET /chat'), f'and calls again five seconds later ({line.heard[n:]})')
    line.left.clear(); r = list(op.run('bridge off', 0.6))
    expect(r == ['The bridge is closed'] and line.left == [1000], f'/bridge off says goodbye ({r}, {line.left})')
    with open(os.path.join(folder, 'plugins', 'bridge', 'config.toml'), 'w') as f: f.write(f'address = "ws://127.0.0.1:{port + 1}/"\ntoken = ""\n')
    reload(op); r = list(op.run('bridge'))
    expect(len(r) == 1 and 'has not allowed plugin bridge to reach 127.0.0.1' in r[0], f'a host the owner did not list is never reached ({r})')
    line.l.close()

def staff(op, user, out):
    """The staff plugin: what a plugin does to one player."""
    global EXTRA_JOINS
    EXTRA_JOINS += 5  # PlugLate, below
    apple, helmet, pane = (item_id(n) for n in ('apple', 'iron_helmet', 'gray_stained_glass_pane'))
    abilities = lambda b: [(d[0], round(struct.unpack('>f', d[1:5])[0], 4)) for d in b.got(66)]
    def gone(b, who):
        ids = []
        for d in b.got(79):
            n, j = rvi(d, 0)
            for _ in range(n):
                i, j = rvi(d, j); ids.append(i)
        return who in ids
    came = lambda b, who: any(rvi(d, 0)[0] == who for d in b.got(1))
    def fresh(b):
        b.catch_up(); b.chat.clear(); b.pk.clear()

    # Nothing wild hurts the players or leaves things around meanwhile.
    # (Big slimes split when they die, and the small ones would kill PlugUser.)
    op.run('gamerule spawn_mobs false')
    op.run('execute as @e[type=slime] run data merge entity @s {Size:0}')
    op.run('kill @e[type=!player]')

    # Flying: the client is told it may, how fast, and falling no longer hurts.
    op.run('gamemode survival PlugOp')
    op.run('fly')
    may = abilities(op)
    op.run('fly 4')
    fast = abilities(op)
    # (A new game mode puts who is only just above the ground on it, as in vanilla.)
    op.run('gamemode creative'); op.run('gamemode survival')
    still = abilities(op)
    op.run('fly')
    no = abilities(op)
    expect(may[-1:] == [(4, 0.05)] and fast[-1:] == [(6, 0.2)] and still[-1:] == [(4, 0.2)] and no[-1:] and no[-1][0] == 0,
           f'/fly lets a survival player fly, at the speed asked for, through game modes, until it is taken back ({may}, {fast}, {still}, {no})')
    op.run('gamemode creative')

    # Vanishing: the other player loses sight of the operator, whatever happens to them.
    # (On the locator bar: 0 a new dot, 1 a dot taken away, 2 one that moves.)
    dots = lambda b: [d[0] for d in b.got(142) if uuid.UUID(offline_uuid('PlugOp')).bytes in d]
    op.run('tp PlugUser PlugOp', 0.4); fresh(user)
    r = list(op.run('vanish')); user.pump(0.3)
    taken = dots(user)
    left = gone(user, op.id); unlisted = bool(user.got(71))
    fresh(user)
    op.run('tp PlugOp ~3 ~ ~'); op.run('gamemode survival'); op.run('gamemode creative'); user.pump(0.3)
    moved = dots(user)
    fresh(user); op.say('still listening'); op.pump(0.4); user.pump(0.3)
    said = [p for p, d in user.pk if p in (34, 67) and b'still listening' in d]
    expect(r == ['You are gone. 0 still see you.'] and left and unlisted and not came(user, op.id) and not user.got(72),
           f'/vanish takes a player out of the world and the player list of others ({r}, {left}, {unlisted}, {came(user, op.id)})')
    # Player chat (67) of someone who is not in its list is an error to a client; the
    # disguised kind (34) is not.
    expect(said == [34] and any('still listening' in c for c in user.chat), f'what they say still reaches the others, as chat that needs no player ({said}, {user.chat})')
    third = join('PlugLate', out)
    expect(not came(third, op.id) and came(third, user.id), f'who joins later does not see them either')
    # Nor does anything take notice of them: other people's commands, or a pressure plate.
    names = [' '.join(b.run('list')) for b in (user, op)]
    asked = ' '.join(user.run('msg PlugOp hello'))
    op.run('setblock ~ ~ ~ stone_pressure_plate'); op.pump(0.6)
    plate = lambda on: passed(op, f'if block ~ ~ ~ stone_pressure_plate[powered={on}]')
    light = plate('false')
    expect('PlugOp' not in names[0] and 'PlugLate' in names[0] and 'PlugOp' in names[1] and 'No player' in asked and light,
           f'commands of others do not find who has vanished, a pressure plate does not feel them ({names}, {asked}, {light})')
    fresh(user); fresh(third)
    fresh(op)
    r = list(op.run('vanish')); user.pump(0.3); third.pump(0.3)
    expect(r == ['Everyone sees you again.'] and came(user, op.id) and came(third, op.id), f'and back they are, for everyone ({r})')
    op.pump(0.6)
    listed = ' '.join(third.run('list'))
    expect(plate('true') and 'PlugOp' in listed, f'and noticed again: by the plate, in the list ({listed})')
    op.run('setblock ~ ~ ~ air')
    expect((taken, moved, dots(user)) == ([1], [], [0]), f'the locator bar does not give them away meanwhile ({taken}, {moved}, {dots(user)})')

    # The plugin's words for coming and going, and nothing about the vanished.
    fresh(user)
    third.sock.close(); user.pump(1.0)
    quit = list(user.chat); fresh(user)
    third = join('PlugLate', out); user.pump(0.3)
    joined = list(user.chat)
    expect(quit == ['§c- §7PlugLate'] and joined == ['§a+ §7PlugLate'] and not any('PlugLate' in c and '+' in c for c in third.chat),
           f'the plugin has its own lines for joining and leaving ({quit}, {joined}, {third.chat})')
    op.run('perm player PlugLate add staff.vanish')
    # (Beside the operator: where players join can be just too far off to be seen.)
    op.run('tp PlugLate ~2 ~ ~'); third.pump(0.3)
    third.run('vanish'); fresh(user)
    third.sock.close(); user.pump(0.8)
    third = join('PlugLate', out); user.pump(0.4)
    for _ in range(10):
        op.pump(0.3)
        if came(op, third.id): break
    expect(not any('PlugLate' in c for c in user.chat) and not came(user, third.id) and came(op, third.id),
           f'a vanished player leaves and comes back without a word, seen only by the staff ({user.chat}, {came(user, third.id)}, {came(op, third.id)}; {third.id} at {third.pos}, {op.pos} was told of {[rvi(d, 0)[0] for d in op.got(1)]})')
    third.run('vanish'); third.sock.close(); op.pump(0.6); fresh(user)
    op.run('perm player PlugLate remove staff.vanish')

    # Another player's inventory, open on this player's screen.
    user.run('gamemode survival'); op.run('gamemode survival PlugUser'); op.run('clear PlugUser'); op.run('clear')
    op.run('item replace entity PlugUser container.0 with minecraft:apple 5')
    op.run('item replace entity PlugUser armor.head with minecraft:iron_helmet')
    op.run('peek PlugUser', 0.6)
    opened = [(rvi(d, rvi(d, 0)[1])[0], text(d, rvi(d, rvi(d, 0)[1])[1])[0]) for d in op.got(61)]
    win, stacks, _ = screen(op)
    look = [stacks[i][:2] for i in (27, 36, 41, 44)] if len(stacks) == 81 else len(stacks)
    expect(opened and opened[0][0] == 4 and 'PlugUser' in opened[0][1] and look == [(apple, 5), (helmet, 1), (pane, 1), (pane, 1)],
           f'/peek opens another player\'s things: backpack, hotbar, armour ({opened}, {look})')
    fresh(user)
    op.click(27); op.pump(0.2); op.click(0); op.pump(0.2); op.click(36, 0, 1); op.pump(0.4); user.pump(0.3)
    r = list(op.run('clear PlugUser minecraft:apple 0')); r2 = list(op.run('execute if items entity PlugUser container.9 minecraft:apple')); r3 = list(op.run('clear PlugOp minecraft:iron_helmet 0'))
    told = [s for w in (0, -2) for s in slot_updates(user, w)]
    expect(any('Found 5' in x for x in r) and any('Test passed' in x for x in r2) and any('Found 1' in x for x in r3) and (told or user.got(19) or user.got(108)),
           f'moving things there moves them for their owner, and a shift-click takes them ({r}, {r2}, {r3}, {told})')
    op.pk.clear()
    op.run('item replace entity PlugUser container.10 with minecraft:apple 2', 0.5)
    shown = [(i, s[:2]) for i, s in slot_updates(op, win)]
    expect((1, (apple, 2)) in shown, f'what changes for the owner shows on the screen ({shown})')
    op.close(); op.pump(0.2)
    op.run('peek PlugUser look', 0.5)
    op.click(0); op.pump(0.2); op.click(0, 0, 1); op.pump(0.4)
    _, _, cur = screen(op)
    r = list(op.run('clear PlugUser minecraft:apple 0')); r2 = list(op.run('clear PlugOp minecraft:apple 0'))
    expect(cur == (0, 0, {}) and any('Found 7' in x for x in r) and not any('Found' in x for x in r2), f'only looking moves nothing ({cur}, {r}, {r2})')
    op.close(); op.pump(0.2)

    # Somebody who is away: their things and their place are what a plugin makes them meanwhile.
    op.run('clear'); third = join('PlugLate', out)
    op.run('item replace entity PlugLate container.0 with minecraft:apple 5'); op.run('experience set PlugLate 9 levels'); op.run('tp PlugLate ~40 ~ ~'); third.pump(0.4)
    here = [int(v) for v in third.pos]
    third.sock.close(); op.pump(1.0)
    r = list(op.run('seen pluglate')); r2 = list(op.run('seen PlugUser')); r3 = list(op.run('seen Nobody'))
    expect(re.fullmatch(r'PlugLate was here \d seconds ago, at -?\d+ -?\d+ -?\d+, at level 9\.', r[0]) and abs(int(r[0].split(' at ')[1].split()[0]) - here[0]) <= 1
           and r2[0].startswith('PlugUser is online, at ') and r3 == ['§cNobody has never been here'], f'/seen says when somebody was last here, and where ({r}, {here}, {r2}, {r3})')
    op.run('peek PlugLate', 0.6)
    opened = [text(d, rvi(d, rvi(d, 0)[1])[1])[0] for d in op.got(61)]
    _, stacks, _ = screen(op)
    op.click(27, 0, 1); op.pump(0.4)
    r = list(op.run('clear PlugOp minecraft:apple 0')); r2 = list(op.run('bring PlugLate'))
    op.pk.clear()
    third = join('PlugLate', out); third.pump(0.5); op.pump(0.4)
    r3 = list(op.run('clear PlugLate minecraft:apple 0'))
    expect(opened and 'PlugLate' in opened[0] and len(stacks) == 81 and stacks[27][:2] == (apple, 5) and any('Found 5' in x for x in r) and not any('Found' in x for x in r3)
           and r2 == ['PlugLate will come back here.'] and math.dist(third.pos, op.pos) < 1.5,
           f'/peek and /bring work on who is away, and they come back to that ({opened}, {r}, {r2}, {r3}, {third.pos}, {op.pos})')
    third.sock.close(); op.close(); op.pump(0.4); op.run('clear')

    # Workstations with no block, and a chest that forgets.
    kinds = {}
    for name in ('crafting', 'anvil', 'grindstone', 'cartography', 'loom', 'smithing', 'stonecutter'):
        op.run(f'bench {name}', 0.3)
        kinds[name] = [rvi(d, rvi(d, 0)[1])[0] for d in op.got(61)]
        op.close(); op.pump(0.1)
    want = {'crafting': [13], 'anvil': [9], 'grindstone': [16], 'cartography': [24], 'loom': [19], 'smithing': [22], 'stonecutter': [25]}
    expect(kinds == want, f'/bench opens every workstation without its block ({kinds})')
    op.run('clear'); op.run('item replace entity PlugOp container.0 with minecraft:oak_log 1')
    op.run('bench crafting', 0.3)
    op.click(37); op.pump(0.1); op.click(1); op.pump(1.4); op.click(0, 0, 1); op.pump(0.3); op.close(); op.pump(0.2)
    r = list(op.run('clear PlugOp minecraft:oak_planks 0'))
    expect(any('Found 4' in x for x in r), f'the crafting table crafts ({r})')
    op.run('trash', 0.3)
    slot = next((i for i, s in enumerate(screen(op)[1]) if s[0] == item_id('oak_planks')), 0)
    op.click(slot, 0, 1); op.pump(0.2); op.close(); op.pump(0.3)
    r = list(op.run('clear PlugOp minecraft:oak_planks 0')); r2 = list(op.run('execute if entity @e[type=item,distance=..5,nbt={Item:{id:"minecraft:oak_planks"}}]'))
    expect(slot and not any('Found' in x for x in r) and not any('passed' in x for x in r2), f'/trash forgets what is put into it ({slot}, {r}, {r2})')

    # A sky of one\'s own: the player sees midnight standing still, the other their own day.
    def overworld(b):
        out = []
        for d in b.got(116):
            n, j = rvi(d, 8)
            for _ in range(n):
                _, j = rvi(d, j); total = shift = 0
                while True:
                    c = d[j]; j += 1; total |= (c & 0x7f) << shift; shift += 7
                    if not c & 0x80: break
                rate = struct.unpack('>f', d[j+4:j+8])[0]; j += 8
                out.append((total % 24000, rate))
        return out
    op.run('time set 1000'); fresh(user)
    op.run('sky 18000', 0.5); user.pump(0.2)
    mine, theirs = overworld(op), overworld(user)
    op.pk.clear(); op.pump(1.5); later = overworld(op)
    expect((18000, 0.0) in mine and not any(t == 18000 for t, _ in theirs) and all(t != 18000 or r == 0 for t, r in later),
           f'/sky 18000 is midnight for one player ({mine}, {theirs})')
    fresh(user)
    op.run('sky thunder', 0.4); user.pump(0.2)
    rain = [d[0] for d in op.got(40)]; dry = [d[0] for d in user.got(40)]
    op.run('sky reset', 0.4)
    back = overworld(op); clear = [d[0] for d in op.got(40)]
    expect(1 in rain and 8 in rain and not dry and any(900 < t < 3000 and r > 0 for t, r in back) and 2 in clear,
           f'a storm for one player, and the world\'s sky again ({rain}, {dry}, {back}, {clear})')

    # Fire and frost, a name in the list, how far away, and a far chunk.
    op.run('effect give PlugUser minecraft:resistance 20 4'); op.run('burn PlugUser 5')
    r = list(op.run('data get entity PlugUser Fire'))
    op.run('burn PlugUser 0'); op.run('chill PlugUser 5')
    r2 = list(op.run('data get entity PlugUser TicksFrozen'))
    num = lambda lines: int((re.findall(r'(-?\d+)s?$', ' '.join(lines)) or ['-1'])[0])
    expect(50 < num(r) <= 100 and 200 < num(r2) <= 340, f'/burn and /chill ({r}, {r2})')
    op.run('chill PlugUser 0'); op.run('effect clear PlugUser'); fresh(user)
    op.run('tag &6The Boss'); user.pump(0.2)
    named = any(b'The Boss' in d for d in user.got(72))
    op.run('tag'); op.pump(0.1)
    expect(named, 'a name of the plugin\'s choosing in the player list')
    r = list(op.run('far'))
    expect(len(r) == 1 and re.match(r'\d+ ms$', r[0]), f'/far knows the ping ({r})')
    op.chat.clear(); op.run('scout 300 300', 0.1)
    expect(wait(op, 'Chunk 300 300 is there', 10.0), f'/scout has a far chunk made ({op.chat})')

    # What the anti-cheat finds wrong: somebody rises into the air. Staff read of it once, with a way
    # there, and whom they trust goes up without anybody minding.
    def rise():
        back, (x, _, z) = 0, user.pos
        for _ in range(30):
            user.move(x, user.pos[1] + 0.4, z, False); at = list(user.pos); user.pump(0.05)
            back += list(user.pos) != at
        return back
    # (It is only looked at once it is known what the client has seen: this one says so.)
    user.pongs, asked = True, user.pongs
    if user.pinged: user.send(45, user.pinged)
    op.run('gamemode survival PlugUser'); op.run('tp PlugUser 151.5 -60 151.5', 0.6)
    for _ in range(20):
        user.move(*user.pos); user.pump(0.05)
    fresh(op)
    back = rise(); op.pump(0.3)
    told = [x for x in op.chat if '[Look]' in x]
    r = list(op.run('suspects PlugUser'))
    expect(back > 0 and len(told) == 1 and 'stays up in the air' in told[0] and any('flying' in x for x in r), f'staff read what is wrong with a player ({back}, {told}, {r})')
    op.run('trust PlugUser'); op.run('tp PlugUser 151.5 -60 151.5', 0.6); user.pump(0.8); fresh(op)
    back = rise(); op.pump(0.3)
    expect(back == 0 and user.pos[1] > -54 and not any('stays up' in x for x in op.chat), f'and let one through whom they trust ({back}, {user.pos})')
    user.pongs = asked
    op.run('trust PlugUser off'); op.run('gamemode creative PlugUser'); op.run('tp PlugUser PlugOp', 0.6); user.pump(0.4); fresh(user)

    # Dying, in the plugin\'s colour.
    fresh(op)
    r = list(op.run('kill PlugUser', 0.6))
    expect('§4PlugUser was killed' in r, f'the plugin words a death ({r})')
    user.send(12, vi(0)); user.pump(0.6)
    op.run('gamemode creative PlugUser'); op.run('gamerule spawn_mobs true')

def server_list(host, port):
    """What the server tells a game that only lists it."""
    import socket
    s = socket.create_connection((host, port), 5); s.settimeout(5)
    for body in (vi(0) + vi(javabot.PROTO) + st(host) + struct.pack('>H', port) + vi(1), vi(0)):
        s.sendall(vi(len(body)) + body)
    got = b''
    while True:
        got += s.recv(65536)
        try:
            n, i = rvi(got, 0)
            if len(got) >= i + n: break
        except IndexError: pass
    s.close()
    _, i = rvi(got, i); n, i = rvi(got, i)
    return json.loads(got[i:i+n])

def teams(b):
    """What a client makes of the teams it was told of since it joined: who is on which, what
    each is like (prefix, colour, who sees the names, who is pushed), and what would have
    thrown it off the server."""
    on, like, wrong = {}, {}, []
    for d in b.got(112):
        n, i = rvi(d, 0); name = d[i:i+n].decode(); i += n
        method = d[i]; i += 1
        if method in (0, 2):
            _, i = text(d, i); prefix, i = text(d, i); _, i = text(d, i)
            sees, i = rvi(d, i); pushed, i = rvi(d, i)
            colour = None
            if d[i]: colour, i = rvi(d, i + 1)
            else: i += 1
            i += 1
            if method == 2 and name not in like: wrong.append(f'{name} changed, but is not there')
            like[name] = (prefix, colour, sees, pushed)
        if method == 1:
            if name not in like: wrong.append(f'{name} removed, but is not there')
            like.pop(name, None); on = {k: v for k, v in on.items() if v != name}
        if method in (0, 3, 4):
            n, i = rvi(d, i)
            for _ in range(n):
                k, i = rvi(d, i); who = d[i:i+k].decode(); i += k
                if method != 4: on[who] = name
                elif on.pop(who, None) != name: wrong.append(f'{who} taken off {name}, but is not on it')
    return on, like, wrong

def names(op, user, out, host, port):
    """The staff plugin's words to click on, names above heads and the server list."""
    global EXTRA_JOINS
    EXTRA_JOINS += 2  # PlugNew, twice
    new = join('PlugNew', out)
    mine = lambda: (new.pump(0.3), teams(new))[1]
    r = list(op.run('rank PlugUser gold [Mod]'))
    on, like, wrong = mine()
    listed = [d for d in new.got(72) if d[0] == 0x40]
    expect(on.get('PlugUser') == 'flint:PlugUser' and like.get('flint:PlugUser') == ('[Mod] ', 6, 0, 0) and not wrong and r[-1:] == ['PlugUser is [Mod] PlugUser now.'],
           f'/rank gives a player a prefix and a colour above their head ({r}, {on}, {like}, {wrong})')
    expect(listed and listed[-1][-1] == 1, f'and the first place in the player list ({listed})')
    # A real team: its rules are kept, and no client is told what would throw it out.
    op.run('team add plugteam'); op.run('team modify plugteam nametagVisibility hideForOtherTeams'); op.run('team modify plugteam collisionRule never')
    op.run('team join plugteam PlugUser')
    on, like, wrong = mine()
    alone = (on.get('PlugUser'), like.get('flint:PlugUser'))
    op.run('team add plugothers'); op.run('team join plugothers PlugNew')
    on, like, wrong2 = mine()
    other = like.get('flint:PlugUser')
    op.run('team join plugteam PlugNew')
    on, like, wrong3 = mine()
    same = like.get('flint:PlugUser')
    expect(alone == ('flint:PlugUser', ('[Mod] ', 6, 0, 1)) and other == ('[Mod] ', 6, 1, 1) and same == ('[Mod] ', 6, 0, 1) and not wrong + wrong2 + wrong3,
           f'a real team\'s rules stay with it, for each who looks ({alone}, {other}, {same}, {wrong3})')
    new.sock.close(); op.pump(0.4)
    new = join('PlugNew', out)
    on, like, wrong = mine()
    late = (on.get('PlugUser'), like.get('flint:PlugUser', [0])[0])
    op.run('rank PlugUser hide')
    on, like, wrong2 = mine()
    hidden = like.get('flint:PlugUser')
    op.run('team leave PlugUser')
    on, like, wrong3 = mine()
    left = on.get('PlugUser')
    op.run('team join plugteam PlugUser'); op.run('rank PlugUser off')
    on, like, wrong4 = mine()
    expect(late == ('flint:PlugUser', '[Mod] ') and hidden and hidden[2] == 1 and left == 'flint:PlugUser' and (on.get('PlugUser'), 'flint:PlugUser' in like) == ('plugteam', False)
           and not wrong + wrong2 + wrong3 + wrong4,
           f'who joins later sees it too, it can be hidden, and without it a player is on their team again ({late}, {hidden}, {left}, {on}, {wrong4})')
    for t in ('plugteam', 'plugothers'): op.run(f'team remove {t}')

    # Words to click on: Java gets what each click does, and the command runs as whoever clicks.
    op.pk.clear()
    user.run('call where is spawn')
    op.pump(0.4)
    said = [d for d in op.got(125) if b'needs help' in d]
    has = lambda *what: said and all(w in said[-1] for w in what)
    expect(has(b'run_command', b'/tp PlugUser', b'show_text', b'Teleport to PlugUser', b'suggest_command', b'/msg PlugUser ') and 'PlugUser needs help: §fwhere is spawn' in text(said[-1], 0)[0],
           f'/call sends words to click on ({said and text(said[-1], 0)[0]})')

    # The server list.
    before = server_list(host, port)
    r = list(op.run('listing &6Tonight: contest|&7From eight'))
    now = server_list(host, port)
    lines = [p['name'] for p in now['players'].get('sample', [])]
    op.run('listing reset')
    after = server_list(host, port)
    expect(now['description'] == '§6Tonight: contest\n§7From eight' and '§6PlugOp' in lines and now['players']['online'] == before['players']['online']
           and after['description'] == before['description'] and '§6PlugOp' not in [p['name'] for p in after['players'].get('sample', [])],
           f'/listing has the server list say something else, and back ({r}, {now["description"]!r}, {lines}, {after["description"]!r})')
    new.sock.close(); op.pump(0.5)

def care(op, user, out, folder):
    """An owner looks after the plugins in the game: which of them go together, switching
    them, and what becomes of a plugin's blocks while it is away. The last part needs
    FLINT_RESTART, a command that starts the server again with the same world."""
    def plugins(what, end):
        op.chat.clear()
        op.run('plugins ' + what, 0.3)
        wait(op, end, 20.0)
        return list(op.chat)
    user.catch_up(); op.catch_up()
    r = list(user.run('plugins'))
    expect(len(r) == 1 and 'bakery 0.1.0' in r[0] and 'bank 0.1.0' in r[0], f'everyone sees which plugins there are ({r})')
    r = plugins('check', 'would')
    expect(any('Nothing would change' in c for c in r), f'/plugins check finds nothing to change ({r})')
    r = list(op.run('plugins bakery'))
    expect(any('It runs' in c for c in r) and any('Needs: economy (bank 0.1.0 is here)' in c for c in r), f'/plugins bakery says what it needs and who has it ({r})')

    # What a plugin may do beyond the game itself, and what its owner does not let it.
    r = list(op.run('plugins bank')) + list(op.run('plugins forbid bank network')) + list(op.run('plugins bank'))
    expect(sum('It may use the network' in c for c in r) == 1 and any('bank may not use the network' in c for c in r) and any('You do not let it use the network' in c for c in r), f'/plugins says what a plugin may do, and forbids it ({r})')
    r = [suggestions(op, line) for line in ('/plugins forbid ba', '/plugins allow bank op')] + [suggestions(user, '/plugins forbid ba')]
    expect([h and h[1] for h in r[:2]] == [['bakery', 'bank'], ['operators']] and not (r[2] and r[2][1]), f'with both words completed, for owners alone ({r})')
    r = list(op.run('plugins allow bank network')) + list(op.run('plugins forbid nobody bans')) + list(user.run('plugins forbid bank bans'))
    expect(any('bank may use the network' in c for c in r) and any('There is no plugin nobody' in c for c in r) and not any('may not kick' in c for c in r), f'and allowed again ({r})')

    # Two plugins at work together: the bakery's bread, the bank's coins.
    op.run('clear')
    r = list(op.run('bread 2', 0.8))
    expect(any('2 bread for 6 coins' in c for c in r) and any('Removed 2 item' in c for c in op.run('clear PlugOp minecraft:bread')), f'the bakery sells for the coins of the bank ({r})')
    r = list(op.run('bread 64', 0.8))
    expect(any('You do not have 192 coins' in c for c in r), f'and not without them ({r})')
    r = [list(op.run('ask ' + q)) for q in ('economy show 7', 'bank sing', 'nobody show 7', f'economy take {uuid.UUID(offline_uuid("PlugOp"))} 9999 a_boat')]
    expect(['economy: 7 coins' in r[0], 'bank has no answer to that' in r[1], 'nobody has no answer to that' in r[2], any('You do not have 9999 coins for a_boat' in c for c in r[3])] == [True] * 4,
           f'one plugin asks another ({r})')
    r = list(op.run('showcase:hello'))
    expect(any('Hello, PlugOp!' in c for c in r), f'a command goes by its plugin\'s name too ({r})')

    # Whose time it is, the server's console says.
    r, one, not_for = list(op.run('plugins times')), list(op.run('plugins times showcase 5')), list(user.run('plugins times'))
    expect(all(len(c) == 1 and "told on the server's console" in c[0] for c in (r, one)) and any('Usage: /plugins' in c for c in not_for),
           f'nobody in the game is told what the plugins take ({r}, {one}, {not_for})')

    # A newer version from the network, and back to the one before.
    file, sources = (os.path.join(folder, 'plugins', name) for name in ('bakery.wasm', 'sources.txt'))
    old = open(file, 'rb').read()
    new = old.replace(b'0.1.0', b'0.2.0')
    there = {'/new/list.json': json.dumps({'version': '0.2.0', 'file': 'bakery.wasm', 'sha256': hashlib.sha256(new).hexdigest(), 'news': 'Warm bread'}).encode(), '/new/bakery.wasm': new}
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    class Site(BaseHTTPRequestHandler):
        def do_GET(self):
            body = there.get(self.path)
            self.send_response(200 if body else 404); self.send_header('Content-Length', str(len(body or b''))); self.end_headers()
            self.wfile.write(body or b'')
        def log_message(self, *a): pass
    site = ThreadingHTTPServer(('127.0.0.1', 0), Site)
    threading.Thread(target=site.serve_forever, daemon=True).start()
    address = f'http://127.0.0.1:{site.server_port}/new/list.json'
    with open(sources, 'w') as f: f.write(f'bakery {address}\n')
    try:
        r = plugins('updates', 'Nobody says where')
        expect(any('bakery 0.2.0 is there, you have 0.1.0 (Warm bread)' in c for c in r) and any('bank' in c and 'Nobody says where' in c for c in r), f'/plugins updates finds a newer version ({r})')
        r = plugins('update bakery', 'Restarted bakery')
        expect(any('bakery goes from 0.1.0 to 0.2.0' in c for c in r) and any('bakery 0.2.0' in c for c in user.run('plugins')) and open(file, 'rb').read() == new, f'/plugins update puts it to use ({r})')
        expect(any('2 bread' in c for c in op.run('bread 2', 0.8)), f'and it works ({op.chat})')
        r = plugins('back bakery', 'Restarted bakery')
        expect(any('bakery 0.1.0' in c for c in user.run('plugins')) and open(file, 'rb').read() == old, f'/plugins back brings the one before ({r})')
        r = plugins(f'get {address}', 'console')
        expect(any("New plugins are got from the server's console" in c for c in r), f'an operator gets no new ones unless the owner says so ({r})')
    finally:
        with open(file, 'wb') as f: f.write(old)
        os.remove(sources)
        site.shutdown()

    # One plugin starts anew: the boss bar that another one has on a screen stays there and moves on.
    # When its own plugin starts anew it is gone.
    if any('menus' in c for c in op.run('plugins')):
        plugins('reload bakery', 'went on')  # (its file was written again above)
        user.run('hud', 0.5); user.pk.clear()
        r = plugins('reload bank', 'Restarted'); user.pump(1.2)
        stays = [b[0] for b in boss(user)]
        expect(any('Restarted bank and bakery (it uses bank). ' in c and 'others went on' in c for c in r) and 1 not in stays and {2, 3} & set(stays),
               f'/plugins reload bank leaves the other plugins alone ({r}, {stays})')
        user.pk.clear()
        r = plugins('reload menus', 'Restarted'); user.pump(1.2)
        gone = [b[0] for b in boss(user)]
        expect(any('Restarted menus. ' in c for c in r) and gone.count(1) == 1 and gone[-1] == 1, f'and what a plugin shows ends with it ({r}, {gone})')
        r = plugins('reload changed', 'changed')
        expect(any('Nothing has changed: all ' in c for c in r), f'/plugins reload changed finds nothing to do ({r})')

    # Without the bank there is no bakery, and that is said, not only logged.
    op.pk.clear()
    r = plugins('off bank', 'Stopped bank and bakery (it uses bank)')
    trees = op.got(17)
    said = list(op.run('plugins'))
    expect(trees and st('bread') not in trees[-1] and any("it needs economy, and bank is switched off. Switch it on with /plugins on bank" in c for c in r + said),
           f'a plugin whose need is switched off stays off and says why ({r}, {said})')
    r = list(op.run('bread'))
    expect(any('Unknown or incomplete command' in c for c in r), f'its command is gone ({r})')
    late = join('PlugLate', out)
    expect(not any('/plugins' in c for c in late.chat), f'a player who cannot do anything about it is not told ({late.chat})')
    late.sock.close()
    op.pk.clear()
    r = plugins('on bank', 'Started bank and bakery')
    trees = op.got(17)
    expect(trees and st('bread') in trees[-1] and any('2 bread' in c for c in op.run('bread 2', 0.8)), f'and is back with it ({r}, {op.chat})')

    again = os.environ.get('FLINT_RESTART')
    if not again: return
    # A world with a plugin's blocks is started without the plugin, and then with it again.
    gems = os.path.join(folder, 'plugins', 'gems.wasm')
    x, y, z = int(op.pos[0]) + 3, int(op.pos[1]) + 6, int(op.pos[2])
    blocks = ['gems:ruby_block', 'gems:wind_rose[points=east,lit=true]', 'gems:ruby_grate[waterlogged=true]', 'gems:ruby_pillar[axis=x]', 'gems:pedestal[facing=south]']
    for i, b in enumerate(blocks):
        op.run(f'setblock {x + i} {y} {z} {b}')
    op.run('clear'); op.run('gems')
    had = list(op.run('clear PlugOp minecraft:recovery_compass 0'))
    here = [passed(op, f'if block {x + i} {y} {z} {b}') for i, b in enumerate(blocks)]
    def restart():
        nonlocal op, user
        for b in (op, user):
            try: b.sock.close()
            except OSError: pass
        import subprocess
        subprocess.run(again, shell=True, timeout=60, stdout=subprocess.DEVNULL)
        # On a busy machine it may be a while until the server listens.
        for _ in range(60):
            try: op = join('PlugOp', out); break
            except ConnectionRefusedError: time.sleep(0.5)
        user = join('PlugUser', out)
    os.rename(gems, gems + '.away')
    try:
        restart()
        gone = [passed(op, f'if block {x + i} {y} {z} minecraft:bedrock') for i in range(len(blocks))]
        r = list(op.run('plugins'))
        expect(all(here) and all(gone), f'blocks of a plugin that is not here stand as bedrock ({here}, {gone})')
        expect(any('gems' in c and 'bedrock' in c for c in r), f'and /plugins says whose they are ({r})')
        op.run(f'setblock {x} {y} {z} minecraft:glass')
    finally:
        os.rename(gems + '.away', gems)
    restart()
    back = [passed(op, f'if block {x + i} {y} {z} {b}') for i, b in enumerate(blocks)]
    expect(back == [False] + [True] * 4 and passed(op, f'if block {x} {y} {z} minecraft:glass'), f'with the plugin they are what they were, and what was built there meanwhile stays ({back})')
    has = list(op.run('clear PlugOp minecraft:recovery_compass 0'))
    expect(had == has and any('Found' in c for c in had), f'its items stayed with the player ({had}, {has})')
    op.sock.close(); user.sock.close()

def news(op):
    """What players and their animals do, as events (API 0.44): the herald plugin tells whoever
    listens of each, and stops what is forbidden. Walked through as a player does it."""
    SHIFT, PLAYER_INPUT = 32, 43
    x, y, z = 130, -60, 100
    earned, struck = [], []
    def told(lines):
        # (Advancements earned on the way are told too, and blows after what they did: kept apart.)
        lines = [c[4:] for c in lines if c.startswith('§e* ')]
        earned.extend(c for c in lines if ' has done ' in c)
        struck.extend(c for c in lines if ' strikes at ' in c)
        return [c for c in lines if ' has done ' not in c and ' strikes at ' not in c]
    def heard(secs=0.4):
        """What the herald has told since the last command or look."""
        op.pump(secs)
        out = told(op.chat); op.chat.clear()
        return out
    def do(cmd, secs=0.4):
        return told(list(op.run(cmd, secs)))
    def forbid(what): return op.run('herald forbid ' + what, 0.2)
    def allow(what): return op.run('herald allow ' + what, 0.2)
    def interact(eid):
        if eid is not None: op.send(26, vi(eid) + vi(0) + b'\0' + b'\0')
    def summon(what, at, data=''):
        """Summons it and finds its number among the entities the client is shown, by its place
        (others turn up by themselves)."""
        op.pk.clear()
        op.run('summon %s %s %s %s %s' % ((what,) + tuple(at) + (data,)), 0.4)
        for d in op.got(1):
            eid, j = rvi(d, 0); _, j = rvi(d, j + 16)
            px, py, pz = struct.unpack('>ddd', d[j:j + 24])
            if abs(px - at[0] - 0.5) < 0.6 and abs(py - at[1]) < 0.6 and abs(pz - at[2] - 0.5) < 0.6: return eid
        return None
    op.run('gamemode creative'); op.run('clear'); op.run('time set noon', 0.2); op.run('weather clear', 0.2)
    op.run('tp PlugOp %d.5 %d %d.5 0 0' % (x, y, z), 0.5)
    op.run('fill %d %d %d %d %d %d air' % (x - 4, y, z - 4, x + 4, y + 3, z + 4), 0.2)
    op.send(54, struct.pack('>h', 0)); op.pump(0.3)
    r = op.run('herald listen')
    expect(any('PlugOp hears of everything now' in t for t in r), f'/herald listen ({r})')

    # Commands and pearls that move a player.
    went = do('tp PlugOp %d.5 %d %d.5 0 0' % (x + 3, y, z))
    forbid('teleporting'); before = list(op.pos)
    kept = do('tp PlugOp %d.5 %d %d.5 0 0' % (x, y, z))
    stayed = op.pos == before
    allow('teleporting')
    expect(len(went) == 1 and went[0].startswith('a command takes PlugOp to 13') and kept and kept[0].endswith('but that is forbidden') and stayed and abs(op.pos[0] - x - 3.5) < 0.01,
           f'a plugin hears of /tp and may keep the player where they are ({went}, {kept}, {op.pos})')
    op.run('tp PlugOp %d.5 %d %d.5 0 0' % (x, y, z), 0.4)
    op.run('item replace entity @s weapon.mainhand with minecraft:ender_pearl 2', 0.3); op.chat.clear()
    op.use_item(0, 60); landed = heard(1.0)
    expect(any(t.startswith('an ender pearl takes PlugOp to') for t in landed), f'and of an ender pearl ({landed})')
    op.run('clear'); op.run('tp PlugOp %d.5 %d %d.5 0 0' % (x, y, z), 0.4)

    # The slot in the hand, levels, advancements.
    op.chat.clear(); op.send(54, struct.pack('>h', 5)); slot = heard()
    op.send(54, struct.pack('>h', 0)); slot += heard()
    expect(slot == ['PlugOp turns from slot 0 to 5', 'PlugOp turns from slot 5 to 0'], f'the slot in the hand ({slot})')
    # A click at nothing, one at the ground (which the client tells as a dig) and one at a cow.
    op.run('item replace entity @s weapon.mainhand with minecraft:stick', 0.3)
    op.run('tp PlugOp %d.5 %d %d.5 0 -20' % (x, y, z), 0.8); op.chat.clear(); struck.clear()
    op.send(46, b''); air = heard()
    op.run('tp PlugOp %d.5 %d %d.5 0 70' % (x, y, z), 0.4); op.chat.clear()
    op.send(46, b''); ground = heard()
    op.run('tp PlugOp %d.5 %d %d.5 0 20' % (x, y, z), 0.4)
    cow = summon('cow', (x, y, z + 2), '{NoAI:1b,Tags:["news"]}'); op.chat.clear()
    op.send(1, vi(cow or 0)); op.send(46, b''); hit = heard()
    op.run('kill @e[tag=news]', 0.3); op.run('tp PlugOp %d.5 %d %d.5 0 0' % (x, y, z), 0.4); op.run('clear')
    expect(cow and air == ['PlugOp swings a stick at nothing'] and ground == [] and hit == [], f'a swing at nothing is told of, one that hits is not ({air}, {ground}, {hit})')
    expect(len(struck) == 2 and struck[0] == 'PlugOp strikes at nobody (100% ready)' and re.match(r'PlugOp strikes at a cow \(\d+% ready\)$', struck[1]), f'and either is a blow ({struck})')

    # What a furnace, a campfire, a brewing stand and a crafter make.
    at = '%d %d %d' % (x + 2, y, z)
    works = [
        ('furnace[lit=true]', '{Items:[{Slot:0b,id:"minecraft:raw_iron",count:1},{Slot:1b,id:"minecraft:coal",count:1}],cooking_time_spent:195,cooking_total_time:200,lit_time_remaining:100,lit_total_time:1600}',
         f'the furnace at {at} makes 1 iron ingot of 1 raw iron'),
        ('campfire[lit=true]', '{Items:[{Slot:0b,id:"minecraft:beef",count:1}],CookingTimes:[I;595,0,0,0],CookingTotalTimes:[I;600,0,0,0]}', f'the campfire at {at} makes 1 cooked beef of 1 beef'),
        ('brewing_stand', '{Items:[{Slot:0b,id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:water"}}},{Slot:3b,id:"minecraft:nether_wart",count:2}],BrewTime:5s,Fuel:3b}',
         f'the brewing stand at {at} makes 1 potion of 1 nether wart and 1 potion'),
        ('crafter', '{Items:[{Slot:0b,id:"minecraft:oak_log",count:1}]}', f'the crafter at {at} makes 4 oak planks of 1 oak log')]
    makes = []
    for block, data, line in works:
        op.run(f'setblock {at} minecraft:{block}{data}', 0.2)
        if block == 'crafter': op.run('setblock %d %d %d redstone_block' % (x + 2, y, z + 1), 0.2)
        makes.append((heard(1.2), line))
        op.run('fill %s %d %d %d air' % (at, x + 2, y, z + 1), 0.2)
    op.run('kill @e[type=item]', 0.2)
    expect(all([l for l in lines if ' makes ' in l] == [line] for lines, line in makes), f'what machines make ({makes})')
    op.run('experience set PlugOp 0 levels', 0.3)
    levels = do('experience add PlugOp 30 levels')
    expect(levels == ['PlugOp goes from level 0 to 30'], f'levels ({levels})')
    op.run('advancement revoke PlugOp only minecraft:story/mine_stone', 0.2)
    earned.clear(); do('advancement grant PlugOp only minecraft:story/mine_stone')
    expect(earned == ['PlugOp has done Stone Age (minecraft:story/mine_stone)'], f'advancements ({earned})')

    # Sticks out of the inventory's grid, a sword at the enchanting table, a farmer's emerald.
    op.close(); op.run('clear'); op.run('give PlugOp minecraft:oak_planks 2', 0.4); op.chat.clear()
    op.click(36); op.click(1, 1); op.click(3, 1); op.pump(0.3)
    op.click(0, 0, 1); made = heard()
    expect(made == ['PlugOp makes 4 stick (minecraft:stick)'], f'what is crafted ({made})')
    op.run('clear'); op.run('setblock %d %d %d minecraft:enchanting_table' % (x + 1, y, z), 0.2)
    op.run('item replace entity @s hotbar.0 with minecraft:lapis_lazuli 3', 0.2)
    op.run('item replace entity @s hotbar.1 with minecraft:wooden_sword', 0.4); op.chat.clear()
    op.use_on(x + 1, y, z, 1); op.pump(0.5)
    op.click(29); op.click(1); op.click(30); op.click(0); op.pump(0.4)
    op.send(17, vi(op.window) + vi(0)); spells = heard(0.5)
    op.close(); spells += heard()
    expect(len(spells) == 4 and spells[0].startswith('PlugOp looks into the enchanting table') and re.fullmatch(r'PlugOp puts .+ on a wooden sword for 1 levels', spells[1])
           and spells[2:] == ['PlugOp goes from level 30 to 29', 'PlugOp closes it (minecraft:enchantment)'], f'what is enchanted ({spells})')
    op.run('setblock %d %d %d air' % (x + 1, y, z), 0.2); op.run('clear')
    otto = summon('villager', (x + 2, y, z), '{NoAI:1b,PersistenceRequired:1b,Tags:["news"],CustomName:"Otto",VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:1,'
                  'Offers:{Recipes:[{buy:{id:"minecraft:wheat",count:20},sell:{id:"minecraft:emerald",count:1},maxUses:16,xp:2,priceMultiplier:0.05f}]}}')
    op.run('item replace entity @s hotbar.1 with minecraft:wheat 20', 0.4); op.chat.clear()
    interact(otto); op.pump(0.5)
    op.click(31); op.click(0); op.pump(0.2); op.click(2); op.pump(0.2); op.click(30); op.pump(0.2); op.close()
    trade = [t for t in heard() if ' learns ' not in t]
    expect(trade == ['PlugOp looks into Otto (minecraft:merchant)', 'PlugOp buys 1 emerald from Otto', 'PlugOp closes it (minecraft:merchant)'], f'what is traded ({trade})')
    op.run('kill @e[tag=news]', 0.3); op.run('kill @e[type=item]', 0.2); op.run('clear')

    # A chest that stays shut.
    op.run('setblock %d %d %d minecraft:chest' % (x + 1, y, z), 0.2)
    forbid('containers'); op.pk.clear(); op.chat.clear()
    op.use_on(x + 1, y, z, 1); shut = heard(0.5); screens = len(op.got(61))
    allow('containers'); op.pk.clear(); op.chat.clear()
    op.use_on(x + 1, y, z, 1); opened = heard(0.5); screens = (screens, len(op.got(61)))
    op.close(); opened += heard()
    expect(len(shut) == 1 and shut[0].endswith('but that is forbidden') and screens == (0, 1) and len(opened) == 2 and opened[1] == 'PlugOp closes it (minecraft:generic_9x3)',
           f'a plugin keeps a chest shut, or hears who looks into it ({shut}, {opened}, {screens})')
    op.run('setblock %d %d %d air' % (x + 1, y, z), 0.2)

    # To bed.
    for part, dz in (('foot', 1), ('head', 2)):
        op.run('setblock %d %d %d minecraft:red_bed[facing=south,part=%s]' % (x + 1, y, z + dz, part), 0.2)
    op.run('time set midnight', 0.3)
    forbid('sleeping'); op.chat.clear()
    op.use_on(x + 1, y, z + 1, 1); awake = heard()
    allow('sleeping'); op.chat.clear()
    op.use_on(x + 1, y, z + 1, 1); night = heard(0.6)
    op.send(42, vi(op.id) + vi(0) + vi(0)); night += heard()
    # (At night wild mobs may be heard of as well: a skeleton that gets on a spider.)
    awake, night = ([t for t in l if t.startswith('PlugOp')] for l in (awake, night))
    bed = '%d %d %d' % (x + 1, y, z + 2)
    expect(awake == [f'PlugOp lies down at {bed}, but that is forbidden'] and night == [f'PlugOp lies down at {bed}', f'PlugOp gets up from {bed}'], f'who sleeps, and who may not ({awake}, {night})')
    op.run('time set noon', 0.3); op.run('fill %d %d %d %d %d %d air' % (x + 1, y, z + 1, x + 1, y, z + 2), 0.2)
    op.run('tp PlugOp %d.5 %d %d.5 0 0' % (x, y, z), 0.4)

    # A boat, a wolf and two cows.
    boat = summon('oak_boat', (x + 2, y, z), '{Tags:["news"]}')
    forbid('riding'); op.chat.clear()
    interact(boat); off = heard()
    allow('riding'); op.chat.clear()
    interact(boat); ride = heard()
    op.send(PLAYER_INPUT, bytes([SHIFT])); op.pump(0.3); op.send(PLAYER_INPUT, b'\0'); ride += heard()
    expect(off == ['PlugOp gets on an oak boat, but that is forbidden'] and ride == ['PlugOp gets on an oak boat', 'PlugOp gets off an oak boat'], f'who rides, and who may not ({off}, {ride})')
    op.run('kill @e[tag=news]', 0.3)
    op.run('tp PlugOp %d.5 %d %d.5 0 0' % (x, y, z), 0.4)
    wolf = summon('wolf', (x + 2, y, z), '{NoAI:1b,Tags:["news"]}')
    op.run('item replace entity @s weapon.mainhand with minecraft:bone 64', 0.3); op.chat.clear()
    tamed = []
    for _ in range(60):   # each bone does it one time in three
        interact(wolf); tamed += heard(0.15)
        if tamed: break
    expect(tamed == ['a wolf is a friend of PlugOp now'], f'who is tamed ({tamed})')
    op.run('kill @e[tag=news]', 0.3)
    cows = [summon('cow', (x + 2, y, z + dz), '{PersistenceRequired:1b,Tags:["news"]}') for dz in (0, 1)]
    op.run('item replace entity @s weapon.mainhand with minecraft:wheat 64', 0.3); op.chat.clear()
    for c in cows:
        interact(c); op.pump(0.1)
    young = []
    for _ in range(20):
        young += [t for t in heard(0.5) if ' learns ' not in t]
        if young: break
    expect(young == ['a cow and a cow have a young one, thanks to PlugOp'], f'who has young ({young})')
    op.run('kill @e[type=cow,distance=..20]', 0.3); op.run('clear')

    # Hunger, and mobs that leave a player alone.
    op.run('time set midnight', 0.2); op.run('difficulty normal', 0.2)
    op.run('gamemode survival', 0.3)
    op.run('effect give PlugOp minecraft:hunger 30 200 true', 0.3); op.chat.clear()
    hungry = []
    for _ in range(12):
        hungry += [t for t in heard(0.5) if 'hungrier' in t]
        if len(hungry) > 1: break
    forbid('hunger'); full = []; op.chat.clear()
    for _ in range(6): full += [t for t in heard(0.25) if 'hungrier' in t]  # (slimes come by too)
    op.run('effect clear PlugOp'); allow('hunger')
    left = [int(m.group(1)) for m in (re.search(r'gets hungrier \((\d+) left\)', t) for t in full) if m]
    expect(len(hungry) > 1 and all('PlugOp gets hungrier' in t for t in hungry) and len(left) > 1 and len(set(left)) == 1 and all(t.endswith('forbidden') for t in full),
           f'a player gets hungrier, and no more when a plugin says so ({hungry}, {full})')
    op.run('effect give PlugOp minecraft:saturation 1 20 true', 0.3)
    # (Nobody else about who hunts the player already, or a slime to bump into: killed ones fall apart into
    # small ones a second later, those that a peaceful world puts away do not.)
    op.run('gamerule spawn_mobs false', 0.2); op.run('difficulty peaceful', 0.3); op.run('difficulty normal', 0.2); op.run('kill @e[type=!player]', 0.5)
    forbid('hunting'); op.chat.clear()
    summon('zombie', (x + 4, y, z), '{IsBaby:0b,PersistenceRequired:1b,Tags:["news"]}')
    life = op.health if hasattr(op, 'health') else 20.0
    alone = heard(5.0); unhurt = getattr(op, 'health', 20.0) >= life
    after = told(list(allow('hunting'))); op.chat.clear()
    for _ in range(24):   # it looks for someone again after five seconds
        if 'a zombie goes after PlugOp' in after: break
        after += heard(0.5)
    op.run('gamemode creative', 0.3); op.run('kill @e[tag=news]', 0.3); op.run('gamerule spawn_mobs true', 0.2)
    mine = lambda lines: [t for t in lines if t.startswith('a zombie goes after')]
    expect(mine(alone) and all(t.endswith('but that is forbidden') for t in mine(alone)) and len(mine(alone)) <= 2 and unhurt and mine(after)[-1:] == ['a zombie goes after PlugOp'],
           f'a zombie leaves a player alone, or goes after them ({alone}, {after}, unhurt at first: {unhurt})')

    # Running, jumping, flying and gliding (API 0.63).
    MOTION, ABILITIES, FLIGHT = 42, 40, 66
    def motion(what): op.send(MOTION, vi(op.id) + vi(what) + vi(0))
    op.run('time set noon', 0.2); op.run('effect clear PlugOp', 0.2); op.run('clear', 0.2)
    op.run('tp PlugOp %d.5 %d %d.5 0 0' % (x, y, z), 0.4)
    op.move(x + 0.5, y, z + 0.5); op.pump(0.2); op.chat.clear()
    motion(1); op.pump(0.2); motion(2); op.pump(0.2)
    for up in (0.42, 0.75, 1.0, 1.17, 1.25, 1.25, 1.17, 1.0, 0.76, 0.44, 0.04, 0.0):
        op.move(x + 0.5, y + up, z + 0.5, ground=up == 0); op.pump(0.05)
    moved = heard()
    expect(moved == ['PlugOp starts running', 'PlugOp stops running', 'PlugOp jumps'], f'who runs and jumps ({moved})')
    forbid('flying'); op.pk.clear(); op.chat.clear()
    op.send(ABILITIES, b'\2'); low = heard(); told_so = [d[0] & 2 for d in op.got(FLIGHT)]
    allow('flying'); op.chat.clear()
    op.send(ABILITIES, b'\2'); high = heard(); op.send(ABILITIES, b'\0'); high += heard()
    expect(low == ['PlugOp takes off, but that is forbidden'] and told_so[-1:] == [0] and high == ['PlugOp takes off', 'PlugOp stops flying'], f'who flies, and who may not ({low}, {told_so}, {high})')
    op.run('item replace entity @s armor.chest with minecraft:elytra', 0.4)
    def high_up():
        op.run('tp PlugOp %d.5 %d %d.5 0 0' % (x, y + 12, z), 0.4)
        op.move(x + 0.5, y + 11.9, z + 0.5, ground=False); op.pump(0.2); op.chat.clear()
        motion(6); return heard()
    forbid('gliding'); no = high_up(); allow('gliding'); yes = high_up()
    op.run('tp PlugOp %d.5 %d %d.5 0 0' % (x, y, z), 0.1); op.move(x + 0.5, y, z + 0.5); yes += heard()
    expect(no == ['PlugOp glides, but that is forbidden'] and yes[0] == 'PlugOp glides' and 'PlugOp stops gliding' in yes, f'who glides, and who may not ({no}, {yes})')

    # What is worn, and worn out; effects; health; orbs; shots.
    def seen(cmd, secs):
        """What is told from a command on, for so long."""
        op.run(cmd, 0.4)
        return heard(secs)
    op.run('gamerule spawn_mobs false', 0.2); op.run('kill @e[type=!player]', 0.3)
    worn = seen('item replace entity @s armor.head with minecraft:golden_helmet[damage=76]', 0.2)
    op.run('gamemode survival', 0.3); op.run('effect give PlugOp saturation 1 20 true', 0.3); forbid('healing'); op.chat.clear()
    broke = seen('damage PlugOp 8 minecraft:mob_attack', 0.6)
    expect(worn == ['PlugOp has golden helmet on the head, not nothing'] and [t for t in broke if 'helmet' in t] == ['the golden helmet of PlugOp breaks', 'PlugOp has nothing on the head, not golden helmet'],
           f'what is put on, and what breaks ({worn}, {broke})')
    life = op.health; held = heard(1.5); same = op.health
    allow('healing'); op.chat.clear(); back = heard(1.5)
    expect(any(re.fullmatch(r'PlugOp gets [\d.]+ back \(food\), but that is forbidden', t) for t in held) and same == life < 20 and any(re.fullmatch(r'PlugOp gets [\d.]+ back \(food\)', t) for t in back) and op.health > life,
           f'who heals, and who may not ({held}, {life}, {same}, {back}, {op.health})')
    op.run('gamemode creative', 0.3); op.run('item replace entity @s armor.chest with air', 0.3); op.chat.clear()
    fast = [t for t in seen('effect give PlugOp speed 1 1', 1.5) if '(food)' not in t]
    forbid('effects'); slow = do('effect give PlugOp speed 1 1'); allow('effects')
    expect(fast == ['PlugOp gets speed 2', 'PlugOp has no speed any more'] and slow == ['PlugOp gets speed 2, but that is forbidden'], f'who gets an effect, and who may not ({fast}, {slow})')
    learnt = seen('summon experience_orb ~ ~ ~ {Value:7}', 1.0)
    forbid('experience'); dull = seen('summon experience_orb ~ ~ ~ {Value:7}', 1.0); allow('experience')
    expect(learnt == ['PlugOp learns 7'] and dull == ['PlugOp learns 7, but that is forbidden'], f'who learns, and who may not ({learnt}, {dull})')
    op.run('item replace entity @s weapon.mainhand with minecraft:snowball 3', 0.3); op.chat.clear()
    came = lambda: [rvi(d, rvi(d, 0)[1] + 16)[0] for d in op.got(1)]
    op.pk.clear(); op.use_item(0, -60); shot = heard(); balls = came()
    forbid('shooting'); op.pk.clear(); op.chat.clear(); op.use_item(0, -60); shot += heard(); balls = (balls, came()); allow('shooting')
    # (Something else may come near meanwhile.)
    expect(shot == ['PlugOp shoots a snowball', 'PlugOp shoots a snowball, but that is forbidden'] and len(balls[0]) > 0 and balls[0][0] not in balls[1], f'who shoots, and who may not ({shot}, {balls})')
    # Whom shots hit: a pig in front of a target, in the air.
    x, y, z = int(op.pos[0]) + 3, int(op.pos[1]) + 8, int(op.pos[2])
    op.run(f'setblock {x + 6} {y} {z} target', 0.2); op.run(f'summon pig {x + 3} {y} {z + 0.5} {{NoAI:1b,Silent:1b,Tags:["shot_at"]}}', 0.2)
    def shot_at():
        op.chat.clear()
        op.run(f'summon arrow {x + 0.5} {y + 0.5} {z + 0.5} {{Motion:[1.5,0.0,0.0],NoGravity:1b}}', 0.6)
        said = heard()
        return said, passed(op, f'if block {x + 6} {y} {z} target[power=0]'), any('10.0f' in c for c in op.run('data get entity @e[type=pig,tag=shot_at,limit=1] Health'))
    forbid('hitting'); spared = shot_at(); allow('hitting'); pierced = shot_at()
    op.run('kill @e[type=pig,tag=shot_at]', 0.2); rung = shot_at()
    expect(spared == (['an arrow hits a pig, but that is forbidden', f'an arrow hits the block at {x + 6} {y} {z}, but that is forbidden'], True, True) and pierced[1:] == (True, False) and not rung[1],
           f'a plugin lets shots fly through whoever is in their way, and a target does not mind them ({spared}, {pierced}, {rung})')
    op.run(f'setblock {x + 6} {y} {z} air', 0.2); op.run('kill @e[type=arrow]', 0.2)
    op.run('gamerule spawn_mobs true', 0.2); op.run('clear', 0.3)

    # The sky.
    op.run('time set noon', 0.2)
    rain = do('weather rain') + do('weather clear')
    forbid('weather'); op.pk.clear()
    dry = do('weather thunder')
    allow('weather')
    expect(rain == ['rain is coming', 'the sky clears'] and dry == ['a storm is coming, but that is forbidden'], f'the weather ({rain}, {dry})')
    op.run('weather clear', 0.2)
    r = list(op.run('herald listen'))
    quiet = do('tp PlugOp %d.5 %d %d.5 0 0' % (x + 3, y, z))
    expect(any('PlugOp hears no more' in t for t in r) and quiet == [], f'/herald listen again ends it ({r}, {quiet})')
    op.run('clear')

def worlds(op, user, out):
    """Worlds that come and go while everybody plays (API 0.46): the arena plugin makes one
    of nothing but a floor and one like the overworld, throws them away and makes them anew.
    With FLINT_RESTART the arena is also there after the server started again. Gives the two
    players back, as they are other bots by then."""
    global EXTRA_JOINS
    def went(b):
        """The dimensions a player's game was sent to since the last look."""
        to = []
        for d in b.got(85):
            _, j = rvi(d, 0); n, j = rvi(d, j); to.append(d[j:j + n].decode())
        return to
    def until(b, n, secs=8.0):
        """Waits for the n-th change of dimension, then for the chunks."""
        end = time.time() + secs
        while len(went(b)) < n and time.time() < end: b.pump(0.1)
        b.pump(1.0)
        return went(b)
    def around(b):
        """How many of the 9 chunks around the bot came since its last change of dimension."""
        last = max([i for i, (p, _) in enumerate(b.pk) if p == 85], default=0)
        have = {struct.unpack('>ii', d[:8]) for p, d in b.pk[last:] if p == 47}
        cx, cz = int(b.pos[0] // 16), int(b.pos[2] // 16)
        return sum((cx + i, cz + j) in have for i in (-1, 0, 1) for j in (-1, 0, 1))
    def near(b, x, y, z): return all(abs(a - c) < 0.6 for a, c in zip(b.pos, (x, y, z)))
    def there(what): return passed(op, what)
    def dimension(name):
        r = list(op.run(f'data get entity {name} Dimension'))
        return next((c.split('"')[1] for c in r if c.count('"') > 1), str(r))
    op.run('gamemode creative'); op.run('gamemode creative PlugUser'); op.run('clear'); user.catch_up()
    op.run('tp PlugOp 30.5 -60 30.5', 0.5); op.run('tp PlugUser 33.5 -60 30.5', 0.5); user.pump(0.5)

    op.pk.clear(); op.run('arena', 0.2)
    to = until(op, 1); n = around(op)
    expect(to == ['arena:arena'] and near(op, 0.5, 65, 0.5) and n == 9, f'a player goes into a world that was not there before ({to}, {op.pos}, {n} chunks)')
    floor = [there('if block 20 64 -20 glass'), there('if block 0 64 0 glass'), there('unless block 21 64 0 glass'), there('if block 0 -64 0 air')]
    expect(all(floor), f'with the floor the plugin laid and nothing else ({floor})')
    user.pk.clear(); user.run('arena', 0.2)
    to = until(user, 1)
    user.events.clear()
    op.run('setblock 3 65 3 gold_block', 0.3); user.pump(0.5)
    seen = [e for e in user.events if e[0] == 'block_update' and e[1] == (3, 65, 3)]
    expect(to == ['arena:arena'] and near(user, 0.5, 65, 0.5) and seen, f'a second one meets them there ({to}, {seen})')
    user.pk.clear(); user.run('leave', 0.2)
    to = until(user, 1)
    expect(to == ['minecraft:overworld'] and near(user, 33.5, -60, 30.5), f'/leave takes them back to where they were ({to}, {user.pos})')

    # A fresh one under the same name: who is in the old one leaves it first.
    op.pk.clear(); op.run('arena new', 0.2)
    to = until(op, 2); n = around(op)
    clean = [there('if block 0 64 0 glass'), there('if block 3 65 3 air')]
    expect(to == ['minecraft:overworld', 'arena:arena'] and near(op, 0.5, 65, 0.5) and n == 9 and all(clean), f'/arena new throws it away and makes another ({to}, {n} chunks, {clean})')

    # A world like the overworld (a flat one, on this server), by a seed of its own.
    op.pk.clear(); op.run('wild 7', 0.2)
    to = until(op, 1, 20.0)
    for _ in range(20):
        if around(op) == 9: break
        op.pump(0.5)
    n = around(op)
    land = there('if block 0 -61 0 grass_block')
    expect(to == ['arena:wild'] and n == 9 and land, f'/wild 7 is a world with land like the overworld\'s ({to}, {n} chunks, {land})')
    r = list(op.run('seed'))
    expect(any('[7]' in c for c in r), f'of the seed that was asked for ({r})')
    op.run('wild 99', 0.5); r = list(op.run('seed'))
    expect(any('[7]' in c for c in r), f'and it stays what it is ({r})')
    op.pk.clear(); op.run('wild end', 0.2)
    to = until(op, 1)
    r = list(op.run('execute in arena:wild run seed'))
    expect(to == ['minecraft:overworld'] and any('Unknown dimension' in c for c in r), f'/wild end takes it away, and whoever was in it to the spawn ({to}, {r})')

    # A match in a copy of the arena (API 0.47): what is there is there too, and as it was afterwards.
    user.run('arena', 1.5); op.run('arena', 1.5)
    op.run('setblock 3 65 3 chest'); op.run('item replace block 3 65 3 container.4 with emerald 5'); op.run('worldborder set 90')
    op.run('summon pig 5.5 65 -5.5 {NoAI:1b,PersistenceRequired:1b,Tags:["mascot"]}', 0.3)
    whose = lambda: next((c.split(': ', 1)[1] for c in list(op.run('data get entity @e[tag=mascot,limit=1,distance=..80] UUID')) if ': ' in c), None)
    first = whose()
    op.pk.clear(); user.pk.clear()
    r = list(op.run('match', 0.2))
    to = [until(op, 1, 20.0), until(user, 1, 20.0)]; n = around(op)
    same = [there('if block 3 65 3 chest'), there('if data block 3 65 3 Items[{Slot:4b,id:"minecraft:emerald",count:5}]'), there('if block 0 64 0 glass')]
    second = whose()
    wide = list(op.run('worldborder get'))
    expect(to == [['arena:match-1']] * 2 and n == 9 and all(same) and any('90' in c for c in wide), f'/match takes everybody in the arena into a copy of it ({r}, {to}, {n} chunks, {same}, {wide})')
    expect(first and second and first != second, f'with the pig that stands in it, which is another one ({first}, {second})')
    # (PlugUser's client: every command of PlugOp's forgets what that one was sent.)
    on, like, wrong = teams(user)
    def words(d, i, n):
        out = []
        for _ in range(n): k, i = rvi(d, i); out.append(d[i:i + k].decode()); i += k
        return out, i
    def count():
        """The scores the client was told: who, in what, how many."""
        return [(*w, rvi(d, i)[0]) for d in user.got(113) for w, i in [words(d, 0, 2)]]
    slots = [(d[0], words(d, 1, 1)[0][0]) for d in user.got(101)]
    op.run('scoreboard players add PlugOp arena.kills 2', 0.3); user.pump(0.3)
    expect({on.get('PlugOp'), on.get('PlugUser')} == {'arena.blue', 'arena.red'} and not wrong and (1, 'arena.kills') in slots
           and count()[-1:] == [('PlugOp', 'arena.kills', 2)] and ('PlugUser', 'arena.kills', 0) in count(), f'in two teams, with a count at the side of the screen ({on}, {like}, {slots}, {count()})')
    op.run('fill 0 64 0 6 65 6 air')
    r = list(op.run('match end', 0.2))
    to = [until(op, 1), until(user, 2)[1:]]; _, like, wrong = teams(user)
    gone = list(op.run('execute in arena:match-1 run seed'))
    won = 'Red' if on.get('PlugOp') == 'arena.red' else 'Blue'
    objectives = list(op.run('scoreboard objectives list')) + list(op.run('team list'))
    expect(any(f'{won} wins' in c for c in r) and to == [['minecraft:overworld']] * 2 and any('Unknown dimension' in c for c in gone) and 'arena' not in ''.join(objectives)
           and not like and not wrong, f'/match end says who won, and nothing is left of it ({r}, {to}, {gone}, {objectives}, {like}, {wrong})')
    op.run('arena', 1.5)
    same = [there('if block 3 65 3 chest'), there('if block 0 64 0 glass'), whose() == first]
    expect(all(same), f'and the arena is as it was ({same})')
    op.run('worldborder set 59999968'); op.run('kill @e[tag=mascot]'); op.run('execute in overworld run tp PlugOp 0.5 -60 0.5', 0.8); user.catch_up()

    # Whoever left the server in a world that is gone comes back at the world spawn.
    user.pk.clear(); user.run('arena', 0.2); until(user, 1)
    before = dimension('PlugUser')
    user.sock.close(); op.pump(0.5)
    op.run('arena new', 0.2); op.pump(1.5)
    user = join('PlugUser', out); EXTRA_JOINS += 1
    after = dimension('PlugUser')
    expect((before, after) == ('arena:arena', 'minecraft:overworld'), f'who left in the old arena comes back at the spawn ({before}, {after})')

    again = os.environ.get('FLINT_RESTART')
    if again:
        if dimension('PlugOp') != 'arena:arena': op.run('arena', 1.5)
        op.run('setblock 3 65 3 diamond_block'); op.run('tp PlugOp 5.5 65 5.5', 0.4)
        for b in (op, user): b.sock.close()
        import subprocess
        subprocess.run(again, shell=True, timeout=60, stdout=subprocess.DEVNULL)
        op = join('PlugOp', out); user = join('PlugUser', out); EXTRA_JOINS += 2
        op.pump(1.0)
        at = dimension('PlugOp'); kept = [there('if block 3 65 3 diamond_block'), there('if block 0 64 0 glass')]
        expect(at == 'arena:arena' and near(op, 5.5, 65, 5.5) and all(kept), f'the arena and who is in it are still there after a restart ({at}, {op.pos}, {kept})')
    op.run('execute in overworld run tp PlugOp 0.5 -60 0.5', 1.0)
    op.run('effect clear PlugOp')   # (/wild lets one fall slowly)
    return op, user

def marks(bot, ids):
    """What a client was told of marks on its locator bar, but not of players: + a new one with its
    look, > one that moved, - one that is gone, each with its number in `ids`."""
    out, players = [], [uuid.UUID(offline_uuid(n)).bytes for n in ('PlugOp', 'PlugUser')]
    for d in bot.got(142):
        op, i = rvi(d, 0)
        who, i = d[i + 1:i + 17], i + 17
        if who in players: continue
        if who not in ids: ids.append(who)
        n, i = rvi(d, i)
        style, i = d[i:i + n].decode(), i + n
        color, i = (d[i + 1:i + 4].hex(), i + 4) if d[i] else (None, i + 1)
        kind, i = rvi(d, i); at = []
        while kind == 1 and i < len(d):
            v, i = rvi(d, i); at.append(v)
        out.append({0: ('+', ids.index(who), at, style, color), 1: ('-', ids.index(who)), 2: ('>', ids.index(who), at)}[op])
    return out

def scout(op, user):
    """The scout plugin: the nearest places with a flag that leads there, marks that go along with
    others, what the game counts, a camp, and a world border that one player has for themself."""
    INITIALIZE_BORDER, CHUNKS_BIOMES = 45, 14
    fy, x, z = -60, 340, 340
    there = 'tp %s %d.5 %d %d.5 0 0'
    op.run('gamemode creative'); op.run(f'fill {x - 9} {fy} {z - 9} {x + 9} {fy + 4} {z + 9} minecraft:air')
    op.run(there % ('PlugOp', x, fy, z), 1.0); op.run(there % ('PlugUser', x, fy, z), 1.0); user.pump(0.5)
    op.run('clear')

    plain = lambda lines: [re.sub('§.', '', l) for l in lines]
    # The search runs beside the game: the answer comes a moment after the command's own.
    def find(kind, what, secs=20.0):
        op.run(f'find {kind} {what}', 0.1)
        wait(op, ' blocks to the ', secs) if not any('no ' in c for c in op.chat) else None
        return plain(op.chat)
    r = find('biome', 'minecraft:plains')
    expect(r == ['Looking for minecraft:plains...', f'minecraft:plains is 0 blocks to the east, at {x} {z}'], f'a plugin looks for the nearest biome ({r})')
    said = ' '.join(op.run('locate structure #minecraft:village', 3.0))
    at = re.search(r'\[?(-?\d+), ~, (-?\d+)', said)
    r = find('structure', '#minecraft:village')
    expect(bool(at) and len(r) == 2 and r[1].startswith('minecraft:village_') and r[1].endswith(f'at {at[1]} {at[2]}'), f'and the nearest structure, which is the one /locate finds ({r}, {said})')
    op.pump(0.2); ids = []; flag, points = marks(op, ids), compass(op)
    expect(flag == [('+', 0, [int(at[1]), fy, int(at[2])], 'scout:flag', 'ff5555')], f'a flag on the locator bar leads there ({flag})')
    expect(points == [('minecraft:overworld', int(at[1]), fy, int(at[2]))], f'and so does a compass ({points})')
    op.pk.clear(); r = plain(op.run('find off', 0.3)); flag, points = marks(op, ids), compass(op)
    expect(r == ['The flag is gone'] and flag == [('-', 0)] and len(points) == 1 and points[0][1:] != (int(at[1]), fy, int(at[2])), f'until it is taken away ({r}, {flag}, {points})')
    # The nearest village, seen from in it.
    op.run(f'tp PlugOp {at[1]} {fy} {at[2]}', 3.0); r = plain(op.run('around'))
    expect(len(r) == 1 and re.match(r'You are in minecraft:village_\w+, \d+ by \d+ blocks, in one of its houses or rooms$', r[0]), f'a plugin knows what the land was made with ({r})')
    op.run(there % ('PlugOp', x, fy, z), 1.0); r = plain(op.run('around'))
    expect(r == ['Nothing was built here when the world was made'], f'and where it was made with nothing ({r})')
    op.run('find biome minecraft:plains', 0.1); wait(op, 'You are there', 0.3); op.pump(1.5); flag = marks(op, ids)
    expect(flag == [('+', 0, [x, fy, z], 'scout:flag', 'ff5555'), ('-', 0)] or flag == [('+', 1, [x, fy, z], 'scout:flag', 'ff5555'), ('-', 1)], f'or one is there ({flag})')
    op.run(f'tp PlugUser {x + 5} {fy} {z}', 0.5); ids = []
    r = plain(op.run('follow PlugUser', 0.3)); one = marks(op, ids)
    op.pk.clear(); op.run(f'tp PlugUser {x + 5} {fy + 2} {z + 3}', 0.3); two = marks(op, ids)
    op.run('execute in the_nether run tp PlugUser 0 100 0', 1.0); user.pump(1.0); three = marks(op, ids)
    op.run(there % ('PlugUser', x, fy, z), 1.0); user.pump(1.0); four = marks(op, ids)
    op.run('follow', 0.3); five = marks(op, ids)
    expect(r == ['The locator bar shows where PlugUser is'] and one == [('+', 0, [x + 5, fy, z], 'default', '55ffff')] and two and two[-1] == ('>', 0, [x + 5, fy + 2, z + 3]),
           f'a mark goes along with somebody ({r}, {one}, {two})')
    expect(three[-1:] == [('-', 0)] and four[:1] and four[0][0] == '+' and four[0][3:] == ('default', '55ffff') and five == [('-', 0)], f'and is not there while they are in another dimension ({three}, {four}, {five})')
    r = plain(op.run('find structure minecraft:cheese')) + plain(op.run('find biome #minecraft:cheese'))
    expect(r == ['there is no structure minecraft:cheese', 'there is no tag #minecraft:cheese'], f'what is not there cannot be looked for ({r})')

    # What the game counts.
    op.run('advancement revoke PlugOp everything'); op.run('advancement grant PlugOp only minecraft:story/root')
    r = plain(op.run('record', 1.0))
    counted = re.match(r'(\d+) blocks mined, (\d+) mobs killed, (\d+) blocks walked$', r[0]) if r else None
    expect(counted and len(r) == 2 and re.match(r'1 of 1\d\d advancements; next: Stone Age$', r[1]), f'a plugin reads statistics and advancements ({r})')

    # A camp: another biome, things from a loot table, and the place one comes back to.
    op.pk.clear(); user.pk.clear()
    r = plain(op.run('camp', 1.0)); user.pump(0.3)
    unpacked = [int(m[1]) for m in (re.match(r'You unpack (\d+) things', l) for l in r) if m]
    expect('This is your camp: you come back here' in r and 'The land round it is a cherry grove now' in r and len(unpacked) == 1 and unpacked[0] > 0, f'/camp says what it does ({r})')
    expect(op.got(CHUNKS_BIOMES) and user.got(CHUNKS_BIOMES) and passed(op, f'if biome {x + 8} {fy} {z - 8} minecraft:cherry_grove') and passed(op, f'unless biome {x + 9} {fy} {z} minecraft:cherry_grove'),
           'the land round it is another biome, for whoever is near')
    have = number(op.run('clear PlugOp * 0'))
    expect(have >= unpacked[0] > 0, f'what a village chest holds is in the inventory ({have}, {unpacked})')
    r = plain(op.run('camp', 0.8))
    expect(not any('unpack' in l or 'cherry' in l for l in r), f'but only once ({r})')
    op.run(f'tp PlugOp {x + 60} {fy} {z}', 0.8)
    op.run('kill PlugOp', 0.5); op.send(12, vi(0)); op.pump(1.5)
    expect(op.pos and all(abs(a - b) < 0.2 for a, b in zip(op.pos, (x + 0.5, fy, z + 0.5))), f'who dies comes back to the camp ({op.pos})')
    op.run('spawnpoint PlugOp 0 -60 0')

    # A border of one's own.
    borders = lambda bot: [struct.unpack('>dddd', d[:32]) for d in bot.got(INITIALIZE_BORDER)]
    op.run(there % ('PlugOp', x, fy, z), 0.6); op.pk.clear(); user.pk.clear()
    r = list(op.run('ring 20 1', 0.3)); user.pump(0.2)
    mine, theirs = borders(op), borders(user)
    expect(mine == [(x + 0.5, z + 0.5, 20.0, 4.0)] and not theirs, f'/ring gives one player a border that closes in ({r}, {mine}, {theirs})')
    op.pump(1.2)
    # (Who is in creative mode is believed, as on vanilla: the game itself stops them.)
    op.run('gamemode survival'); op.run('gamemode survival PlugUser')
    op.move(x + 1.5, fy, z + 0.5); op.pump(0.3)
    inside = op.pos[0]
    op.move(x + 6.5, fy, z + 0.5); op.pump(0.5)
    user.move(x + 1.5, fy, z + 0.5); user.pump(0.3); user.move(x + 6.5, fy, z + 0.5); user.pump(0.5)
    where = [re.search(r'\[(-?[\d.]+)d', ' '.join(op.run(f'data get entity {n} Pos'))) for n in ('PlugOp', 'PlugUser')]
    where = [float(m[1]) for m in where if m]
    expect(inside == x + 1.5 and len(where) == 2 and where[0] < x + 3.2 and where[1] == x + 6.5, f'they cannot walk out of it, and others walk about ({inside}, {where})')
    op.run('gamemode creative'); op.run('gamemode creative PlugUser')
    op.run('item replace entity PlugOp hotbar.0 with minecraft:stone 8'); op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    for dx in (1, 4): op.use_on(x + dx, fy - 1, z + 1, 1); op.pump(0.4)
    built = [passed(op, f'if block {x + dx} {fy} {z + 1} minecraft:stone') for dx in (1, 4)]
    expect(built == [True, False], f'and build inside only ({built})')
    op.pk.clear()
    r = list(op.run('ring off', 0.5))
    expect(r == ['The ring is gone'] and len(borders(op)) == 1 and borders(op)[0][2] > 1e7, f'/ring off gives them the world\'s again ({r}, {borders(op)})')
    op.move(x + 6.5, fy, z + 0.5); op.pump(0.4)
    expect(op.pos[0] == x + 6.5, f'and they walk on ({op.pos})')
    op.run('clear'); op.run('advancement revoke PlugOp everything')
    op.run(f'fill {x - 9} {fy} {z - 9} {x + 9} {fy + 4} {z + 9} minecraft:air'); user.run('spawn', 0.2); op.run('spawn', 0.2)

def duel(op, user, out):
    """The duel plugin's greatsword: blows of its own, which a client with the companion mod is told
    by their numbers and any other sees as movements it knows."""
    global EXTRA_JOINS
    CUSTOM_PAYLOAD, SWING_ANIMATION, PLAYER_INPUT, SHIFT = 25, 124, 43, 32
    BACKSLASH, BOW, GUARD, SLASH, WHIRL = range(5)
    fy, x, z = -60, 380, 380
    op.run('gamemode creative'); op.run(f'fill {x - 6} {fy} {z - 6} {x + 6} {fy + 4} {z + 6} minecraft:air')
    op.run(f'tp PlugOp {x}.5 {fy} {z}.5 0 -20', 0.6); op.run(f'tp PlugUser {x + 2}.5 {fy} {z + 3}.5', 0.6); user.pump(0.4)
    mod = Bot('PlugMod2', f'{out}/PlugMod2', mod=True)
    for _ in range(80):
        mod.pump(0.05)
        if mod.pos and mod.id: break
    EXTRA_JOINS += 1 if mod.id else 0
    op.run(f'tp PlugMod2 {x - 2}.5 {fy} {z + 3}.5', 0.6); mod.pump(0.6)
    expect(mod.moves == 5 and op.moves == 5, f'the animations for players are sent while joining ({mod.moves}, {op.moves})')
    def played(bot):
        """Which animations the mod was told PlugOp begins, -1 for the end of one."""
        out = []
        for d in bot.got(CUSTOM_PAYLOAD):
            n, j = rvi(d, 0)
            if d[j:j+n] != b'flint:animate': continue
            who, j = rvi(d, j + n); what, j = rvi(d, j)
            if who == op.id: out.append(what if what < 1 << 31 else what - (1 << 32))
        return out
    def swings(bot): return [(k, t) for who, _, k, t in ([*varints(d, 4)] for d in bot.got(SWING_ANIMATION)) if who == op.id]
    def spins(bot): return [d[-2] for d in bot.got(SET_ENTITY_DATA) if d == vi(op.id) + b'\x08\x00' + d[-2:] and d[-1] == 0xff]
    def varints(d, n):
        j = 0
        for _ in range(n):
            v, j = rvi(d, j); yield v
    def clear(): [b.pk.clear() for b in (op, user, mod)]
    def see(secs): op.pump(secs / 3); user.pump(secs / 3); mod.pump(secs / 3)
    op.run('clear'); r = op.run('duel sword', 0.4); op.send(54, struct.pack('>h', 0)); see(0.9)

    # Three blows, each when the sword is ready again (17 ticks).
    clear()
    for _ in range(3): op.send(46, b''); see(1.05)
    see(0.6)
    expect(played(mod) == [SLASH, -1, BACKSLASH, -1, WHIRL, -1], f'blows with the greatsword follow each other for a client with the mod ({r}, {played(mod)})')
    seen = swings(user)
    expect(seen.count((1, 10)) >= 5 and set(seen) == {(1, 10)} and spins(user) == [4, 0] and not played(user), f'any other sees the game\'s blows, and a spin ({seen}, {spins(user)})')
    expect(spins(op) == [] and not played(op), f'but nobody spins for themself ({spins(op)})')

    # Whoever comes back into view sees the next one too.
    for _ in range(3): op.send(46, b''); see(1.0)
    op.run(f'tp PlugUser {x + 900} {fy} {z}', 0.3); see(1.2); op.run(f'tp PlugUser {x + 2}.5 {fy} {z + 3}.5', 0.3); see(1.2); clear()
    for _ in range(3): op.send(46, b''); see(1.05)
    see(0.6)
    expect(spins(user) == [4, 0], f'also after being away ({spins(user)}, {played(mod)})')

    # A stance that lasts as long as one sneaks.
    clear(); op.send(PLAYER_INPUT, bytes([SHIFT])); see(1.5); down = played(mod); op.send(PLAYER_INPUT, bytes([0])); see(0.6)
    expect(down == [GUARD] and played(mod) == [GUARD, -1], f'who sneaks with it stands on guard until they get up ({down}, {played(mod)})')
    clear(); op.run('duel bow', 0.3); see(2.0)
    expect(played(mod) == [BOW, -1], f'/duel bow bows ({played(mod)})')
    mod.sock.close(); Bot.online.remove(mod)
    op.run('clear'); op.run('spawn', 0.2); user.run('spawn', 0.2)

def market(op, user):
    """The market plugin: a trade screen with nobody behind it, coins of its own that villagers
    take too, and stalls from a template."""
    MERCHANT_OFFERS, SELECT_TRADE, BLOCK_UPDATE, SECTION = 54, 52, 9, 87
    fy, x, z = -60, 440, 440
    op.run('gamerule spawn_mobs false'); op.run('kill @e[type=slime]')   # (one has killed PlugOp here)
    op.run('gamemode survival'); op.run('clear'); user.run('clear')
    op.run(f'tp PlugOp {x}.5 {fy} {z}.5 0 20', 0.8); op.run(f'tp PlugUser {x - 3}.5 {fy} {z}.5', 0.6); user.pump(0.6)
    op.run(f'fill {x - 8} {fy} {z - 8} {x + 24} {fy + 6} {z + 12} minecraft:air')
    def shown(bot):
        """(window, number of offers) for each time offers came."""
        return [(w, rvi(d, j)[0]) for d in bot.got(MERCHANT_OFFERS) for w, j in [rvi(d, 0)]]
    op.run('give PlugOp minecraft:emerald 9'); op.run('give PlugOp minecraft:stick 5')
    op.run('market', 0.6); first = shown(op)
    expect(len(first) == 1 and first[0] == (op.window, 3), f'/market opens a trade screen with three offers ({first}, {op.window})')
    # The payment goes in, and every coin there is comes out.
    op.send(SELECT_TRADE, vi(0)); op.pump(0.3); op.click(2, 0, 1); op.pump(0.4)
    coins = list(op.run('data get entity @s Inventory', 0.4))
    expect(any('market:coin' in t and 'count: 36' in t for t in coins) and not any('minecraft:emerald"' in t for t in coins), f'emeralds become coins ({coins})')
    user.pk.clear(); user.run('market', 0.6); theirs = shown(user)
    op.send(SELECT_TRADE, vi(2)); op.pump(0.3); user.pk.clear(); user.chat.clear(); op.chat.clear()
    op.click(2, 0, 1); op.pump(0.6); user.pump(0.5)
    sold = [t for t in user.chat if "market's swords" in t]
    expect(len(theirs) == 1 and len(shown(user)) == 2 and sold == ["PlugOp bought one of the market's swords"] * 2, f'who else looks at them is told what is sold ({theirs}, {shown(user)}, {sold})')
    op.send(SELECT_TRADE, vi(1)); op.pump(0.3); op.close(); op.pump(0.3)
    left = list(op.run('data get entity @s Inventory', 0.4))
    expect(any('Market Sword' in t and 'count: 12' in t and 'market:coin' in t for t in left), f'and what lies there goes back to them ({left})')
    user.close(); user.run('market', 0.5); again = shown(user); user.close()
    r = list(op.run('market restock'))
    expect(len(again) == 1 and any('New swords are here' in t for t in r), f'/market restock ({again}, {r})')

    # A farmer who takes the coins.
    op.run(f'summon minecraft:villager {x}.5 {fy} {z + 2}.5 {{NoAI:1b,PersistenceRequired:1b,Tags:["market"],Xp:1,VillagerData:{{profession:"minecraft:farmer",level:1,type:"minecraft:plains"}}}}', 0.5)
    r = list(op.run('market clerk')); twice = list(op.run('market clerk'))
    m = re.search(r'\((\d+) offers\)', ' '.join(r))
    expect(m and int(m[1]) >= 2 and any('already' in t for t in twice), f'a villager learns to take the coins ({r}, {twice})')
    r = list(op.run('data get entity @e[tag=market,limit=1] Offers.Recipes[0]', 0.4))
    expect(any('market:coin' in t and 'minecraft:emerald' in t and 'maxUses: 8' in t for t in r), f'and keeps that offer ({r})')
    op.run('kill @e[tag=market]', 0.3); op.run('kill @e[type=item]', 0.2)

    # Somebody to sell it: a person with a skin out of the pack, who waves, trades and walks.
    MANNEQUIN, HER = 86, '@e[type=mannequin,limit=1,sort=nearest]'
    status, body, _ = http(op.pack['url']) if op.pack else (0, b'', {})
    try: skin = zipfile.ZipFile(io.BytesIO(body)).read('assets/market/textures/skin/keeper.png')
    except (zipfile.BadZipFile, KeyError): skin = b''
    expect(skin[:4] == b'\x89PNG' and struct.unpack('>II', skin[16:24]) == (64, 64), f"the Java pack holds the keeper's skin ({len(skin)} bytes)")
    [b.pk.clear() for b in (op, user)]
    r = list(op.run('market keeper', 0.8)); user.pump(0.4)
    came = [rvi(d, 0)[0] for d in user.got(1) if rvi(d, rvi(d, 0)[1] + 16)[0] == MANNEQUIN]
    eid = came[0] if came else -1
    told = [d for p, d in user.pk if b'market:skin/keeper' in d and rvi(d, 0)[0] == eid]
    expect(len(came) == 1 and told and b'Otto' in told[0] and b'Click to trade' in told[0], f'/market keeper: somebody with that skin, a name and a line under it ({r}, {came}, {len(told)})')
    [b.pk.clear() for b in (op, user)]
    op.send(26, vi(eid) + vi(0) + b'\0' + b'\0'); op.pump(0.6); user.pump(0.3)
    waves = [d for d in user.got(124) if rvi(d, 0)[0] == eid]
    expect(len(shown(op)) == 1 and len(waves) == 1, f'a click on them opens the trade screen, and they wave ({shown(op)}, {len(waves)})')
    op.close(); op.pump(0.2); op.chat.clear()
    op.send(1, vi(eid)); op.pump(0.5)
    expect(any('Hands off' in t for t in op.chat) and passed(op, f'if entity {HER}'), f'a blow does them no harm, and they mind it ({op.chat})')
    op.run(f'tp PlugOp {x + 9}.5 {fy} {z}.5 90 0', 0.5)
    r = list(op.run('market call'))
    for _ in range(12):
        if passed(op, 'if entity @e[type=mannequin,distance=..1.5]'): break
        op.pump(0.4)
    expect(any('1 on the way' in t for t in r) and passed(op, 'if entity @e[type=mannequin,distance=..1.5]'), f'/market call: they walk to the player ({r})')
    op.pk.clear(); r = list(op.run('market keeper Notch', 0.6))
    named = [d for p, d in op.pk if b'Notch' in d and b'skin/keeper' not in d and b'Click to trade' in d]
    r2 = list(op.run('market close'))
    expect(named and any('2 went home' in t for t in r2) and passed(op, 'unless entity @e[type=mannequin]'), f'one with the skin of a player, and both go home ({r}, {len(named)}, {r2})')
    op.run(f'tp PlugOp {x}.5 {fy} {z}.5 0 20', 0.4)

    # A stall: saved, shown to one player, built a quarter round, and in ruins.
    op.run('gamemode creative')
    op.run(f'fill {x - 2} {fy} {z + 2} {x + 2} {fy} {z + 6} minecraft:oak_planks'); op.run(f'setblock {x + 2} {fy + 1} {z + 2} minecraft:gold_block')
    op.run(f'summon minecraft:armor_stand {x}.5 {fy + 1} {z + 4}.5 {{NoGravity:1b}}', 0.3)
    r = list(op.run('market save')); far = x + 16
    op.run(f'tp PlugOp {far}.5 {fy} {z}.5 0 20', 0.8); op.run(f'tp PlugUser {far - 3}.5 {fy} {z}.5', 0.6); user.pump(0.8)
    # Turned to the right, its corner stays and it reaches west: gold five to the south.
    gold = (far - 2, fy + 1, z + 6); test = 'if block %d %d %d minecraft:gold_block' % gold
    [b.pk.clear() for b in (op, user)]; [b.events.clear() for b in (op, user)]
    show = list(op.run('market show right', 0.6)); user.pump(0.3)
    # (Not counting the ground, where grass may turn to dirt meanwhile.)
    def above(bot):
        ys = [javabot.unpos(struct.unpack('>q', d[:8])[0])[1] for d in bot.got(BLOCK_UPDATE)]
        for d in bot.got(SECTION):
            sy = struct.unpack('>q', d[:8])[0] & 0xfffff; sy -= (sy & 0x80000) << 1
            n, i = rvi(d, 8)
            for _ in range(n):
                v, i = rvi(d, i); ys.append(sy * 16 + (v & 15))
        return sum(y >= fy for y in ys)
    told = [above(b) for b in (op, user)]
    expect(any('That is what a stall' in t for t in r) and told[0] > 0 and told[1] == 0 and not passed(op, test), f'/market show is for one player only ({r}, {show}, {told})')
    r = list(op.run('market build right', 0.6))
    expect(passed(op, test) and passed(op, f'if entity @e[type=armor_stand,x={far - 4},y={fy + 1},z={z + 4},distance=..1.5]'), f'/market build puts it up, who lives in it included ({r})')
    r = list(op.run('market build ruin', 0.6))
    n = re.search(r'\d+', ' '.join(op.run(f'fill {far - 2} {fy} {z + 2} {far + 2} {fy} {z + 6} minecraft:stone replace minecraft:oak_planks', 0.4)))
    expect(n and 0 < int(n[0]) < 25, f'a ruin has only some of it ({r}, {n and n[0]})')
    op.run('kill @e[type=armor_stand]', 0.2)
    op.run(f'fill {far - 8} {fy} {z - 8} {far + 8} {fy + 6} {z + 12} minecraft:air')
    r = list(op.run('market garden', 0.8))
    expect(any('A tree for the market' in t for t in r) and passed(op, f'if block {far} {fy} {z} minecraft:cherry_log'), f'/market garden lets a cherry tree grow ({r})')
    op.run(f'fill {far - 8} {fy} {z - 8} {far + 8} {fy + 14} {z + 12} minecraft:air'); op.run('kill @e[type=item]', 0.2)
    op.run('clear'); op.run('gamerule spawn_mobs true'); op.run('spawn', 0.2); user.run('spawn', 0.2)

def hunt(op, user, out):
    """The hunt plugin's gold, which only the player who looks for it is shown, and their words."""
    fy, x, z = -60, 300, 300
    gold = [(x, fy, z + 4), (x + 4, fy, z + 1), (x + 3, fy, z - 4), (x - 3, fy, z - 4), (x - 4, fy, z + 1)]
    there = 'tp @s %d.5 %d %d.5 0 0' % (x, fy, z)
    def said(bot): return {p: updates(bot, p) for p in gold if updates(bot, p)}
    def clear(): op.events.clear(); user.events.clear(); op.pk.clear(); user.pk.clear()
    def words(bot):
        """(the text displays that came, the words they were given)."""
        came = [rvi(d, 0)[0] for d in bot.got(1) if rvi(d, rvi(d, 0)[1] + 16)[0] == TEXT_DISPLAY]
        read = [m.decode() for d in bot.got(SET_ENTITY_DATA) for m in re.findall(rb'\d blocks? of gold to find', d)]
        return came, read
    op.run(there, 1.0); user.run('spawn', 0.2)
    op.run('tp PlugUser %d.5 %d %d.5' % (x, fy, z + 1), 1.0); user.pump(1.0)
    op.run('clear'); op.run('give PlugOp minecraft:stone 4')
    clear()
    op.run(f'setblock {x} {fy} {z + 8} minecraft:gold_block'); looks = updates(op, (x, fy, z + 8))[-1]
    op.run(f'setblock {x} {fy} {z + 8} minecraft:light[level=10]'); lamp = updates(op, (x, fy, z + 8))[-1]
    op.run(f'setblock {x} {fy} {z + 8} minecraft:light[level=9]'); darker = updates(op, (x, fy, z + 8))[-1]; op.run(f'setblock {x} {fy} {z + 8} minecraft:air'); user.pump(0.3)
    air = updates(op, (x, fy, z + 8))[-1]
    def lights(bot): return [updates(bot, (gx, gy + 1, gz)) for gx, gy, gz in gold]
    clear()
    r = list(op.run('hunt', 0.8)); user.pump(0.3)
    mine, theirs, (came, read), others = said(op), said(user), words(op), words(user)
    expect(mine == {p: [looks] for p in gold} and not theirs and passed(op, f'if block {x} {fy} {z + 4} minecraft:air'), f'/hunt shows a player blocks that nobody else sees ({r}, {mine}, {theirs})')
    expect(lights(op) == [[lamp]] * 5 and lights(user) == [[]] * 5, f'with a light over each ({lights(op)}, {lights(user)}, {lamp})')
    expect(len(came) == 1 and set(read) == {'5 blocks of gold to find'} and others == ([], []), f'and words that only they can read ({came}, {read}, {others})')

    # Whatever becomes of the real block: this player sees gold, the other one what is there.
    clear()
    op.run(f'setblock {x + 4} {fy} {z + 1} minecraft:oak_planks'); user.pump(0.3)
    planks = said(user).get(gold[1])
    expect(said(op) == {gold[1]: [looks]} and planks and planks[0] != looks, f'a real block set there is shown to the others only ({said(op)}, {said(user)})')
    # They go away, to where the client forgets it all, and to another dimension.
    op.run('tp PlugOp 2300 100 2300', 1.5); clear()
    op.run(there, 2.0)
    far, (came, read), lit = said(op), words(op), lights(op)
    op.run('execute in minecraft:the_nether run tp PlugOp 0 200 0', 1.5); clear()
    op.run('execute in minecraft:overworld run ' + there.replace('@s', 'PlugOp'), 2.0)
    back = said(op)
    expect(all(m.get(p, [None])[-1] == looks for m in (far, back) for p in gold) and len(came) == 1 and read[-1:] == ['5 blocks of gold to find'],
           f'it is all still there for who comes back ({far}, {back}, {came}, {read})')
    # (The client lays the light of a chunk over what it made of the lights in it, some frames later.)
    expect(all(l[:3] == [lamp, darker, lamp] and set(l) == {lamp, darker} for l in lit), f'and the lights are told of again after the light of their chunk ({lit}, {lamp}, {darker})')

    # Found with either button, and nothing in the world changes.
    clear()
    op.dig(*gold[0]); op.pump(0.5)
    hit, (_, read) = said(op), words(op)
    expect(hit.get(gold[0], [looks])[-1] != looks and read[-1:] == ['4 blocks of gold to find'] and passed(op, f'if block {x} {fy - 1} {z + 4} minecraft:grass_block'),
           f'a hit finds one, and the ground under it is whole ({hit}, {read})')
    lit = lights(op)
    expect(lit[0][-1:] == [air] and all(set(l) <= {lamp, darker} for l in lit[1:]), f'its light goes out, and the others stay ({lit}, {air})')
    clear()
    op.dig(*gold[1]); op.pump(0.5)
    expect(said(op).get(gold[1]) and said(op)[gold[1]][-1] == planks[0] and passed(op, f'if block {x + 4} {fy} {z + 1} minecraft:oak_planks'),
           f'under another there is the real block, whole ({said(op)}, {planks})')
    clear()
    op.use_on(*gold[2], 1); op.pump(0.5)
    expect(said(op).get(gold[2], [looks])[-1] != looks and passed(op, f'if block {x + 3} {fy + 1} {z - 4} minecraft:air') and holds(op, 'minecraft:stone') == 4,
           f'the other button finds one too, and no block is put against it ({said(op)})')
    clear()
    op.dig(*gold[3]); op.pump(0.3); one = words(op)[1]; op.chat.clear()
    op.dig(*gold[4]); op.pump(0.6)
    done, gone = list(op.chat), [d for d in op.got(REMOVE_ENTITIES)]
    expect(one[-1:] == ['1 block of gold to find'] and any('You have found all the gold!' in c for c in done) and gone and holds(op, 'minecraft:gold_ingot') == 1,
           f'who has found all is told so and gets gold, and the words go ({one}, {done}, {len(gone)})')
    r = list(op.run('hunt stop'))
    op.run(f'setblock {x + 4} {fy} {z + 1} minecraft:air')
    op.run('hunt'); clear()
    r += op.run('hunt stop', 0.6)
    ended = said(op)
    expect(r == ['You are not looking for anything', 'The hunt is over'] and sorted(ended) == sorted(gold) and all(v[-1] != looks for v in ended.values()) and op.got(REMOVE_ENTITIES),
           f'/hunt stop shows the real blocks again ({r}, {ended})')
    op.run('clear'); user.pump(0.2)

def fortune(op, user):
    """The example written in JavaScript: an item with a recipe, a command with its completion, a
    form the plugin waits for, its database, its store, and a paper that is read a second later."""
    ate = lambda: next((int(m[1]) for l in op.run('fortune eaters') for m in [re.search(r'PlugOp§r ate (\d+)', l)] if m), 0)
    before = ate()
    op.run('gamemode survival'); op.run('clear')
    op.run('fortune', 0.6)
    at = next((k for k in range(36, 45) if item_at(op, 0, k)[2].get('custom_data', {}).get('flint:item') == 'fortune:cookie'), None)
    expect(at is not None and item_at(op, 0, at)[1] == 4, f'a plugin in JavaScript hands out its own item ({at})')
    if at is None: return
    op.send(54, struct.pack('>h', at - 36)); op.pump(0.2)
    op.chat.clear(); op.use_item(0, 0); op.pump(1.1)
    early, left = [l for l in op.chat if l.startswith('§o')], item_at(op, 0, at)[1]
    op.pump(1.4)
    late = [l for l in op.chat if l.startswith('§o')]
    expect(left == 3 and not early and len(late) == 1 and re.match(r'§o".+"$', late[0]), f'whoever eats it reads their fortune a second later ({left}, {early}, {late})')
    after = ate()
    expect(after == before + 1, f'its database counts who ate how many ({before}, {after})')
    r = user.run('fortune', 0.5)
    expect(any('Bake them' in l for l in r), f'and it knows who may not have them for nothing ({r})')
    r = op.run('fortune nonsense')
    expect(any('/fortune [write|eaters]' in l for l in r), f'a command it does not know shows how it is used ({r})')

    # A form, and what the plugin does once it is answered.
    def ask():
        op.run('fortune write', 0.6)
        d = dialog(op) or {}
        return d, (d.get('actions') or [{}])[0].get('action', {}).get('additions', {}).get('form', -1)
    d, form = ask()
    r = press(op, {'form': form, 'f0': 'You will pass this test.', 'f1': True})
    expect(d.get('title') == 'A new fortune' and [i.get('type') for i in d.get('inputs', [])] == ['minecraft:text', 'minecraft:boolean'] and r == ['§6Somebody will find it in a cookie.'],
           f'it waits for the answer to a form ({d}, {r})')
    d, form = ask()
    r = press(op, {'form': form, 'closed': True})
    expect(r == ['§7The paper stays empty.'], f'also for the one that is closed ({r})')
    r = op.run('recipe give PlugOp fortune:cookie')
    expect(any('Unlocked 1' in l or 'No new recipes' in l for l in r), f'its item has a recipe ({r})')
    op.run('plugins reload', 1.5)
    again = ate()
    expect(again == after, f'and it is all there after a reload ({again})')
    op.run('gamemode creative'); op.run('clear')

def quiz(op, user):
    """The example written in Python: questions in the chat, whose answers it waits for, an item of
    its own to win, a job on another core, a form, its database and its store."""
    user.send(12, vi(0)); user.pump(0.5)
    texts = os.path.join(os.path.dirname(__file__), '../plugin-sdk/python/examples/quiz/questions.txt')
    known = {q: a for q, *a in ([part.strip() for part in line.split('|')] for line in open(texts))}
    known['Who asks here?'] = ['a robot', 'robot']
    def score(name): return next((int(m[1]) for l in op.run('quiz top') for m in [re.search(name + r'§r knew (\d+)', l)] if m), 0)
    def question(): return next((l[8:] for l in op.chat if l.startswith('§eQuiz: ')), None)
    before = score('PlugUser'), score('PlugOp')
    op.run('clear PlugUser quiz:trophy'); op.run('clear PlugOp quiz:trophy')
    op.run('quiz', 0.5)
    asked = question()
    expect(asked in known, f'a plugin in Python asks everybody ({asked})')
    if asked not in known: return
    again = list(op.run('quiz', 0.4))
    user.say('no idea, really'); user.pump(0.3); op.pump(0.3)
    early = [l for l in op.chat if 'knew' in l]
    user.say(f' {known[asked][-1].upper()} '); user.pump(0.4); op.pump(0.3)
    late = [l for l in op.chat if 'knew' in l]
    expect(again == ['§cOne question at a time.'] and not early and late == [f'§6PlugUser§r knew it: {known[asked][0]}'],
           f'it hears the right answer in the chat, and one question at a time ({again}, {early}, {late})')
    won = list(op.run('clear PlugUser quiz:trophy 0'))
    expect(any('Found 1 matching' in l for l in won) and score('PlugUser') == before[0] + 1, f'whoever knew it has a trophy and a point ({won}, {before}, {score("PlugUser")})')
    r = list(op.run('quiz nonsense'))
    expect(r == ['Incorrect argument for command', 'quiz nonsense<--[HERE]'], f'its command takes only the words it has ({r})')

    # A tower to guess at: a job on another core looks for it.
    x, z = int(op.pos[0]) + 40, int(op.pos[2]) - 30
    op.run(f'setblock {x} 251 {z} gold_block', 0.3)
    op.run('quiz land', 1.0)
    asked = question() or ''
    user.say('240'); op.say('255'); user.say('251'); op.say('or 250'); op.pump(0.5)
    early = [l for l in op.chat if 'closest' in l]
    for _ in range(20): op.pump(1.0); user.pump(0.1)
    late = [l for l in op.chat if 'closest' in l]
    op.run(f'setblock {x} 251 {z} air', 0.3)
    expect('around PlugOp?' in asked and not early and late == ['§6PlugOp§r came closest with 255: it is 251'] and score('PlugOp') == before[1] + 1,
           f'a job finds the highest place, and the closest guess wins when the time is up ({asked}, {early}, {late})')

    r = list(user.run('quiz add', 0.5))
    op.run('quiz add', 0.6)
    d = dialog(op) or {}
    form = (d.get('actions') or [{}])[0].get('action', {}).get('additions', {}).get('form', -1)
    said = press(op, {'form': form, 'f0': 'Who asks here?', 'f1': 'A robot, robot'})
    expect(d.get('title') == 'A new question' and [i.get('type') for i in d.get('inputs', [])] == ['minecraft:text'] * 2 and said == ['§aIt will be asked.'] and any('Only operators' in l for l in r),
           f'an operator writes a question on a form ({r}, {d}, {said})')
    was = score('PlugUser'), score('PlugOp')
    op.run('plugins reload', 2.0)
    now = score('PlugUser'), score('PlugOp')
    expect(was == now and was[0] > 0, f'and all is there after a reload ({was}, {now})')
    op.run('clear PlugUser quiz:trophy'); op.run('clear PlugOp quiz:trophy')

def graves(op, user):
    """What blocks, mobs and dying players leave behind, as the showcase and the graves plugin have it."""
    fy, x, z = -60, 360, 360
    there = 'tp %s %d.5 %d %d.5 0 0'
    def lies():
        """What lies on the ground."""
        found = [re.search(r'id: "([^"]+)"', l) and (re.search(r'id: "([^"]+)"', l)[1], int((re.search(r'count: (\d+)', l) or [0, 1])[1])) for l in op.run('execute as @e[type=item] run data get entity @s Item')]
        return sorted(f for f in found if f)
    def experience():
        """The operator's (levels, points on the way to the next)."""
        return tuple(int((re.findall(r'has (\d+) experience', ' '.join(op.run(f'experience query PlugOp {what}'))) or [-1])[0]) for what in ('levels', 'points'))
    def bars(bot, words): return [c for c in bot.chat if words in c]
    op.run('gamerule spawn_mobs false'); op.run('gamerule respawn_radius 0'); op.run('spawnpoint PlugOp 0 -60 0'); op.run('effect clear PlugOp')
    user.send(12, vi(0)); user.pump(0.5)   # (main() has had them killed)
    op.run(there % ('PlugOp', x, fy, z), 1.0); op.run(there % ('PlugUser', x, fy, z - 3), 0.8); user.pump(0.5)
    op.run('kill @e[type=!player]'); op.run('clear'); op.run('clear PlugUser')
    op.pump(1.0); op.run('kill @e[type=!player]')   # (a slime from a chunk that came in late would kill the operator, whose grave is then in the way)
    op.run('gamemode survival'); op.run('experience set PlugOp 0 levels'); op.run('experience set PlugOp 0 points')
    op.run('item replace entity PlugOp hotbar.0 with minecraft:diamond_pickaxe[enchantments={"minecraft:efficiency":5}]')
    op.run('item replace entity PlugOp hotbar.1 with minecraft:shears')

    # Blocks.
    def dug(block, slot, secs):
        at = (x + 3, fy, z)
        op.run('kill @e[type=item]'); op.run('setblock %d %d %d %s' % (*at, block))
        op.send(54, struct.pack('>h', slot)); op.pump(0.2)
        op.dig(*at); op.pump(secs)
        op.dig_seq += 1; op.send(41, vi(3) + javabot.pos_long(*at) + bytes([1]) + vi(op.dig_seq)); op.pump(0.5)
        gone = passed(op, 'if block %d %d %d minecraft:air' % at)
        return lies() if gone else 'still there'
    glass, iron, web, stone = dug('minecraft:glass', 0, 0.7), dug('minecraft:iron_ore', 0, 0.4), dug('minecraft:cobweb', 1, 0.7), dug('minecraft:stone', 0, 0.2)
    points = experience()
    expect(glass == [('minecraft:glass', 1)] and iron == [('minecraft:iron_ingot', 1)] and web == [] and stone == [('minecraft:cobblestone', 1)],
           f'a plugin decides what blocks drop: glass itself, iron ore an ingot, a cobweb nothing ({glass}, {iron}, {web}, {stone})')
    expect(points == (0, 1), f'and the experience that comes out ({points})')

    # Mobs.
    def left(kind, data, dx):
        op.run('kill @e[type=item]'); op.run(f'summon {kind} {x + dx}.5 {fy} {z + 4}.5 {data}')
        op.run(f'kill @e[type={kind}]', 0.6)
        return lies(), list(op.chat)
    held = 'equipment:{mainhand:{id:"minecraft:golden_hoe",count:1}},drop_chances:{mainhand:2.0f}'
    named, plain_one = left('zombie', '{NoAI:1b,CustomName:"Bob",%s}' % held, 0), left('zombie', '{NoAI:1b,%s}' % held, 0)
    expect(named[0] == [('minecraft:name_tag', 1)] and any('"Bob"' in l for l in named[1]) and ('minecraft:golden_hoe', 1) in plain_one[0] and ('minecraft:candle', 1) not in plain_one[0],
           f'a mob with a name leaves a tag with it, one without what it has ({named}, {plain_one[0]})')

    # Trees.
    def fed(sapling, dx):
        """What became of a sapling after a lot of bone meal, and what was said over the hotbar."""
        at = (x + dx, fy, z + 6)
        op.run('gamemode creative'); op.run('item replace entity PlugOp hotbar.2 with minecraft:bone_meal 64'); op.send(54, struct.pack('>h', 2)); op.pump(0.2)
        op.run('setblock %d %d %d minecraft:dirt' % (at[0], fy - 1, at[2])); op.run('setblock %d %d %d minecraft:%s[stage=1]' % (*at, sapling))
        op.chat.clear()
        for _ in range(24):
            op.use_on(*at, 1); op.pump(0.08)
        op.pump(0.3); said = list(op.chat)
        same = passed(op, 'if block %d %d %d minecraft:%s' % (*at, sapling))
        op.run(f'fill {x - 6} {fy} {z + 1} {x + 9} {fy + 14} {z + 12} minecraft:air'); op.run('kill @e[type=item]'); op.run('gamemode survival')
        return same, said
    birch = fed('birch_sapling', 2)
    oak = fed('oak_sapling', 2)
    expect(birch[0] and any('Atchoo' in c for c in birch[1]) and not oak[0], f'no birch grows, whatever one does ({birch}, {oak[0]})')

    # Something bound to its owner, and a grave for the rest.
    op.run('clear'); op.run('item replace entity PlugOp hotbar.3 with minecraft:diamond_sword'); op.send(54, struct.pack('>h', 3)); op.pump(0.2)
    poor = list(op.run('soulbound'))
    op.run('experience set PlugOp 5 levels'); op.run('experience set PlugOp 0 points'); op.pk.clear()
    r = list(op.run('soulbound')); sword = item_at(op, 0, 39)
    levels = experience()
    expect(any('A bond takes 3 levels' in l for l in poor) and any('Not even death will part you' in l for l in r) and 'Soulbound' in str(sword[2].get('lore')) and levels == (2, 0),
           f'/soulbound binds the item in the hand, for three levels ({poor}, {r}, {sword}, {levels})')
    op.run('give PlugOp minecraft:dirt 64'); op.run('give PlugOp minecraft:bread 3'); op.run('item replace entity PlugOp armor.head with minecraft:iron_helmet')
    op.events.clear(); user.events.clear()
    r = list(op.run('kill PlugOp', 0.6)); user.pump(0.3)
    fell, stands = lies(), passed(op, f'if block {x} {fy} {z} graves:grave[facing=south]')
    expect(any(f'Your things wait for you at {x} {fy} {z}' in l for l in r) and fell == [] and stands, f'a gravestone stands where a player died, and nothing lies there ({r}, {fell})')
    expect(updates(user, (x, fy, z))[-1:] and updates(user, (x, fy, z))[-1] != 0, f'which others see ({updates(user, (x, fy, z))})')
    op.pk.clear(); op.send(12, vi(0)); op.pump(1.5)
    have = [(i, item_at(op, 0, i)[1]) for i in range(5, 46) if item_at(op, 0, i)[1]]
    expect(have == [(39, 1)] and 'Soulbound' in str(item_at(op, 0, 39)[2].get('lore')), f'who comes back has what is bound to them, where it was ({have})')

    # Only for the one who lies there.
    user.chat.clear(); user.pk.clear()
    user.use_on(x, fy, z, 1); user.pump(0.5); looked = (bars(user, 'Here lies PlugOp'), screen(user)[0])
    user.chat.clear(); user.dig(x, fy, z); user.pump(0.5)
    expect(looked[0] and looked[1] is None and bars(user, 'Here lies PlugOp') and passed(op, f'if block {x} {fy} {z} graves:grave'), f'nobody else may look into it or break it ({looked}, {user.chat})')
    # (Nearer than the other one: the orbs fly to whoever is.)
    op.run(there % ('PlugOp', x, fy, z - 2), 0.8); op.pk.clear()
    op.use_on(x, fy, z, 1); op.pump(0.6)
    win, stacks, _ = screen(op)
    expect(win and len(stacks) >= 54 and sorted(s[1] for s in stacks[:54] if s[1]) == [1, 3, 64], f'they do: it holds what they had ({win}, {[s for s in stacks[:54] if s[1]]})')
    if win: op.window = win; op.close(); op.pump(0.2)
    near = left('zombie', '{NoAI:1b,%s}' % held, 2)
    op.run('gamemode creative'); op.run('item replace entity PlugOp hotbar.2 with minecraft:bone_meal 64'); op.send(54, struct.pack('>h', 2)); op.pump(0.2)
    op.run(f'setblock {x + 2} {fy - 1} {z - 2} minecraft:dirt'); op.run(f'setblock {x + 2} {fy} {z - 2} minecraft:oak_sapling[stage=1]'); op.chat.clear()
    for _ in range(24):
        op.use_on(x + 2, fy, z - 2, 1); op.pump(0.08)
    op.pump(0.3); said = bars(op, 'Nothing grows near a grave')
    expect(('minecraft:candle', 1) in near[0] and said and passed(op, f'if block {x + 2} {fy} {z - 2} minecraft:oak_sapling'), f'the undead leave a candle near it, and no tree grows there ({near[0]}, {said})')
    op.run('kill @e[type=item]'); op.run(f'setblock {x + 2} {fy} {z - 2} minecraft:air'); op.run('item replace entity PlugOp hotbar.2 with minecraft:air')
    op.run('gamemode survival'); op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    op.dig(x, fy, z)
    for _ in range(20):
        op.pump(0.4)
        if updates(op, (x, fy, z))[-1:] == [0]: break
    op.pump(0.4)
    for _ in range(6):   # (the orbs come flying)
        op.pump(1.0); points = experience()
        if points == (1, 7): break
    back = {}   # (a stack falls out in pieces, as from a chest, and some may be picked up already)
    for item, n in lies(): back[item] = back.get(item, 0) + n
    for item in ('minecraft:bread', 'minecraft:dirt', 'minecraft:iron_helmet'): back[item] = back.get(item, 0) + number(op.run(f'clear PlugOp {item} 0'))
    expect(back == {'minecraft:bread': 3, 'minecraft:dirt': 64, 'minecraft:iron_helmet': 1}, f'broken, it gives all of it back ({back})')
    expect(points == (1, 7), f'and the experience, 14 points for the two levels ({points})')
    op.run('kill @e[type=item]'); op.run('clear'); op.run('gamemode creative'); op.run('gamerule spawn_mobs true'); op.run('experience set PlugOp 0 levels'); op.run('experience set PlugOp 0 points')

def locks(op, user):
    """A chest with an owner, hoppers that ask, and what a grid and an anvil make as the locks plugin has it."""
    fy, x, z = -60, 400, 400
    chest, hopper, table = (x + 2, fy + 1, z), (x + 2, fy, z), (x - 2, fy, z)
    def bars(bot, words): return [c for c in bot.chat if words in c]
    def inside(at):
        """What a block holds: {slot: (item, count)}."""
        said = ' '.join(op.run('data get block %d %d %d Items' % at))
        return {int(s): (i, int(n)) for one in re.findall(r'\{[^{}]*\}', said)
                for s, i, n in [(re.search(r'Slot: (\d+)', one)[1], re.search(r'id: "minecraft:(\w+)"', one)[1], (re.search(r'count: (\d+)', one) or [0, 1])[1])]}
    def open_(bot, at):
        bot.pk.clear(); bot.use_on(*at, 1); bot.pump(0.6)
        win = screen(bot)[0]
        if win: bot.window = win
        return win
    op.run('gamerule spawn_mobs false')
    user.send(12, vi(0)); user.pump(0.5)   # (main() has had them killed)
    op.run(f'fill {x - 6} {fy} {z - 6} {x + 6} {fy + 4} {z + 6} air'); op.run('kill @e[type=item]')
    def face(at): op.look(*op.look_at(at[0] + 0.5, at[1] + 0.6, at[2] + 0.5)); op.pump(0.3)
    op.run(f'tp PlugOp {x}.5 {fy} {z}.5', 1.0); op.run(f'tp PlugUser {x}.5 {fy} {z - 1}.5', 0.8); user.pump(0.5)
    for who in ('PlugOp', 'PlugUser'): op.run(f'clear {who}'); op.run(f'gamemode survival {who}')
    op.run('setblock %d %d %d minecraft:hopper[facing=down]' % hopper); op.run('setblock %d %d %d minecraft:stone' % (hopper[0], fy - 1, hopper[2]))
    op.run('setblock %d %d %d minecraft:barrel' % chest)
    face(chest); r = list(op.run('lock'))
    for slot, what in enumerate(('diamond 5', 'bread 3')): op.run('item replace block %d %d %d container.%d with minecraft:%s' % (*chest, slot, what))
    full = {0: ('diamond', 5), 1: ('bread', 3)}
    op.pump(1.5)
    expect(any('Only you take things out' in l for l in r) and inside(chest) == full and inside(hopper) == {}, f'a hopper gets nothing out of a locked barrel ({r}, {inside(chest)}, {inside(hopper)})')

    # Somebody else.
    op.run('item replace entity PlugUser hotbar.0 with minecraft:dirt 4'); user.chat.clear()
    win = open_(user, chest)
    tries = []
    for button, mode in ((0, 1), (0, 0), (1, 4), (3, 2)):
        user.pk.clear(); user.chat.clear(); user.click(0, button, mode); user.pump(0.4)
        again = screen(user)
        tries.append((len(bars(user, "This is PlugOp's")), again[0] == win and again[1][0][1], again[2] and again[2][1]))
    expect(win and tries == [(1, 5, 0)] * 4 and inside(chest) == full, f'another player gets nothing out of it, and their screen is put right ({win}, {tries}, {inside(chest)})')
    user.chat.clear(); user.click(27 + 27, 0, 1); user.pump(0.4); user.close(); user.pump(0.2)
    expect(inside(chest) == {**full, 2: ('dirt', 4)} and not bars(user, 'This is'), f'but may leave something there ({inside(chest)}, {user.chat})')
    user.chat.clear(); user.dig(*chest); user.pump(0.4)
    r = list(user.run('unlock'))
    expect(passed(op, 'if block %d %d %d minecraft:barrel' % chest), 'nobody else breaks it')

    # Its owner, and the hopper with a filter.
    win = open_(op, chest); op.click(0, 0, 1); op.pump(0.4); op.close(); op.pump(0.2)
    expect(number(op.run('clear PlugOp minecraft:diamond 0')) == 5 and 0 not in inside(chest), f'its owner does ({win}, {inside(chest)})')
    op.run('clear'); op.run('item replace entity PlugOp hotbar.0 with minecraft:dirt'); op.send(54, struct.pack('>h', 0))
    face(hopper); said = list(op.run('filter'))
    face(chest); said += op.run('unlock'); op.pump(2.5)
    expect(any('It takes only minecraft:dirt' in l for l in said) and any("It is anybody's again" in l for l in said) and inside(hopper) == {0: ('dirt', 4)} and inside(chest) == {1: ('bread', 3)},
           f'a hopper with a filter takes that one thing, once the barrel is open to all ({said}, {inside(hopper)}, {inside(chest)})')

    # What comes out of a grid.
    op.run('setblock %d %d %d minecraft:crafting_table' % table); op.run('clear')
    for slot, what in enumerate(('diamond 2', 'stick', 'gunpowder 5', 'sand 4')): op.run(f'item replace entity PlugOp hotbar.{slot} with minecraft:{what}')
    win = open_(op, table)
    op.click(37); op.click(2, 1); op.click(5, 1); op.pump(0.1)   # (the diamonds: slot 37 is hotbar.0)
    op.click(38); op.click(8, 1); op.pump(0.5)
    shows = item_at(op, win, 0)
    op.pk.clear(); op.click(0, 0, 1); op.pump(0.5)
    has = passed(op, 'if items entity PlugOp container.* minecraft:diamond_sword[minecraft:lore~{size:{min:1}}]') or any('Made by PlugOp' in l for l in op.run('data get entity PlugOp Inventory'))
    expect(win and shows[:2] == (item_id('diamond_sword'), 1) and 'Made by PlugOp' in str(shows[2].get('lore')) and has, f'a sword says who made it, on the screen and in the hand ({shows}, {has})')
    op.pk.clear()
    op.click(39); [op.click(s, 1) for s in (1, 3, 5, 7, 9)]; op.click(40); [op.click(s, 1) for s in (2, 4, 6, 8)]; op.pump(0.5)
    grid, made = [item_at(op, win, s)[1] or op.slot(s)[1] for s in range(1, 10)], op.slot(0)
    op.click(0); op.pump(0.4)
    expect(not made[1] and not number(op.run('clear PlugOp minecraft:tnt 0')), f'nobody makes TNT ({grid}, {made})')
    op.close(); op.pump(0.2)

    # And of an anvil.
    op.run('clear'); op.run('setblock %d %d %d minecraft:anvil' % table); op.run('experience set PlugOp 5 levels')
    for slot in (0, 1): op.run(f'item replace entity PlugOp hotbar.{slot} with minecraft:iron_sword[minecraft:damage=200]')
    win = open_(op, table); op.pk.clear()
    op.click(30, 0, 1); op.click(31, 0, 1); op.pump(0.5)
    price = [struct.unpack('>h', d[rvi(d, 0)[1] + 2:][:2])[0] for d in op.got(20) if struct.unpack('>h', d[rvi(d, 0)[1]:][:2])[0] == 0]
    op.click(2, 0, 1); op.pump(0.5); op.close(); op.pump(0.2)
    left = number(op.run('experience query PlugOp levels')) or [int(n) for l in op.run('experience query PlugOp levels') for n in re.findall(r'has (\d+) experience', l)]
    expect(price[-1:] in ([1], [0]) and 1 in price and left == [4] and number(op.run('clear PlugOp minecraft:iron_sword 0')) == 1, f'an anvil takes half of the two levels ({price}, {left})')
    op.run('clear'); op.run('gamemode creative'); op.run('experience set PlugOp 0 levels'); op.run('gamerule spawn_mobs true'); op.run('kill @e[type=item]')

def smithy(op, user):
    """What the game does by itself, as the smithy plugin has it: a blast furnace, a campfire, an enchanting table, a worn
    tool, a villager struck by lightning, diamonds that lie around, and where a portal leads."""
    fy, x, z = -60, 800, 400
    op.run('gamerule spawn_mobs false'); op.run('gamemode creative')
    op.run(f'tp PlugOp {x}.5 {fy} {z}.5', 1.2)
    op.run(f'fill {x - 6} {fy} {z - 6} {x + 6} {fy + 6} {z + 8} air'); op.run('kill @e[type=item]'); op.run('clear')
    def said(what): return ' '.join(op.run(what))
    def face(at): op.look(*op.look_at(at[0] + 0.5, at[1] + 0.5, at[2] + 0.5)); op.pump(0.3)

    # Machines.
    works = 'cooking_time_spent:%d,cooking_total_time:%d,lit_time_remaining:900,lit_total_time:1600'
    for i, block in enumerate(('blast_furnace', 'furnace')):
        op.run(f'setblock {x + 2 + i} {fy} {z + 2} {block}[lit=true]{{Items:[{{Slot:0b,id:"minecraft:raw_iron",count:3}}],{works % (90, 100)}}}')
    op.run(f'setblock {x - 3} {fy} {z - 3} campfire[lit=true]{{Items:[{{Slot:0b,id:"minecraft:beef",count:1}}],CookingTimes:[I;590,0,0,0],CookingTotalTimes:[I;600,0,0,0]}}')
    op.pump(1.6)
    made = [said(f'data get block {x + 2 + i} {fy} {z + 2} Items') for i in range(2)]
    count = [(re.search(r'count: (\d+), (?:Slot: 2b, )?id: "minecraft:iron_ingot"', m) or re.search(r'id: "minecraft:iron_ingot"[^}]*count: (\d+)', m) or [0, 0])[1] for m in made]
    expect(count == ['2', '1'], f'a blast furnace makes two ingots of a raw one, a furnace one ({count}, {made})')
    lies = [passed(op, f'if entity @e[type=item,distance=..12,nbt={{Item:{{id:"minecraft:{i}"}}}}]') for i in ('cooked_beef', 'charcoal')]
    expect(lies == [True, True], f'a campfire leaves charcoal beside the food ({lies})')
    op.run('kill @e[type=item]')

    # An enchanting table takes sticks.
    table = (x, fy, z + 2)
    op.run('setblock %d %d %d enchanting_table' % table); op.run('gamemode survival'); op.run('experience set PlugOp 30 levels')
    op.run('item replace entity PlugOp hotbar.0 with minecraft:stick'); op.run('item replace entity PlugOp hotbar.1 with minecraft:lapis_lazuli 9')
    op.send(54, struct.pack('>h', 8))
    op.pk.clear(); op.use_on(*table, 1); op.pump(0.6)
    win = screen(op)[0]
    if win: op.window = win
    op.pk.clear()
    op.click(29, 0, 1); op.click(30, 0, 1); op.pump(0.6)   # (the screen has 2 slots, then the backpack's 27: 29 is hotbar.0)
    shows = {}
    for d in op.got(20):
        _, j = rvi(d, 0); prop, value = struct.unpack('>hh', d[j:j + 4]); shows[prop] = value
    offers = ([shows.get(i, 0) for i in range(3)], [shows.get(7 + i, -1) for i in range(3)], len({shows.get(4), shows.get(5)}))
    op.send(17, vi(win or 0) + vi(1)); op.pump(0.6); op.close(); op.pump(0.3)
    stick = passed(op, 'if items entity PlugOp container.* minecraft:stick[minecraft:enchantments~[{enchantments:"minecraft:knockback",levels:3}]]')
    left = re.findall(r'has (\d+) experience', said('experience query PlugOp levels'))
    expect(win and offers == ([1, 5, 0], [1, 3, -1], 1) and stick and left == ['28'], f'an enchanting table offers Knockback for a stick, and gives it ({offers}, {stick}, {left})')

    # A tool on its last legs.
    op.run('clear'); op.run('item replace entity PlugOp hotbar.0 with minecraft:stone_pickaxe[minecraft:damage=129]'); op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    worn, stone = [], (x - 2, fy, z + 1)
    for _ in range(3):
        op.run('setblock %d %d %d minecraft:netherrack' % stone); face(stone); op.chat.clear()
        op.dig_seq += 1; op.send(41, vi(0) + javabot.pos_long(*stone) + bytes([1]) + vi(op.dig_seq)); op.pump(0.6)
        op.dig_seq += 1; op.send(41, vi(3) + javabot.pos_long(*stone) + bytes([1]) + vi(op.dig_seq)); op.pump(0.4)
        told = any('Your stone pickaxe needs mending' in c for c in op.chat)
        worn.append((passed(op, 'if block %d %d %d air' % stone), told, (re.findall(r'"minecraft:damage": (\d+)', said('data get entity PlugOp SelectedItem')) or [None])[0]))
    expect(worn == [(True, False, '130'), (True, True, '130'), (True, True, '130')], f'a tool stops before it breaks ({worn})')

    # A villager under a thundercloud, and a pig.
    op.run('gamemode creative'); op.run('clear'); at = f'{x}.5 {fy} {z + 5}.5'
    for mob in ('villager', 'pig'): op.run(f'summon {mob} {at} {{NoAI:1b,Health:900f,Invulnerable:0b,Tags:["struck"]}}')
    op.run(f'summon lightning_bolt {at}'); op.pump(1.0)
    there = [passed(op, f'if entity @e[type={m},distance=..12]') for m in ('villager', 'witch', 'pig', 'zombified_piglin')]
    expect(there == [True, False, False, True], f'lightning makes no witch of a villager ({there})')
    for m in ('villager', 'witch', 'pig', 'zombified_piglin'): op.run(f'kill @e[type={m},distance=..20]')
    op.run(f'fill {x - 6} {fy} {z - 6} {x + 6} {fy + 6} {z + 8} air'); op.run('kill @e[type=item]')

    # What lies around for five minutes.
    for i, item in enumerate(('diamond', 'dirt')): op.run(f'summon item {x + 3}.5 {fy} {z + i * 2}.5 {{Item:{{id:"minecraft:{item}",count:2}},Age:5980s,PickupDelay:32767s}}')
    op.pump(2.0)
    lies = [passed(op, f'if entity @e[type=item,distance=..12,nbt={{Item:{{id:"minecraft:{i}"}}}}]') for i in ('diamond', 'dirt')]
    expect(lies == [True, False], f'diamonds do not vanish, dirt does ({lies})')
    op.run('kill @e[type=item]')

    # Where a portal leads.
    portal = (x, fy + 1, z + 3)
    def build(px, py, pz, d):
        op.run(f'execute in {d} run fill {px - 1} {py - 1} {pz} {px + 2} {py + 3} {pz} obsidian', 0.5)
        op.run(f'execute in {d} run fill {px} {py} {pz} {px + 1} {py + 2} {pz} nether_portal[axis=x]', 0.5)
    op.run(f'execute in the_nether run forceload add {x // 8 - 4} {z // 8 - 4} {x // 8 + 12} {z // 8 + 12}', 3.0)
    build(*portal, 'overworld'); face(portal)
    none = list(op.run('beyond', 1.0))
    build(x // 8 + 5, 70, z // 8 + 3, 'the_nether')
    leads = list(op.run('beyond', 1.0))
    said_to = [tuple(map(int, re.findall(r'-?\d+', l.split('leads to')[1])))[:3] for l in leads if 'leads to' in l]
    expect(any('no portal on the other side' in l for l in none) and said_to in ([(x // 8 + 5, 70, z // 8 + 3)], [(x // 8 + 6, 70, z // 8 + 3)]), f'and a plugin says where a portal leads ({none}, {leads})')
    op.run(f'execute in the_nether run fill {x // 8 + 4} 69 {z // 8 + 3} {x // 8 + 7} 73 {z // 8 + 3} air'); op.run('execute in the_nether run forceload remove all')
    op.run(f'fill {x - 6} {fy} {z - 6} {x + 6} {fy + 6} {z + 8} air'); op.run('experience set PlugOp 0 levels'); op.run('gamerule spawn_mobs true')

def tongues(op, out):
    """Names and texts in each player's own language: what the pack and the items say, what a
    plugin says to a player whose game is in German, and what it says once they chose Spanish."""
    x, fy, z = 760, -60, 420
    at = (x, fy, z + 2)
    op.run('gamemode creative'); op.run(f'tp PlugOp {x + 4}.5 {fy} {z}.5', 1.0)
    op.run(f'fill {x - 3} {fy} {z - 3} {x + 3} {fy + 4} {z + 5} air')
    german = Bot('PlugDe', f'{out}/PlugDe', language='de_de')
    for _ in range(80):
        german.pump(0.05)
        if german.pos and german.id: break
    german.pump(0.8)
    expect('§aWillkommen, PlugDe!' in german.chat, f'a German player is welcomed in German ({german.chat})')

    # What the game itself puts into words: by a key, with a text for who has not got the pack.
    pack = zipfile.ZipFile(io.BytesIO(http(german.pack['url'])[1]))
    words = {l: json.loads(pack.read(f'assets/tongues/lang/{l}.json')) for l in ('en_us', 'de_de', 'de_at', 'es_es', 'es_mx')}
    is_ = [words[l].get(k) for l, k in (('en_us', 'item.tongues.phrasebook'), ('de_de', 'item.tongues.phrasebook'), ('de_at', 'block.tongues.talking_stone'), ('es_mx', 'enchantment.tongues.eloquence'))]
    expect(is_ == ['Phrasebook', 'Sprachführer', 'Sprechender Stein', 'Elocuencia'] and not any('welcome' in k for w in words.values() for k in w), f'the pack names the plugin\'s things in each language, and in its kin ({is_})')
    registry = b''.join(d for d in german.registries if d.startswith(st('minecraft:enchantment')))
    expect(b'enchantment.tongues.eloquence' in registry and b'Eloquence' in registry, 'an enchantment is told by its key, with its name for who has no pack')
    op.run('gamemode creative PlugDe'); op.run(f'tp PlugDe {x}.5 {fy} {z}.5 0 0'); op.run('setblock %d %d %d tongues:talking_stone' % at)
    german.pump(0.6); german.pk.clear()
    op.run('item replace entity PlugDe hotbar.0 with tongues:phrasebook', 0.3); german.pump(0.4)
    given = [d for p, d in german.pk if b'tongues:phrasebook' in d]
    expect(given and all(b'item.tongues.phrasebook' in d and b'Phrasebook' in d for d in given), f'and so is an item in the hand ({len(given)})')
    german.send(54, struct.pack('>h', 0)); german.look(*german.look_at(at[0] + 0.5, at[1] + 0.5, at[2] + 0.5)); german.pump(0.4)

    def what(*language):
        german.run(' '.join(('what',) + language), 0.4)
        # (The first time, the plugin fetches the game's own words in that language.)
        for _ in range(40):
            if len(german.chat) >= 2: break
            german.pump(0.25)
        return list(german.chat)
    r = what()
    expect(r == ['In deiner Hand: §bSprachführer', 'Vor dir: §bSprechender Stein'], f'/what names a plugin\'s item and block in German ({r})')
    r = what('es_es')
    expect(r == ['In deiner Hand: §bLibro de frases', 'Vor dir: §bPiedra parlante'], f'or in another language ({r})')
    german.chat.clear()
    german.use_on(*at, 2); german.pump(0.4)
    expect('§7Der Stein sagt: §fGuten Tag!' in german.chat, f'the stone speaks German with them ({german.chat})')
    op.chat.clear(); op.look(*op.look_at(at[0] + 0.5, at[1] + 0.5, at[2] + 0.5)); op.use_on(*at, 2); op.pump(0.4)
    expect('§7The stone says: §fGood day to you!' in op.chat, f'and English with somebody else ({op.chat})')

    # The game's own things are called as Mojang calls them, once the server has the words.
    op.run('setblock %d %d %d minecraft:crafting_table' % at); op.run('item replace entity PlugDe hotbar.0 with minecraft:diamond_sword[enchantments={"tongues:eloquence":2}]'); german.pump(0.4)
    for _ in range(40):
        r = what()
        if r and 'Diamantschwert' in r[0]: break
        german.pump(0.5)
    expect(r == ['In deiner Hand: §bDiamantschwert', 'Vor dir: §bWerkbank'], f'the game\'s own things have their German names ({r})')

    # Another language, chosen while they play.
    german.speak('es_es'); german.pump(0.3)
    op.run('item replace entity PlugDe hotbar.0 with tongues:phrasebook', 0.3); op.run('setblock %d %d %d tongues:talking_stone' % at); german.pump(0.4)
    r = what()
    expect(r == ['En tu mano: §bLibro de frases', 'Delante de ti: §bPiedra parlante'], f'a language chosen while they play is spoken from then on ({r})')
    german.sock.close(); Bot.online.remove(german)

def almanac(op):
    """Where things come from: what makes, gives and sells an item, what a loot table holds, and
    what a handful of things would make."""
    op.run('gamemode creative'); op.run('clear')
    def said(what, t=0.5): return [re.sub('§.', '', l) for l in op.run(what, t)]
    r = said('from minecraft:saddle', 2.5)   # (the first call looks through all the tables)
    expect(r[0] == 'Saddle (minecraft:saddle)' and 'Found' in r and any(re.fullmatch(r'- chests/[a-z_/]+: [0-9.]+%', l) for l in r), f'/from finds the chests a saddle is in, with the chance ({r})')
    r = said('from flint')
    expect('- blocks/gravel: 10%' in r, f'and that gravel gives flint one time in ten ({r})')
    r = said('from bread')
    expect('- Crafted from 3 Wheat' in r and '- farmer of level 1: 1 Emerald, 40%' in r, f'how bread is made and which farmers sell it ({r})')
    r = said('from minecraft:enchanted_book')
    expect(any(re.fullmatch(r'- librarian of level 1: [0-9]+ to [0-9]+ Emerald and 1 Book, [0-9]+%', l) for l in r), f'that the price of an enchanted book is not always the same ({r})')
    r = said('from nothing_such'), said('from bedrock')
    expect(r[0] == ['There is no item minecraft:nothing_such'] and r[1][1:] == ['Nothing makes, drops or sells it.'], f'and what there is no way to get ({r})')
    r = said('loot-in blocks/stone')
    expect(r == ['minecraft:blocks/stone', '- Stone: always, if tool/can_silk_touch', '- Cobblestone: always'], f'/loot-in tells what stone gives ({r})')
    r = said('loot-in minecraft:no_such')
    expect(r == ['there is no loot table minecraft:no_such'], f'and says so when there is no such table ({r})')
    for i, item in enumerate(('milk_bucket',) * 3 + ('sugar', 'egg', 'sugar') + ('wheat',) * 3): op.run(f'item replace entity PlugOp hotbar.{i} with minecraft:{item}', 0.1)
    r = said('mix')
    op.run('item replace entity PlugOp hotbar.4 with minecraft:dirt', 0.1); r2 = said('mix')
    expect(r == ['These make 1 Cake, and leave Bucket, Bucket, Bucket'] and r2 == ['These make nothing'], f'/mix tells what the hotbar would make, and what stays of it ({r}, {r2})')
    op.run('clear'); op.run('item replace entity PlugOp hotbar.0 with minecraft:paper'); op.run('item replace entity PlugOp hotbar.1 with minecraft:gunpowder')
    r = said('mix')
    expect(r == ['These make 3 Firework Rocket'], f'rockets too, which no list of recipes has ({r})')
    names = str(suggestions(op, '/from saddl')) + str(suggestions(op, '/loot-in simple_dun'))
    expect('minecraft:saddle' in names and 'minecraft:chests/simple_dungeon' in names, f'items and tables are suggested ({names[:200]})')
    op.run('clear')

def survey(op):
    """Work on other cores: counts the blocks of the land around with jobs that read the world."""
    x, z = 3008, 3008
    op.run('gamemode creative'); op.run(f'tp PlugOp {x}.5 -60 {z}.5', 2.0)
    op.run(f'fill {x} -50 {z} {x + 2} -50 {z} minecraft:diamond_ore', 0.4)
    def survey_of(chunks):
        op.pk.clear(); op.run(f'survey {chunks}', 0.2)
        wait(op, 'blocks in', 30)
        op.pump(0.2)
        return [re.sub('§.', '', l) for l in op.chat]
    r = survey_of(1)
    # Four chunks of flat land (a layer of bedrock, two of dirt, one of grass) and the ores.
    expect(re.match(r'4,099 blocks in 4 chunks, counted in \d+\.\d s', r[0]) and r[1:] == ['Ores: Diamond Ore 3', 'Most of it: Dirt 2,048, Bedrock 1,024, Grass Block 1,024'],
           f'/survey counts the blocks around, on other cores ({r})')
    titles = [p for p, d in op.pk if b'Survey: ' in d]
    expect(titles, f'and a bar shows how far it is ({len(titles)})')
    r = survey_of(6)
    expect(re.match(r'[\d,]+ blocks in 144 chunks', r[0]) and 'Diamond Ore 3' in r[1], f'more chunks in several jobs at once ({r})')
    op.run(f'fill {x} -50 {z} {x + 2} -50 {z} minecraft:air')
    expect(op.run('survey 99')[0].endswith('/survey [chunks | stop]'), f'and not more than it can ({op.chat})')
    expect(op.run('survey stop') == ['§cYou have no survey under way'], f'none is under way after that ({op.chat})')

def outlook(op, out):
    """A mod in the player's game that talks with a plugin (API 0.85), and land from afar: the bot is the mod."""
    channel = 'outlook:land'
    def says(data): op.send(22, st(channel) + data)
    def heard(name, by=op):
        found = []
        for d in by.got(25):
            n, j = rvi(d, 0)
            if d[j:j + n].decode() == name: found.append(d[j + n:])
        return found
    new = join('Modded', out)
    expect(any(channel in d.decode().split('\0') for d in heard('minecraft:register', new)), 'a game that joins is told which channels are open')
    new.sock.close()
    x, z = 110, 10
    op.pk.clear()
    says(b'what?'); says(struct.pack('>ii', x, z))
    for _ in range(40):
        if heard(channel): break
        op.pump(0.25)
    r = heard(channel)
    expect(len(r) == 1 and struct.unpack('>ii', r[0][:8]) == (x, z), f'the mod gets one answer, about what it asked for ({[len(d) for d in r]})')
    op.pk.clear(); op.run('outlook', 0.2)
    for _ in range(40):
        if len(op.chat) >= 4 or any('cannot be seen from afar' in l for l in op.chat): break
        op.pump(0.25)
    if any('cannot be seen from afar' in l for l in op.chat):
        return expect(len(r[0]) == 8, 'a flat world has no land to see from afar')
    expect(len(op.chat) == 4 and all(re.match(r'(North|East|South|West): \S+, \S+ at y -?\d+$', l) for l in op.chat), f'/outlook tells what lies far away ({op.chat})')
    seen = struct.unpack('>256h', r[0][8:])
    op.run('gamemode spectator'); op.run(f'tp PlugOp {x * 16 + 8} 250 {z * 16 + 8}', 4.0)
    op.pk.clear(); says(struct.pack('>ii', x, z)); op.pump(1.5)
    real = struct.unpack('>256h', heard(channel)[0][8:])
    # (In a forest: some trees stand elsewhere from afar, so only about.)
    a, b = sum(seen) / 256, sum(real) / 256
    expect(abs(a - b) < 4, f'and it is about what one finds there ({a:.1f} high on average, {b:.1f} from near by)')

def realms(op):
    """Worlds whose land the plugin makes itself (API 0.81): a maze without an end, and islands the game
    puts ground, trees and ores on."""
    def there(what): return passed(op, what)
    def go(what, far=None):
        """The dimension the player is sent to, and how many of the nine chunks around came."""
        op.pk.clear(); op.run(what, 0.2)
        for _ in range(40):
            last = max([i for i, (p, _) in enumerate(op.pk) if p == 85], default=0)
            have = {struct.unpack('>ii', d[:8]) for p, d in op.pk[last:] if p == 47}
            cx, cz = int(op.pos[0] // 16), int(op.pos[2] // 16)
            near = sum((cx + i, cz + j) in have for i in (-1, 0, 1) for j in (-1, 0, 1))
            if near == 9: break
            op.pump(0.25)
        to = None
        for d in op.got(85):
            _, j = rvi(d, 0); n, j = rvi(d, j); to = d[j:j + n].decode()
        return to, near
    def throw(seed, x, z, salt):
        """The first throw of the SDK's dice for a place: a number below 1."""
        m = 0xffffffff
        def mix(h):
            h = (h ^ h >> 16) * 0x85ebca6b & m; h = (h ^ h >> 13) * 0xc2b2ae35 & m
            return h ^ h >> 16
        s = mix(seed ^ mix(0) ^ (x * 0x8da6b343 & m) ^ (salt * 0xd8163841 & m) ^ (z * 0xcb1ab31f & m)) + 0x6d2b79f5 & m
        t = (s ^ s >> 15) * (s | 1) & m
        t ^= t + ((t ^ t >> 7) * (t | 61) & m) & m
        return (t ^ t >> 14) / 2 ** 32
    op.run('gamemode creative'); op.run('tp PlugOp 3108.5 -60 3108.5', 1.5)
    r = go('realm maze')
    maze = [there('if block 0 65 0 #minecraft:leaves'), there('if block 0 68 0 #minecraft:leaves'), there('if block 2 65 2 air'), there('if block 2 60 2 bedrock'), there('if block 2 59 2 air'), there('if biome 2 65 2 flower_forest')]
    expect(r == ('realms:maze', 9) and all(maze) and abs(op.pos[1] - 65) < 0.1, f'a player goes into a maze the plugin makes ({r}, {maze}, {op.pos})')
    cell = next((x, z) for x in range(1, 40) for z in range(1, 40) if throw(2026, x, z, 4) < 0.05)
    at = [c * 4 + 2 for c in cell]
    r = go(f'tp PlugOp {at[0]}.5 70 {at[1]}.5')
    expect(there(f'if block {at[0]} 65 {at[1]} barrel{{LootTable:"minecraft:chests/simple_dungeon"}}'), f'with a barrel where the dice say, and what is to be in it ({at})')
    r = go('tp PlugOp -4002.5 65 4002.5')
    expect(r[1] == 9 and there('if block -4000 65 4000 #minecraft:leaves') and there('if block -4002 65 4002 air'), f'and it is there as far as one goes ({r})')
    r = go('realm islands')
    # (One arrives on top of whatever stands there, and that can be a tree.)
    down = next((i for i in range(1, 30) if there(f'if block ~ ~-{i} ~ grass_block')), 0)
    land = [down > 0, there('if block 0 0 0 air'), there(f'if block ~ ~-{down + 1} ~ dirt')]
    expect(r == ('realms:islands', 9) and all(land), f'the game puts the ground on the stone of the islands ({r}, {land}, {op.pos})')
    op.pk.clear(); op.run('survey 5', 0.2); wait(op, 'blocks in', 40); op.pump(0.3)
    r = [re.sub('§.', '', l) for l in op.chat]
    expect(any('Iron Ore' in l and 'Coal Ore' in l for l in r) and any('Most of it: Stone' in l for l in r), f'and its ores into it ({r})')
    r = go('realm islands -77')
    seed = list(op.run('seed'))
    expect(r == ('realms:islands-m77', 9) and any('[-77]' in l for l in seed), f'others for another seed ({r}, {seed})')
    # Hills with the game's caves and villages in them (API 0.102).
    r = go('realm wilds'); said = ' '.join(op.run('locate structure #minecraft:village', 4.0))
    at = re.search(r'minecraft:village_(\w+).*\[(-?\d+), ~, (-?\d+)\]', said)
    expect(r == ('realms:wilds', 9) and bool(at), f'/locate finds a village in the hills the plugin makes ({r}, {said})')
    if at:
        x, z = int(at[2]) // 16 * 16, int(at[3]) // 16 * 16
        r = go(f'tp PlugOp {x + 8} 140 {z + 8}'); op.pump(1.5)
        def filled(low, high, what, by='air'):
            said = ' '.join(op.run(f'fill {x} {low} {z} {x + 15} {high} {z + 15} {by} replace {what}', 0.4))
            m = re.search(r'filled ([\d,]+) block', said); return int(m[1].replace(',', '')) if m else 0
        people = there('if entity @e[type=villager,distance=..180]')
        def caves(): return sum(filled(low, low + 49, '#minecraft:air', 'glass') for low in (-60, -10))
        n = [filled(60, 139, 'dirt_path'), caves()]
        expect(r[1] == 9 and people and n[0] > 10, f'with paths and people in it ({r}, {people}, {n})')
        # (Not every chunk has a cave: look around.)
        for i in range(1, 8):
            if n[1] > 200: break
            x += 16; op.run(f'tp PlugOp {x + 8} 140 {z + 8}', 1.0); n[1] += caves()
        expect(n[1] > 200, f'and caves under it ({n[1]} blocks of air)')
    # The plugins are loaded again: the land goes on where it was left.
    op.run('plugins reload', 0.5); wait(op, 'eloaded', 20)
    r = go('realm maze')
    r = go('tp PlugOp 6002.5 65 -6002.5')
    expect(r[1] == 9 and there('if block 6000 65 -6000 #minecraft:leaves'), f'the plugin, loaded again, goes on with it ({r})')
    r = go('realm home')
    expect(op.chat and 'nowhere' in op.chat[0], f'(it has forgotten where they came from) ({op.chat})')
    r = go('execute in minecraft:overworld run tp PlugOp 3108.5 -60 3108.5')
    go('realm maze'); r = go('realm home')
    expect(r == ('minecraft:overworld', 9) and abs(op.pos[0] - 3108.5) < 0.6, f'/realm home brings them back ({r}, {op.pos})')

def chunk_blocks(data):
    """level_chunk_with_light as a Java client reads it: the chunk's x and z, and a function that says
    which state is at a place (of the overworld)."""
    cx, cz = struct.unpack('>ii', data[:8])
    n, j = rvi(data, 8)
    for _ in range(n):   # the heightmaps
        _, j = rvi(data, j); longs, j = rvi(data, j); j += longs * 8
    _, j = rvi(data, j)
    def container(j, most, all_bits):
        """Its palette (None: the numbers are the values), its bits and where its longs start; then the end."""
        bits = data[j]; j += 1
        if bits == 0:
            v, j = rvi(data, j)
            return ([v], 0, j), j
        palette = None
        if bits <= most:
            count, j = rvi(data, j); palette = []
            for _ in range(count): v, j = rvi(data, j); palette.append(v)
        size = 4096 if most == 8 else 64
        return (palette, bits, j), j + -(-size // (64 // bits)) * 8
    sections = []
    for _ in range(24):
        blocks, j = container(j + 4, 8, 15)
        _, j = container(j, 3, 7)
        sections.append(blocks)
    def at(x, y, z):
        palette, bits, start = sections[(y + 64) >> 4]
        if bits == 0: return palette[0]
        i = (y & 15) << 8 | (z & 15) << 4 | x & 15
        long = struct.unpack_from('>Q', data, start + i // (64 // bits) * 8)[0]
        v = long >> i % (64 // bits) * bits & (1 << bits) - 1
        return palette[v] if palette else v
    return cx, cz, at

def warps(op, user, out, folder):
    """Commands whose plugin says how they are written (API 0.87), used by players, by a command
    block, by a data pack's function and behind /execute. Gives the two players (with
    FLINT_RESTART the server starts again meanwhile)."""
    def said(who, line, wait=0.3): return [re.sub('§.', '', c) for c in who.run(line, wait)]
    def at(who): return tuple(math.floor(c) for c in who.pos[:3])
    x, y, z = 1500, -60, 1500
    user.send(12, vi(0)); user.pump(0.5)
    op.run('gamemode creative'); op.run('gamemode creative PlugUser'); op.run(f'tp PlugOp {x}.5 {y} {z}.5', 1.0); op.run('tp PlugUser PlugOp', 1.0)
    for old in ('home', 'gate', 'old'): op.run(f'delwarp {old}', 0.1)

    r = said(op, 'setwarp home') + said(op, f'setwarp gate {x + 9} {y} {z + 9}')
    expect(r == [f'home is at {x}.5 {y}.0 {z}.5 now', f'gate is at {x + 9}.5 {y}.0 {z + 9}.5 now'], f'places get a name where one stands and elsewhere ({r})')
    r = said(user, 'setwarp mine')
    expect(any('Unknown or incomplete command' in c for c in r), f'who may not give names has no such command ({r})')
    r, hint = said(user, 'warp gate', 0.6), suggestions(user, '/warp ')
    expect(r[-1:] == ['PlugUser is at gate now'] and at(user) == (x + 9, y, z + 9) and hint == (6, ['gate', 'home']), f'a player goes there, and the names are completed ({r}, {user.pos}, {hint})')
    hint = [suggestions(op, line) for line in ('/parts whole 1', '/parts choice b', '/parts te', '/parts text he', '/parts text x a', '/execute as @a run warp h')]
    expect([h and h[1] for h in hint] == [[], ['blue'], ['text'], ['hello'], [], ['home']], f'so are the words of a command ({hint})')
    hint = [suggestions(op, line) for line in ('/plugins off wa', '/perm player PlugUser group add def', '/perm group default add warps.')]
    expect([h and h[1] for h in hint] == [['warden', 'warps'], ['default'], ['warps.edit', 'warps.send']], f'/plugins and /perm are completed with what there is ({hint})')
    hint = [suggestions(op, line) for line in ('/give PlugOp rub', '/setblock ~ ~ ~ gems:ruby_bl', '/clear PlugOp minecraft:dia')]
    expect(all('gems:ruby' in h[1] for h in hint[:1]) and 'gems:ruby_block' in hint[1][1] and hint[2] == (0, []), f'and plugins\' items and blocks, which a game does not know ({hint})')
    r = said(user, 'warp home PlugOp')
    expect(r == ['You may only go there yourself'], f'but sends nobody else there ({r})')
    r = said(op, 'warp nowhere') + said(op, 'parts whole 65') + said(op, 'parts player nobody') + said(op, 'parts')
    expect(r[0] == 'There is no warp called nowhere: /warps lists them' and 'must not be more than 64' in ' '.join(r) and 'No player was found' in ' '.join(r) and 'incomplete command' in ' '.join(r), f'what does not fit is told by the game ({r})')
    r = [said(op, 'parts ' + w) for w in ('whole 7', 'item diamond_sword[damage=3]', 'players @a[name=PlugUser]', 'position ~ ~1 ~', 'time 3s', 'text "a b" and more', 'dimension the_end')]
    expect(r == [['whole: 7'], ['item: minecraft:diamond_sword, damaged by 3'], ['players: players: PlugUser'], [f'position: {x}.50 {y + 1}.00 {z}.50 in minecraft:overworld'], ['time: 60'],
                 ['text: the text "a b" and the text "and more"'], ['dimension: minecraft:the_end']], f'and what does is worked out before the plugin has it ({r})')

    # Behind /execute, in a command block, and in a function of a data pack.
    r = said(op, 'execute as PlugUser run warp home', 0.6); user.pump(0.3)
    expect(r == ['PlugUser is at home now'] and at(user) == (x, y, z), f'/execute as sends somebody else ({r}, {user.pos})')
    r = said(op, 'execute positioned ~3 ~ ~ run parts here')
    expect(r == [f'PlugOp is at {x + 3}.50 {y}.00 {z}.50 in minecraft:overworld'], f'and its place is the command\'s ({r})')
    op.run(f'setblock {x} {y} {z + 4} command_block{{Command:"warp gate @a[name=PlugUser]",auto:1b}}', 0.8); user.pump(0.3)
    last = ' '.join(said(op, f'data get block {x} {y} {z + 4} LastOutput'))
    expect(at(user) == (x + 9, y, z + 9) and 'PlugUser is at gate now' in last, f'a command block does it ({user.pos}, {last})')
    op.run(f'setblock {x} {y} {z + 4} command_block{{Command:"plugins off warps",auto:1b}}', 0.6)
    r = said(op, 'warps')
    expect(r == ['Warps: gate, home'], f'but does not look after plugins ({r})')
    op.run(f'setblock {x} {y} {z + 4} air')
    pack = os.path.join(folder, 'world', 'datapacks', 'warps')
    os.makedirs(os.path.join(pack, 'data', 'w', 'function'), exist_ok=True)
    with open(os.path.join(pack, 'pack.mcmeta'), 'w') as f: f.write('{"pack": {"min_format": 129, "max_format": 129, "description": "warps"}}')
    with open(os.path.join(pack, 'data', 'w', 'function', 'back.mcfunction'), 'w') as f: f.write('warp home @a[name=PlugUser]\n')
    op.run('reload', 1.0); op.run('datapack enable "file/warps"', 1.5)
    r = said(op, 'function w:back', 0.6); user.pump(0.3)
    expect(at(user) == (x, y, z) and any('w:back' in c for c in r), f'a function does it ({user.pos}, {r})')

    again = os.environ.get('FLINT_RESTART')
    if again:
        # The pack is read before the plugins start.
        for b in (op, user):
            try: b.sock.close()
            except OSError: pass
        import subprocess
        subprocess.run(again, shell=True, timeout=60, stdout=subprocess.DEVNULL)
        for _ in range(60):
            try: op = join('PlugOp', out); break
            except ConnectionRefusedError: time.sleep(0.5)
        user = join('PlugUser', out)
        op.run(f'tp PlugUser {x + 5} {y} {z}', 0.6)
        r = said(op, 'function w:back', 0.6); user.pump(0.3)
        expect(at(user) == (x, y, z) and any('w:back' in c for c in r), f'also after the server started again, and the names are still known ({user.pos}, {r})')
    op.run('datapack disable "file/warps"', 1.0)
    import shutil
    shutil.rmtree(pack)
    r = said(op, 'delwarp gate') + said(op, 'delwarp gate')
    hint = suggestions(op, '/warp ')
    expect(r == ['There is no gate any more', 'There is no warp called gate'] and hint == (6, ['home']), f'a forgotten name is no longer completed ({r}, {hint})')
    return op, user

def beams(op, all):
    """The lines a plugin draws (API 0.122) as this client has them: {entity: [from, to, block]} in
    `all`, brought up to date by the packets that came since. Each is a block display that stands
    above the world, stretched to a beam a sixteenth of a block thick."""
    for p, d in op.pk:
        if p == 1:
            eid, j = rvi(d, 0); ty, j = rvi(d, j + 16)
            if ty == BLOCK_DISPLAY and eid < -1 << 30: all[eid] = [struct.unpack('>ddd', d[j:j+24]), None, None]
        elif p == REMOVE_ENTITIES:
            n, j = rvi(d, 0)
            for _ in range(n): eid, j = rvi(d, j); all.pop(eid, None)
        elif p == SET_ENTITY_DATA:
            eid, v = display_values(d)
            if eid not in all: continue
            stands, (a, b, _, w), t = all[eid][0], v[13], 1 / 16
            def lies(p):
                p = [p[0] * t, p[1] * t, p[2]]
                c = [b * p[2], -a * p[2], a * p[1] - b * p[0]]
                e = [b * c[2], -a * c[2], a * c[1] - b * c[0]]
                return tuple(round(stands[i] + v[11][i] + p[i] + 2 * w * c[i] + 2 * e[i], 2) + 0.0 for i in range(3))
            all[eid] = [stands, (lies((0.5, 0.5, t / 2)), lies((0.5, 0.5, v[12][2] - t / 2))), v.get(9)]
    return all

def edges(lo, hi):
    """The edges of the box around these blocks."""
    hi = [v + 1 for v in hi]
    corner = lambda n: tuple(float(hi[i] if n >> i & 1 else lo[i]) for i in range(3))
    return sorted((corner(n), corner(n | 1 << i)) for n in range(8) for i in range(3) if not n >> i & 1)

def mason(op, user, folder):
    """Many blocks changed at once (API 0.82), with the small world editor."""
    x, y, z = 1196, -60, 1196
    def said(): return re.sub('§.', '', ' '.join(op.chat))
    def there(what): return passed(op, what)
    def changed(what, want, secs=6):
        """Run it, and say whether so many blocks were said to change."""
        op.chat.clear(); op.pk.clear(); op.run(what, 0.05); wait(op, f'{want} block', secs)
        return re.search(rf'(?<![\d,]){want} blocks? changed', said())
    op.run('gamemode creative'); op.run('clear'); op.run(f'tp PlugOp {x + 1}.5 {y} {z - 2}.5 0 20', 1.5)
    op.run(f'fill {x - 8} {y} {z - 8} {x + 24} {y + 29} {z + 24} air')
    user.run('mason wand', 0.4)
    expect(not any('axe' in c for c in user.chat) and any('nknown' in c or 'ermission' in c for c in user.chat), f'who may not build does not get the axe ({user.chat})')
    # A small house: stairs that face north, a chest with an apple, a torch at the wall.
    for i, (dx, dy, dz, b) in enumerate([(0, 0, 0, 'oak_stairs[facing=north]'), (1, 0, 0, 'chest[facing=north]{Items:[{Slot:3b,id:"minecraft:apple",count:5}]}'),
                                         (2, 0, 0, 'stone'), (2, 1, 0, 'stone'), (1, 1, 0, 'wall_torch[facing=west]'), (2, 1, 1, 'oak_planks'), (0, 1, 1, 'oak_planks')]):
        op.run(f'setblock {x + dx} {y + dy} {z + dz} {b}', 0.1)
    op.run('mason wand', 0.4); op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    user.pump(0.1); user.pk.clear()
    op.pk.clear(); op.dig(x, y, z); op.pump(0.4)
    first = [d for p, d in op.pk if f'Corner 1: {x} {y} {z}'.encode() in d]
    drawn = beams(op, {}); one = sorted(b[1] for b in drawn.values())
    op.pk.clear(); op.use_on(x + 2, y + 1, z + 1, 4); op.pump(0.4)
    second = [d for p, d in op.pk if f'Corner 2: {x + 2} {y + 1} {z + 1}'.encode() in d and b'(12 blocks)' in d]
    beams(op, drawn); user.pump(0.2)
    expect(first and second and there(f'if block {x} {y} {z} oak_stairs') and there(f'if block {x + 2} {y + 2} {z + 1} air'), f'the axe marks two corners and does nothing else ({len(first)}, {len(second)})')
    three = sorted(b[1] for b in drawn.values())
    want = edges((x, y, z), (x, y, z)), edges((x, y, z), (x, y, z)) + edges((x, y, z), (x + 2, y + 1, z + 1)) + edges((x + 2, y + 1, z + 1), (x + 2, y + 1, z + 1))
    expect(one == want[0] and three == sorted(want[1]) and not beams(user, {}), f'whoever marks a box sees its edges, and nobody else does ({one}, {three}, {len(beams(user, {}))})')
    op.pk.clear(); op.run('mason 2', 0.4); ids = set(drawn); beams(op, drawn)
    lines = sorted(b[1] for b in drawn.values())
    expect(set(drawn) == ids and {b[2] for b in drawn.values()} == {None, 2} and lines == sorted(edges((x, y, z), (x, y, z)) + edges((x, y, z - 2), (x + 1, y, z)) + edges((x + 1, y, z - 2), (x + 1, y, z - 2))),
           f'the lines glide to the new corner ({lines})')
    op.use_on(x + 2, y + 1, z + 1, 4); op.pump(0.4)
    op.run('mason size'); r = said()
    expect('3 x 2 x 2' in r and 'oak_planks 2' in r and 'stone 2' in r and 'air 5' in r, f'/mason size counts what is in it ({r})')

    # Copied, and put down a quarter round.
    op.run(f'tp PlugOp {x}.5 {y} {z - 2}.5 0 20', 0.4); op.run('mason copy'); r = said()
    op.run(f'tp PlugOp {x + 10}.5 {y} {z}.5', 0.4)
    ok = changed('mason paste right noair', 7); fx, fz = x + 8, z   # two before the feet is now two to the west
    house = [there(f'if block {fx} {y} {fz} oak_stairs[facing=east]'), there(f'if block {fx} {y} {fz + 1} chest[facing=east]{{Items:[{{Slot:3b,id:"minecraft:apple",count:5}}]}}'),
             there(f'if block {fx} {y + 1} {fz + 1} wall_torch[facing=north]'), there(f'if block {fx - 1} {y + 1} {fz + 2} oak_planks'), there(f'if block {fx} {y + 1} {fz + 2} stone')]
    expect('12 blocks copied' in r and ok and all(house), f'a house is copied and put down a quarter round, with what is in its chest ({r}, {said()}, {house})')
    ok = changed('mason undo', 7)
    expect(ok and there(f'if block {fx} {y} {fz + 1} air') and there(f'if block {fx} {y + 1} {fz + 1} air') and not there('if entity @e[type=item,distance=..20]'), f'/mason undo takes it away and nothing drops ({said()})')

    # A large box: the chunks come again, and hold what the server says.
    lo, hi = (x - 4, y, z - 4), (x + 27, y + 23, z + 27)
    op.run(f'tp PlugOp {lo[0]}.5 {lo[1]} {lo[2]}.5', 0.3); op.run('mason 1'); op.run(f'tp PlugOp {hi[0]}.5 {hi[1]} {hi[2]}.5', 0.3); op.run('mason 2')
    op.run(f'tp PlugOp {x - 7}.5 {y} {z - 7}.5', 1.0)
    def chunks():
        op.pump(0.5); return {c[:2]: c[2] for c in map(chunk_blocks, op.got(47))}
    def seen(have, state):
        """Whether each block of the box is this one in the chunks that came."""
        every = [(i, j, k) for i in range(lo[0], hi[0] + 1) for j in range(lo[1], hi[1] + 1) for k in range(lo[2], hi[2] + 1)]
        return all((i >> 4, k >> 4) in have for i, _, k in every) and sum(have[i >> 4, k >> 4](i, j, k) != state for i, j, k in every)
    t = time.time()
    ok = changed('mason set stone', '24,574'); took = time.time() - t; r = said()
    have = chunks(); wrong = seen(have, 1)
    expect(ok and wrong == 0 and wrong is not False and there(f'if block {lo[0]} {hi[1]} {hi[2]} stone') and there(f'if block {x} {hi[1] + 1} {z} air'),
           f'24,576 blocks are stone at once, and the chunks come again with them ({r}, {took:.2f} s, {sorted(have)}, {wrong} wrong)')
    ok = changed('mason undo', '24,574'); r = said(); back = seen(chunks(), 0)
    expect(ok and back == 7 and there(f'if block {x + 1} {y} {z} chest{{Items:[{{Slot:3b,id:"minecraft:apple",count:5}}]}}') and there(f'if block {x} {y} {z} oak_stairs[facing=north]') and there(f'if block {x + 1} {y + 1} {z} wall_torch[facing=west]'),
           f'and all of it is as it was again, the chest with its apples ({r}, {back})')
    ok = changed('mason redo', '24,574'); r = said()
    gone = changed('mason set air', '24,576')
    expect(ok and gone, f'/mason redo, and air ({r}, {said()})')
    ok = changed('mason walls glass', '2,976'); r = said()   # (4 * 31 around, 24 high)
    expect(ok and there(f'if block {lo[0]} {hi[1]} {z} glass') and there(f'if block {x} {y} {z} air'), f'walls go around it ({r})')
    ok = changed('mason replace glass oak_leaves[persistent=true]', '2,976')
    expect(ok and there(f'if block {lo[0]} {y} {hi[2]} oak_leaves[persistent=true]'), f'one block takes the place of another ({said()})')
    # (Grass under water becomes earth sooner or later, and the water above it flows then.)
    op.run('gamerule random_tick_speed 0', 0.2)
    ok = changed('mason set water', '24,576'); op.pump(1.0)
    expect(ok and there(f'if block {lo[0] - 1} {y} {z} air') and there(f'if block {x} {y + 1} {z} water[level=0]'), f'water stays where it was put ({said()})')
    ok = changed('mason set nonsense', 'nothing', 1); r = said()
    expect('nonsense' in r, f'a block that is none is told ({r})')
    changed('mason set air', '24,576'); op.run('gamerule random_tick_speed 3')
    op.run('mason none', 0.3); op.pk.clear(); op.run('mason 1', 0.3); drawn = beams(op, {}); had = len(drawn); op.pk.clear(); op.run('mason none', 0.3); beams(op, drawn)
    expect(had == 12 and not drawn, f'/mason none takes the lines away ({had}, {len(drawn)} are left)')
    # Shapes of several blocks, and a brush used in the air, which works where its player looks.
    op.run('clear'); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 30', 0.4); op.run('mason around 3 7')
    ok = changed('mason ball hollow 3 stone 1 gold_block', '98'); r = said()
    expect(ok and there(f'if block {x} {y + 3} {z} air') and not there(f'if block {x} {y + 6} {z} air'), f'a hollow ball of two blocks ({r})')
    expect(changed('mason undo', '98') and there(f'if block {x} {y + 6} {z} air'), f'and it is gone again ({said()})')
    op.run('mason brush smooth 2'); op.send(54, struct.pack('>h', 0)); op.run(f'setblock {x} {y} {z + 3} dirt', 0.3); op.pk.clear()
    op.use_item(0.0, 25.0); op.pump(0.4)
    expect(any(b'2 blocks changed' in d for p, d in op.pk) and there(f'if block {x} {y} {z + 3} air'), f'a brush smooths a heap of earth away from afar ({[d[:60] for p, d in op.pk if b"chang" in d or b"reach" in d]})')
    op.run('mason undo', 0.3); expect(there(f'if block {x} {y} {z + 3} dirt'), 'and undo puts it back')
    op.run(f'setblock {x} {y} {z + 3} air'); op.run('mason none')
    op.run('clear'); op.run('kill @e[type=item]')
    buildings(op, os.path.join(folder, 'plugins', 'mason', 'buildings'), changed)

def nbt_file(root):
    """A file of NBT. Every value goes with its type: a compound is {name: (type, value)}, a list
    (type, [values])."""
    def put(t, v):
        if t <= 6: return struct.pack('>' + ' bhiqfd'[t], v)
        if t == 7: return struct.pack('>i', len(v)) + bytes(v)
        if t == 8: return struct.pack('>H', len(v.encode())) + v.encode()
        if t == 9: return bytes([v[0]]) + struct.pack('>i', len(v[1])) + b''.join(put(v[0], x) for x in v[1])
        if t == 10: return b''.join(bytes([k]) + put(8, name) + put(k, x) for name, (k, x) in v.items()) + b'\0'
        return struct.pack(f'>i{len(v)}i', len(v), *v)
    return gzip.compress(b'\x0a\0\0' + put(10, root))

def buildings(op, files, changed):
    """Files of other programs (API 0.94): `/mason load` and `save`."""
    x, y, z = 1196, -60, 1240
    def said(): return re.sub('§.', '', ' '.join(op.chat))
    def there(what): return passed(op, what)
    os.makedirs(files, exist_ok=True)
    for f in os.listdir(files): os.remove(os.path.join(files, f))
    op.run(f'tp PlugOp {x}.5 {y} {z}.5', 1.0); op.run(f'fill {x - 4} {y} {z - 4} {x + 44} {y + 5} {z + 14} air'); op.run('kill @e[type=armor_stand]')

    # As MCEdit wrote them before 1.13: blocks are numbers. Two fences, a sign, wool, a bed, a chest.
    blocks, data = [85, 85, 63, 26, 26, 54, 0, 0, 0, 0, 0, 35], [0, 0, 4, 3, 11, 3, 0, 0, 0, 0, 0, 5]
    old = {'Width': (2, 3), 'Height': (2, 2), 'Length': (2, 2), 'Materials': (8, 'Alpha'), 'Blocks': (7, blocks), 'Data': (7, data),
           'WEOffsetX': (3, 2), 'WEOffsetY': (3, 0), 'WEOffsetZ': (3, -3),
           'TileEntities': (9, (10, [{'id': (8, 'Sign'), 'x': (3, 2), 'y': (3, 0), 'z': (3, 0), 'Text1': (8, '{"text":"Hello"}'), 'Text2': (8, '""'), 'Text3': (8, '""'), 'Text4': (8, '""')},
                                     {'id': (8, 'Chest'), 'x': (3, 2), 'y': (3, 0), 'z': (3, 1), 'Items': (9, (10, [{'Slot': (1, 1), 'id': (8, 'minecraft:dye'), 'Damage': (2, 4), 'Count': (1, 7)}]))}])),
           'Entities': (9, (10, [{'id': (8, 'ArmorStand'), 'Pos': (9, (6, [0.5, 1.0, 0.5])), 'CustomName': (8, 'Old Bob'), 'NoGravity': (1, 1)}]))}
    with open(os.path.join(files, 'old.schematic'), 'wb') as f: f.write(nbt_file(old))
    op.run('mason files'); r = said()
    op.run('mason load old.schematic'); r2 = said()
    ok = changed('mason paste', 7); a, c = x + 2, z - 3
    stands = [there(f'if block {a} {y} {c} oak_fence[east=true,west=false]'), there(f'if block {a + 1} {y} {c} oak_fence[west=true]'), there(f'if block {a + 2} {y} {c} oak_sign[rotation=4]{{front_text:{{messages:["Hello","","",""]}}}}'),
              there(f'if block {a} {y} {c + 1} red_bed[facing=east,part=foot]'), there(f'if block {a + 1} {y} {c + 1} red_bed[facing=east,part=head]'),
              there(f'if block {a + 2} {y} {c + 1} chest[facing=south]{{Items:[{{Slot:1b,id:"minecraft:lapis_lazuli",count:7}}]}}'), there(f'if block {a + 2} {y + 1} {c + 1} lime_wool'),
              there(f'positioned {a}.5 {y + 1} {c}.5 if entity @e[type=armor_stand,distance=..0.1,name="Old Bob"]')]
    expect('old.schematic' in r and '3 x 2 x 2 with 1 living in it' in r2 and ok and all(stands), f'a file from before 1.13 comes to stand where it was from its copier ({r}, {r2}, {said()}, {stands})')

    # A newer one, with a block of a mod's in it.
    new = {'Version': (3, 2), 'DataVersion': (3, 3465), 'Width': (2, 3), 'Height': (2, 1), 'Length': (2, 1), 'Palette': (10, {'minecraft:grass[]': (3, 0), 'create:cogwheel[axis=x]': (3, 1), 'minecraft:oak_log[axis=z]': (3, 2)}),
           'PaletteMax': (3, 3), 'BlockData': (7, [0, 1, 2])}
    with open(os.path.join(files, 'new.schem'), 'wb') as f: f.write(nbt_file(new))
    op.run(f'tp PlugOp {x}.5 {y} {z + 3}.5', 0.3); op.run(f'fill {x + 1} {y - 1} {z + 4} {x + 3} {y - 1} {z + 4} grass_block'); op.run(f'setblock {x + 2} {y} {z + 4} glass')
    op.run('mason load new.schem'); r = said(); ok = changed('mason paste', 2)
    expect('3 x 1 x 1' in r and 'create:cogwheel 1' in r.replace('[axis=x]', '') and ok and there(f'if block {x + 1} {y} {z + 4} short_grass') and there(f'if block {x + 2} {y} {z + 4} glass') and there(f'if block {x + 3} {y} {z + 4} oak_log[axis=z]'),
           f'blocks nobody knows are told and left out, others have the names of today ({r}, {said()})')

    # Out of the world into every kind of file, and back.
    op.run(f'setblock {a + 1} {y + 1} {c + 1} player_head[rotation=5]'); op.run(f'setblock {a} {y + 1} {c + 1} oak_slab[type=top]')
    # (A sign of today: an old one keeps a mark that Bedrock knows nothing of, as nothing there floats.)
    op.run(f'setblock {a + 2} {y} {c} air'); op.run(f'setblock {a + 2} {y} {c} oak_sign[rotation=4]{{front_text:{{messages:["Hello","","",""],color:"red"}}}}')
    op.run(f'tp PlugOp {a}.5 {y} {c}.5', 0.3); op.run('mason 1'); op.run(f'tp PlugOp {a + 2}.5 {y + 1} {c + 1}.5', 0.3); op.run('mason 2')
    op.run(f'tp PlugOp {a - 2}.5 {y} {c}.5', 0.3); op.run('mason copy'); kinds = []
    for i, ending in enumerate(['schem', 'litematic', 'nbt', 'mcstructure']):
        op.run(f'mason save house.{ending}', 0.6); wrote = said(); op.run(f'mason load house.{ending}', 0.6); got = said()
        tx = a + 8 * (i + 1); ahead = (2, 0) if ending == 'schem' else (1, 1)   # (only WorldEdit's says where from)
        op.run(f'tp PlugOp {tx - ahead[0]}.5 {y} {c - ahead[1]}.5', 0.4); ok = changed('mason paste', 9)
        same = there(f'if blocks {a} {y} {c} {a + 2} {y + 1} {c + 1} {tx} {y} {c} all')
        bob = there(f'positioned {tx}.5 {y + 1} {c}.5 if entity @e[type=armor_stand,distance=..{1.5 if ending == 'mcstructure' else 0.1},name="Old Bob"]')
        kinds.append((ending, f'house.{ending}: ' in wrote and '3 x 2 x 2 with 1 living in it' in got, bool(ok), same, bob, wrote[:60], got[:80], said()[:80]))
    expect(all(all(k[1:5]) for k in kinds), f'what was copied goes into the files of WorldEdit, Litematica and both editions, and comes back the same ({kinds})')

    with open(os.path.join(files, 'broken.schem'), 'wb') as f: f.write(nbt_file(old)[:90])
    r = []
    for what in ['load broken.schem', 'load none.schem', 'load ../config.toml', 'save house.png']:
        op.run('mason ' + what); r.append(said())
    expect('no file none.schem' in r[1] and 'no name of a file' in r[2] and 'ends in .schem' in r[3] and r[0] and 'living' not in r[0], f'what is no building is told ({r})')
    op.run('kill @e[type=armor_stand]'); op.run(f'fill {x - 4} {y} {z - 4} {x + 44} {y + 5} {z + 14} air'); op.run('kill @e[type=item]')

def hub(op, user, folder):
    """The hub plugin: players are sent to other servers (which this client does not go to)."""
    TRANSFER, mine = 133, os.path.join(folder, 'plugins', 'hub')
    os.makedirs(mine, exist_ok=True)
    with open(os.path.join(mine, 'config.toml'), 'w') as f:
        f.write('# ours\n[servers]\nsurvival = "survival.example.org"\ncreative = "play.example.org:25570, [2001:db8::1]:19140"\n')
    reload(op); user.send(12, vi(0)); user.pump(0.5)   # (main() has had them killed)
    def sent(bot):
        out = []
        for d in bot.got(TRANSFER):
            n, i = rvi(d, 0); out.append((d[i:i + n].decode(), rvi(d, i + n)[0]))
        return out
    r = list(op.run('server creative', 0.5))
    expect(sent(op) == [('play.example.org', 25570)] and not r, f'a plugin sends a player to another server ({sent(op)}, {r})')
    user.pk.clear(); r = list(op.run('server survival PlugUser', 0.5)); user.pump(0.3)
    expect(r == ['1 on the way to survival'] and sent(user) == [('survival.example.org', 25565)] and not sent(op), f'and others ({r}, {sent(user)})')
    user.pk.clear(); r = list(user.run('server creative PlugOp', 0.5)); op.pump(0.3)
    expect(any('only go there yourself' in c for c in r) and not sent(op), f'for whom that is allowed ({r})')
    r = suggestions(op, '/server cr')
    expect(r and r[1] == ['creative'], f'the servers are completed ({r})')
    user.pk.clear(); op.run('transfer localhost 25999 PlugUser', 0.4); user.pump(0.2)
    expect(sent(user) == [('localhost', 25999)], f'as /transfer does ({sent(user)})')

def away(op, user, staff):
    """The afk plugin (API 0.119): the server's menu on Java's pause screen, for the key G and as `/menu`."""
    known = []
    for d in op.registries:
        if not d.startswith(st('minecraft:dialog')): continue
        n, i = rvi(d, len(st('minecraft:dialog')))
        for _ in range(n):
            k, i = rvi(d, i); name = d[i:i + k].decode(); i += k
            value = None
            if d[i]: value, i = nbt(d, i + 2, d[i + 1])
            else: i += 1
            known.append((name, value))
    menu = dict(known).get('flint:menu') or {}
    act = [(a['action'], a.get('tooltip')) for a in menu.get('actions', []) if 'Take a break' in json.dumps(a['label'])]
    expect(act == [({'type': 'minecraft:custom', 'id': 'flint:menu', 'payload': {'entry': 'afk:break'}}, 'Tell the others that you are away')] and 'flint:menu_now' in dict(known),
           f'a Java game is told what the server has in its menu before it plays ({[k for k, _ in known]}, {menu})')
    shown = lambda: [known[n][0] for n in op.dialog_tags or []]
    expect(shown() == ['flint:menu'], f'and shows it on the pause screen ({shown()})')
    def pick(entry):
        """A button of the pause screen's menu."""
        data = b'\0' if entry is None else tag({'entry': entry})
        op.chat.clear(); op.pk.clear()
        op.send(68, st('flint:menu') + vi(len(data)) + data); op.pump(0.5)
        return list(op.chat)
    r = pick('afk:break'); closed = len(op.got(18))
    expect(r == ['§7PlugOp is away: taking a break'] and closed == 1, f'who picks something there has it done and is back in the game ({r}, {closed})')
    r = list(op.run('afk'))
    expect(r == ['§7PlugOp is back'], f'/afk ({r})')
    seen = []
    for entry in (None, 'afk:nothing'):
        said = pick(entry); d = dialog(op) or {}
        seen.append((said, d.get('title'), [json.dumps(a['label']) for a in d.get('actions', [])]))
    op.run('menu'); d = dialog(op) or {}
    seen.append(([], d.get('title'), [json.dumps(a['label']) for a in d.get('actions', [])]))
    expect(seen[0] == seen[1] == seen[2] and seen[0][0] == [] and any('Take a break' in b for b in seen[0][2]), f'what is out of date opens the menu as it is, as /menu does ({seen})')
    took = [a['action']['payload'] for a in d.get('actions', []) if 'Take a break' in json.dumps(a['label'])]
    r = press(op, took[0]) if took else None
    expect(r == ['§7PlugOp is away: taking a break'], f'and that button works too ({r})')
    op.run('afk')
    # What is in the menu changes while they play: the tags are told again.
    op.run('plugins off afk', 1.5); without = shown(); r = list(op.run('menu')); gone = dialog(op)
    op.run('plugins on afk', 1.5); op.run('plugins', 0.5)
    expect('flint:menu' not in without and shown() == ['flint:menu'], f'without the plugin the pause screen does not have it, with it again it does ({without}, {shown()}, {r}, {gone})')
    if staff:
        user.speak('en_us'); r = list(op.run('plays PlugUser'))
        expect(len(r) == 1 and re.fullmatch(r"PlugUser plays Java \S+ \(plugin_bot\) with a keyboard, sees 8 chunks far, and has done nothing for \d+ seconds\.", r[0]), f'what somebody plays with ({r})')
        r = list(op.run('count @a')) + list(op.run('count @a[name=PlugOp]'))
        expect(r and r[0].startswith('2') and r[1].startswith('1'), f'a plugin uses selectors ({r})')

def quests(op, user):
    """The quests plugin (API 0.123): what the game counts of a player and what they carry, on a bar at the top."""
    x, y, z = 540, -60, 500
    plain = lambda lines: [re.sub('§.', '', l) for l in lines]
    def titles():
        op.pump(0.2); out = [b[1] for b in boss(op) if b[0] in (0, 3)]
        return out, sum(b[0] == 1 for b in boss(op))
    def pick(title):
        op.pk.clear(); op.run('quests'); d = dialog(op) or {}
        took = [a['action']['payload'] for a in d.get('actions', []) if title in json.dumps(a['label'])]
        said = plain(press(op, took[0])) if took else None
        return json.dumps(d.get('body')), said, titles()[0]
    op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 1.0); op.run('clear', 0.3); op.run('gamemode survival')
    body, said, bar = pick('The smith waits')
    expect('What will it be?' in body and said == [] and bar == ['The smith waits: 0/8'], f'a quest from a list, and a bar for it ({body}, {said}, {bar})')
    op.pk.clear(); op.run('give PlugOp minecraft:iron_ingot 5'); more = titles()
    op.pk.clear(); op.run('clear PlugOp minecraft:iron_ingot 2'); less = titles()
    expect((more, less) == ((['The smith waits: 5/8'], 0), (['The smith waits: 3/8'], 0)), f'it goes by what they have with them ({more}, {less})')
    op.pk.clear(); user.chat.clear(); op.run('give PlugOp minecraft:iron_ingot 6'); done = titles(); user.pump(0.3)
    left = [passed(op, f'if items entity PlugOp hotbar.* minecraft:{i}') for i in ('iron_ingot[count=1]', 'iron_pickaxe')]
    expect(done == ([], 1) and left == [True, True] and 'PlugOp is through with "The smith waits"' in plain(user.chat), f'enough of it is taken, and there is something for it ({done}, {left}, {user.chat})')

    pick('Long legs'); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 1.2); op.pk.clear()
    for i in range(1, 101):
        op.move(x + 0.5, y, z + 0.5 + 0.2 * i); op.pump(0.05)
    op.pump(1.1); bar, _ = titles()
    way = [int(re.search(r'Long legs: (\d+)/500', t)[1]) for t in bar if 'Long legs' in t]
    # (Once a second, however many steps they take.)
    expect(way and way == sorted(way) and 18 <= way[-1] <= 21 and 3 <= len(way) <= 8, f'the way they walk is counted ({way})')

    pick('The night watch'); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 20', 0.6)
    before = titles(); op.pk.clear(); op.events.clear()
    op.run(f'summon zombie {x}.5 {y} {z + 2}.5 {{NoAI:1b,Health:0.5f,Tags:["quest"]}}')
    zombie = next((e[1] for e in op.events if e[0] == 'add_entity'), 0)
    op.pk.clear(); op.send(1, vi(zombie)); op.send(46, b''); op.pump(0.5); bar = titles()
    expect(bar[0] == ['The night watch: 1/5'], f'and so is whom they strike down ({before}, {zombie}, {bar})')
    op.pk.clear(); pick('Something else'); op.run('clear'); op.run('gamemode creative')

def agenda(op, user, out):
    """The agenda plugin (API 0.124): what is to happen at a time of the day, and a title once a game shows the world."""
    global EXTRA_JOINS
    TITLE, SUBTITLE, PLACED, LOADED = 117, 115, 74, 44
    plain = lambda t: re.sub('§.', '', t)
    # (Not at a minute that is about to begin.)
    if time.time() % 60 > 45: op.pump(60.5 - time.time() % 60)
    due = (int(time.time()) // 60 + 1) * 60
    at = time.strftime('%H:%M', time.localtime(due))
    r = [plain(l) for l in op.run(f'plugins settings agenda agenda.tasks ["The party > {at} > say The party begins", "Lunch > on friday > say Hello"]')]
    r = [plain(l) for l in op.run('agenda')]
    expect(any(re.fullmatch(rf'\w{{3}} [\d-]+ {at}: The party \(in .*\)', l) for l in r) and any('is no time: write' in l for l in r), f'what comes next, and what is no time ({r})')
    late = Bot('PlugLate', f'{out}/PlugLate'); EXTRA_JOINS += 1
    # (The bot says that it shows the world as soon as it is told where it stands. The showcase has a title, too.)
    ours = lambda pk: [t for t in (plain(text(d, 0)[0]) for p, d in pk if p in (TITLE, SUBTITLE)) if t == 'The party' or t.endswith(f'at {at}')]
    late.pump(1.5); here = next((i for i, (p, _) in enumerate(late.pk) if p == PLACED), 0)
    before, after = ours(late.pk[:here]), ours(late.pk[here:])
    late.pk.clear(); late.send(LOADED, b''); late.pump(0.4); again = ours(late.pk)
    expect(here and before == again == [] and len(after) == 2, f'who comes in reads it once their game shows the world ({here}, {before}, {after}, {again})')
    late.sock.close(); Bot.online.remove(late)
    op.chat.clear(); user.chat.clear()
    while time.time() < due + 4 and not any('The party begins' in l for l in op.chat):
        user.pump(0.02); op.pump(0.05)
    came, off = any('The party begins' in l for l in op.chat), time.time() - due
    user.pump(0.5)
    expect(came and -0.1 <= off <= 1.6 and any('The party begins' in l for l in user.chat), f'it begins when the clock on the wall says so ({off:.2f} s after it)')
    op.pump(1.5); times = sum('The party begins' in l for l in op.chat); r = [plain(l) for l in op.run('agenda')]
    expect(times == 1 and any(f'{at}: The party (in 23 h 59 min)' in l for l in r), f'once, and again tomorrow ({times}, {r})')
    op.run('plugins settings agenda agenda.tasks []')

def compass(bot):
    """Where its compass was told to point since the last look."""
    out = []
    for d in bot.got(100):
        n, i = rvi(d, 0)
        v = struct.unpack('>Q', d[i + n:i + n + 8])[0]
        signed = lambda v, bits: v - (1 << bits) if v >> (bits - 1) else v
        out.append((d[i:i + n].decode(), signed(v >> 38, 26), signed(v & 0xfff, 12), signed(v >> 12 & 0x3ffffff, 26)))
    return out

def quarry(op, user, staff):
    """The quarry plugin (API 0.121): land that is put back, compasses that point there, a view that shakes; and how far
    one sees, with the staff plugin."""
    HURT, RADIUS = 44, 98
    x, y, z = 500, -60, 500
    op.run('gamemode creative'); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 1.0); op.run(f'tp PlugUser {x + 30}.5 {y} {z}.5 0 0', 1.0); user.pump(0.5)
    op.pk.clear(); r = list(op.run('quarry here 6')); r += list(op.run('quarry find'))
    at = compass(op)
    expect(r == ['The land 6 blocks round you is the quarry', 'Your compass points to the quarry'] and at == [('minecraft:overworld', x, y, z)], f'a compass points where a plugin wants it to ({r}, {at})')
    op.pk.clear(); op.run('setworldspawn 3 -60 4', 0.5); moved = compass(op)
    op.run('setworldspawn 0 -60 0', 0.5); op.pk.clear()
    r = list(op.run('quarry find')); back = compass(op)
    expect(set(moved) <= {('minecraft:overworld', x, y, z)} and back == [('minecraft:overworld', 0, y, 0)],
           f'whatever becomes of the world spawn, until it points there again ({moved}, {r}, {back})')
    op.run(f'fill {x - 6} {y - 3} {z - 6} {x + 6} {y - 1} {z + 6} air', 0.5); op.run(f'setblock {x} {y + 2} {z} gold_block'); op.run(f'setblock {x + 7} {y} {z} gold_block')
    op.pk.clear(); user.pk.clear(); op.run('quarry renew', 0.1); wait(op, 'blocks came back', 15.0); user.pump(0.5); op.pump(0.5)
    jerks = [len(b.got(HURT)) for b in (op, user)]
    # (Five seconds: once in 3 ticks in the quarry, in 9 near it.)
    expect(30 <= jerks[0] <= 36 and 10 <= jerks[1] <= 13, f'the ground trembles, most of all in it ({jerks})')
    r = [re.sub('§.', '', l) for l in op.chat]
    expect(any(l == f'The quarry is as new: {13 * 13 * 3 + 1} blocks came back' for l in r), f'the land is as it was ({r})')
    expect(passed(op, f'if block {x} {y - 1} {z} grass_block') and passed(op, f'if block {x + 6} {y - 3} {z - 6} dirt') and passed(op, f'if block {x} {y + 2} {z} air') and passed(op, f'if block {x + 7} {y} {z} gold_block'),
           'to its last block, and no block further')
    expect(op.pos and abs(op.pos[0] - (x + 8.5)) < 0.1, f'who was in it stands at its edge ({op.pos})')
    op.run(f'setblock {x + 7} {y} {z} air')
    if staff:
        op.pk.clear(); r = list(op.run('view 5', 0.6)); near = [rvi(d, 0)[0] for d in op.got(RADIUS)]
        op.pk.clear(); r += list(op.run('view off', 0.6)); far = [rvi(d, 0)[0] for d in op.got(RADIUS)]
        expect(near == [5] and far and far[-1] > 5, f'a plugin says how far somebody sees ({r}, {near}, {far})')

def cinema(op, user):
    """The cinema plugin (API 0.89): a camera that flies along places, and a screen that goes dark before and after."""
    FADE, MODE, SYNC, GONE, CAMERA = uuid.UUID(int=0xF117B1C7BA2600000000000000000000).bytes, 40, 36, 79, 96
    user.send(12, vi(0)); user.pump(0.5)   # (main() has had them killed)
    for bot, mode in ((op, 'creative'), (user, 'survival')): op.run(f'gamemode {mode} {bot.name}')
    op.run('scene remove intro')
    op.run('tp PlugOp 300.5 -60 300.5 0 0', 0.4); first = list(op.run('scene add intro 5s 10t'))
    op.run('tp PlugOp 310.5 -50 300.5 90 20', 0.4); second = list(op.run('scene add intro 20t 10t'))
    expect(first == ['Place 1 of the scene intro'] and second == ['Place 2 of the scene intro'], f'a scene is made of places in the game ({first}, {second})')
    op.run('tp PlugUser 305.5 -60 296.5 45 0', 0.6); user.pump(0.4); user.pk.clear()
    def modes(bot): return [struct.unpack('>f', d[1:5])[0] for d in bot.got(MODE) if d[0] == 3]
    def dark(bot):
        """The strengths of the colour over the screen, one after the other; None when it goes."""
        out = []
        for d in bot.got(10):
            kind, i = rvi(d, 16)
            if d[:16] != FADE: continue
            if kind == 1: out.append(None); continue
            line = nbt(d, i + 1, d[i])[0]
            if line.get('font') != 'flint:fade' or line.get('color') != '#000000': out.append(line); continue
            out.append(ord(line['text'][1]) - 0x4e00 if line['text'] else 0)
        return out
    def moves(bot, of):
        out = []
        for d in bot.got(SYNC):
            n, i = rvi(d, 0)
            if n == of: out.append(struct.unpack('>3d2f', d[i + 1:i + 33]))
        return out
    r = list(op.run('scene play intro PlugUser', 0.3)); user.pump(0.5)
    expect(r == ['1 see intro'], f'and shown to somebody ({r})')
    d = dark(user)
    rise = d[:d.index(32) + 1] if 32 in d else []
    expect(len(rise) > 8 and rise[0] and None not in d and rise == sorted(rise), f'their screen goes dark first ({d})')
    user.pump(0.4)
    seen = [rvi(d, 0)[0] for d in user.got(CAMERA)]
    new = [(rvi(d, 0)[0], d[rvi(d, 0)[1] + 16], struct.unpack('>3d', d[rvi(d, 0)[1] + 17:rvi(d, 0)[1] + 41])) for d in user.got(1)]
    new = [e for e in new if e[1] == 75]
    expect(len(seen) == 1 and [(e[0], e[2]) for e in new] == [(seen[0], (300.5, -58.38, 300.5))] and seen[0] != user.id and modes(user) == [3.0],
           f'then they look through a camera at the first place, with no hotbar or hand ({seen}, {new}, {modes(user)})')
    cam = seen[0] if seen else 0
    glide = [d[rvi(d, 0)[1]:] for d in user.got(102) if rvi(d, 0)[0] == cam]
    expect(glide == [b'\x0a\x01\x03\xff'], f'which glides from place to place ({glide})')
    d = dark(user)
    expect(None in d or d[-1] < 32, f'and the dark clears ({d[-8:]})')
    user.pump(1.6); way = moves(user, cam)
    xs = [w[0] for w in way]
    expect(len(way) == 21 and xs == sorted(xs) and way[0][:3] == (300.5, -58.38, 300.5) and way[-1] == (310.5, -48.38, 300.5, 90.0, 20.0) and 1.0 < xs[10] - 300.5 < 9.0,
           f'it flies to the second place, a step each tick ({len(way)}, {way[:2]}, {way[-1:]})')
    user.pump(1.6)
    seen, gone = [rvi(d, 0)[0] for d in user.got(CAMERA)], [d for d in user.got(GONE) if vi(cam) in d]
    back = [struct.unpack('>3d', d[rvi(d, 0)[1]:][:24]) for d in user.got(74)]
    expect(seen == [cam, user.id] and gone and modes(user) == [3.0, 0.0] and dark(user)[-1] is None and back and back[-1] == (305.5, -60.0, 296.5),
           f'and they have their own eyes, body and hotbar back ({seen}, {len(gone)}, {modes(user)}, {dark(user)[-4:]}, {back})')
    # Whoever has seen enough sneaks.
    user.pk.clear(); op.run('scene play intro PlugUser', 0.3); user.pump(1.0)
    grass = (305, -60, 298)
    op.run('setblock %d %d %d minecraft:short_grass' % grass); user.dig(*grass); user.pump(0.4)
    r = list(op.run('execute if block %d %d %d minecraft:short_grass' % grass)); acks = [rvi(d, 0)[0] for d in user.got(5)]
    expect(any('Test passed' in c for c in r) and acks == [user.dig_seq], f'their body does nothing meanwhile ({r}, {acks})')
    user.send(43, bytes([32])); user.pump(0.2); user.send(43, b'\0'); user.pump(1.0)
    seen = [rvi(d, 0)[0] for d in user.got(CAMERA)]
    expect(len(seen) == 2 and seen[1] == user.id, f'who sneaks leaves it ({seen})')
    # Death ends it, and one too far away is not begun.
    user.pk.clear(); op.run('scene play intro PlugUser', 0.3); user.pump(1.0); op.run('kill PlugUser', 0.3); user.pump(0.3)
    seen = [rvi(d, 0)[0] for d in user.got(CAMERA)]
    expect(len(seen) == 2 and seen[1] == user.id, f'and who dies ({seen})')
    user.send(12, vi(0)); user.pump(1.0)
    op.run('tp PlugUser 900.5 -60 900.5', 0.4); r = list(op.run('scene play intro PlugUser')); user.pump(0.2)
    expect(r == ['PlugUser is too far away from it to see it'], f'nobody sees land that their game does not have ({r})')
    r = list(op.run('scene list')); gone = list(op.run('scene remove intro')); left = list(op.run('scene play intro'))
    expect(r == ['Scenes: intro'] and gone == ['The scene intro is gone'] and left == ['There is no scene called intro'], f'scenes are listed and forgotten ({r}, {gone}, {left})')

def masks(op, user):
    """The masks plugin (API 0.90): whoever puts a mask on looks like something else to everybody but themself."""
    ADD, GONE, EVENT, DAMAGE, DATA, WEARS, SWING = 1, 79, 35, 26, 102, 105, 124
    FOX, STRANGER, PLAYER, SHEEP, BARREL = 55, 86, 161, 116, 15
    user.send(12, vi(0)); user.pump(0.5)   # (main() has had them killed)
    for bot in (op, user): op.run(f'gamemode survival {bot.name}'); op.run(f'clear {bot.name}'); op.run(f'effect clear {bot.name}')
    x, y, z = 340, -60, 340
    op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 0.4); op.run(f'tp PlugUser {x}.5 {y} {z + 3}.5 180 0', 0.6); user.pump(0.4)
    def fresh(): op.pk.clear(); user.pk.clear()
    def came(bot, who):
        """What this client was given with somebody's id: kinds, in order."""
        out = []
        for d in bot.got(ADD):
            n, i = rvi(d, 0)
            if n == who.id: out.append(rvi(d, i + 16)[0])
        return out
    def went(bot, who):
        n = 0
        for d in bot.got(GONE):
            count, i = rvi(d, 0)
            for _ in range(count):
                e, i = rvi(d, i); n += e == who.id
        return n
    def of(bot, packet, who): return [d for d in bot.got(packet) if rvi(d, 0)[0] == who.id]
    def wear(who, what): op.run(f'item replace entity {who.name} armor.head with {what}', 0.6); user.pump(0.3)

    fresh(); wear(user, 'masks:fox_mask')
    expect(went(op, user) == 1 and came(op, user) == [FOX] and not came(user, user) and not went(user, user), f'somebody with the fox mask on is a fox to others, and not to themself ({went(op, user)}, {came(op, user)}, {came(user, user)})')
    data = b''.join(of(op, DATA, user))
    expect(b'PlugUser' not in data, f'with no name over it ({data[:80]})')
    expect(not op.got(71) and not op.got(72), 'the player list stays as it is')

    # It goes where they go, swings as they do, is hurt with them.
    fresh(); user.move(x + 0.5, y, z + 2.5); user.pump(0.1); user.move(x + 0.5, y, z + 2.2); user.pump(0.1); op.pump(0.4)
    expect(of(op, 55, user) or of(op, 56, user) or of(op, 36, user), 'it goes where they go')
    fresh(); user.send(46, vi(0)); user.pump(0.2); op.pump(0.3)
    expect(len(of(op, SWING, user)) == 1, f'it swings when they do ({len(of(op, SWING, user))})')
    fresh(); user.sneak(True); user.pump(0.2); op.pump(0.3)
    d = of(op, DATA, user)
    expect(d and d[0][rvi(d[0], 0)[1]:][:3] == b'\x00\x00\x02', f'it ducks when they do ({d})')
    user.sneak(False); user.pump(0.2)
    fresh(); op.send(1, vi(user.id)); op.send(46, vi(0)); op.pump(0.4); user.pump(0.2)
    expect(len(of(op, DAMAGE, user)) == 1 and user.got(107), f'who hits the fox hits the player ({len(of(op, DAMAGE, user))}, {len(user.got(107))})')
    r = list(op.run('mask who PlugUser'))
    expect(r == ['That minecraft:fox is PlugUser'], f'/mask who tells who is behind it ({r})')

    # Dead, and back again with the mask that it kept.
    op.run('gamerule keep_inventory true'); fresh(); op.run('kill PlugUser', 0.3); op.pump(1.4)
    falls = [d for d in op.got(EVENT) if d[:4] == struct.pack('>i', user.id)]
    expect(any(d[4] == 3 for d in falls) and went(op, user) == 1, f'it dies with them ({falls}, {went(op, user)})')
    fresh(); user.send(12, vi(0)); user.pump(0.5); op.run(f'tp PlugUser {x}.5 {y} {z + 3}.5 180 0', 0.6)
    expect(came(op, user) == [FOX], f'and comes back as a fox ({came(op, user)})')
    op.run('gamerule keep_inventory false')

    fresh(); wear(user, 'masks:stranger_mask')
    data = b''.join(of(op, DATA, user))
    expect(went(op, user) == 1 and came(op, user) == [STRANGER] and b'masks:skin/stranger' in data and b'PlugUser' not in data, f"another mask makes a stranger of them, in the plugin's skin ({came(op, user)}, {data[:90]})")
    fresh(); op.run('item replace entity PlugUser weapon.mainhand with minecraft:iron_sword', 0.4)
    expect(of(op, WEARS, user), 'who holds what they hold')
    # Somebody who comes now sees no player.
    op.run('tp PlugUser 2000 -60 2000', 0.5); user.pump(0.5); fresh(); op.run(f'tp PlugUser {x}.5 {y} {z + 3}.5 180 0', 0.6); user.pump(0.3)
    expect(came(op, user) == [STRANGER], f'also from far away ({came(op, user)})')
    fresh(); wear(user, 'minecraft:air')
    expect(went(op, user) == 1 and came(op, user) == [PLAYER], f'without the mask they are themself ({went(op, user)}, {came(op, user)})')

    # Anything there is, for operators.
    fresh(); r = list(op.run('mask as sheep {Color:14b}', 0.5)); user.pump(0.3)
    expect(r == ['Everybody takes you for a sheep now'] and came(user, op) == [SHEEP] and b'PlugOp' in b''.join(of(user, DATA, op)), f'/mask as: an operator is a red sheep with their name over it ({r}, {came(user, op)})')
    fresh(); r = list(op.run('mask as gems:ruby_beetle', 0.5)); user.pump(0.3)
    parts = [rvi(d, 0)[0] for d in user.got(ADD)]
    if 'no kind' in ' '.join(r): print('note  no gems here')
    else:
        expect(op.id in parts and len(parts) > 5 and user.id not in parts, f"or another plugin's mob, with all its parts ({r}, {len(parts)})")
        fresh(); op.move(x + 0.5, y, z + 0.8); op.pump(0.2); op.move(x + 0.5, y, z + 1.1); op.pump(0.2); user.pump(0.4)
        expect(any(rvi(d, 0)[0] in parts[1:] for d in user.got(DATA) + user.got(36) + user.got(55) + user.got(56)), 'which walks')
    r = [list(op.run(f'mask as {k}')) for k in ('minecraft:unicorn', 'minecraft:arrow')]
    expect(r == [['there is no kind of creature minecraft:unicorn'], ['nobody can look like minecraft:arrow']], f'and what it cannot be it says ({r})')
    fresh(); op.run('mask off', 0.4); user.pump(0.3)
    expect(came(user, op) == [PLAYER], f'/mask off ({came(user, op)})')
    fresh(); op.run('mask as fox', 0.4); reload(op); user.pump(0.5)
    expect(came(user, op)[-1:] == [PLAYER], f'who is disguised is themself once the plugin stops ({came(user, op)})')

def watchman(op, user):
    """The watchman plugin (API 0.95): a bell and note blocks a plugin may keep silent, and raids."""
    RINGS = 8
    x, y, z = 370, -60, 340
    pos_long = javabot.pos_long
    plain = lambda lines: [re.sub('§.', '', l) for l in lines]
    user.send(12, vi(0)); user.pump(0.3)   # (main() has had them killed)
    op.run('clear PlugOp'); op.run('time set noon'); op.run('difficulty easy')
    op.run(f'tp PlugUser {x + 4}.5 {y} {z}.5', 0.2); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 0.8)
    r = plain(op.run('watchman'))
    expect(r == ['Somebody keeps watch here now'], f'/watchman ({r})')
    eid = [rvi(d, 0)[0] for d in op.got(1) if rvi(d, rvi(d, 0)[1] + 16)[0] == 86]
    if eid:
        op.chat.clear(); op.send(26, vi(eid[0]) + vi(0) + b'\0' + b'\0'); op.pump(0.4)
    expect(eid and plain(op.chat) == ['Watchman: All is quiet'], f'a click on them has their news ({eid}, {op.chat})')
    op.run(f'setblock {x} {y} {z + 3} bell[attachment=floor,facing=south]'); op.run(f'setblock {x + 2} {y} {z + 2} note_block')
    def hit(px, pz, height=0.5):
        """Clicks on a block's north side; what was said, and how often the block did something."""
        op.chat.clear(); op.pk.clear(); op.dig_seq += 1
        op.send(66, vi(0) + pos_long(px, y, pz) + vi(2) + struct.pack('>fff', 0.5, height, 0.0) + b'\0\0' + vi(op.dig_seq)); op.pump(0.5)
        return plain(op.chat), sum(d[:8] == pos_long(px, y, pz) for d in op.got(RINGS))
    a, b = hit(x, z + 3), hit(x, z + 3)
    expect(a == (['PlugOp rings the bell!'], 1), f'a bell that is rung calls everybody ({a})')
    expect(b == ([], 0), f'and is silent for a while then ({b})')
    a = hit(x + 2, z + 2); op.run('time set midnight'); b = hit(x + 2, z + 2)
    tuned = op.run(f'execute if block {x + 2} {y} {z + 2} note_block[note=2]')
    expect(a[1] == 1 and b[1] == 0, f'a note block plays by day and not at night ({a}, {b})')
    expect(any('passed' in t for t in tuned), f'a click tunes it all the same ({tuned})')
    r = plain(op.run('siege'))
    expect(len(r) == 1 and 'village' in r[0], f'there is no raid where there is no village ({r})')
    # A village: a bed, and somebody who lives there.
    op.run('time set noon'); op.run(f'setblock {x + 6} {y} {z + 6} red_bed[part=head,facing=south]'); op.run(f'setblock {x + 6} {y} {z + 5} red_bed[part=foot,facing=south]')
    op.run(f'summon villager {x + 6}.5 {y} {z + 8}.5')
    for _ in range(40):
        r = plain(op.run('siege 2', 0.5))
        if not any('village' in t and 'no' in t for t in r): break
    expect('A siege begins!' in r and any(t.startswith('A raid of ') for t in r), f'/siege in a village brings a raid ({r})')
    op.chat.clear()
    for _ in range(60):
        op.pump(0.4); user.pump(0.1)   # (whoever does not answer for so long is thrown out)
        if any(t.startswith('Wave 1 of ') for t in plain(op.chat)): break
    expect(any(re.fullmatch(r'Wave 1 of \d: [1-9]\d* raiders', t) for t in plain(op.chat)), f'and its first wave is told ({op.chat})')
    r = plain(op.run('difficulty peaceful', 1.5))
    expect('The raiders went home' in r, f'a raid that is called off, too ({r})')
    op.run('difficulty easy'); op.run('kill @e[type=villager,distance=..60]'); op.run('kill @e[type=mannequin,distance=..60]')
    op.run(f'fill {x} {y} {z + 2} {x + 6} {y} {z + 6} air')

def brawl(op, user):
    """The brawl plugin (API 0.99): somebody who would die is knocked out, and helped up by a friend; blows that
    throw half as far, twice as far, or as ever."""
    MOTION, DIED = 104, 70
    x, y, z = 520, -60, 340
    plain = lambda s: re.sub('§.', '', s)
    user.send(12, vi(0)); user.pump(0.3)   # (main() has had them killed)
    for name in ('PlugOp', 'PlugUser'): op.run(f'clear {name}'); op.run(f'gamemode survival {name}')
    op.run('gamerule natural_health_regeneration false')
    op.run(f'fill {x - 8} {y} {z - 8} {x + 8} {y + 2} {z + 12} air')
    def stand():
        op.run('effect give PlugUser instant_health 1 4'); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 0.2); op.run(f'tp PlugUser {x}.5 {y} {z + 2}.5 180 0', 0.4)
        user.pump(1.0); op.pump(0.2)
    def blow():
        """How fast a blow throws them, as their own game is told, and what it cost them."""
        stand(); before = user.health; user.pk.clear()
        op.send(1, vi(user.id)); op.send(46, vi(0)); op.pump(0.1); user.pump(0.4)
        told = []
        for d in user.got(MOTION):
            eid, j = rvi(d, 0)
            if eid == user.id: told.append(lp_vec3(d, j))
        return told, before - user.health
    speeds = {}
    for rules in ('normal', 'combos', 'sumo'):
        op.run(f'brawl {rules}'); speeds[rules] = blow()
    (usual, cost), (half, _), (double, nothing) = (speeds[r] for r in ('normal', 'combos', 'sumo'))
    ok = [len(s) for s in (usual, half, double)] == [1, 1, 1]
    expect(ok and usual[0][2] > 0.3 and cost == 1.0, f'a blow throws them back ({usual}, {cost})')
    near = lambda a, b: abs(a - b) < 0.002
    expect(ok and near(half[0][2], usual[0][2] / 2) and near(half[0][1], usual[0][1]), f'/brawl combos: half as far ({half})')
    expect(ok and near(double[0][2], usual[0][2] * 2) and nothing < 0.1, f'/brawl sumo: twice as far, and next to no harm ({double}, {nothing})')
    op.run('brawl combos'); stand(); before = user.health
    for _ in range(4): op.run('damage PlugUser 2 generic', 0.05)
    user.pump(0.4)
    expect(before - user.health == 8.0, f'and every blow counts, as fast as they come ({before} to {user.health})')
    op.run('brawl normal'); stand(); before = user.health
    for _ in range(4): op.run('damage PlugUser 2 generic', 0.02)
    user.pump(0.4)
    expect(before - user.health <= 4.0, f'/brawl normal: only one in half a second ({before} to {user.health})')
    stand(); user.pk.clear(); op.chat.clear()
    op.run('damage PlugUser 100 generic', 0.4); user.pump(0.4)
    titles = [plain(text(d, 0)[0]) for d in user.got(117)]
    expect(user.health == 2.0 and not user.got(DIED) and 'Knocked out' in titles, f'who would die is knocked out, and sees no death screen ({user.health}, {len(user.got(DIED))}, {titles})')
    expect(any('PlugUser is knocked out' in plain(c) for c in op.chat), f'and the others read of it ({op.chat})')
    op.send(26, vi(user.id) + vi(0) + b'\0' + b'\0'); op.pump(0.4); user.pump(0.4)
    gold = ' '.join(op.run('data get entity PlugUser AbsorptionAmount'))
    expect(user.health == 8.0 and '8.0f' in gold, f'a friend helps them up, with golden hearts ({user.health}, {gold})')
    user.pump(0.6); op.run('damage PlugUser 5 generic', 0.3); user.pump(0.3)
    expect(user.health == 8.0, f'which take the next blow ({user.health})')
    op.run('brawl final'); op.run('item replace entity PlugUser weapon.offhand with totem_of_undying'); user.pk.clear()
    op.run('damage PlugUser 100 generic', 0.4); user.pump(0.4)
    left = passed(op, f'positioned {x} {y} {z} if entity @e[type=item,distance=..12,nbt={{Item:{{id:"minecraft:totem_of_undying"}}}}]')
    expect(len(user.got(DIED)) == 1 and left, f'in the last round no totem helps, and it lies there whole ({len(user.got(DIED))}, {left})')
    op.run('brawl normal'); op.run('gamerule natural_health_regeneration true'); user.send(12, vi(0)); user.pump(0.4)
    op.run(f'kill @e[type=item,x={x},y={y},z={z},distance=..60]')
    for name in ('PlugOp', 'PlugUser'): op.run(f'clear {name}')
    op.run('gamemode creative PlugOp')

def no_board(op, folder):
    """The board plugin (API 0.103) writes on everybody's screen and in the chat: not while the other
    parts look at those."""
    mine = os.path.join(folder, 'plugins', 'board')
    os.makedirs(mine, exist_ok=True)
    with open(os.path.join(mine, 'board.txt'), 'w') as f: f.write('# Nothing.\n')
    return op.run('board reload', 0.5)

def board(op, user, folder):
    """The board plugin (API 0.103): texts of the owner's own, with words that the game and another
    plugin (the bank) fill in, and lines of chat with a group's prefix."""
    path = os.path.join(folder, 'plugins', 'board', 'board.txt')
    def write(text):
        with open(path, 'w') as f: f.write(text)
        return list(op.run('board reload', 0.5))
    def sidebar(): return [(l[2], l[3]) for l in scores(op) if l[1] == 'flint.sidebar']
    def plain(lines): return [re.sub('§.', '', l) for l in lines]
    def coins(who): return next((int(m[1]) for l in who.run('bank', 0.4) if (m := re.search(r'You have (\d+) coins', l))), -1)
    user.send(12, vi(0)); user.pump(0.5)
    for who in ('player PlugUser unset prefix', 'group vip delete', 'group default unset prefix'): op.run('perm ' + who, 0.1)
    op.run('scoreboard objectives remove hits', 0.1); op.run('scoreboard objectives add hits dummy', 0.1); op.run('scoreboard players set PlugOp hits 7', 0.1)
    have, theirs = coins(op), coins(user)
    r = write('[sidebar]\n&6&lBoard\n&7Coins: &f{bank.balance|none}\nHits: {player.score:hits}\nTown: {town.name|no town}\n{who.knows}\n\n[top]\n&6Hello, {player}\n\n[bottom]\n{server.online} here\n\n'
              '[list]\n{player.prefix}{player}\n\n[name]\n{player.prefix}{player}\n\n[chat]\n{player.prefix}&f{player}&7: &f{message}\n')
    lines, tab = sidebar(), [(text(d, 0)[0], text(d, text(d, 0)[1])[0]) for d in op.got(126)]
    objective = [text(d, 2 + d[0])[0] for d in op.got(109) if d[1 + d[0]] == 0]
    expect(plain(r)[-1:] == ['Read board.txt again'] and objective == ['§6§lBoard'] and lines == [(4, f'§7Coins: §f{have}'), (3, 'Hits: 7'), (2, 'Town: no town'), (1, '{who.knows}')],
           f'an owner\'s sidebar has what the game and another plugin know in it ({r}, {objective}, {lines})')
    expect(len(tab) == 1 and tab[0][0] == '§6Hello, PlugOp' and re.fullmatch(r'\d+ here', tab[0][1]), f'and so have the texts around the player list ({tab})')
    op.pk.clear(); op.pump(2.4); quiet = sidebar()
    op.run('bank pay PlugUser 3', 0.1); op.pump(1.6); lines = sidebar()
    expect(not quiet and lines == [(4, f'§7Coins: §f{have - 3}')], f'only what changed is told again ({quiet}, {lines})')

    r = plain(op.run('plugins words', 0.4)); known = ' '.join(r)
    expect(all(w in known for w in ('player.health', 'server.online', 'bank.balance', 'how many coins the player has')), f'/plugins words lists them ({r[:4]}, ...)')
    r = list(op.run('plugins words Hi {player}, {bank.balance|no bank}, {town.name|no town}, {no.such} {"a": 1} {bank.richest:99|nobody}', 0.4))
    expect(r[-1:] == [f'Hi PlugOp, {have - 3}, no town, {{no.such}} {{"a": 1}} nobody'], f'and tries a text ({r})')

    # A line of chat as the owner wants it, and a prefix that a group gives.
    op.chat.clear(); op.pk.clear(); user.say('it costs {bank.balance}'); wait(op, 'it costs', 3.0)
    first, kinds = [c for c in op.chat if 'it costs' in c], len(op.got(67))
    r = plain(op.run('perm group vip set prefix "&6[VIP] "', 0.2)) + plain(op.run('perm player PlugUser group add vip', 0.2))
    op.pump(1.4)
    op.chat.clear(); user.chat.clear(); user.say('and now?'); wait(op, 'and now?', 3.0); wait(user, 'and now?', 3.0)
    now = [[c for c in b.chat if 'and now?' in c] for b in (op, user)]
    expect(first == ['§fPlugUser§7: §fit costs {bank.balance}'] and kinds == 1, f'the chat looks as the owner says, and nothing that a player types is filled in ({first}, {kinds})')
    expect(now == [['§6[VIP] §fPlugUser§7: §fand now?']] * 2, f'a group\'s prefix stands before it, for everybody ({r}, {now})')
    listed, above = [[d for d in told if '[VIP] '.encode() in d] for told in (op.got(72), op.got(112))]
    expect(listed and any(b'flint:PlugUser' in d for d in above), f'in the player list and above their head as well ({listed}, {above})')
    op.run('perm player PlugUser set prefix &c[Boss]', 0.1); op.chat.clear(); user.say('mine'); wait(op, 'mine', 3.0); own = [c for c in op.chat if 'mine' in c]
    op.run('perm player PlugUser unset prefix', 0.1); r = plain(op.run('perm group vip delete', 0.2)); op.chat.clear(); user.say('gone'); wait(op, 'gone', 3.0); gone = [c for c in op.chat if 'PlugUser' in c and 'gone' in c]
    expect(own == ['§c[Boss]§fPlugUser§7: §fmine'] and gone == ['§fPlugUser§7: §fgone'], f'a player\'s own comes first, and without the group it is gone ({own}, {r}, {gone})')
    # Each may put their own away.
    op.pk.clear(); r = plain(op.run('board', 0.4)); away = [d[1 + d[0]] for d in op.got(109)]
    op.pk.clear(); r += plain(op.run('board', 0.4)); back = [d[1 + d[0]] for d in op.got(109)]
    expect(away == [1] and back == [0] and 'Your sidebar is away. /board has it back' in r and 'Here it is' in r, f'/board puts the sidebar away and has it back ({r}, {away}, {back})')
    r = write('[sidebra]\nx\n'); expect('there is no part [sidebra]' in ' '.join(r), f'a mistake in the file is told ({r})')
    op.pk.clear(); r = no_board(op, folder); gone = [d[1 + d[0]] for d in op.got(109)]
    op.chat.clear(); user.say('as ever'); wait(op, 'as ever', 3.0)
    expect(gone == [1] and '<PlugUser> as ever' in op.chat, f'and without its parts all is as the game has it ({gone}, {op.chat})')
    op.run('scoreboard objectives remove hits', 0.1); op.run('bank pay PlugUser 1', 0.1)

def garrison(op, user):
    """The garrison plugin (API 0.100): guards who fight, come along and walk a round, and a baker who runs away."""
    ADD, SWING, WEARS, ARROW, STRANGER = 1, 124, 105, 6, 86
    x, y, z = 620, -60, 340
    plain = lambda lines: [re.sub('§.', '', l) for l in lines]
    user.send(12, vi(0)); user.pump(0.3)   # (main() has had them killed)
    op.run('gamemode creative PlugOp'); op.run('time set noon'); op.run('difficulty easy'); op.run('kill @e[type=mannequin]')
    op.run(f'tp PlugUser {x - 8}.5 {y} {z}.5', 0.2); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 0.8); op.run(f'fill {x - 4} {y} {z - 4} {x + 16} {y + 2} {z + 6} air')
    guard = lambda px, far: passed(op, f'positioned {px}.5 {y} {z}.5 if entity @e[type=mannequin,distance=..{far}]')
    heard, seen = [], []
    def fresh():
        for all in (heard, seen, op.chat, op.pk): all.clear()
    def keep():
        """(A command forgets what came before it.)"""
        heard.extend(plain(op.chat)); seen.extend(op.pk); op.chat.clear(); op.pk.clear()
    def until(ok, seconds):
        """Whether it comes to that in time."""
        for _ in range(int(seconds * 2)):
            op.pump(0.4); keep()
            if ok(): return True
        return False
    def hire(what):
        op.pk.clear(); r = plain(op.run(f'guard {what}')); op.pump(0.3)
        ids = [rvi(d, 0)[0] for d in op.got(ADD) if rvi(d, rvi(d, 0)[1] + 16)[0] == STRANGER]
        return r, ids[0] if ids else None
    def gone(kind): return lambda: passed(op, f'positioned {x} {y} {z} unless entity @e[type={kind},distance=..60]')
    r, eid = hire('sword')
    held = [d for d in op.got(WEARS) if rvi(d, 0)[0] == eid]
    expect(r == ['Guard on duty'] and eid is not None and held, f'/guard sword puts a guard there, with something in the hand ({r}, {eid}, {len(held)})')
    fresh(); op.run(f'summon husk {x + 6}.5 {y} {z}.5 {{NoAI:1b}}'); won = until(gone('husk'), 12)
    blows = [d for p, d in seen if p == SWING and rvi(d, 0)[0] == eid]
    expect(won and 'Guard: Halt, husk!' in heard, f'who calls out and kills a monster ({won}, {heard})')
    expect(4 <= len(blows) <= 6, f'with the few blows that takes, which are seen ({len(blows)})')
    expect(until(lambda: guard(x, 1.5), 8), 'and goes back to the post')
    op.run('guard dismiss')
    r, eid = hire('bow'); fresh()
    op.run(f'summon husk {x + 10}.5 {y} {z}.5 {{NoAI:1b}}'); won = until(gone('husk'), 20)
    arrows = sum(p == ADD and rvi(d, rvi(d, 0)[1] + 16)[0] == ARROW for p, d in seen)
    expect(won and arrows >= 3 and guard(x, 1.5), f'/guard bow: an archer does it from where they stand ({won}, {arrows} arrows)')
    op.run('guard dismiss')
    hire('sword'); r = plain(op.run('guard follow'))
    op.run(f'tp PlugOp {x + 12}.5 {y} {z}.5 0 0', 0.3)
    expect(r == ['They are with you'] and until(lambda: guard(x + 12, 7), 8), f'/guard follow: they come along ({r})')
    op.run('gamemode survival PlugOp'); op.run(f'summon cow {x + 12}.5 {y} {z + 2}.5 {{NoAI:1b}}', 0.6)
    prey = [rvi(d, 0)[0] for d in op.got(ADD) if rvi(d, rvi(d, 0)[1] + 16)[0] == 30]
    fresh()
    if prey: op.send(1, vi(prey[-1])); op.send(46, vi(0))
    won = until(gone('cow'), 12)
    expect(prey and won and 'Guard: Halt, cow!' in heard, f'and fight whom one fights oneself ({prey}, {won}, {heard})')
    op.run('gamemode creative PlugOp'); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 0.3); op.run('guard mark')
    op.run(f'tp PlugOp {x + 5}.5 {y} {z}.5 0 0', 0.3); op.run('guard mark'); r = plain(op.run('guard round')); fresh()
    out = until(lambda: guard(x + 5, 1.2), 20); back = until(lambda: guard(x, 1.2), 12)
    expect(r == ['They are on their round'] and out and back and until(lambda: 'Guard: All is quiet' in heard, 8), f'/guard round: from one place to the other and back ({r}, {out}, {back}, {heard})')
    op.run('guard dismiss')
    hire('baker'); op.run(f'summon husk {x + 8}.5 {y} {z}.5 {{NoAI:1b}}')
    fled = until(lambda: not guard(x + 8, 9), 12)
    expect(fled and not gone('husk')(), f'a baker runs from monsters ({fled})')
    op.run('kill @e[type=mannequin]'); op.run('kill @e[type=husk]'); op.run(f'kill @e[type=item,x={x},y={y},z={z},distance=..60]')

def kennel(op, user):
    """The kennel plugin (API 0.98): pets and horses that only their owner leads, rides and hurts, and that come,
    stay and change hands."""
    x, y, z = 470, -60, 340
    plain = lambda lines: [re.sub('§.', '', l) for l in lines]
    whose = lambda what, near=60: passed(op, 'positioned %d %d %d if entity @e[distance=..%d,%s]' % (x, y, z, near, what))
    user.send(12, vi(0)); user.pump(0.3)   # (main() has had them killed)
    for name in ('PlugOp', 'PlugUser'): op.run(f'clear {name}'); op.run(f'gamemode survival {name}')
    op.run(f'fill {x - 6} {y} {z - 6} {x + 8} {y + 2} {z + 8} air')
    op.run(f'tp PlugUser {x + 2}.5 {y} {z + 2}.5 90 15', 0.3); op.run(f'tp PlugOp {x}.5 {y} {z - 1}.5 0 15', 0.8)
    ints = ','.join(str(i) for i in struct.unpack('>4i', uuid.UUID(offline_uuid('PlugOp')).bytes))
    def summon(what, dx, dz, more=''):
        op.pk.clear(); op.run('summon %s %d.5 %d %d.5 {NoAI:1b,Tame:1b,Owner:[I;%s]%s}' % (what, x + dx, y, z + dz, ints, more), 0.5)
        return [rvi(d, 0)[0] for d in op.got(1)][0]
    horse = summon('horse', 0, 2)
    r = [plain(op.run('pets')), plain(user.run('pets'))]
    expect(r == [["This horse is PlugOp's"]] * 2, f'/pets tells whose the horse is ({r})')
    def clicks(bot, item=None):
        name = 'PlugOp' if bot is op else 'PlugUser'
        op.run(f'item replace entity {name} hotbar.0 with {item or "air"}', 0.2); bot.send(54, struct.pack('>h', 0)); bot.pump(0.2)
        op.pk.clear(); bot.pk.clear(); bot.send(26, vi(horse) + vi(0) + b'\0' + b'\0'); bot.pump(0.4); op.pump(0.1)
        return [re.sub('§.', '', b) for b in bars(bot)]
    said = clicks(user, 'lead')
    expect(said == ["This is PlugOp's"] and not whose('type=horse,nbt={leash:{}}') and passed(op, 'if items entity PlugUser hotbar.0 lead'), f'a stranger puts no lead on it, and keeps it ({said})')
    user.pk.clear(); user.send(1, vi(horse)); user.pump(0.4); op.pump(0.1)
    expect([re.sub('§.', '', b) for b in bars(user)] == ["This is PlugOp's"] and not op.got(26), f'nor do they hurt it ({bars(user)}, {op.got(26)})')
    said = clicks(user)
    expect(said and not passed(op, 'as PlugUser on vehicle if entity @s'), f'nor ride it ({said})')
    clicks(op, 'lead'); led = passed(op, 'positioned %d %d %d as @e[type=horse,distance=..9] on leasher if entity @s[name=PlugOp]' % (x, y, z))
    expect(led, 'its owner leads it')
    user.chat.clear(); r = plain(op.run('pets give PlugUser')); user.pump(0.3)
    expect(r == ["This horse is PlugUser's now"] and plain(user.chat) == ['PlugOp gave you a horse'], f'/pets give gives it away ({r}, {user.chat})')
    said = clicks(op)
    expect(said == ["This is PlugUser's"], f'and then it is somebody else\'s ({said})')
    clicks(user); mounted = passed(op, 'as PlugUser on vehicle if entity @s[type=horse]')
    expect(mounted, 'who rides it')
    summon('wolf', 6, 6)
    r = plain(op.run('pets stay')); sits = whose('type=wolf,nbt={Sitting:1b}')
    expect(r == ['1 stay where they are'] and sits, f'/pets stay has a dog sit ({r}, {sits})')
    r = plain(op.run('pets come')); there = passed(op, 'at PlugOp if entity @e[type=wolf,distance=..1,nbt={Sitting:0b}]')
    expect(r == ['1 came to you'] and there, f'/pets come has it come ({r}, {there})')
    op.run('kill @e[type=horse,distance=..60]'); op.run('kill @e[type=wolf,distance=..60]'); op.run('kill @e[type=item,distance=..60]')
    for name in ('PlugOp', 'PlugUser'): op.run(f'clear {name}')
    op.run('gamemode creative PlugOp')

def claims(op, user):
    """The claims plugin (API 0.96): land where nobody but its owner breaks, places, opens or pours anything. What a
    stranger's own game has done already is put right: the block, and the bucket in the hand."""
    BLOCK = 9
    x, y, z = 420, -60, 340
    pos_long = javabot.pos_long
    plain = lambda lines: [re.sub('§.', '', l) for l in lines]
    user.send(12, vi(0)); user.pump(0.3)   # (main() has had them killed)
    op.run('clear PlugOp'); op.run('clear PlugUser'); op.run('gamemode survival PlugUser')
    op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 0.8)
    op.run(f'fill {x - 6} {y} {z - 6} {x + 6} {y + 2} {z + 6} air'); op.run('claim remove')
    op.run(f'setblock {x + 2} {y} {z + 3} chest[facing=north]'); op.run(f'setblock {x} {y} {z + 3} torch')
    r = plain(op.run('claim 4'))
    expect(len(r) == 1 and 'is your land now, 9 by 9' in r[0], f'/claim 4 makes the land theirs ({r})')
    op.run(f'tp PlugUser {x + 1}.5 {y} {z + 1}.5 0 40', 0.4); user.pump(0.4)
    def does(what, item=None):
        """Does it with an item in the hand; the blocks sent back to them, what their hand holds then, how many screens open."""
        op.run('item replace entity PlugUser hotbar.0 with ' + (item or 'air'), 0.3); user.pump(0.3)
        user.pk.clear(); user.events.clear(); user.dig_seq += 1
        what(); user.pump(0.6)
        hand = [(36, *e[3:]) for e in user.events if e[:3] == ('set_slot', 0, 36)] + [(36, *user.slots[0, 36]) for e in user.events if e[:2] == ('set_content', 0)]
        return {d[:8]: rvi(d, 8)[0] for d in user.got(BLOCK)}, hand, len(user.opened())
    def click(px, py, pz, face=1):
        user.send(66, vi(0) + pos_long(px, py, pz) + vi(face) + struct.pack('>fff', 0.5, 1.0 if face == 1 else 0.5, 0.5) + b'\0\0' + vi(user.dig_seq))
    def dig(px, py, pz):
        user.send(41, vi(0) + pos_long(px, py, pz) + bytes([1]) + vi(user.dig_seq))
    torch, chest, ground = (x, y, z + 3), (x + 2, y, z + 3), (x + 1, y - 1, z + 3)
    there = lambda at, block: passed(op, 'if block %d %d %d %s' % (*at, block))
    blocks, _, _ = does(lambda: dig(*torch))
    expect(blocks.get(pos_long(*torch)) and there(torch, 'torch'), f'a stranger breaks nothing, and their game is given the torch back ({blocks})')
    _, _, opened = does(lambda: click(*chest, 2))
    expect(not opened, 'opens no chest')
    above = (ground[0], y, ground[2])
    blocks, hand, _ = does(lambda: click(*ground), 'stone')
    expect(blocks.get(pos_long(*above)) == 0 and there(above, 'air') and hand and hand[-1][2] == 1, f'places nothing, and keeps their stone ({blocks}, {hand})')
    def pour():
        click(*ground); user.send(67, vi(0) + vi(user.dig_seq + 1) + struct.pack('>ff', 0.0, 40.0)); user.dig_seq += 1
    blocks, hand, _ = does(pour, 'water_bucket')
    held = passed(op, 'if items entity PlugUser hotbar.0 water_bucket')
    expect(held and there(above, 'air') and passed(op, f'unless block {x + 1} {y} {z + 2} water') and hand, f'pours nothing out, and their bucket is full again in their game ({blocks}, {hand})')
    r = plain(op.run('claim trust PlugUser'))
    expect(any('PlugUser may do things on this land now' in t for t in r), f'the owner trusts them ({r})')
    does(lambda: dig(*torch))
    expect(there(torch, 'air'), 'and then they may')
    _, _, opened = does(lambda: click(*chest, 2))
    expect(opened == 1, f'open the chest as well ({opened})')
    user.close(); user.pump(0.2)
    r = plain(op.run('claim remove'))
    expect(any("nobody's land again" in t for t in r), f'/claim remove gives the land up ({r})')
    op.run(f'fill {x - 6} {y} {z - 6} {x + 6} {y + 2} {z + 6} air'); op.run('clear PlugUser')

def wardrobe(op, user, out, folder):
    """The wardrobe plugin (API 0.91): players in other skins, which others and their own games are told of. Gives the
    second player, who comes back meanwhile. A server whose flint.toml has what `skin_bot.py config <port>` prints finds
    Mojang's and MineSkin's stand-ins here; any other has nobody to ask or to sign anything."""
    ADD, GONE, UNLISTED, LISTED, RESPAWN, DATA = 1, 79, 71, 72, 85, 102
    PERSON, PLAYER = 86, 161
    try: port = int(re.search(r'^mineskin_url = "http://127.0.0.1:(\d+)/', open(f'{folder}/flint.toml').read(), re.M).group(1))
    except (AttributeError, OSError): port = None
    import skin_bot
    mock = skin_bot.Mock(port) if port else None
    user.send(12, vi(0)); user.pump(0.5)   # (main() has had them killed)
    for bot in (op, user): op.run(f'gamemode survival {bot.name}'); op.run(f'clear {bot.name}')
    x, y, z = 340, -60, 380
    op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 0.4); op.run(f'tp PlugUser {x}.5 {y} {z + 3}.5 180 0', 0.6); user.pump(0.4)
    def asked(): return [n for n in mock.name_hits if not n.startswith('Plug')]
    def fresh(): op.pk.clear(); user.pk.clear()
    def bodies(bot, who):
        """What this client was given with somebody's id: kinds, in order."""
        out = []
        for d in bot.got(ADD):
            n, i = rvi(d, 0)
            if n == who.id: out.append(rvi(d, i + 16)[0])
        return out
    def look(bot, who): return b''.join(d for d in bot.got(DATA) if rvi(d, 0)[0] == who.id)
    def says(r): return [re.sub('§.', '', c) for c in r]
    def both(secs): user.pump(secs); op.pump(0.2)
    def choose(who, button):
        who.run('skin', 0.5); d = dialog(who) or {}; acts = d.get('actions', [])
        if button is None: return [a['label'] for a in acts]
        return says(press(who, {'form': acts[0]['action']['payload']['form'], 'button': button}, 0.4))
    def wears(bot, who, value):
        """Whether this client heard last that somebody has this skin (None: no signed one)."""
        told = [d for d in bot.got(LISTED) if who.name.encode() in d]
        return bool(told) and (value.encode() in told[-1] if value else b'textures' not in told[-1])
    def waits(what, secs=8.0):
        end = time.time() + secs
        while not what() and time.time() < end: both(0.2)
        return what()

    r = choose(user, None)
    expect(r == ['Diver', 'Knight', 'Gardener', 'My own skin'], f'/skin opens the wardrobe ({r})')
    fresh(); said = choose(user, 1); op.pump(0.3)
    seen = bodies(op, user)
    expect(seen[:1] == [PERSON] and b'wardrobe:skin/knight' in look(op, user) and b'PlugUser' in look(op, user), f"others see a person in the plugin's skin in the player's place, with their name ({seen}, {look(op, user)[:90]})")
    if not mock:
        expect(said == ['You wear the Knight skin now'] and not user.got(RESPAWN), f'the plugin hears that they have it on ({said}, {len(user.got(RESPAWN))})')
        fresh(); said = says(user.run('skin of Nobody99', 6.0))
        expect(any(s.startswith("You cannot have Nobody99's skin: Mojang knows no player Nobody99") for s in said), f'a skin that cannot be had is said to be so ({said})')
    else:
        expect(not said, f'the plugin waits for the signature ({said})')
        user.chat.clear()
        ok = waits(lambda: len(mock.uploads) == 1 and wears(op, user, mock.uploads[0]['value']) and user.got(RESPAWN))
        up = mock.uploads[0] if mock.uploads else {}
        expect(ok and up['variant'] == 'classic' and up['signature'].encode() in b''.join(op.got(LISTED)), f"once it is signed the player themself has it, with Mojang's signature ({len(mock.uploads)}, {bodies(op, user)})")
        both(0.5)
        expect(bodies(op, user) == [PERSON, PLAYER] and op.got(UNLISTED), f'and the person is gone ({bodies(op, user)})')
        expect(says(user.chat)[-1:] == ['You wear the Knight skin now'], f'the plugin hears of it then ({user.chat})')
        order = [p for p, _ in user.pk if p in (LISTED, RESPAWN, 74, 21, 107)]
        back = user.got(RESPAWN)
        expect(len(back) == 1 and back[0][-1] == 3 and order.index(LISTED) < order.index(RESPAWN) < order.index(74) and 107 in order[order.index(RESPAWN):],
               f'their own game makes their body anew, where it was, with all that it had ({order})')
        expect(math.dist(user.pos[:3], (x + 0.5, y, z + 3.5)) < 0.1, f'they stand where they stood ({user.pos})')
        fresh(); user.move(x + 0.5, y, z + 3.3); user.pump(0.2); op.pump(0.4)
        expect(any(rvi(d, 0)[0] == user.id for p in (36, 55, 56) for d in op.got(p)), 'and walk on')

        fresh(); said = choose(op, 1); user.pump(0.4)
        expect(said == ['You wear the Knight skin now'] and wears(user, op, up['value']) and bodies(user, op) == [PLAYER] and len(mock.uploads) == 1, f'the next one has it at once, and nothing is uploaded again ({said}, {bodies(user, op)}, {len(mock.uploads)})')
        fresh(); user.chat.clear(); user.run('skin of SkinAlex', 0.3)
        alex = lambda: wears(op, user, None) is False and any(b'mojang signature of' in base64.b64decode(m) for m in re.findall(rb'[A-Za-z0-9+/]{24,}={0,2}', op.got(LISTED)[-1]) if len(m) % 4 == 0) if op.got(LISTED) else False
        ok = waits(alex)
        expect(ok and bodies(op, user) == [PLAYER] and asked() == ['SkinAlex'], f"the skin of somebody who is not here comes from Mojang ({bodies(op, user)}, {asked()})")
        user.pump(0.3); expect(says(user.chat)[-1:] == ["You wear SkinAlex's skin now"], f'the plugin says so ({user.chat})')
        fresh(); said = says(user.run('skin of Nobody99', 1.2)); op.pump(0.2)
        expect(said == ["You cannot have Nobody99's skin: Mojang knows no player Nobody99, or could not be asked"] and not bodies(op, user) and not op.got(LISTED), f'a skin that cannot be had is said to be so, and they look as before ({said})')

        # They come back in it, and it is there again when the plugins start over.
        user.sock.close(); op.pump(1.0); fresh()
        user = join('PlugUser', out); both(0.6)
        expect(waits(alex) and asked() == ['SkinAlex', 'Nobody99'], f'somebody who comes back has it on again ({asked()})')
        fresh(); reload(op); both(0.6)
        expect(waits(alex) and wears(user, op, up['value']), 'also when the plugins start over')
    r = says(op.run('skin of')) + says(op.run('skin of "not a name"'))
    expect(any('is no player\'s name' in s for s in r), f'what is no name is refused ({r})')
    op.run('skin off', 0.4); both(0.4); fresh()
    said = says(user.run('skin off', 0.5)); op.pump(0.4)
    expect(said == ['You wear your own skin'] and bodies(op, user) == [PLAYER] and b'wardrobe' not in look(op, user), f'/skin off: they are themself again ({said}, {bodies(op, user)})')
    if mock:
        expect(wears(op, user, None), 'with no skin from anywhere')
        expect(not mock.bad, f'every request names Flint ({mock.bad})'); mock.server.shutdown(); mock.server.server_close()
    return user

def gallery(op, user):
    """The gallery plugin (API 0.92): a music disc, a goat horn's call and paintings of its own. Their songs, calls and
    pictures are entries of the game's registries, which every client was told of as it joined."""
    ADD, GONE, COOLDOWN, DATA = 1, 79, 23, 102
    PAINTING, x, y, z = 96, 300, -60, 430
    user.send(12, vi(0)); user.pump(0.5)   # (main() has had them killed)
    def entries(registry):
        data = next((d for d in op.registries if d.startswith(st('minecraft:' + registry))), None)
        if not data: return {}
        n, j = rvi(data, 0); count, j = rvi(data, j + n); out = {}
        for _ in range(count):
            n, j = rvi(data, j); name = data[j:j+n].decode(); j += n + 1; at = j
            if data[j-1]: _, j = nbt(data, j + 1, data[j])
            out[name] = (len(out), data[at:j])
        return out
    songs, horns, pictures = entries('jukebox_song'), entries('instrument'), entries('painting_variant')
    has = [songs.get('gallery:waltz', (0, b''))[1], horns.get('gallery:muster', (0, b''))[1], pictures.get('gallery:dawn', (0, b''))[1]]
    expect(b'song.gallery.waltz' in has[0] and b'Waltz for Sparks' in has[0] and b'gallery:muster' in has[1] and b'Dawn over the Hills' in has[2] and len(songs) > 20,
           f'every client is told of the song, the call and the pictures ({[len(h) for h in has]})')
    pack = zipfile.ZipFile(io.BytesIO(http(op.pack['url'])[1])) if op.pack else None
    names = set(pack.namelist()) if pack else set()
    expect({f'assets/gallery/textures/painting/{p}.png' for p in ('dawn', 'spark')} <= names and pack.read('assets/gallery/textures/painting/dawn.png')[:4] == b'\x89PNG', 'the pictures are in the pack')

    op.run('gamemode survival PlugOp'); op.run('gamemode survival PlugUser'); op.run('clear PlugOp'); op.run('kill @e[type=!player,distance=..200]')
    op.run(f'fill {x - 4} {y} {z - 4} {x + 6} {y + 4} {z + 6} air'); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 0', 0.4); op.run(f'tp PlugUser {x}.5 {y} {z - 3}.5 0 0', 0.6); user.pump(0.4)
    op.pk.clear(); r = op.run('gallery', 0.5)
    given = [d for p, d in op.pk if p == 21]
    expect(any(b'gallery:waltz_disc' in d for d in given), f'/gallery hands them over ({len(given)}, {r})')
    counts = [passed(op, f'if items entity @s container.* {i}') for i in ('minecraft:goat_horn[instrument="gallery:muster"]', 'minecraft:painting[painting/variant="gallery:dawn"]', 'minecraft:painting[painting/variant="gallery:spark"]')]
    expect(counts == [True] * 3, f'the horn and the paintings are the game\'s, with the plugin\'s call and pictures ({counts})')

    def only(piece):
        op.run('clear PlugOp'); op.run(f'gallery {piece}', 0.3); op.send(54, struct.pack('>h', 0)); op.pump(0.1)
    def fresh():
        for b in (op, user): b.pk.clear(); b.events.clear(); b.sounds.clear()
    def levels(bot, event): return [e[3] for e in bot.events if e[0] == 'level_event' and e[1] == event and tuple(e[2]) == juke]

    # ---- the disc ----
    juke = (x + 2, y, z)
    op.run('setblock %d %d %d jukebox' % juke); op.run(f'setblock {x + 2} {y} {z + 1} comparator[facing=north]'); op.run(f'setblock {x + 3} {y} {z} redstone_lamp')
    only('disc'); fresh(); op.use_on(*juke); op.pump(0.5); user.pump(0.3)
    number = songs.get('gallery:waltz', (None,))[0]
    expect(levels(op, 1010) == [number] and levels(user, 1010) == [number], f'the disc plays its song for everybody near ({levels(op, 1010)}, {levels(user, 1010)}, {number})')
    on = [passed(op, 'if block %d %d %d jukebox[has_record=true]' % juke), passed(op, f'if block {x + 3} {y} {z} redstone_lamp[lit=true]')]
    strength = [c for c in op.run(f'data get block {x + 2} {y} {z + 1} OutputSignal')]
    expect(on == [True, True] and any(c.endswith(' 9') for c in strength), f'the jukebox powers a lamp, and a comparator reads the song ({on}, {strength})')
    fresh(); op.use_on(*juke); op.pump(0.6); user.pump(0.3)
    expect(levels(op, 1011) and levels(user, 1011), 'a click stops it')
    r = list(op.run('data get entity @e[type=item,limit=1,sort=nearest] Item'))
    expect(any('gallery:waltz_disc' in c and 'jukebox_playable' not in c for c in r) or passed(op, 'if items entity @s container.* recovery_compass'), f'and the disc comes out as it went in ({r})')
    # A hopper puts it in as well.
    only('disc'); op.run('kill @e[type=item]'); op.run(f'setblock {x + 2} {y + 1} {z} hopper[facing=down]'); fresh()
    op.run(f'item replace block {x + 2} {y + 1} {z} container.0 from entity PlugOp hotbar.0', 1.2); user.pump(0.3)
    expect(levels(user, 1010) == [number], f'a hopper puts it in too ({levels(user, 1010)})')
    op.run('setblock %d %d %d air' % juke); op.run(f'fill {x + 2} {y} {z} {x + 3} {y + 1} {z + 1} air'); op.run('kill @e[type=item]')

    # ---- the horn ----
    only('horn'); fresh(); op.use_item(0, 0); op.pump(0.4); user.pump(0.3)
    heard = [(n, src, vol) for n, src, _, vol, _ in user.sounds if 'muster' in n]
    follows = [d for p, d in user.pk if p == 119 and b'gallery:muster' in d]
    expect(heard == [('gallery:muster', 2, 8.0)] or len(follows) == 1, f'the horn is heard ({heard}, {len(follows)}, {user.sounds})')
    cool = [d for p, d in op.pk if p == COOLDOWN]
    expect(not any('muster' in n for n, *_ in op.sounds) and cool == [st('minecraft:goat_horn') + vi(60)], f'who blows it plays it alone, and waits for three seconds ({cool})')

    # ---- the paintings ----
    op.run(f'fill {x - 3} {y} {z + 3} {x + 3} {y + 3} {z + 3} stone'); op.run('gamemode survival PlugOp')
    def hangs(piece, at):
        only(piece); fresh(); op.look(*op.look_at(at[0] + 0.5, at[1] + 0.5, at[2])); op.use_on(*at, 2); op.pump(0.5); user.pump(0.3)
        for d in user.got(ADD):
            n, i = rvi(d, 0)
            if rvi(d, i + 16)[0] == PAINTING: return n, b''.join(m for m in user.got(DATA) if rvi(m, 0)[0] == n)
        return None, b''
    dawn, shown = hangs('dawn', (x, y + 1, z + 3))
    r = list(op.run('data get entity @e[type=painting,limit=1,sort=nearest] variant'))
    expect(dawn and any('gallery:dawn' in c for c in r) and vi(pictures['gallery:dawn'][0] + 1) in shown, f'the painting item becomes its own picture ({dawn}, {r}, {shown})')
    fresh(); op.send(1, vi(dawn or 0)); op.pump(0.5); user.pump(0.3)
    r = passed(op, 'if items entity @s container.* minecraft:painting[painting/variant="gallery:dawn"]') or any('gallery:dawn' in c for c in op.run('data get entity @e[type=item,limit=1,sort=nearest] Item'))
    expect(user.got(GONE) and r, f'and comes off the wall as that item ({len(user.got(GONE))}, {r})')
    spark, _ = hangs('spark', (x + 1, y + 1, z + 3))
    op.run('clear PlugOp'); op.run('kill @e[type=item]'); op.send(1, vi(spark or 0)); op.pump(0.7)
    plain = passed(op, 'if items entity @s container.* minecraft:painting') or any('minecraft:painting' in c for c in op.run('data get entity @e[type=item,limit=1,sort=nearest] Item'))
    own = passed(op, 'if items entity @s container.* minecraft:painting[painting/variant="gallery:spark"]') or any('gallery:spark' in c for c in op.run('data get entity @e[type=item,limit=1,sort=nearest] Item'))
    expect(spark and plain and not own, f'the common one comes off as a plain painting ({spark}, {plain}, {own})')
    op.run(f'fill {x - 4} {y} {z - 4} {x + 6} {y + 4} {z + 6} air'); op.run('kill @e[type=item]'); op.run('clear PlugOp')

def sheriff(op, user, out, folder):
    """The sheriff plugin (API 0.93): bans, the allow list, operators and the server's settings. Returns the second
    player, who is sent away more than once. (Everybody here plays from one address, so none is banned.)"""
    plain = lambda t: re.sub('\u00a7.', '', t)
    user.send(12, vi(0)); user.pump(0.5)   # (main() has had them killed)
    said = lambda bot: [plain(c) for c in bot.chat]
    def console(line, secs=0.6):
        with open(folder + '/console.txt', 'a') as f: f.write(line + '\n')
        op.pump(secs)
    def leaves(bot):
        try: bot.pump(0.6)
        except (EOFError, OSError): pass
        return plain(bot.kicked or '')
    def comes():
        global EXTRA_JOINS
        bot = Bot('PlugUser', f'{out}/PlugUser')
        try:
            for _ in range(60):
                bot.pump(0.05)
                if bot.kicked or bot.pos and bot.id: break
        except (EOFError, OSError): pass
        EXTRA_JOINS += 1 if bot.id else 0
        return bot
    for line in ('pardon PlugUser', 'whitelist remove PlugUser', 'whitelist add PlugOp'): console(line, 0.2)

    op.chat.clear(); console('op PlugUser')
    expect('[Sheriff] PlugUser is an operator of level 4 now (was 0)' in said(op), f'the plugin hears of a new operator ({said(op)})')
    r = [plain(c) for c in user.run('sheriff record PlugOp', 0.4)]
    expect(any('PlugOp may come in' in c for c in r), f'and an operator may ask the sheriff ({r})')
    op.chat.clear(); console('deop PlugUser')
    expect('[Sheriff] PlugUser is no operator any more' in said(op), f'and of one who is none any more ({said(op)})')

    first = [plain(c) for c in op.run('warn PlugUser too loud')]; user.pump(0.3)
    second = [plain(c) for c in op.run('warn pluguser still loud')]
    expect(any('PlugUser has 1 of 3 warnings' in c for c in first) and any('has 2 of 3' in c for c in second) and not user.kicked and user.got(117), f'a warning is counted, by a name in any case, and shown ({first}, {second})')
    third = [plain(c) for c in op.run('warn PlugUser far too loud')]
    why = leaves(user)
    expect('Too many warnings: too loud, still loud, far too loud' in why and any('[Sheriff] PlugOp banned PlugUser 1 d' in c for c in third), f'the third sends them away with the reason ({why}, {third})')
    user = comes()
    expect(user.id is None and 'Too many warnings' in (user.kicked or '') and 'banned.expiration' in user.kicked, f'who comes back reads it again, and until when ({user.kicked})')
    r = [plain(c) for c in op.run('banlist players')]
    expect(any('PlugUser was banned by PlugOp: Too many warnings' in c for c in r), f'the game\'s own list has it ({r})')

    # The list in a form: pressing the name lifts the ban.
    op.run('sheriff bans', 0.5); shown = op.got(144)
    expect(shown and b'PlugUser (1 d): Too many warnings' in shown[-1], f'the bans are in a menu ({shown and shown[-1][:300]})')
    op.chat.clear(); console('pardon PlugUser')
    expect('[Sheriff] PlugUser may come in again' in said(op), f'a pardon by the console is heard of ({said(op)})')
    user = comes(); expect(user.id is not None, 'and they are back in')

    # A ban that ends by itself. (Who has just come in reads what is still on its way first: answering that on a line
    # that is closed already would lose the reason.)
    user.pump(0.5); op.run('timeout PlugUser 3s calm down'); why = leaves(user)
    user = comes(); out_now = user.id is None
    op.pump(3.2); user = comes()
    expect('calm down' in why and out_now and user.id is not None, f'a timeout ends by itself ({why}, {out_now})')

    # Guests, and what a plugin says of the settings.
    r = [plain(c) for c in op.run('sheriff guests false')]
    user.sock.close(); op.pump(0.6); user = comes()
    expect(any('Only who is on the allow list may come in' in c for c in r) and user.id is None and 'not_whitelisted' in (user.kicked or ''), f'a server closed to guests lets in who is on the list ({r}, {user.kicked})')
    console('whitelist add PlugUser'); user = comes()
    expect(user.id is not None, f'as they are now ({user.kicked})')
    r = [plain(c) for c in op.run('sheriff guests true')]
    kept = open(folder + '/flint.toml').read()
    expect(any('Everybody may come in' in c for c in r) and re.search(r'(?m)^white_list = false', kept), f'the setting is in the server\'s file ({r})')
    for line in ('whitelist remove PlugUser', 'whitelist remove PlugOp'): console(line, 0.2)
    user.pump(0.3)
    return user

def votes(op, user, out, folder):
    """The votes plugin (API 0.83): it listens on a port the server's flint.toml allows it
    ([plugins.network] votes = ["listen 25614"]), and what calls it here is a list of servers that
    speaks version 2 of the Votifier protocol."""
    import base64, hmac, socket
    global EXTRA_JOINS
    port, mine = 25614, os.path.join(folder, 'plugins', 'votes')
    def config(port):
        os.makedirs(mine, exist_ok=True)
        with open(os.path.join(mine, 'config.toml'), 'w') as f:
            f.write(f'port = {port}\nreward = "give @s minecraft:diamond 2"\nreward = "/tag @s add voter"\nsay = "§b{{player}}§7 voted on §f{{service}}§7 ({{votes}})"\n')
    def call():
        """A line to the port, and the challenge it greets with."""
        s = socket.create_connection(('127.0.0.1', port), 3); s.settimeout(0.05); greeting = hear(s, b'\n')
        m = re.fullmatch(rb'VOTIFIER 2 (\w{24})\n', greeting)
        return s, m and m[1].decode()
    def hear(s, until=None, secs=4.0):
        """What comes, until that ends it or they hang up."""
        got, end = b'', time.time() + secs
        while time.time() < end and not (until and got.endswith(until)):
            op.pump(0.02); user.pump(0.02)
            try: piece = s.recv(4096)
            except TimeoutError: continue
            except ConnectionError: return got + b'<cut>'
            if not piece: return got + b'<end>'
            got += piece
        return got
    def message(name, service, challenge, token):
        payload = json.dumps({'username': name, 'serviceName': service, 'address': '198.51.100.4', 'timestamp': 1, 'challenge': challenge})
        sign = base64.b64encode(hmac.new(token.encode(), payload.encode(), 'sha256').digest()).decode()
        said = json.dumps({'payload': payload, 'signature': sign}).encode()
        return struct.pack('>HH', 0x733a, len(said)) + said
    def answer(s, said):
        """What the plugin says to that, and that it hangs up then."""
        s.sendall(said); got = hear(s); s.close()
        try: return json.loads(got.removesuffix(b'\r\n<end>'))
        except ValueError: return got
    def vote(name, service='a list'):
        s, challenge = call()
        return answer(s, message(name, service, challenge, token))
    def owned(who): return passed(op, f'if items entity {who} container.* minecraft:diamond[count={{min:1}}]') and next((m[1] for c in op.run(f'clear {who} minecraft:diamond 0') if (m := re.search(r'(\d+)', c))), '0')
    def fresh(): op.chat.clear(); user.chat.clear()

    user.send(12, vi(0)); user.pump(0.5)   # (main() has had them killed)
    op.run('gamemode creative'); op.run('clear'); op.run('clear PlugUser'); op.run('tag PlugUser remove voter')
    config(port); reload(op); before = os.path.getmtime(os.path.join(mine, 'token.txt'))
    with open(os.path.join(mine, 'token.txt')) as f: token = f.read().strip()
    r = re.sub('§.', '', ' '.join(op.run('votes')))
    def counted(name, before=r): return int(m[1]) if (m := re.search(rf'{name} (\d+)', before)) else 0   # (votes of earlier runs stay)
    expect(re.fullmatch('[a-z2-7]{32}', token) and f'Votes come in on port {port}' in r, f'a plugin listens on the port its owner allowed, with a token it made up ({r})')

    fresh(); s, challenge = call(); ok = answer(s, message('pluguser', 'Best Servers', challenge, token))
    wait(user, 'voted on', 3.0); tagged = passed(op, 'if entity @a[name=PlugUser,tag=voter]')
    expect(challenge and ok == {'status': 'ok'} and any('§bpluguser§7 voted on §fBest Servers§7 (' in c for c in user.chat) and owned('PlugUser') == '2' and tagged,
           f'a vote from outside is answered, told to everybody and rewarded ({challenge}, {ok}, {user.chat}, {owned("PlugUser")}, {tagged})')

    # In pieces, by two callers at once, the second one done first.
    fresh(); (a, ca), (b, cb) = call(), call(); said = message('PlugUser', 'Slow List', ca, token)
    a.sendall(said[:3]); op.pump(0.2); a.sendall(said[3:90]); op.pump(0.2)
    second = answer(b, message('PlugUser', 'Quick List', cb, token)); first = answer(a, said[90:]); wait(user, 'Slow List', 3.0)
    order = [next(i for i, c in enumerate(user.chat) if w in c) if any(w in c for c in user.chat) else -1 for w in ('Quick List', 'Slow List')]
    expect(ca != cb and first == second == {'status': 'ok'} and 0 <= order[0] < order[1] and owned('PlugUser') == '6', f'two lines at once, one of them slow, do not get in each other\'s way ({first}, {second}, {order})')

    # What must not count.
    fresh(); s, c = call(); wrong = answer(s, message('PlugUser', 'x', c, 'guessed'))
    s, c = call(); again = answer(s, said)
    s, c = call(); s.sendall(b'GET / HTTP/1.1\r\n\r\n'); web = hear(s); s.close()
    s, c = call(); s.sendall(struct.pack('>HH', 0x733a, 9) + b'{"a": 1} '); poor = hear(s); s.close()
    s, c = call(); named = answer(s, message('@a', 'evil §4list\n', c, token)); op.pump(0.5)
    expect(wrong['status'] == 'error' and 'right token' in wrong['error'] and 'challenge' in again['error'] and web in (b'<end>', b'<cut>') and b'no payload' in poor and named == {'status': 'ok'}
           and owned('PlugUser') == '6' and not owned('PlugOp'), f'a wrong token, a vote sent twice and what is no vote get nothing ({wrong}, {again}, {web}, {poor}, {named})')

    # Somebody who is away, and then comes.
    r = [vote('PlugAway'), vote('plugaway')]; away = join('PlugAway', out); EXTRA_JOINS += 1 if away.id else 0
    wait(away, 'Thank you', 4.0); got = owned('PlugAway')
    expect(r == [{'status': 'ok'}] * 2 and any('Thank you for 2 votes while you were away!' in c for c in away.chat) and got == '4', f'who was away gets it when they come ({r}, {away.chat[-2:]}, {got})')
    away.run('clear'); r = re.sub('§.', '', ' '.join(away.run('votes')))
    expect(f'PlugUser {counted("PlugUser") + 3}' in r and f'Yours: {counted("plugaway") + 2}' in r and 'token' not in r, f'/votes tells who votes the most, and no secrets ({r})')
    r = away.run('votes test PlugOp', 0.5); no = owned('PlugOp'); op.run('votes test PlugOp', 0.5)
    expect(not no and owned('PlugOp') == '2', f'operators can try it out, and only they ({r}, {owned("PlugOp")})')
    away.sock.close()

    # The dead get it once they are alive again.
    op.run('clear PlugUser'); op.run('kill PlugUser', 0.3); fresh(); r = vote('PlugUser'); op.run('say x'); none = owned('PlugUser')
    user.send(12, vi(0)); wait(user, 'Thank you', 3.0)
    expect(r == {'status': 'ok'} and not none and owned('PlugUser') == '2', f'who is dead gets it when they live again ({r}, {none}, {user.chat[-2:]}, {owned("PlugUser")})')

    # The port is free again after a reload, and lines that were open are cut.
    s, c = call(); reload(op); cut = hear(s); s.close(); fresh(); ok = vote('PlugUser'); kept = os.path.getmtime(os.path.join(mine, 'token.txt')) == before
    expect(cut in (b'<end>', b'<cut>') and ok == {'status': 'ok'} and kept, f'it listens again after a reload, with the same token ({cut}, {ok}, {kept})')
    config(port + 1); reload(op); r = re.sub('§.', '', ' '.join(op.run('votes')))
    try: socket.create_connection(('127.0.0.1', port + 1), 1).close(); shut = False
    except OSError: shut = True
    try: socket.create_connection(('127.0.0.1', port), 1).close(); shut = False
    except OSError: pass
    expect('has not allowed' in r and shut, f'a port the owner did not list stays shut ({r}, {shut})')
    config(port); op.run('clear @a minecraft:diamond'); op.run('tag PlugUser remove voter')

def wagon(op, user):
    """Freight wagons, moving structures (API 0.84): hoppers of the world load and unload one, and
    arrows stick in it and go along."""
    x, y, z = 1240, -60, 1240
    at = {}
    def heard():
        """Where the client has each entity by now."""
        news, op.pk[:] = list(op.pk), []
        for p, d in news:
            if p == 1:
                e, j = rvi(d, 0); ty, j = rvi(d, j + 16); at[e] = [ty, *struct.unpack('>ddd', d[j:j+24])]
            elif p == POSITION_SYNC:
                e, j = rvi(d, 0); _, j = rvi(d, j)
                if e in at: at[e][1:] = struct.unpack('>ddd', d[j:j+24])
            elif p in (MOVE_POS, MOVE_POS_ROT):
                e, j = rvi(d, 0)
                if e in at: at[e][1:] = [a + b for a, b in zip(at[e][1:], javabot.read_delta(d, j)[0])]
    def there(what): return passed(op, what)
    def place(what, secs=0.25):
        r = list(op.run(f'data get entity {what} Pos', secs)); heard()
        return [float(v) for v in re.findall(r'(-?[\d.]+(?:E-?\d+)?)d', ' '.join(r))]
    def held(cx, cy, cz): return sum(int(n) for n in re.findall(r'count: (\d+)', ' '.join(op.run(f'data get block {cx} {cy} {cz} Items', 0.25))))
    car, arrow = f'@e[type=block_display,x={x},y={y},z={z},distance=..60,limit=1]', f'@e[type=arrow,x={x},y={y},z={z},distance=..60,limit=1]'
    op.run('gamemode creative'); op.run('clear'); op.run(f'tp PlugOp {x}.5 {y} {z}.5 -90 0', 1.5)
    op.run(f'fill {x - 6} {y} {z - 12} {x + 30} {y + 9} {z + 12} air'); op.run(f'fill {x - 6} {y - 1} {z - 12} {x + 30} {y - 1} {z + 12} grass_block')
    op.run(f'kill {car}'); op.run('kill @e[type=arrow]'); op.run('kill @e[type=item]')
    # One end of the line, with a hopper over the barrel, and the other with one under it.
    op.run(f'setblock {x + 19} {y - 2} {z} barrel'); op.run(f'setblock {x + 19} {y - 1} {z} hopper[facing=down]')
    op.run(f'setblock {x + 3} {y + 1} {z} hopper[facing=down]{{Items:[{{Slot:0b,id:"minecraft:dirt",count:9}}]}}')
    op.pump(1.5); before = held(x + 3, y + 1, z)
    user.run('wagon 16', 0.4); op.pk.clear(); r = list(op.run('wagon 16', 0.3))
    expect(before == 9 and any('nknown' in c or 'ermission' in c for c in user.chat) and any('Off it goes' in c for c in r), f'an operator gets a wagon ({before}, {user.chat}, {r})')
    began = time.time()
    while time.time() - began < 6 and held(x + 3, y + 1, z): op.pump(0.2)
    aboard = place(car)
    expect(held(x + 3, y + 1, z) == 0 and time.time() - began < 6 and aboard == [x + 3.5, y + 0.5, z + 0.5], f'the hopper over it loads it before it leaves ({time.time() - began:.1f} s, {aboard})')
    # On its way an arrow hits its side, below the target: the wagon goes on with it.
    while time.time() - began < 9 and place(car, 0.1)[0] < x + 4: pass
    now = place(car, 0.1)
    op.run('summon arrow %.2f %.2f %.2f {Motion:[0.0,0.0,-2.5],NoGravity:1b,pickup:1b}' % (now[0] + 1.4, y + 0.5, z + 4.5), 0.25); heard()
    one = (place(car, 0.1), place(arrow, 0.1))
    two = (place(car), place(arrow)); op.pump(2.0); heard(); three = (place(car), place(arrow))
    off = [[a - c for a, c in zip(who, on)] for on, who in (two, three)]
    # (The two are asked for one after the other, some ticks apart while it moves.)
    expect(all(len(v) == 3 for v in (*one, *two, *three)) and three[0][0] == x + 19.5 and abs(three[1][2] - (z + 2.05)) < 0.02 and abs(off[1][0]) < 1.51 and one[0][0] < x + 19.5 and three[1][0] > one[1][0] + 0.5,
           f'an arrow sticks in its side and goes along ({one}, {two}, {three})')
    seen = [v[1:] for v in at.values() if abs(v[3] - (z + 2.05)) < 0.02 and abs(v[2] - three[1][1]) < 0.05]
    expect(any(max(abs(a - b) for a, b in zip(v, three[1])) < 0.02 for v in seen), f'and players see it there ({seen}, {three[1]})')
    began = time.time()
    while time.time() - began < 6 and held(x + 19, y - 2, z) < 9: op.pump(0.2)
    expect(held(x + 19, y - 2, z) == 9, f'the hopper under the other end unloads it ({held(x + 19, y - 2, z)})')
    # The target on its side stops it, and sends it on again.
    began = time.time()
    while time.time() - began < 8 and place(car)[0] > x + 18: op.pump(0.05)
    def shoot(what='arrow', extra=''):
        now = place(car)
        op.run('summon %s %.2f %.2f %.2f {Motion:[0.0,0.0,-2.5],NoGravity:1b%s}' % (what, now[0], y + 1.5, z + 5.5, extra), 0.4)
    # (It goes a quarter of a block a tick: straight ahead of where it was is too late, so stand still first.)
    hits = 0
    for lead in (0.0, -0.5, 0.5, -1.0):
        now = place(car); op.sounds.clear()
        op.run('summon arrow %.2f %.2f %.2f {Motion:[0.0,0.0,-2.5],NoGravity:1b}' % (now[0] - 0.6 + lead, y + 1.5, z + 2.4), 0.4)
        if any(n == 'minecraft:block.bell.use' for n, *_ in op.sounds): hits = 1; break
    stood = place(car); op.pump(1.0); still = place(car)
    expect(hits and stood == still and x + 3.5 < stood[0] < x + 19.5, f'an arrow in its target stops it on the way ({stood}, {still})')
    op.run('kill @e[type=snowball]'); shoot('snowball'); op.pump(0.3); ball = place('@e[type=snowball,limit=1]')
    expect(len(ball) == 3 and ball[2] < z - 3, f'a snowball flies through it, as the plugin wants ({ball})')
    # Who walks up to it takes the arrow out.
    op.run('clear'); op.run('gamemode survival'); three = place(arrow)
    held_before = there('if items entity PlugOp container.* arrow')
    op.run('tp PlugOp %.2f %d %.2f 180 0' % (still[0] + 1.6, y, z + 2.9), 1.2)
    got = there('if items entity PlugOp container.* arrow'); op.run('gamemode creative')
    expect(not held_before and got, f'a player pulls an arrow out of it ({three}, {place("PlugOp")})')
    op.run(f'tp PlugOp {x}.5 {y} {z + 8}.5 -90 0', 0.4)
    shoot(); op.pump(1.0); on = place(car)
    expect(abs(on[0] - still[0]) > 0.3, f'one more hit sends it on ({still}, {on})')
    began = time.time()
    while time.time() - began < 6 and place(car)[0] > x + 3.5: op.pump(0.2)
    op.run(f'setblock {x + 3} {y + 1} {z} hopper[facing=down]{{Items:[{{Slot:0b,id:"minecraft:apple",count:2}}]}}', 1.5)
    op.run(f'tp PlugOp {x}.5 {y} {z}.5 -90 0', 0.4); r = list(op.run('wagon gone', 0.5))
    lies = there('if entity @e[type=item,nbt={Item:{id:"minecraft:apple"}}]') or there('if items entity PlugOp container.* apple')
    expect(any('gone' in c for c in r) and there(f'unless entity {car}') and lies, f'/wagon gone leaves what was in it ({r}, {lies})')
    op.run(f'fill {x - 6} {y} {z - 12} {x + 30} {y + 9} {z + 12} air'); op.run(f'fill {x + 19} {y - 2} {z} {x + 19} {y - 1} {z} grass_block'); op.run('clear'); op.run('kill @e[type=item]'); op.run('kill @e[type=arrow]')

def runes(op, user):
    """Enchantments of a plugin's own: the names a Java game is told, one put on by command, by an enchanting table and at
    an anvil, and what they do."""
    fy, x, z, SNOWBALL = -60, 840, 400, 125
    op.run('gamerule spawn_mobs false'); op.run('gamemode creative'); op.run('gamerule natural_health_regeneration false')
    op.run(f'tp PlugOp {x}.5 {fy} {z}.5', 1.2)
    op.run(f'fill {x - 6} {fy} {z - 6} {x + 6} {fy + 6} {z + 8} air'); op.run('kill @e[type=item]'); op.run('clear')
    def said(what, t=0.3): return ' '.join(op.run(what, t))
    def face(at): op.look(*op.look_at(at[0] + 0.5, at[1] + 0.5, at[2] + 0.5)); op.pump(0.3)
    def lies(item): return passed(op, f'if entity @e[type=item,distance=..12,nbt={{Item:{{id:"minecraft:{item}"}}}}]')

    # The registry a game gets as it joins has them, with the names that show on items.
    names = b''.join(d for d in op.registries if d.startswith(st('minecraft:enchantment')))
    told = [n for n in ('ember', 'leap', 'thirst', 'rust', 'echo') if st(f'runes:{n}') in names]
    expect(len(told) == 5 and b'Ember Touch' in names and b'Curse of Rust' in names, f'a Java game is told of the enchantments and their names ({told})')

    # By command, on what takes it. A pickaxe then smelts what it digs.
    op.run('gamemode survival'); op.run('item replace entity PlugOp hotbar.0 with minecraft:iron_pickaxe'); op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    r = said('enchant PlugOp runes:ember'), said('enchant PlugOp minecraft:silk_touch'), said('enchant PlugOp runes:thirst')
    ore = (x - 2, fy, z + 1)
    op.run('setblock %d %d %d minecraft:iron_ore' % ore); face(ore)
    op.dig_seq += 1; op.send(41, vi(0) + javabot.pos_long(*ore) + bytes([1]) + vi(op.dig_seq)); op.pump(1.2)
    op.dig_seq += 1; op.send(41, vi(3) + javabot.pos_long(*ore) + bytes([1]) + vi(op.dig_seq)); op.pump(0.6)
    has = [passed(op, f'if items entity PlugOp container.* minecraft:{i}') or lies(i) for i in ('iron_ingot', 'raw_iron')]
    expect('Ember Touch' in r[0] and 'Applied' in r[0] and not any('Applied' in t for t in r[1:]) and has == [True, False], f'/enchant puts Ember Touch on a pickaxe, not beside it Silk Touch, and it smelts ore ({r}, {has})')
    op.run('kill @e[type=item]'); op.run('clear')

    # An enchanting table: a wand gets nothing but Echo, and shoots once more for each level.
    table = (x, fy, z + 2)
    op.run('setblock %d %d %d enchanting_table' % table); op.run('experience set PlugOp 30 levels')
    op.run(f'fill {x - 2} {fy} {z + 4} {x + 2} {fy + 1} {z + 4} bookshelf')
    op.run('give PlugOp runes:wand'); op.run('item replace entity PlugOp hotbar.1 with minecraft:lapis_lazuli 9'); op.send(54, struct.pack('>h', 8)); op.pump(0.2)
    face(table); op.pk.clear(); op.use_on(*table, 1); op.pump(0.6)
    win = screen(op)[0]
    if win: op.window = win
    op.pk.clear()
    op.click(29, 0, 1); op.click(30, 0, 1); op.pump(0.6)   # (the screen has 2 slots, then the backpack's 27: 29 is hotbar.0)
    shows = {}
    for d in op.got(20):
        _, j = rvi(d, 0); prop, value = struct.unpack('>hh', d[j:j + 4]); shows[prop] = value
    costs, hints, levels = [shows.get(i, 0) for i in range(3)], [shows.get(4 + i, -1) for i in range(3)], [shows.get(7 + i, -1) for i in range(3)]
    op.send(17, vi(win or 0) + vi(2)); op.pump(0.6); op.close(); op.pump(0.3)
    item = said('data get entity PlugOp Inventory', 0.5)
    level = int((re.findall(r'"runes:echo": (\d+)', item) or ['0'])[0])
    expect(win and costs[2] and len(set(hints)) == 1 and hints[0] >= 0 and level == levels[2] >= 1, f'an enchanting table offers a wand Echo, and gives it ({costs}, {hints}, {levels}, {item})')
    op.run('clear'); op.run('give PlugOp runes:wand[enchantments={"runes:echo":3}]'); op.run('tp PlugOp ~ ~ ~ 180 -30', 0.4); op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.events.clear(); op.use_item(180.0, -30.0); op.pump(0.6)
    snowballs = [e for e in op.events if e[0] == 'add_entity' and e[2] == SNOWBALL]
    expect(len(snowballs) == 4, f'a wand with Echo III shoots four times at once ({len(snowballs)})')

    # Boots that leap: the player's own game is told of the strength.
    op.run('clear'); op.pk.clear()
    op.run('item replace entity PlugOp armor.feet with minecraft:iron_boots[enchantments={"runes:leap":3}]', 0.5)
    sent = any(b'runes:enchantment.leap.0' in d for p, d in op.pk)
    jump = re.findall(r'is ([\d.]+)', said('attribute PlugOp minecraft:jump_strength get'))
    expect(sent and jump and abs(float(jump[0]) - 0.672) < 0.001, f'boots with Leap III jump more than half as high again ({jump}, {sent})')

    # Thirst: a blow heals who gives it.
    op.run('clear'); op.run('item replace entity PlugOp hotbar.0 with minecraft:iron_sword[enchantments={"runes:thirst":2}]')
    op.run('damage PlugOp 10 minecraft:magic', 0.4)
    op.events.clear(); op.run(f'summon husk {x}.5 {fy} {z - 2}.5 {{NoAI:1b,Tags:["thirsty"]}}', 0.8)
    mob = [e[1] for e in op.events if e[0] == 'add_entity']; before = op.health
    op.look(180.0, 0.0); op.pump(0.2)
    if mob: op.send(1, vi(mob[-1])); op.send(46, b''); op.pump(0.6)
    expect(mob and before and op.health == before + 2, f'a sword with Thirst II gives a heart back at each blow ({before} to {op.health})')
    op.run('kill @e[tag=thirsty]'); op.run('effect give PlugOp instant_health 1 5'); op.run('gamemode creative'); op.run('clear'); op.run('experience set PlugOp 0 levels')
    op.run(f'fill {x - 6} {fy} {z - 6} {x + 6} {fy + 6} {z + 8} air'); op.run('kill @e[type=item]'); op.run('gamerule natural_health_regeneration true'); op.run('gamerule spawn_mobs true')

def vats(op, user):
    """Liquids of a plugin's own: how each height of one looks, how far they flow and what they harden to, their buckets,
    and what they do to who and what is in them."""
    fy, x, z = -60, 880, 400
    op.run('gamerule spawn_mobs false'); op.run('gamemode creative'); op.run('gamerule natural_health_regeneration false')
    op.run(f'tp PlugOp {x}.5 {fy} {z + 6}.5 180 40', 1.2)
    def said(what, t=0.3): return ' '.join(op.run(what, t))
    def is_(at, block): return passed(op, 'if block %d %d %d %s' % (*at, block))
    def area():
        op.run(f'fill {x - 8} {fy} {z - 8} {x + 8} {fy + 4} {z + 8} air'); op.run(f'fill {x - 8} {fy - 3} {z - 8} {x + 8} {fy - 1} {z + 8} stone'); op.run('kill @e[type=item]')
    area(); op.run('clear')
    at = (x, fy, z)
    def put(block):
        """The state the client is told of a block put there as it is."""
        op.run('setblock %d %d %d minecraft:air strict' % at, 0.05); op.events.clear()
        op.run('setblock %d %d %d %s strict' % (*at, block), 0.15)
        return (updates(op, at) or [-100000])[-1]

    # A state of its own for each height, those one swims in as a kelp's, which has water in it.
    pack = zipfile.ZipFile(io.BytesIO(http(op.pack['url'])[1])); name = 'assets/minecraft/blockstates/%s.json'
    read, drawn = flat_looks({b: json.loads(pack.read(name % b))['variants'] for b in FLATS if name % b in pack.namelist()}, put)
    seen, wrong = [], []
    for liquid in ('honey', 'acid'):
        for level in range(10):
            state, high = put(f'vats:{liquid}[level={level}]'), min(level, 8)
            seen.append(state)
            if drawn(state) != (f'vats:block/{f"liquid_{high}/" if high else ""}{liquid}', 0) or (read(state)[0] == 'kelp') != (level in (0, 9)): wrong.append((liquid, level, read(state), drawn(state)))
    expect(not wrong and len(set(seen)) == 20, f'each height of a liquid has a look of its own, with water in it where it is deep ({len(set(seen))}, {wrong[:3]})')
    icon = struct.unpack('>II', pack.read('assets/vats/textures/item/honey.png')[16:24])
    names = json.loads(pack.read('assets/vats/models/block/liquid_4/honey.json'))['elements'][0]['to']
    expect(icon == (16, 16) and abs(names[1] - 7.11) < 0.01, f'the pack has a bucket for it, and a lower box for less of it ({icon}, {names})')

    # Honey creeps three blocks, a second for each, and sets where it meets water.
    area(); op.run('setblock %d %d %d vats:honey' % at, 0.5)
    early = is_((x + 1, fy, z), 'air'); op.pump(4.5)
    far = [is_((x + d, fy, z), b) for d, b in ((0, 'vats:honey[level=0]'), (1, 'vats:honey[level=2]'), (3, 'vats:honey[level=6]'), (4, 'air'))]
    op.run('setblock %d %d %d air' % at, 6.5)
    gone = [is_((x + d, fy, z), 'air') for d in (1, 2, 3)]
    op.run('setblock %d %d %d vats:honey' % at); op.run(f'setblock {x + 1} {fy} {z} water', 0.5)
    hard = is_(at, 'honeycomb_block')
    expect(early and all(far) and hard and all(gone), f'honey creeps three blocks far, dries up without its source, and sets next to water ({early}, {far}, {gone}, {hard})')
    area()

    # Its bucket: made from a block of honey, poured out, and filled again.
    op.run('gamemode survival'); op.send(54, struct.pack('>h', 0))
    op.run(f'tp PlugOp {x}.5 {fy} {z + 2}.5', 0.5)
    op.run('item replace entity PlugOp hotbar.0 with vats:honey'); op.pump(0.2)
    def use(spot):
        yaw, pitch = op.look_at(*spot); op.look(yaw, pitch); op.pump(0.2); op.use_item(yaw, pitch); op.pump(0.5)
    def has(item): return passed(op, f'if items entity PlugOp hotbar.0 {item}')
    full = has('vats:honey')
    use((x + 0.5, fy, z + 0.5)); poured = is_(at, 'vats:honey[level=0]') and has('minecraft:bucket')
    use((x + 0.5, fy + 0.5, z + 0.5)); taken = not is_(at, 'vats:honey[level=0]') and has('vats:honey')
    r = said('data get entity PlugOp SelectedItem')
    expect(full and poured and taken and 'Honey Bucket' in r, f'a bucket of it is poured out and filled again ({full}, {poured}, {taken}, {r})')
    op.run('clear'); op.run('gamemode creative'); area()

    # A vat of each in the ground: who falls into the acid is hurt, honey slows them down and heals.
    vat = lambda dx, liquid: op.run(f'fill {x + dx} {fy - 3} {z} {x + dx} {fy - 1} {z} vats:{liquid}')
    vat(-3, 'acid'); vat(3, 'honey')
    deep = [is_((x - 3, fy - d, z), f'vats:acid[level={l}]') for d, l in ((1, 0), (2, 9), (3, 9))]
    op.run('effect clear PlugOp'); op.run('effect give PlugOp instant_health 1 5'); op.run('gamemode survival'); op.pump(0.3)
    before = op.health
    op.run(f'tp PlugOp {x - 2.5} {fy - 3} {z}.5', 1.3); hurt = op.health
    op.run(f'tp PlugOp {x + 3.5} {fy - 3} {z}.5', 1.0)
    effects = re.findall(r'id: "minecraft:(\w+)"', said('data get entity PlugOp active_effects'))
    op.run(f'tp PlugOp {x}.5 {fy} {z + 6}.5', 0.6); op.run('gamemode creative')
    expect(all(deep) and before and hurt is not None and before - 12 <= hurt <= before - 4 and sorted(effects) == ['regeneration', 'slowness'],
           f'acid hurts who is in it, honey holds on to them and heals ({deep}, {before}, {hurt}, {effects})')

    # What is thrown into the acid dissolves, and ore comes out as twice as many ingots.
    def lies(item): return sum(int(n) for l in op.run(f'execute as @e[type=item,distance=..12] if items entity @s contents minecraft:{item} run data get entity @s Item.count') for n in re.findall(r': (\d+)', l))
    for item, n in (('dirt', 5), ('raw_iron', 3)): op.run(f'summon item {x - 2.5} {fy - 1} {z}.5 {{Item:{{id:"minecraft:{item}",count:{n}}},PickupDelay:32767s}}')
    op.pump(1.5)
    left = {i: lies(i) for i in ('dirt', 'raw_iron', 'iron_ingot')}
    expect(left == {'dirt': 0, 'raw_iron': 0, 'iron_ingot': 6}, f'acid dissolves dirt and makes two ingots of a raw one ({left})')
    area(); op.run(f'fill {x - 8} {fy - 1} {z - 8} {x + 8} {fy - 1} {z + 8} grass_block'); op.run('effect clear PlugOp'); op.run('effect give PlugOp instant_health 1 5')
    op.run('gamerule natural_health_regeneration true'); op.run('gamerule spawn_mobs true')

def tag_blocks(data, tag, registry='minecraft:block'):
    """The numbers of the blocks (or of what another registry has) in one of the tags a client was told of."""
    registries, j = rvi(data, 0)
    for _ in range(registries):
        n, j = rvi(data, j); of = data[j:j+n].decode(); j += n
        tags, j = rvi(data, j)
        for _ in range(tags):
            n, j = rvi(data, j); name = data[j:j+n].decode(); j += n
            count, j = rvi(data, j); ids = []
            for _ in range(count): i, j = rvi(data, j); ids.append(i)
            if (of, name) == (registry, tag): return set(ids)
    return set()

def rigging(op, user):
    """What hangs and what one climbs, of a plugin (API 0.76): how a rope, a ladder, a lantern and a gauge look
    in every way they hang, that the client climbs in the rope, what they sound like, and what the plugin does with them."""
    fy, x, z = -60, 960, 400
    op.run('gamerule spawn_mobs false'); op.run('gamemode creative'); op.run('clear')
    op.run(f'tp PlugOp {x}.5 {fy} {z + 4}.5 180 0', 1.2)
    def is_(at, block): return passed(op, 'if block %d %d %d %s' % (*at, block))
    def area():
        op.run(f'fill {x - 8} {fy} {z - 8} {x + 8} {fy + 8} {z + 8} air'); op.run('kill @e[type=item]')
    area(); at = (x, fy + 1, z)
    def put(block):
        """The state the client is told of a block put there as it is."""
        op.run('setblock %d %d %d minecraft:air strict' % at, 0.05); op.events.clear()
        op.run('setblock %d %d %d %s strict' % (*at, block), 0.15)
        return (updates(op, at) or [-100000])[-1]

    # Each state is one of a vanilla block no real one is sent as, and the pack draws it as the plugin's.
    pack = zipfile.ZipFile(io.BytesIO(http(op.pack['url'])[1]))
    files = {b: json.loads(pack.read(f'assets/minecraft/blockstates/{b}.json')) for b in ('waxed_copper_chain', 'waxed_copper_lantern', 'cave_vines', 'crimson_shelf', 'warped_shelf', 'kelp')}
    chain, lantern = put('minecraft:waxed_oxidized_copper_chain[axis=x,waterlogged=true]') - 7 * 6, put('minecraft:waxed_oxidized_copper_lantern[hanging=true,waterlogged=true]') - 7 * 4
    copper = [put(f'minecraft:waxed_copper_{b}') for b in ('chain[axis=x,waterlogged=true]', 'lantern[hanging=true,waterlogged=true]')]
    first = {'waxed_copper_chain': chain + 4 * 6, 'waxed_copper_lantern': lantern + 4 * 4, 'cave_vines': put('minecraft:cave_vines[age=0,berries=true]'), 'kelp': put('minecraft:kelp[age=0]'),
             **{b: put(f'minecraft:{b}[facing=north,powered=true,side_chain=unconnected,waterlogged=true]') for b in ('crimson_shelf', 'warped_shelf')}}
    expect(copper == [chain, lantern], f'a real waxed copper chain or lantern is sent as one without wax ({copper}, {chain}, {lantern})')
    def drawn(state):
        """The block a state is one of, whether it stands in water, and the model it is drawn with and how that is turned."""
        for b, base in first.items():
            if not base <= state < base + len(states_of(b)): continue
            props = dict(kv.split('=') for kv in states_of(b)[state - base].split(','))
            fits = lambda when: all(props.get(k) in str(v).split('|') for k, v in when.items())
            if 'variants' in files[b]: found = [v for k, v in files[b]['variants'].items() if fits(dict(kv.split('=') for kv in k.split(',') if kv))]
            else: found = [p['apply'] for p in files[b]['multipart'] if any(map(fits, p.get('when', {'OR': [{}]})['OR']))]
            return b, b == 'kelp' or props.get('waterlogged') == 'true', [(v['model'], v.get('x', 0), v.get('y', 0)) for v in found]
        return None, None, state
    want, turn = {}, {'north': 0, 'east': 90, 'south': 180, 'west': 270}
    for wet in (False, True):
        w = f'waterlogged={str(wet).lower()}'
        for axis, how in (('y', (0, 0)), ('x', (90, 90)), ('z', (90, 0))): want[f'rope[axis={axis},{w}]'] = ('waxed_copper_chain', wet, [('rigging:block/chain/rope', *how)])
        for f, y in turn.items(): want[f'iron_ladder[facing={f},{w}]'] = ('kelp' if wet else 'cave_vines', wet, [('rigging:block/ladder/iron_ladder', 0, y)])
        for hanging in FLAG: want[f'ember_lantern[hanging={hanging},{w}]'] = ('waxed_copper_lantern', wet, [('rigging:block/lantern%s/ember_lantern' % ('_hanging' if hanging == 'true' else ''), 0, 0)])
    for f, y in turn.items():
        for i, level in enumerate(('empty', 'some', 'most', 'full')): want[f'gauge[facing={f},level={level}]'] = ('warped_shelf' if level == 'full' else 'crimson_shelf', False, [('rigging:block/gauge' + (f'-{i}' if i else ''), 0, y)])
    seen = {b: put(f'rigging:{b}') for b in want}
    wrong = [(b, drawn(seen[b]), w) for b, w in want.items() if drawn(seen[b]) != w]
    expect(not wrong and len(set(seen.values())) == len(want) == 34, f'each way they hang is a state of its own with their picture on it ({len(set(seen.values()))}, {len(wrong)}, {wrong[:4]})')
    models = {n: json.loads(pack.read(f'assets/rigging/models/block/{n}.json')) for n in ('chain/rope', 'ladder/iron_ladder', 'lantern/ember_lantern')}
    icons = [struct.unpack('>II', pack.read(f'assets/rigging/textures/item/{n}.png')[16:24]) for n in ('rope', 'ember_lantern')]
    expect(all(set(m.get('textures', {}).values()) == {f'rigging:block/{n.split("/")[1]}'} and m['parent'].startswith('minecraft:block/') for n, m in models.items()) and icons == [(32, 32)] * 2, f'drawn as the game draws its own, with flat pictures for the items ({models}, {icons})')

    # The client climbs where a tag says so: what ropes are sent as is in it, beside the game's.
    climbed, chains = tag_blocks(op.tags or b'\0', 'minecraft:climbable'), tag_blocks(op.tags or b'\0', 'minecraft:chains')
    expect(len(climbed) == 10 and len(climbed & chains) == 1, f'the client is told that one climbs in it ({sorted(climbed)}, {sorted(chains)})')

    # A rope hung from a beam, and let down until it comes to the ground.
    def hold(item, n=1): op.run(f'item replace entity PlugOp hotbar.0 with rigging:{item} {n}'); op.send(54, struct.pack('>h', 0)); op.pump(0.1)
    def count(item): return sum(int(n) for l in op.run(f'clear PlugOp rigging:{item} 0') for n in re.findall(r'Found (\d+)', l))
    area(); op.run('setblock %d %d %d oak_planks' % (x, fy + 4, z)); op.run('gamemode survival'); hold('rope', 10)
    op.run(f'tp PlugOp {x}.5 {fy} {z + 2}.5 180 0', 0.5)
    op.sounds.clear(); op.use_on(x, fy + 4, z, 0); op.pump(0.3)
    heard = [(n, v, p) for n, _, _, v, p in op.sounds if n.startswith('rigging:')]
    hung = [is_((x, fy + 3, z), 'rigging:rope[axis=y]')]
    for _ in range(4): op.use_on(x, fy + 3, z, 3); op.pump(0.3)
    hung += [is_((x, fy + d, z), 'rigging:rope[axis=y]') for d in (2, 1, 0)] + [is_((x, fy + 3, z + 1), 'air'), count('rope') == 6]
    expect(all(hung), f'a rope is hung up and let down block by block to the ground ({hung})')
    expect(heard == [('rigging:creak', 1.0, 0.8)], f'and creaks, with the sound of the plugin ({heard})')
    # Cut at the top: all of it comes down, and somebody else hears it too.
    op.run(f'tp PlugUser {x + 3}.5 {fy} {z + 2}.5', 0.5)
    op.run('gamemode creative'); user.catch_up(); user.sounds.clear()
    had = count('rope'); op.dig(x, fy + 3, z); op.pump(0.8); user.pump(0.4)
    down = [is_((x, fy + d, z), 'air') for d in range(4)]
    lies = sum(int(n) for l in op.run('execute as @e[type=item,distance=..12] run data get entity @s Item.count') for n in re.findall(r': (\d+)', l)) + count('rope') - had
    heard = [n for n, *_ in user.sounds if n == 'rigging:creak']
    expect(all(down) and lies == 3 and len(heard) >= 1, f'a rope that is cut comes down ({down}, {lies}, {heard})')

    # A ladder on the side of the beam, a lantern under it and a gauge on a chest.
    area(); op.run('clear'); op.run('setblock %d %d %d oak_planks' % (x, fy + 3, z)); op.run('setblock %d %d %d chest[facing=south]' % (x, fy, z))
    hold('iron_ladder'); op.use_on(x, fy + 3, z, 3); op.pump(0.2)
    hold('ember_lantern'); op.use_on(x, fy + 3, z, 0); op.pump(0.2)
    hold('gauge'); op.sneak(True); op.pump(0.1); op.use_on(x, fy, z, 3); op.pump(0.2); op.sneak(False)
    gauge = (x, fy, z + 1)
    there = [is_((x, fy + 3, z + 1), 'rigging:iron_ladder[facing=south]'), is_((x, fy + 2, z), 'rigging:ember_lantern[hanging=true]'), is_(gauge, 'rigging:gauge[facing=south,level=empty]')]
    expect(all(there), f'a ladder hangs on the side of a block, a lantern under it and a gauge on a chest ({there})')
    levels = []
    for slots in (1, 14, 27):
        for i in range(slots): op.run(f'item replace block {x} {fy} {z} container.{i} with dirt', 0.03)
        op.pump(1.0); levels.append(next((l for l in ('empty', 'some', 'most', 'full') if is_(gauge, f'rigging:gauge[facing=south,level={l}]')), None))
    op.pk.clear(); op.use_on(*gauge, 3); op.pump(0.4); told = bars(op)
    op.run('data remove block %d %d %d Items' % (x, fy, z), 1.0); levels.append(is_(gauge, 'rigging:gauge[level=empty]'))
    expect(levels == ['some', 'most', 'full', True] and any('27 of 27' in t for t in told), f'the gauge shows how full the chest is ({levels}, {told})')
    op.sounds.clear(); user.sounds.clear()
    op.run('setblock %d %d %d air destroy' % (x, fy + 2, z)); user.pump(0.4)
    fizz = [(n, v, p) for n, _, _, v, p in op.sounds if 'fire.extinguish' in n]
    op.run('setblock %d %d %d air' % (x, fy, z)); op.run('setblock %d %d %d air' % (x, fy + 3, z), 0.5)
    gone = [is_(gauge, 'air'), is_((x, fy + 3, z + 1), 'air')]
    expect(all(gone) and fizz == [('minecraft:block.fire.extinguish', 1.0, 1.12)], f'they drop when what they hang on goes, and a lantern goes out with a hiss ({gone}, {fizz})')
    area(); op.run('clear'); op.run('gamerule spawn_mobs true')

def fixings(op, user):
    """A button, a lever and a torch of a plugin (API 0.112, also of the rigging example): what the client is
    shown for them on floors, ceilings and walls, and that they work as the game's do."""
    fy, x, z = -60, 980, 400
    op.run('gamerule spawn_mobs false'); op.run('gamemode creative'); op.run('clear')
    op.run(f'tp PlugOp {x}.5 {fy} {z + 4}.5 180 0', 1.2)
    def is_(at, block): return passed(op, 'if block %d %d %d %s' % (*at, block))
    def area():
        op.run(f'fill {x - 6} {fy} {z - 6} {x + 6} {fy + 6} {z + 3} air'); op.run('kill @e[type=item]')
    area(); at = (x, fy + 1, z)
    def put(block):
        """The state the client is told of a block put there as it is, and the pictures it is told of in its place."""
        op.run('setblock %d %d %d minecraft:air strict' % at, 0.05); op.events.clear(); op.pk.clear()
        op.run('setblock %d %d %d %s strict' % (*at, block), 0.15)
        drawn = [d for p, d in op.pk if p == SET_ENTITY_DATA and b'rigging:' in d]
        return (updates(op, at) or [-100000])[-1], [re.search(rb'rigging:[a-z_/]+(-\d+)?', d)[0].decode() for d in drawn]
    pack = zipfile.ZipFile(io.BytesIO(http(op.pack['url'])[1]))
    real = {'polished_blackstone_button': 'face=floor,facing=north,powered=true', 'tripwire_hook': 'attached=true,facing=north,powered=true',
            'weeping_vines': 'age=0', 'sugar_cane': 'age=0', 'oak_sapling': 'stage=0'}
    files = {b: json.loads(pack.read(f'assets/minecraft/blockstates/{b}.json'))['variants'] for b in real if f'assets/minecraft/blockstates/{b}.json' in pack.namelist()}
    base = {b: put(f'minecraft:{b}[{real[b]}]')[0] for b in files}
    PROPS.setdefault('oak_sapling', [('stage', ['0', '1'])])
    def seen(state):
        for b, first in base.items():
            if not first <= state < first + len(states_of(b)): continue
            v = files[b][states_of(b)[state - first]]
            return b, v['model'], v.get('x', 0), v.get('y', 0)
        return None, state, 0, 0

    # On floors and ceilings a button is another button, a lever a plant or a vine and a torch a plant.
    turn = {'north': 0, 'east': 90, 'south': 180, 'west': 270}
    wrong = []
    for face, facing, on in [(a, b, c) for a in ('floor', 'ceiling') for b in turn for c in FLAG]:
        x_, y_ = (0, turn[facing]) if face == 'floor' else (180, (turn[facing] + 180) % 360)
        got, extra = put(f'rigging:brass_button[face={face},facing={facing},powered={on}]')
        b, model, rx, ry = seen(got)
        # (From its other side it looks the same.)
        if (b, model, rx, ry % 180, extra) != ('polished_blackstone_button', 'rigging:block/button%s/brass_button' % ('_pressed' if on == 'true' else ''), x_, y_ % 180, []): wrong.append((face, facing, on, seen(got), extra))
        got, extra = put(f'rigging:belaying_pin[face={face},facing={facing},powered={on}]')
        b, model, rx, ry = seen(got)
        # (And one that is on as one that is off does from its other side.)
        if model not in ('rigging:block/lever/belaying_pin', 'rigging:block/lever_on/belaying_pin') or b not in ('sugar_cane', 'oak_sapling', 'weeping_vines') \
                or (rx, ry) != (x_, y_ if model.startswith('rigging:block/lever_on') == (on == 'true') else (y_ + 180) % 360) or extra: wrong.append((face, facing, on, seen(got), extra))
    torches = [put(f'rigging:signal_light[facing=up,lit={lit}]') for lit in FLAG]
    torches = [(seen(s)[0] in ('sugar_cane', 'oak_sapling'), seen(s)[1], extra) for s, extra in torches]
    expect(not wrong and torches == [(True, 'rigging:block/torch/signal_light', []), (True, 'rigging:block/torch/signal_light-1', [])],
           f'buttons, levers and torches on floors and ceilings are blocks with their looks ({len(wrong)}, {wrong[:3]}, {torches})')
    # On walls: the one hook each way is not enough for three, so an entity has their look.
    wrong = []
    for facing in turn:
        for block, model in [('brass_button[face=wall,facing=%s,powered=true]', 'button_pressed/brass_button'), ('belaying_pin[face=wall,facing=%s,powered=false]', 'lever/belaying_pin'),
                             ('signal_light[facing=%s,lit=true]', 'torch_wall/signal_light'), ('signal_light[facing=%s,lit=false]', 'torch_wall/signal_light-1')]:
            got, extra = put('rigging:' + block % facing)
            want = base['tripwire_hook'] + offset('tripwire_hook', f'attached=false,facing={facing},powered=true')
            if got != want or len(extra) != 1: wrong.append((block % facing, got, want, extra))
    expect(not wrong, f'on walls the client is told of a hook with an entity for the look ({len(wrong)}, {wrong[:3]})')
    names = pack.namelist()
    icons = [n for n in ('belaying_pin', 'signal_light') if f'assets/rigging/textures/item/{n}.png' in names]
    models = {n: json.loads(pack.read(f'assets/rigging/models/block/{n}.json')) for n in ('button/brass_button', 'lever/belaying_pin', 'lever_on/belaying_pin', 'torch/signal_light', 'torch_wall/signal_light-1')}
    parents = [m['parent'].split('/')[-1] for m in models.values()]
    expect(parents == ['button', 'lever_on', 'lever', 'template_torch', 'template_torch_wall'] and len(icons) == 2, f'drawn as the game draws its own, with flat pictures for the items ({parents}, {icons})')

    # A button on a wall with a lamp behind it, by hand.
    def hold(item, n=1): op.run(f'item replace entity PlugOp hotbar.0 with {item} {n}'); op.send(54, struct.pack('>h', 0)); op.pump(0.1)
    area(); wall, lamp, button = (x, fy + 1, z), (x, fy + 1, z - 1), (x, fy + 1, z + 1)
    op.run('setblock %d %d %d stone' % wall); op.run('setblock %d %d %d redstone_lamp' % lamp)
    op.run(f'tp PlugOp {x}.5 {fy} {z + 3}.5 180 0', 0.5); op.run(f'tp PlugUser {x + 2}.5 {fy} {z + 3}.5', 0.5)
    hold('rigging:brass_button'); op.use_on(*wall, 3); op.pump(0.2)
    placed = is_(button, 'rigging:brass_button[face=wall,facing=south,powered=false]')
    op.run('clear'); user.catch_up(); op.sounds.clear(); user.sounds.clear(); op.use_on(*button, 3); op.pump(0.1)
    # (It comes out again after a second: that first, however slow the machine is.)
    pressed = [is_(button, 'rigging:brass_button[powered=true]'), is_(lamp, 'redstone_lamp[lit=true]')]; user.pump(0.3)
    clicks = [sorted({n for n, *_ in bot.sounds if 'bell' in n or 'button' in n and 'click_off' not in n}) for bot in (op, user)]
    op.pump(1.2); out = [is_(button, 'rigging:brass_button[powered=false]'), is_(lamp, 'redstone_lamp[lit=false]')]
    expect(placed and all(pressed) and all(out) and clicks == [['minecraft:block.bell.use', 'minecraft:block.stone_button.click_on']] * 2,
           f'a button on a wall is pressed, heard, lights the lamp and comes out again ({placed}, {pressed}, {clicks}, {out})')
    op.run('setblock %d %d %d air' % button); hold('rigging:belaying_pin'); op.use_on(*wall, 3); op.pump(0.2); op.run('clear')
    states = []
    for _ in range(2): op.use_on(*button, 3); op.pump(1.0); states.append((is_(button, 'rigging:belaying_pin[face=wall,powered=true]'), is_(lamp, 'redstone_lamp[lit=true]')))
    expect(states == [(True, True), (False, False)], f'a lever stays as it is put ({states})')
    # A torch: on the ground, on the wall, out and lit again, and gone with its wall.
    op.run('setblock %d %d %d air' % button); hold('rigging:signal_light', 4)
    op.use_on(*wall, 3); op.pump(0.2); op.use_on(x + 1, fy - 1, z + 1, 1); op.pump(0.2); op.run('clear')
    lit = [is_(button, 'rigging:signal_light[facing=south,lit=true]'), is_((x + 1, fy, z + 1), 'rigging:signal_light[facing=up,lit=true]')]
    # Both flicker and smoke, each where its flame is, and nothing comes from one that is out.
    def given_off(secs):
        op.pk.clear(); op.pump(secs); at = {}
        for d in op.got(LEVEL_PARTICLES):
            kind, i = rvi(d, 0); at.setdefault(tuple(round(v, 2) for v in struct.unpack_from('>ddd', d, i + 2)), set()).add(kind)
        return at
    leans, stands = (button[0] + 0.5, button[1] + 0.92, button[2] + 0.23), (x + 1.5, fy + 0.7, z + 1.5)
    both = given_off(5.0)
    op.use_on(*button, 3); op.pump(0.3); lit.append(is_(button, 'rigging:signal_light[facing=south,lit=false]')); one = given_off(4.0)
    expect(set(both) == {leans, stands} and all(len(k) == 2 for k in both.values()) and set(one) == {stands}, f'torches flicker by themselves while they burn ({both}, {one})')
    op.use_on(*button, 3); op.pump(0.3); lit.append(is_(button, 'rigging:signal_light[facing=south,lit=true]'))
    op.run('setblock %d %d %d air' % wall, 0.4); lit.append(is_(button, 'air'))
    expect(all(lit), f'a torch stands and leans, is put out and lit again with a click, and drops with its wall ({lit})')
    area(); op.run('clear'); op.run('gamerule spawn_mobs true')

INTERACTION = 72
LEVEL_PARTICLES = 49

def parlour(op, user):
    """Furniture of a plugin (API 0.105): a sofa that takes two places is drawn in the first and is nothing in the
    other, one puts it down, digs it and picks it as one block, two sit on it, and /invite seats a villager."""
    x, y, z = 460, -60, 340
    first, second = (x, y, z + 3), (x + 1, y, z + 3)
    def there(at, block): return passed(op, 'if block %d %d %d %s' % (*at, block))
    def hold(slot, item): op.run(f'item replace entity PlugOp hotbar.{slot} with {item}'); op.send(54, struct.pack('>h', slot)); op.pump(0.2)
    op.run('gamemode creative'); op.run('clear'); op.run('gamerule spawn_mobs false'); op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 30', 1.0)
    op.run(f'fill {x - 6} {y} {z - 6} {x + 6} {y + 3} {z + 6} air'); op.run('kill @e[type=item]')
    user.send(12, vi(0)); user.pump(0.3)   # (main() has had them killed)
    op.events.clear(); op.run('setblock %d %d %d minecraft:barrier' % first); barrier = (updates(op, first) or [-1000])[-1]

    # In the pack: all of its model on leaf states, turned as it stands, and a picture for the slot.
    # (Which leaves have states to spare for it depends on the other plugins there are.)
    pack = zipfile.ZipFile(io.BytesIO(http(op.pack['url'])[1])); shown = {}
    for file in pack.namelist():
        if not re.fullmatch(r'assets/minecraft/blockstates/\w+_leaves.json', file): continue
        ours = {k: v for k, v in json.loads(pack.read(file))['variants'].items() if v['model'].startswith('parlour:')}
        if not ours: continue
        op.events.clear(); op.run('setblock %d %d %d minecraft:%s' % (*first, file.split('/')[-1][:-5]))
        base = (updates(op, first) or [-1000])[-1] - 27
        shown.update({base + offset('spruce_leaves', k): (v['model'], v.get('y', 0)) for k, v in ours.items()})
    op.run('setblock %d %d %d air' % first)
    item = json.loads(pack.read('assets/parlour/items/sofa.json'))['model']['model']
    layers = json.loads(pack.read('assets/%s/models/%s.json' % tuple(item.split(':'))))
    icon = pack.read('assets/parlour/textures/item/sofa.png')
    expect(layers.get('parent') == 'minecraft:item/generated' and struct.unpack('>II', icon[16:24]) == (64, 64), f'the sofa is a picture in the slot ({layers})')

    hold(0, 'parlour:sofa'); op.events.clear()
    op.use_on(x, y - 1, z + 3, 1); op.pump(0.4)
    sent = [(updates(op, at) or [None])[-1] for at in (first, second)]
    expect(there(first, 'parlour:sofa[facing=north,part=0]') and there(second, 'parlour:sofa[facing=north,part=1]') and shown.get(sent[0]) == ('parlour:block/sofa', 0) and sent[1] == barrier,
           f'a sofa is put down over two places: the first draws all of it, the other nothing ({[shown.get(s, s) for s in sent]}, {barrier})')
    op.run('setblock %d %d %d parlour:sofa[facing=east]' % first, 0.3)
    sent = [(updates(op, at) or [None])[-1] for at in (first, (x, y, z + 4), second)]
    expect(shown.get(sent[0]) == ('parlour:block/sofa', 90) and sent[1] == barrier and sent[2] == 0, f'a command turns it ({[shown.get(s, s) for s in sent]})')
    op.run('setblock %d %d %d air' % first); op.run('setblock %d %d %d parlour:sofa' % first)

    # The middle mouse button finds its item at any place.
    op.send(54, struct.pack('>h', 3)); op.pump(0.2); op.pk.clear()
    op.send(36, javabot.pos_long(*second) + b'\0'); op.pump(0.4)
    expect([d[0] for d in op.got(108)] == [0], f'pick block finds the sofa at its other place, too ({[d[0] for d in op.got(108)]})')

    # Two sit down, each on the seat they clicked, on something their games do not draw.
    op.run('gamemode survival'); op.run('clear PlugUser'); op.run('gamemode survival PlugUser')
    op.run(f'tp PlugUser {x + 1}.5 {y} {z + 1}.5 0 30', 0.4); user.pump(0.4); op.pk.clear(); user.pk.clear()
    op.use_on(*first, 2); op.pump(0.4)
    user.use_on(*second, 2); user.pump(0.4); op.pump(0.3)
    def rides(bot, who):
        """What the client was told that somebody rides now."""
        on = None
        for d in bot.got(SET_PASSENGERS):
            v, j = rvi(d, 0); n, j = rvi(d, j); riders = []
            for _ in range(n): r, j = rvi(d, j); riders.append(r)
            on = v if who.id in riders else None if v == on else on
        return on
    kinds = {}
    for d in op.got(1): e, j = rvi(d, 0); kinds[e] = rvi(d, j + 16)[0]
    mine, theirs = rides(op, op), rides(op, user)
    expect(mine is not None and theirs is not None and mine != theirs and kinds.get(mine) == kinds.get(theirs) == INTERACTION and rides(user, user) == theirs,
           f'two sit down on it, each on something nobody sees ({mine}, {theirs}, {kinds})')
    r = op.run('execute as @a[distance=..6] run data get entity @s Rotation', 0.3)
    turned = [re.findall(r'(-?[\d.]+)f', l) for l in r]
    expect(len(turned) == 2 and all(abs(float(t[0])) == 180 and float(t[1]) == 0 for t in turned) and abs(abs(op.rot[0]) - 180) < 0.01, f'looking to its front ({r}, {op.rot})')
    r = op.run('execute as @a[distance=..6] run data get entity @s Pos', 0.3)
    at = sorted(tuple(round(float(v), 2) for v in re.findall(r'(-?[\d.]+(?:E-?\d+)?)d', l)) for l in r)
    expect(at == [(x + 0.5, y - 0.15, z + 3.4), (x + 1.5, y - 0.15, z + 3.4)], f'side by side ({at})')
    r = op.run('invite'); expect(any('no room beside you' in l for l in r), f'there is no room for a guest ({r})')
    user.sneak(True); user.pump(0.4); user.sneak(False); user.pump(0.2)
    expect(rides(user, user) is None and passed(op, f'if entity @a[name=PlugUser,x={x + 1.5},y={y},z={z + 2.5},distance=..0.1]'), 'who sneaks gets up, and stands before it')
    op.run(f'summon villager {x + 4}.5 {y} {z + 3}.5 {{NoAI:1b,Tags:["guest"]}}'); op.run(f'tp PlugUser {x - 4} {y} {z}', 0.3)
    r = op.run('invite', 0.4)
    expect(any('sits down beside you' in l for l in r) and passed(op, f'if entity @e[tag=guest,x={x + 1.5},y={y},z={z + 3.4},distance=..0.6]'), f'/invite has a villager sit down ({r})')

    # Dug at its other place: slow as its wood is, seen on both places, gone as a whole, with one item.
    op.sneak(True); op.pump(0.4); op.sneak(False); op.run('kill @e[tag=guest]'); op.run('clear'); op.run('effect give PlugOp resistance 60 4 true')
    op.run(f'tp PlugOp {x}.5 {y} {z}.5 0 30', 0.4); op.send(54, struct.pack('>h', 0)); op.pump(0.2)
    op.pk.clear(); op.events.clear(); start = time.time(); took = None; op.dig(*second)
    while time.time() - start < 5 and took is None:
        op.pump(0.05)
        if updates(op, second): took = time.time() - start
    op.pump(0.4)
    speeds, marks = break_speeds(op), [cracks(op, p) for p in (first, second)]
    expect(took is not None and 1.0 < took < 2.5 and updates(op, first) == updates(op, second) == [0], f'a hand digs it at its own speed, wherever it is dug ({took})')
    expect(speeds[:1] == [0.0] and speeds[-1:] == [1.0] and len(marks[0]) > 4 and all(stage == 255 for _, stage in marks[1]) and marks[1], f'with cracks on what is drawn, and none left ({speeds}, {marks})')
    expect(lying_or_held(op, 'parlour:sofa') == 1, f'and it drops once ({lying_or_held(op, "parlour:sofa")})')

    # A wardrobe opens at its upper place, and the clock tells the time.
    op.run('setblock %d %d %d parlour:wardrobe' % first); op.run('item replace block %d %d %d container.4 with apple 3' % first)
    op.run('setblock %d %d %d parlour:clock' % (x + 2, y, z + 3)); op.run('time set noon'); op.pk.clear(); op.events.clear()
    op.use_on(x, y + 1, z + 3, 2); op.pump(0.4)
    opened = op.opened(); op.close(); op.pump(0.2)
    expect(len(opened) == 1 and there(first, 'parlour:wardrobe[part=0]'), f'a wardrobe opens at its upper half ({opened})')
    op.pk.clear(); op.use_on(x + 2, y + 1, z + 3, 2); op.pump(0.4); told = bars(op)
    expect(any('It is 12:0' in t for t in told), f'the clock tells the time ({told})')
    # A blast takes it with all that is in it.
    op.run('gamemode creative'); op.run('setblock %d %d %d air destroy' % (x, y + 1, z + 3), 0.4)
    fell = [passed(op, 'if entity @e[type=item,distance=..8,nbt={Item:{id:"minecraft:apple",count:3}}]'), lying_or_held(op, 'parlour:wardrobe')]
    expect(there(first, 'air') and fell == [True, 1], f'a wardrobe that is broken leaves what was in it ({fell})')
    op.run(f'fill {x - 6} {y} {z - 6} {x + 6} {y + 3} {z + 6} air'); op.run('kill @e[type=item]'); op.run('clear'); op.run('gamerule spawn_mobs true')

def main():
    if sys.argv[1] == 'ops':
        print(json.dumps([{'uuid': offline_uuid('PlugOp'), 'name': 'PlugOp', 'level': 4, 'bypassesPlayerLimit': False}], indent=2))
        return
    host, port, out, folder = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
    javabot.setup(host, port, out, {})
    joins_file = os.path.join(folder, 'plugins', 'showcase', 'joins.txt')
    joins_before = int(open(joins_file).read().strip() or 0) if os.path.exists(joins_file) else 0

    op = join('PlugOp', out)
    op.recipe_list = (op.got(137) or [b''])[-1]  # update_recipes, sent while joining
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
    expect(s and {'check', 'list', 'off', 'on', 'reload', 'stopped', 'showcase'} <= set(s[1]) and 'times' not in s[1], f'/plugins completes its words and the plugins ({s})')

    r = op.run('where')
    expect(any(x.startswith('You are at ') and 'Creative' in x for x in r), f'/where reads the player ({r})')
    r = op.run('whereami')
    expect(any(x.startswith('You are at ') for x in r), f'aliases work ({r})')

    op.chat.clear(); user.chat.clear()
    op.say('oh darn it')
    op.pump(0.5); user.pump(0.2)
    expect(any('<PlugOp> oh d*rn it' in c for c in user.chat), f'the plugin rewrites chat ({user.chat})')
    op.chat.clear(); user.chat.clear()
    op.say('!just me')
    op.pump(0.5); user.pump(0.2)
    expect(any('(only you can see this) just me' in c for c in op.chat) and not any('just me' in c for c in user.chat), f'the plugin keeps a message private (op {op.chat}, user {user.chat})')

    r = op.run('kit', 0.8)
    expect(any('You now have 3 diamonds' in x for x in r), f'/kit gives items ({r})')
    slots = [d for p, d in op.pk if p == 21]
    expect(len(slots) >= 2, f'/kit updates inventory slots ({len(slots)})')

    r = op.run('later', 1.2)
    expect(any('See you in half a second' in x for x in r) and any('Later!' in x for x in r), f'a plugin timer fires ({r})')

    # New players start on a random spot near the world spawn: stand where the blocks
    # used below are within a real client's reach.
    op.run('tp PlugOp 0.5 %d 0.5' % int(op.pos[1]), 0.5)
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
    op.run(f'setblock 3 {y} 4 minecraft:stone')
    op.pk.clear()
    op.dig(3, y, 4)
    op.pump(0.6)
    r = op.run(f'execute if block 3 {y} 4 minecraft:air')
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
    has_gems = any('gems' in x for x in r)
    has_menus = any('menus' in x for x in r)
    has_bank = any('bank' in x for x in r)
    has_atlas = any('atlas' in x for x in r)
    has_staff = any('staff' in x for x in r)
    has_bakery = any('bakery' in x for x in r)
    has_herald = any('herald' in x for x in r)
    has_arena = any('arena' in x for x in r)
    has_bridge = any('bridge' in x for x in r)
    has_hunt = any('hunt' in x for x in r)
    has_scout = any('scout' in x for x in r)
    has_duel = any('duel' in x for x in r)
    has_market = any('market' in x for x in r)
    has_fortune = any('fortune' in x.lower() for x in r)
    has_quiz = any('quiz' in x for x in r)
    has_graves = any('graves' in x for x in r)
    has_locks = any('locks 0.1' in x for x in r)
    has_smithy = any('smithy' in x for x in r)
    has_runes = any('runes' in x for x in r)
    has_vats = any('vats' in x for x in r)
    has_tongues = any('tongues' in x for x in r)
    has_almanac = any('almanac' in x for x in r)
    has_survey = any('survey' in x for x in r)
    has_outlook = any('outlook' in x for x in r)
    has_realms = any('realms' in x for x in r)
    has_mason = any('mason' in x for x in r)
    has_warps = any('warps' in x for x in r)
    has_votes = any('votes' in x for x in r)
    has_hub = any('hub' in x for x in r)
    has_afk = any('afk' in x for x in r)
    has_cinema = any('cinema' in x for x in r)
    has_masks = any('masks' in x for x in r)
    has_wardrobe = any('wardrobe' in x for x in r)
    has_watchman = any('watchman' in x for x in r)
    has_claims = any('claims' in x for x in r)
    has_parlour = any('parlour' in x for x in r)
    has_kennel = any('kennel' in x for x in r)
    has_brawl = any('brawl' in x for x in r)
    has_garrison = any('garrison' in x for x in r)
    has_board = any('board 0.1' in x for x in r)
    has_gallery = any('gallery' in x for x in r)
    has_sheriff = any('sheriff' in x for x in r)
    has_wagon = any('wagon' in x for x in r)
    has_quarry = any('quarry' in x for x in r)
    has_quests = any('quests' in x for x in r)
    has_agenda = any('agenda' in x for x in r)
    has_rigging = any('rigging' in x for x in r)
    count = has_agenda + has_quests + has_quarry + has_parlour + has_board + has_garrison + has_brawl + has_kennel + has_claims + has_watchman + has_sheriff + has_gallery + has_wardrobe + has_masks + has_cinema + has_hub + has_afk + has_warps + has_quiz + has_wagon + has_votes + has_mason + has_realms + has_outlook + has_survey + has_almanac + has_tongues + has_rigging + has_vats + has_runes + has_smithy + has_locks + has_graves + 1 + has_warden + has_gems + has_menus + has_bank + has_atlas + has_staff + has_bakery + has_herald + has_arena + has_bridge + has_hunt + has_scout + has_duel + has_market + has_fortune

    if has_board: no_board(op, folder)

    op.run(f'tp PlugOp 20 {y + 5} 20', 0.4)
    r = op.run('spawn', 0.8)
    expect(any('Whoosh!' in x for x in r) and op.pos and abs(op.pos[0] - 20) > 5, f'/spawn teleports ({r}, {op.pos})')

    # Every part, or those named after the server's folder: with a server each, two halves
    # run at the same time (`gems`, and `warden permissions items menus bank staff`).
    parts = sys.argv[5:] or ['warden', 'gems', 'permissions', 'items', 'menus', 'bank', 'bridge', 'staff', 'names', 'news', 'hunt', 'scout', 'duel', 'market', 'worlds', 'fortune', 'quiz', 'graves', 'locks', 'smithy', 'runes', 'vats', 'rigging', 'tongues', 'almanac', 'survey', 'outlook', 'realms', 'mason', 'warps', 'hub', 'away', 'cinema', 'masks', 'wardrobe', 'gallery', 'sheriff', 'watchman', 'parlour', 'claims', 'kennel', 'brawl', 'garrison', 'board', 'votes', 'quarry', 'quests', 'agenda', 'wagon', 'care']
    if has_warden and 'warden' in parts:
        warden(op, user, out, folder)
        warden_events(op, folder)
    # (Flat worlds are full of slimes, which stand where a block is to go and hurt whoever is in
    # survival: none come while the gems plugin is played.)
    of_gems = has_gems and any(p in parts for p in ('gems', 'beetle', 'cart'))
    if of_gems:
        was = no_slimes(op)
        left = passed(op, 'if entity @e[type=slime]')
        expect(not left and any(was in t.lower() for t in op.run('difficulty')), f'the slimes are gone, and it is as hard as before ({left}, {was})')
    if has_gems and 'gems' in parts:
        gems(op, user, out, host, port)
        gem_cog(op, host, port)
        gem_ride(op)
        gem_steer(op)
        gem_crown(op, host, port)
        gem_knight(op, host, port)
    if has_gems and ('gems' in parts or 'beetle' in parts):
        gem_beetle(op, host, port)
    if has_gems and ('gems' in parts or 'cart' in parts):
        cart(op)
        aboard(op)
    if of_gems:
        op.run('gamerule spawn_mobs true', 0.2)
    if 'permissions' in parts:
        permissions(op, user, folder)
        vanilla_permissions(op, user, folder)
    if has_gems and 'items' in parts:
        recipes(op)
        recipe_book(op)
        loot_smithing_brewing(op)
        item_uses(op)
        workshop(op)
        trims(op)
        shield(op, host)
        bow(op, host, port)
    if has_menus and 'menus' in parts:
        menus(op)
        shop(op)
        open_menus(op)
        notices(op)
    if has_bank and 'bank' in parts:
        bank(op, user, folder)
    if has_bridge and 'bridge' in parts:
        bridge(op, user, folder)
    if has_atlas:
        atlas(op, out)
    if has_staff and 'staff' in parts:
        staff(op, user, out)
    if has_staff and 'names' in parts:
        names(op, user, out, host, port)
    if has_herald and 'news' in parts:
        news(op)
    if has_hunt and 'hunt' in parts:
        hunt(op, user, out)
    if has_scout and 'scout' in parts:
        scout(op, user)
    if has_duel and 'duel' in parts:
        duel(op, user, out)
    if has_market and 'market' in parts:
        market(op, user)
    if has_arena and 'worlds' in parts:
        op, user = worlds(op, user, out)

    fishing(op)

    # Fall damage is cancelled (after spawn protection runs out): fall ten blocks.
    # Slimes spawn in flat worlds and would hurt a survival player too.
    # So do zombies, once the server has been up for long enough that it is night.
    no_slimes(op)
    op.run('gamemode survival')
    op.run('effect give PlugOp minecraft:instant_health 1 5')
    op.pump(3.2)
    x, y0, z = op.pos
    op.run(f'tp PlugOp {x} {y0 + 10} {z}', 0.5)
    op.chat.clear()
    for k in range(1, 11):
        op.move(x, y0 + 10 - k, z, ground=(k == 10)); op.pump(0.06)
    op.pump(0.5)
    saved = [c for c in op.chat if 'No fall damage here' in c]
    expect(saved and getattr(op, 'health', 20.0) == 20.0, f'the plugin cancels fall damage ({saved}, health {getattr(op, "health", None)})')
    # A cactus takes half of what it would. (Without what still protects the player from before.)
    op.run('effect clear PlugOp minecraft:resistance')
    op.run('damage PlugOp 8 minecraft:cactus', 0.4)
    expect(getattr(op, 'health', 20.0) == 16.0, f'the plugin halves what a cactus does (health {getattr(op, "health", None)})')
    op.run('gamemode creative')
    # Other damage still happens: /kill reaches the plugin's death event.
    op.run('kill PlugUser', 0.6)
    log = open(os.path.join(folder, 'flint.log')).read() if os.path.exists(os.path.join(folder, 'flint.log')) else ''
    expect('[showcase] PlugUser died: PlugUser was killed' in log, 'the plugin hears about deaths')
    user.send(12, vi(0)); user.pump(0.6)   # (Back to life: the dead hear nothing.)

    joins_now = int(open(joins_file).read().strip()) if os.path.exists(joins_file) else -1
    expect(joins_now == joins_before + 2 + EXTRA_JOINS, f'the plugin saves data in its folder ({joins_before} -> {joins_now})')

    r = list(op.run('plugins reload', 3.0))
    for _ in range(12):   # compiling them takes longer on a busy machine
        if any('Reloaded' in x for x in r): break
        op.pump(1.0)
        r = list(op.chat)
    expect(any(f'Reloaded {count} plugin(s)' in x for x in r), f'/plugins reload ({r})')
    r = op.run('hello')
    expect('Hello, PlugOp!' in ''.join(r), f'commands work after a reload ({r})')
    r = user.run('plugins reload')
    expect(not any('Reloaded' in x for x in r), f'a regular player cannot reload ({r})')
    if has_warden and 'warden' in parts:
        # The plugin's store was saved when it was switched off and read back.
        op.run('tp PlugOp 0 200 0', 0.4)
        r = op.run('home', 0.8)
        expect(any('Welcome home' in x for x in r) and op.pos and abs(op.pos[0] - 40.5) < 1 and op.pos[1] < 100, f'the saved home survives a reload ({r}, {op.pos})')
        r = op.run('report')
        starts = [int(x.rsplit('#', 1)[1]) for x in r if 'start #' in x]
        expect(starts and starts[0] >= 2, f'the plugin counts its starts in its store ({r})')

    if has_fortune and 'fortune' in parts:
        fortune(op, user)
    if has_quiz and 'quiz' in parts:
        quiz(op, user)
    if has_graves and 'graves' in parts:
        graves(op, user)
    if has_locks and 'locks' in parts:
        locks(op, user)
    if has_smithy and 'smithy' in parts:
        smithy(op, user)
    if has_runes and 'runes' in parts:
        runes(op, user)
    if has_vats and 'vats' in parts:
        vats(op, user)
    if has_rigging and 'rigging' in parts:
        rigging(op, user)
        fixings(op, user)
    if has_tongues and 'tongues' in parts:
        tongues(op, out)
    if has_almanac and 'almanac' in parts:
        almanac(op)
    if has_survey and 'survey' in parts:
        survey(op)
    if has_outlook and 'outlook' in parts:
        outlook(op, out)
    if has_realms and 'realms' in parts:
        realms(op)
    if has_mason and 'mason' in parts:
        mason(op, user, folder)
    if has_warps and 'warps' in parts:
        op, user = warps(op, user, out, folder)
    # (Before `hub`, which changes what is in the server's menu.)
    if has_afk and 'away' in parts:
        away(op, user, has_staff)
    if has_hub and 'hub' in parts:
        hub(op, user, folder)
    if has_quarry and 'quarry' in parts:
        quarry(op, user, has_staff)
    if has_quests and 'quests' in parts:
        quests(op, user)
    if has_agenda and 'agenda' in parts:
        agenda(op, user, out)
    if has_cinema and 'cinema' in parts:
        cinema(op, user)
    if has_masks and 'masks' in parts:
        masks(op, user)
    if has_watchman and 'watchman' in parts:
        watchman(op, user)
    if has_parlour and 'parlour' in parts:
        parlour(op, user)
    if has_claims and 'claims' in parts:
        claims(op, user)
    if has_kennel and 'kennel' in parts:
        kennel(op, user)
    if has_brawl and 'brawl' in parts:
        brawl(op, user)
    if has_garrison and 'garrison' in parts:
        garrison(op, user)
    if has_board and has_bank and 'board' in parts:
        board(op, user, folder)
    if has_wardrobe and 'wardrobe' in parts:
        user = wardrobe(op, user, out, folder)
    if has_gallery and 'gallery' in parts:
        gallery(op, user)
    if has_sheriff and 'sheriff' in parts:
        user = sheriff(op, user, out, folder)
    if has_votes and 'votes' in parts:
        votes(op, user, out, folder)
    if has_wagon and 'wagon' in parts:
        wagon(op, user)
    if has_bakery and 'care' in parts:
        return care(op, user, out, folder)
    op.sock.close(); user.sock.close()

if __name__ == '__main__':
    main()
    if RESULTS:
        print(f'{sum(RESULTS)}/{len(RESULTS)} passed')
        sys.exit(0 if all(RESULTS) else 1)
