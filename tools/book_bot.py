# Java check of books and lecterns against a creative-mode Flint (or a vanilla server: the
# checks pass on both). A book and quill takes the pages its editor sends and is signed into
# a written book; a written book opens, with its selectors filled in. A book goes on a
# lectern, two players read it through the lectern's screen, pages turn with a redstone
# pulse and a comparator reading, the book is taken with the screen's button, and it drops
# when the lectern goes.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Author:
#   python3 tools/book_bot.py ops > <server folder>/ops.json
#   python3 tools/book_bot.py host port outdir
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect
from interactbot import Bot, ITEM, ops_json

LECTERN_MENU = 18

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Author'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    javabot.setup(host, port, out, ITEM)
    a = Bot('Author', f'{out}/Author').join()
    b = Bot('Reader', f'{out}/Reader').join()
    a.also = [b]
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    a.run(f'fill {x-1} {y} {z-6} {x+6} {y+3} {z+4} air')
    a.run('kill @e[type=item]')
    a.run('difficulty peaceful')
    a.run('gamemode creative Author')
    a.run('clear @a')
    a.move(x + 0.5, y, z + 0.5); a.look(-90, 20); a.pump(0.25)
    a.run(f'tp Reader {x - 0.5} {y} {z + 0.5}'); b.pump(0.4)

    def said(cmd, secs=0.5):
        a.fresh(); a.run(cmd, secs)
        return list(a.chat)

    def query(cmd, key):
        for c in said(cmd):
            if key in c:
                return c.split(' ', 2)[2] if 'entity' in key else c.split(' ', 4)[4]
        return None

    def held(path):
        """What /data get answers for a path of the stack Author holds, or None."""
        return query(f'data get entity Author SelectedItem.{path}', 'commands.data.entity.query')

    def data(p, path):
        return query(f'data get block {p[0]} {p[1]} {p[2]} {path}', 'commands.data.block.query')

    def count_of(item, who='Author'):
        for c in said(f'clear {who} {item} 0'):
            if 'commands.clear.test' in c:
                return int(c.split()[1])
        return 0

    def around(item):
        """How many of an item lie on the ground or are in a player's inventory."""
        n = 0
        for c in said(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{item}"}}}}]'):
            if 'conditional.pass_count' in c:
                n += int(c.split()[-1])
            elif 'conditional.pass' in c:
                n += 1
        return n + (1 if count_of(item, '@a') else 0)

    def hold(item, count=1):
        a.run(f'item replace entity Author weapon.mainhand with {item or "air"} {count}', 0.25)

    def click(bot, p, secs=0.4):
        a.fresh(); b.fresh()
        bot.click(p, 4, (0.0, 0.5, 0.5)); a.pump(secs); b.pump(0.15)

    def events(bot, kind):
        return [e for e in bot.events if e[0] == kind]

    def pages_of(bot, win):
        return [e[3] for e in bot.events if e[0] == 'data' and e[1] == win and e[2] == 0]

    def press(bot, button, secs=0.5):
        a.fresh(); b.fresh()
        bot.button(button); a.pump(secs); b.pump(0.15)

    CONTENT = 'components."minecraft:writable_book_content"'
    WRITTEN = 'components."minecraft:written_book_content"'

    # =================== writing ===================
    hold('writable_book')
    a.edit_book(0, ['Hello', 'World']); a.pump(0.3)
    expect(held(f'{CONTENT}.pages') == '[{raw: "Hello"}, {raw: "World"}]', f'a book and quill keeps the pages its editor sends: {held(CONTENT)}')
    a.edit_book(0, ['Hello', 'World', 'More']); a.pump(0.3)
    expect(held(f'{CONTENT}.pages[2].raw') == '"More"', '  and the pages of a later edit')
    a.edit_book(20, ['Elsewhere']); a.pump(0.3)
    expect(held(f'{CONTENT}.pages[0].raw') == '"Hello"', '  a slot off the hotbar is not written to')
    a.edit_book(0, ['Hello', 'World'], 'Tale'); a.pump(0.3)
    expect(held('id') == '"minecraft:written_book"', f'signing makes it a written book: {held("id")}')
    expect(held(f'{WRITTEN}.author') == '"Author"' and held(f'{WRITTEN}.title') == '{raw: "Tale"}', f'  by its writer, with its title: {held(WRITTEN)}')
    expect(held(f'{WRITTEN}.pages') == '[{raw: "Hello"}, {raw: "World"}]' and held(f'{WRITTEN}.resolved') == '1b', '  its pages as plain text, with nothing left to fill in')
    expect(held(f'{WRITTEN}.generation') is None, '  an original')
    expect(held(CONTENT) is None, '  and nothing left of the book and quill')
    a.edit_book(0, ['Changed']); a.pump(0.3)
    expect(held(f'{WRITTEN}.pages[0].raw') == '"Hello"', '  a written book cannot be written in')
    hold('stone')
    a.edit_book(0, ['Stone tablet']); a.pump(0.3)
    expect(held('components') is None and held('id') == '"minecraft:stone"', '  nor can a stone')

    # =================== reading ===================
    hold('written_book[written_book_content={title:"Me",author:"Somebody",pages:[{selector:"@s"},"plain"]}]')
    expect(held(f'{WRITTEN}.resolved') is None, 'a book made by a command has its selectors still to fill in')
    a.fresh()
    a.use_item(-90, 20); a.pump(0.5)
    expect(events(a, 'open_book') == [('open_book', 0)], f'using a written book opens it: {events(a, "open_book")}')
    expect(held(f'{WRITTEN}.resolved') == '1b', '  its selectors are filled in, once')
    first = held(f'{WRITTEN}.pages[0]') or ''
    expect('Author' in first and 'selector' not in first, f'  with the reader\'s name: {first[:90]}')
    hold('writable_book')
    a.fresh()
    a.use_item(-90, 20); a.pump(0.4)
    expect(events(a, 'open_book') == [], 'a book and quill opens on the client alone')
    hold('written_book')
    a.fresh()
    a.use_item(-90, 20); a.pump(0.4)
    expect(events(a, 'open_book') == [], 'a written book without content opens nothing')

    # =================== lecterns ===================
    L = (x + 2, y, z)
    C = (x + 2, y, z + 1)
    LAMP = (x + 2, y - 2, z)
    a.run(f'setblock {C[0]} {C[1]} {C[2]} comparator[facing=north]')
    a.run(f'setblock {LAMP[0]} {LAMP[1]} {LAMP[2]} redstone_lamp')
    a.run(f'setblock {L[0]} {L[1]} {L[2]} lectern[facing=west]')
    signal = lambda: data(C, 'OutputSignal')
    lectern = lambda **p: ('lectern', dict({'facing': 'west', 'has_book': 'false', 'powered': 'false'}, **p))
    a.run('gamemode survival Author')
    hold('stone', 2)
    click(a, L)
    expect(count_of('stone') == 2 and a.block((L[0] - 1, L[1], L[2])) in (None, ('air', {})), 'a lectern takes a click with another item and nothing happens')
    hold('writable_book[writable_book_content={pages:["one","two","three"]}]')
    click(a, L)
    expect(a.block(L) == lectern(has_book='true'), f'a book and quill goes on the lectern: {a.block(L)}')
    expect(a.heard('item.book.put') and b.heard('item.book.put'), '  both hear it')
    expect(count_of('writable_book') == 0, '  it left the hand')
    expect(events(a, 'open_screen') == [], '  and does not open yet')
    expect(data(L, 'Book.id') == '"minecraft:writable_book"' and data(L, 'Page') == '0', f'  the lectern keeps the book and its page: {data(L, "Page")}')
    expect(signal() == '1', f'  the first of three pages reads 1: {signal()}')

    click(a, L)
    opened = events(a, 'open_screen')
    expect(len(opened) == 1 and opened[0][2] == LECTERN_MENU, f'a click opens the lectern\'s screen: {[e[:3] for e in opened]}')
    wa = opened[0][1] if opened else 0
    expect(('set_content', wa, 1) in a.events and a.slots.get((wa, 0)) == (ITEM['writable_book'], 1), f'  with the book in its only slot: {a.slots.get((wa, 0))}')
    expect(pages_of(a, wa) == [0], f'  at the first page: {pages_of(a, wa)}')
    click(b, L)
    opened = events(b, 'open_screen')
    expect(len(opened) == 1 and opened[0][2] == LECTERN_MENU, '  a second player reads along')
    wb = opened[0][1] if opened else 0

    press(a, 2)
    expect(pages_of(a, wa) == [1] and pages_of(b, wb) == [1], f'the next page is shown to both readers: {pages_of(a, wa)} {pages_of(b, wb)}')
    expect(any(e[1] == 1043 and tuple(e[2]) == L for e in events(a, 'level_event')) and any(e[1] == 1043 for e in events(b, 'level_event')), '  the page is heard turning')
    states = [e[2] for e in events(a, 'block_update') if tuple(e[1]) == L]
    from interactbot import STATE
    expect([STATE.get(s) for s in states] == [lectern(has_book='true', powered='true'), lectern(has_book='true')], f'  the lectern gives a short pulse: {[STATE.get(s) for s in states]}')
    lamp = [STATE.get(e[2]) for e in events(a, 'block_update') if tuple(e[1]) == LAMP]
    expect(('redstone_lamp', {'lit': 'true'}) in lamp, f'  strong enough for a lamp under the block below: {lamp}')
    expect(data(L, 'Page') == '1' and signal() == '8', f'  the middle page reads 8: {signal()}')
    press(a, 2)
    expect(signal() == '15', f'  the last page reads 15: {signal()}')
    press(a, 2)
    expect(pages_of(a, wa) == [] and data(L, 'Page') == '2', '  there is no page after the last')
    press(b, 1)
    expect(pages_of(a, wa) == [1], '  the other reader turns back')
    press(a, 100)
    expect(pages_of(b, wb) == [0] and data(L, 'Page') == '0', '  and a jump goes to the first page')

    a.run('gamemode adventure Author')
    press(a, 3)
    expect(a.block(L) is None and data(L, 'Book.id') is not None, 'an adventure player cannot take the book')
    a.run('gamemode survival Author')
    press(a, 3, 0.8)
    closes = (events(a, 'close'), events(b, 'close'))
    expect(a.block(L) == lectern(), f'the take book button takes it off: {a.block(L)}')
    expect(closes == ([('close', wa)], [('close', wb)]), f'  both screens close: {closes}')
    expect(count_of('writable_book') == 1, '  into the inventory')
    expect(data(L, 'Book') is None and data(L, 'Page') is None and signal() == '0', '  the lectern is empty again')
    expect(held(f'{CONTENT}.pages') == '[{raw: "one"}, {raw: "two"}, {raw: "three"}]', f'  the book is as it was: {held(CONTENT)}')

    # A written book: the reader walks away.
    hold('written_book[written_book_content={title:"Far",author:"X",pages:["1","2"]}]')
    click(a, L)
    expect(a.block(L) == lectern(has_book='true'), 'a written book goes on too')
    expect(signal() == '1' and data(L, 'Book.components."minecraft:written_book_content".resolved') == '1b', f'  and is resolved there: {signal()}')
    click(a, L)
    wa = (events(a, 'open_screen') or [(0, 0)])[0][1]
    a.fresh()
    a.run(f'tp Author {x + 0.5} {y} {z + 20.5}', 1.0)
    expect(('close', wa) in a.events, f'the screen closes when the reader goes away: {events(a, "close")}')
    a.run(f'tp Author {x + 0.5} {y} {z + 0.5}', 0.5)
    a.move(x + 0.5, y, z + 0.5); a.look(-90, 20); a.pump(0.25)

    # The lectern goes.
    a.run('kill @e[type=item]'); a.run('clear @a')
    a.run(f'setblock {L[0]} {L[1]} {L[2]} air destroy', 0.6)
    expect(around('written_book') == 1 and around('lectern') == 1, f'a broken lectern drops its book: {around("written_book")} {around("lectern")}')
    a.run('kill @e[type=item]'); a.run('clear @a')
    a.run(f'setblock {L[0]} {L[1]} {L[2]} lectern[facing=west]')
    hold('writable_book')
    click(a, L)
    a.run(f'setblock {L[0]} {L[1]} {L[2]} stone', 0.5)
    expect(around('writable_book') == 0, 'a lectern replaced by a command drops nothing')
    a.run(f'setblock {L[0]} {L[1]} {L[2]} air')

    # Placed by a creative operator from an item that carries a book.
    a.run('gamemode creative Author')
    hold('lectern[block_entity_data={id:"minecraft:lectern",Book:{id:"minecraft:writable_book",count:1,components:{"minecraft:writable_book_content":{pages:["a","b"]}}},Page:1}]')
    a.fresh()
    a.click((L[0], L[1] - 1, L[2]), 1, (0.5, 1.0, 0.5)); a.pump(0.5)
    placed = a.block(L)
    expect(placed is not None and placed[0] == 'lectern' and placed[1]['has_book'] == 'true', f'a lectern item with a book is placed showing it: {placed}')
    expect(data(L, 'Page') == '1' and signal() == '15', f'  at its page: {data(L, "Page")} {signal()}')
    a.run(f'setblock {L[0]} {L[1]} {L[2]} air')
    a.run('kill @e[type=item]'); a.run('clear @a')
    print('done')

if __name__ == '__main__':
    main()
