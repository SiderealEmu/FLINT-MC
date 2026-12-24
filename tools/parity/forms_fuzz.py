#!/usr/bin/env python3
"""What players' games send from editors and menus, at random: the forms of command blocks and their minecarts, structure,
jigsaw, test and test instance blocks, signs and books, the recipe book, the advancements screen, beacons and lecterns, the
options that a server hears of, and chat between players who have it off.

  forms_fuzz.py WORK_DIR VANILLA_DIR FLINT_BINARY SEED BATCHES REPORTS

Built on told_fuzz.py (its settings work here too): vanilla, a second vanilla and Flint side by side, and after every form
all that three players are told, and what the block, minecart or player then has saved, must be the same. Ann and Bob send
the forms, now and then without the rights for it or in another game mode.
"""
import random
import re
import struct
import time

import told_fuzz as tf
from javabot import pos_long, rvi, st, vi

SEED, LENGTH = tf.SEED, tf.LENGTH
AT = {'impulse': (-2, -60, 2), 'chain': (-4, -60, 2), 'repeating': (-6, -60, 2), 'save': (-2, -60, 5), 'load': (-6, -60, 5), 'jigsaw': (-4, -60, 5),
      'test': (-2, -60, 8), 'instance': (-4, -60, 8), 'sign': (-6, -60, 8), 'hanging': (-8, -60, 2), 'waxed': (-8, -60, 5), 'beacon': (-9, -60, 6), 'lectern': (-9, -60, 4)}
BLOCKS = {'impulse': 'command_block[facing=up]', 'chain': 'chain_command_block[facing=west]', 'repeating': 'repeating_command_block[facing=up]', 'save': 'structure_block[mode=save]',
          'load': 'structure_block[mode=load]', 'jigsaw': 'jigsaw', 'test': 'test_block', 'instance': 'test_instance_block', 'sign': 'oak_sign[rotation=8]',
          'hanging': 'cherry_hanging_sign', 'waxed': 'birch_sign{is_waxed:1b}', 'beacon': 'beacon',
          'lectern': 'lectern[has_book=true]{Book:{id:"written_book",components:{"minecraft:written_book_content":{title:"T",author:"A",pages:["a","b","c"]}}}}'}
WORDS = ['', 'a', 'Hello world', 'x' * 60, '§cred §lbold', '  spaces  ', 'é ☃ 😀', '{"text":"json"}', '"', '\\', 'a\nb', '%s %d', '@p']
LINES = ['', '', 'one', 'a longer line here', '§4red', 'é☃', ' ', '{"text":"a"}', '"q"', 'x' * 90]
COMMANDS = ['', 'say hi', '/say hi', 'tellraw @a "x"', 'setblock ~ ~2 ~ stone', 'fill ~ ~2 ~ ~ ~2 ~ air', 'nonsense', 'Searge', '/', ' say x', 'give @p stone', 'kill @e[type=arrow]',
            'data get block ~ ~ ~ Command', 'scoreboard players add n o1 1', 'execute if block ~ ~1 ~ air', 'say ' + 'x' * 300, 'tp Bob ~ ~ ~5', 'say @a', 'time query day', 'xp add Ann 1']
NAMES = ['f:a', 'a', 'F:Bad', '', 'minecraft:x/y', 'f:a', 'no such', 'f:..', 'x' * 70]
IDS = ['minecraft:empty', 'f:a', 'minecraft:a/b.c', 'f:none', 'building_entrance']
STATES = ['minecraft:air', 'stone', 'oak_stairs[facing=east]', 'nonsense', '', 'minecraft:chest{Items:[]}']


def varlong(v):
    v &= (1 << 64) - 1
    out = b''
    while v > 127: out, v = out + bytes([v & 127 | 128]), v >> 7
    return out + bytes([v])


class Maker:
    def __init__(self, r):
        self.r, self.next, self.chats = r, [], 0

    def of(self, *what):
        return self.r.choice(what)

    def where(self, *names):
        # (Now and then a block of another kind, or nothing.)
        return pos_long(*(AT[self.of(*names)] if self.r.random() < 0.94 else self.of(*AT.values(), (0, -58, 0), (900, -60, 900))))

    def flag(self):
        return bytes([self.r.random() < 0.5])

    def command_block(self):
        return 55, self.where('impulse', 'chain', 'repeating') + st(self.of(*COMMANDS)) + vi(self.r.randrange(3)) + bytes([self.r.randrange(8)])

    def cart(self):
        return 'cart', st(self.of(*COMMANDS)) + self.flag()

    def structure(self):
        r = self.r
        n = lambda a, b: struct.pack('b', r.randint(a, b) if r.random() < 0.95 else self.of(-128, 127, 49))
        # (What a structure with less than all of its blocks leaves out is chance only with seed 0.)
        whole = self.of(1.0, 1.0, 1.0, 2.0, -1.0, 0.5)
        return 60, (self.where('save', 'load') + vi(r.randrange(4)) + vi(r.randrange(4)) + st(self.of('f:a', 'f:a', 'f:a', *NAMES)) + n(-3, 3) + n(0, 3) + n(-3, 3) + n(0, 4) + n(0, 4) + n(0, 4)
                    + vi(r.randrange(3)) + vi(r.randrange(4)) + st(self.of('', 'chest', 'x' * 128)) + struct.pack('>f', whole) + varlong(self.of(1, 5, -7)) + bytes([r.randrange(16)]))

    def jigsaw(self):
        return 59, (self.where('jigsaw') + st(self.of(*IDS)) + st(self.of(*IDS)) + st(self.of(*IDS)) + st(self.of(*STATES)) + st(self.of('rollable', 'aligned', 'nonsense'))
                    + vi(self.of(0, 1, -5, 2147483647)) + vi(self.of(0, 3, -1)))

    def generate(self):
        return 27, self.where('jigsaw') + vi(self.r.randrange(8)) + self.flag()

    def test(self):
        return 61, self.where('test') + vi(self.r.randrange(4)) + st(self.of(*WORDS))

    def instance(self):
        r = self.r
        test = self.of(b'\0', b'\1' + st('minecraft:always_pass'), b'\1' + st('minecraft:always_pass'), b'\1' + st('f:none'))
        size = b''.join(vi(r.randrange(5)) for _ in range(3))
        said = self.of(b'\0', b'\0', b'\1\x08' + struct.pack('>H', 3) + b'bad')
        return 65, self.where('instance') + vi(r.randrange(7)) + test + size + vi(r.randrange(4)) + self.flag() + vi(r.randrange(3)) + said

    def sign(self):
        return 62, self.where('sign', 'hanging', 'waxed') + b''.join(st(self.of(*LINES)) for _ in range(4)) + vi(self.r.randrange(2))

    def book(self):
        pages = [self.of(*WORDS, *WORDS, 'p' * 1024) for _ in range(self.of(0, 1, 2, 3, 100))]
        return 24, vi(self.of(0, 0, 0, 1, 2, 8, 40, 36, 9)) + vi(len(pages)) + b''.join(map(st, pages)) + (b'\1' + st(self.of('Title', '', '§kx', 't' * 32, ' ')) if self.r.random() < 0.4 else b'\0')

    def recipe_book(self):
        return 47, vi(self.r.randrange(4)) + self.flag() + self.flag()

    def recipe_seen(self):
        return 48, vi(self.of(0, 1, 50, 300, 1000, 1700, 99999, -1))

    def tab(self):
        return 51, vi(0) + st(self.of('minecraft:story/root', 'minecraft:nether/root', 'minecraft:adventure/root', 'f:one', 'f:child', 'f:none', 'minecraft:story/mine_stone')) if self.r.random() < 0.85 else vi(1)

    def options(self):
        # (How far they see stays: when chunks arrive is chance.)
        r = self.r
        return 14, (st(self.of('en_us', 'de_de', '')) + bytes([8]) + vi(self.of(0, 0, 1, 2)) + self.flag() + bytes([self.of(0, 127, 255, r.randrange(256))]) + vi(r.randrange(2)) + self.flag() + self.flag()
                    + vi(r.randrange(3)))

    def chat(self):
        self.chats += 1
        return 9, st(self.of('hello', '%s red', 'x' * 256, ' two  words ', '😀')) + struct.pack('>qq', 1790000000000 + self.chats, 0) + b'\0' + vi(0) + b'\0\0\0' + b'\1'

    def powers(self):
        # (Resistance and regeneration are seen on nobody. What a beacon does not give or nobody paid for gets a client thrown out.)
        one = lambda i: b'\0' if i is None else b'\1' + vi(i)
        first = self.of(None, 10, 10)
        return 53, one(first) + one(self.of(None, 9, 9, first))

    def button(self):
        return 'button', vi(self.of(1, 2, 2, 3, 100, 101, 102, 150, 0, -1))

    def menu(self, who):
        """A beacon paid for, or a lectern read."""
        name = self.of('beacon', 'beacon', 'lectern')
        more = [f'!{who} use {" ".join(map(str, AT[name]))} 1']
        for _ in range(self.r.randrange(1, 4)):
            if name == 'beacon' and self.r.random() < 0.8:
                k = self.r.randrange(9)
                more += [f'item replace entity {who} hotbar.{k} with {self.of("iron_ingot", "diamond 3", "emerald", "stick")}', f'!{who} swap {k}']
            pid, data = (what := self.of(self.powers, self.powers, self.powers, self.button) if name == 'beacon' else self.button)()
            more.append(f'!{who} {pid} {data.hex()} {what.__name__}')
        if self.r.random() < 0.7: more.append(f'!{who} close')
        self.next += more[::-1]

    def step(self):
        r = self.r
        if self.next: return self.next.pop()
        who = 'Ann' if r.random() < 0.8 else 'Bob'
        if r.random() < 0.22:
            name = self.of(*(k for k in AT if k != 'beacon'))
            x, y, z = AT[name]
            return self.of(f'gamemode {self.of("survival", "adventure", "spectator")} {who}', f'gamemode creative {who}', f'gamemode creative {who}', f'op {who}', f'op {who}', f'deop {who}', 'gamerule command_blocks_work ' + self.of('true', 'false'),
                           f'setblock {x} {y} {z} {BLOCKS[name]}', f'setblock {x} {y} {z} {BLOCKS[name]}', f'fill {x} {y + 1} {z} {x} {y + 1} {z} ' + self.of('redstone_block', 'air'),
                           f'item replace entity {who} hotbar.{r.randrange(3)} with writable_book', f'item replace entity {who} weapon.offhand with writable_book[writable_book_content={{pages:["a","b"]}}]',
                           f'recipe give {who} {self.of("*", "stick", "chest")}', f'advancement grant {who} {self.of("everything", "only story/root", "only f:one", "only nether/root")}', f'advancement revoke {who} everything',
                           f'gamerule send_command_feedback {self.of("true", "false")}', f'gamerule command_block_output {self.of("true", "false")}')
        if r.random() < 0.07:
            self.menu(who)
            return self.next.pop()
        if r.random() < 0.18: return f'!{who} use {" ".join(map(str, AT[self.of(*AT)]))} {r.randrange(6)}'
        what = self.of(self.command_block, self.command_block, self.cart, self.structure, self.structure, self.jigsaw, self.generate, self.test, self.instance, self.instance, self.sign, self.sign, self.sign, self.book, self.book,
                       self.recipe_book, self.recipe_seen, self.tab, self.options, self.options, self.chat, self.chat)
        pid, data = what()
        step = f'!{who} {pid} {data.hex()} {what.__name__}'
        if what == self.sign and r.random() < 0.7:
            # (Only who has just clicked on a sign may write on it.)
            self.next.append(step)
            v = struct.unpack('>q', data[:8])[0]
            return f'!{who} use {v >> 38} {(v << 52 & (1 << 64) - 1) >> 52 | -4096} {(v << 26 & (1 << 64) - 1) >> 38 & 0x3ffffff} {r.randrange(6)}'
        return step


def steps(n):
    m = Maker(random.Random(SEED * 100000 + n))
    return [m.step() for _ in range(LENGTH)]


class Ear(tf.Ear):
    def norm(self, name, d):
        # (A beacon looks after its players every 80 ticks: when that is, is chance.)
        if name == 'update_mob_effect' or name == 'system_chat' and b'commands.title.show.actionbar' in d: return []
        if name == 'player_chat':
            # (A message that is not signed has the server's time.)
            j = rvi(d, 0)[1] + 16
            j = rvi(d, j)[1] + 1
            n, j = rvi(d, j)
            self.notes.append((*self.at, name, f'{d[j:j + n].decode()!r} {len(d) - j - n - 16} {sum(d[j + n + 16:])}'))
            return []
        said = super().norm(name, d)
        # (So are the bubbles of its effects.)
        if name == 'set_entity_data': self.notes[:] = [n for n in self.notes if not re.match('(me|player) 1[01][:=]', n[3])]
        self.notes[:] = [n for n in self.notes if 'block.beacon' not in n[3]] if name == 'sound' else self.notes
        return said


tf.Ear = Ear


class Side(tf.Side):
    shown = {}
    # (Who has the chat off hears this too.)
    marker = f'title @a actionbar "{tf.MARK}"'

    def begin(self):
        s, self.shown = self.server, {}
        s.cmd('fill -12 -60 0 -1 -56 12 air')
        s.cmd('kill @e[type=command_block_minecart]')
        for b in self.bots: b.send(14, st('en_us') + bytes([8, 0, 1, 127, 1, 0, 1, 0]))
        for c in ('op Ann', 'op Bob', 'gamemode creative Ann', 'gamemode creative Bob', 'gamerule command_blocks_work true', 'gamerule command_block_output true', 'tp Ann -5.5 -60 6.5 90 20', 'tp Bob -4.5 -60 3.5 0 20',
                  'item replace entity Ann hotbar.0 with writable_book', 'item replace entity Ann hotbar.1 with writable_book', 'item replace entity Bob hotbar.0 with writable_book',
                  'summon command_block_minecart -8.5 -60 8.5 {NoGravity:1b,UUID:[I;0,0,0,77]}'): s.cmd(c)
        s.cmd('fill -13 -64 2 -5 -61 10 iron_block')
        for k, (x, y, z) in AT.items(): s.cmd(f'setblock {x} {y} {z} {BLOCKS[k]}')
        super().begin()

    def cmd(self, c):
        if not c.startswith('!'): return super().cmd(c)
        who, what, *more = c[1:].split(' ')
        bot = next(b for b in self.bots if b.name == who)
        if what == 'use':
            bot.use_on(*map(int, more))
        elif what == 'swap':
            bot.send(18, vi(bot.window) + vi(bot.state_id) + struct.pack('>h', 0) + bytes([int(more[0])]) + vi(2) + vi(0) + b'\0')
        elif what == 'button':
            bot.send(17, vi(bot.window) + bytes.fromhex(more[0]))
        elif what == 'close':
            bot.close()
        elif what == '53' and (bot.data.get((bot.window, 0), 0) < 4 or not bot.slots.get((bot.window, 0), (0, 0))[1]):
            pass
        elif what == 'cart':
            ids = [i for i, _ in list(bot.stands.items()) if bot.ent(i) == 'command_block_minecart']
            if ids: bot.send(56, vi(ids[-1]) + bytes.fromhex(more[0]))
        else:
            bot.send(int(what), bytes.fromhex(more[0]))
        # (All that was sent before is done with when the answer to a command that came after it is there.)
        time.sleep(3 / tf.RATE)
        return ''

    def say(self, c):
        out = super().say(c)
        if c.startswith('!'):
            looks = [f'data get block {x} {y} {z}' for x, y, z in AT.values()] + ['data get entity @e[type=command_block_minecart,limit=1]', *(f'data get entity {w} {k}' for w in ('Ann', 'Bob') for k in ('recipeBook', 'Inventory', 'equipment'))]
            for q in looks:
                said = self.server.cmd(q)
                said = re.sub(r'\[\d\d:\d\d:\d\d\]', '[time]', said)
                # (Vanilla keeps recipes in no order.)
                said = re.sub(r'((?:recipes|toBeDisplayed): \[)([^]]*)', lambda m: m[1] + ', '.join(sorted(m[2].split(', '))), said)
                said = re.sub(r'(LastExecution|UpdateLastExecution): \S+', '', said)
                if self.shown.get(q) != said: self.answers.append((self.n, said))
                self.shown[q] = said
        return out


def show(c):
    """A step as a person reads it."""
    if not c.startswith('!') or c.split(' ')[1] in ('use', 'swap', 'close'): return c
    who, pid, data, name = c.split(' ')
    return f'{who} {name} {bytes.fromhex(data)!r}'


if __name__ == '__main__':
    tf.main(Side, steps, show)
