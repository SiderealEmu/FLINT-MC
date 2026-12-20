# Java check of signs against a creative-mode Flint (or a vanilla server: the checks pass on
# both): placing a sign opens its editor, the text typed reaches everyone and loses its
# formatting codes, dyes and ink sacs colour it, one player edits at a time, the back is a
# side of its own, honeycomb seals it, hanging signs hang under each other, and click
# commands run only on signs an operator made. Phase 2, after a restart on the same world,
# reads the saved text back.
#
# The server runs in creative, offline mode, on a flat world, with ops.json naming Scribe:
#   python3 tools/sign_bot.py ops > <server folder>/ops.json
#   python3 tools/sign_bot.py host port outdir [1|2]
#   python3 tools/sign_bot.py host port outdir get x y z     (prints /data get block x y z)
# With a Bedrock player online (node bsign.js <port> watch 25) phase 1 also shows what
# Bedrock is sent for a Java player's signs.
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import javabot
from javabot import expect
from interactbot import Bot, ITEM, COMPONENT, ops_json, nbt_string
from javabot import vi

def messages(be, side='front_text'):
    from interactbot import plain
    return [plain(m) for m in be[1][side]['messages']] if be and be[1] and side in be[1] else None

def main():
    if sys.argv[1] == 'ops':
        print(ops_json('Scribe'))
        return
    host, port, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    phase = sys.argv[4] if len(sys.argv) > 4 else '1'
    javabot.setup(host, port, out, ITEM)
    a = Bot('Scribe', f'{out}/Scribe').join()
    if phase == 'get':      # print a block's data, to read back a sign a Bedrock player wrote
        a.run('data get block ' + ' '.join(sys.argv[5:8]), 0.6)
        print(a.chat[-1] if a.chat else 'no answer')
        return
    x, y, z = int(a.pos[0] // 1), int(a.pos[1]), int(a.pos[2] // 1)
    S = (x + 2, y, z)                    # the standing sign
    H = (x + 2, y + 1, z + 2)            # the hanging sign, under a stone block
    C = (x + 2, y, z - 2)                # a sign with a click command
    D = (x + 2, y, z - 4)                # the same without the operator flag
    G = (x + 2, y, z - 6)                # a sign placed from an item that carries text

    if phase == '2':
        a.run(f'data get block {S[0]} {S[1]} {S[2]} front_text.messages', 0.6)
        line = next((c for c in a.chat if 'Second' in c), '')
        expect('Second' in line and 'writer' in line, f'the text is still on the sign after a restart: {line!r}')
        a.run(f'data get block {S[0]} {S[1]} {S[2]}', 0.6)
        line = next((c for c in a.chat if 'is_waxed' in c), '')
        expect('is_waxed: 1b' in line and 'red' in line and 'behind' in line, f'with its wax, colour and back text: {line[:300]!r}')
        a.run(f'data get block {H[0]} {H[1]} {H[2]} front_text.messages', 0.6)
        expect(any('Hanging' in c for c in a.chat), f'the hanging sign kept its text too: {a.chat[-1:]!r}')
        print('done')
        return

    b = Bot('Reader', f'{out}/Reader').join()
    a.run(f'fill {x+1} {y} {z-7} {x+5} {y+3} {z+3} air')
    a.move(x + 0.5, y, z + 0.5); a.look(-90, 30); a.pump(0.2)
    a.run(f'tp Reader {x + 0.5} {y} {z - 0.5}'); b.pump(0.5)     # vanilla spreads players around the spawn
    b.look(-90, 30); b.pump(0.2)

    # ---- placing and writing ----
    a.hold('oak_sign')
    a.fresh(); b.fresh()
    a.click((S[0], S[1] - 1, S[2]), 1, (0.5, 1.0, 0.5))
    a.wait(lambda: a.signs)
    st = a.block(S)
    expect(st and st[0] == 'oak_sign' and st[1]['rotation'] == '4', f'a sign placed looking east faces the player: {st}')
    expect(a.signs == [(S, 1)], f'placing it opens the editor on its front: {a.signs}')
    b.pump(0.3)
    expect(messages(b.entity(S)) == [''] * 4, f'a player nearby gets the empty sign: {b.entity(S)}')
    want = ['Hello', 'from Flint', '', 'line 4']
    a.sign_update(S, ['Hello', 'from \u00a7cFlint', '', 'line 4'])
    b.wait(lambda: messages(b.entity(S)) == want)
    a.pump(0.2)
    expect(messages(a.entity(S)) == want and a.entity(S)[0] == 'sign', f'the writer sees the text, formatting codes removed: {a.entity(S)}')
    expect(messages(b.entity(S)) == want, f'so does a player nearby: {messages(b.entity(S))}')
    be = a.entity(S)[1]
    expect(be['front_text'].get('color', 'black') == 'black' and not be['front_text'].get('has_glowing_text') and not be.get('is_waxed'),
           f'black, not glowing, not waxed: {be}')

    # ---- dyes and ink ----
    def apply(item, what, cond, sound):
        a.hold(item)
        a.fresh()
        a.click(S, 4)
        a.wait(lambda: a.entity(S), 1.0); a.pump(0.2)
        be = a.entity(S)
        ok = bool(be) and cond(be[1])
        expect(ok and not a.signs, f'{what}: {be and be[1]} editors {a.signs}')
        expect(a.heard(sound), f'  with the sound {sound}: {[e[1] for e in a.events if e[0] == "sound"]}')
    apply('red_dye', 'red dye colours the text', lambda n: n['front_text'].get('color') == 'red', 'item.dye.use')
    apply('glow_ink_sac', 'a glow ink sac makes it glow', lambda n: n['front_text'].get('has_glowing_text') == 1, 'item.glow_ink_sac.use')
    apply('ink_sac', 'an ink sac takes the glow away', lambda n: not n['front_text'].get('has_glowing_text') and n['front_text'].get('color') == 'red', 'item.ink_sac.use')
    a.hold('red_dye')
    a.fresh()
    a.click(S, 4); a.wait(lambda: a.signs, 1.0)
    expect(a.signs == [(S, 1)] and not a.entity(S), f'the same dye again changes nothing and opens the editor instead: {a.signs} {a.entity(S)}')

    # ---- one editor at a time ----
    b.fresh()
    b.click(S, 4); b.pump(0.5)
    expect(not b.signs, f'nobody else gets the editor while it is open: {b.signs}')
    b.sign_update(S, ['hacked', '', '', '']); b.pump(0.4); a.pump(0.1)
    expect(not b.entity(S) and not a.entity(S), f'and text from someone who is not editing is ignored: {b.entity(S)}')
    a.sign_update(S, want); a.pump(0.3)
    b.fresh()
    b.click(S, 4); b.wait(lambda: b.signs, 1.0)
    expect(b.signs == [(S, 1)], f'once the writer is done the next player can edit: {b.signs}')
    b.fresh(); a.fresh()
    b.sign_update(S, ['Second', 'writer', '', ''])
    a.wait(lambda: a.entity(S)); b.pump(0.2)
    expect(messages(a.entity(S)) == ['Second', 'writer', '', ''], f'and their text replaces the old: {messages(a.entity(S))}')
    expect(a.entity(S)[1]['front_text'].get('color') == 'red', f'keeping the colour: {a.entity(S)[1]["front_text"]}')

    # ---- the back ----
    a.hold(None)
    a.move(x + 4.5, y, z + 0.5); a.look(90, 30); a.pump(0.3)
    a.fresh()
    a.click(S, 5); a.wait(lambda: a.signs, 1.0)
    expect(a.signs == [(S, 0)], f'from behind, an empty hand opens the back: {a.signs}')
    a.sign_update(S, ['', 'behind', '', ''], front=False)
    a.wait(lambda: a.entity(S)); a.pump(0.2)
    expect(messages(a.entity(S), 'back_text') == ['', 'behind', '', ''] and messages(a.entity(S)) == ['Second', 'writer', '', ''],
           f'and the back text is its own: {a.entity(S) and a.entity(S)[1]}')
    a.move(x + 0.5, y, z + 0.5); a.look(-90, 30); a.pump(0.3)

    # ---- wax ----
    a.hold('honeycomb')
    a.fresh()
    a.click(S, 4); a.wait(lambda: a.entity(S), 1.0); a.pump(0.3)
    be = a.entity(S)
    expect(be and be[1].get('is_waxed') == 1, f'honeycomb waxes the sign: {be and be[1]}')
    expect(any(e[0] == 'level_event' and e[1] == 3003 and tuple(e[2]) == S for e in a.events) and a.heard('item.honeycomb.wax_on'),
           f'  with wax particles and the wax sound: {[e for e in a.events if e[0] in ("level_event", "sound")]}')
    a.hold(None)
    a.fresh()
    a.click(S, 4); a.pump(0.5)
    expect(not a.signs and a.heard('block.sign.waxed_interact_fail'), f'a waxed sign cannot be edited (fail sound): {a.signs} {[e[1] for e in a.events if e[0] == "sound"]}')
    a.hold('blue_dye')
    a.fresh()
    a.click(S, 4); a.pump(0.5)
    expect(not a.entity(S), f'or dyed: {a.entity(S)}')

    # ---- hanging signs ----
    a.run(f'setblock {H[0]} {H[1] + 1} {H[2]} stone')
    a.move(x + 0.5, y, z + 2.5); a.look(-90, 0); a.pump(0.3)
    a.hold('oak_hanging_sign')
    a.fresh()
    a.click((H[0], H[1] + 1, H[2]), 0, (0.5, 0.0, 0.5)); a.wait(lambda: a.signs, 1.0)
    st = a.block(H)
    expect(st and st[0] == 'oak_hanging_sign' and a.signs == [(H, 1)], f'a hanging sign under a block opens its editor: {st} {a.signs}')
    a.sign_update(H, ['Hanging', '', '', ''])
    a.wait(lambda: a.entity(H)); a.pump(0.2)
    expect(a.entity(H) and a.entity(H)[0] == 'hanging_sign' and messages(a.entity(H)) == ['Hanging', '', '', ''], f'and takes text: {a.entity(H)}')
    a.fresh()
    a.click(H, 4); a.wait(lambda: a.signs, 1.0); a.pump(0.2)
    side = a.block((H[0] - 1, H[1], H[2]))
    expect(a.signs == [(H, 1)] and (not side or side[0] == 'air'), f'clicking its side with a sign in hand edits it: {a.signs} {side}')
    a.sign_update(H, ['Hanging', '', '', '']); a.pump(0.3)
    below = (H[0], H[1] - 1, H[2])
    a.fresh()
    a.click(H, 0, (0.5, 0.0, 0.5)); a.wait(lambda: a.signs, 1.0)
    st = a.block(below)
    expect(st and st[0] == 'oak_hanging_sign' and a.signs == [(below, 1)], f'clicking its underside hangs another below it: {st} {a.signs}')
    a.sign_update(below, ['', '', '', '']); a.pump(0.3)

    # ---- click commands ----
    text = '{text:"go",click_event:{action:"run_command",command:"setblock ~ ~3 ~ glowstone"}}'
    a.run(f'setblock {C[0]} {C[1]} {C[2]} oak_sign[rotation=4]{{allow_op_features:1b,front_text:{{messages:[{text},"","",""]}}}}')
    a.run(f'setblock {D[0]} {D[1]} {D[2]} oak_sign[rotation=4]{{front_text:{{messages:[{text},"","",""]}}}}')
    a.hold(None)
    a.move(x + 0.5, y, z - 1.5); a.look(-90, 30); a.pump(0.3)
    a.fresh()
    a.click(C, 4); a.wait(lambda: a.block((C[0], C[1] + 3, C[2])), 1.0); a.pump(0.2)
    st = a.block((C[0], C[1] + 3, C[2]))
    expect(st and st[0] == 'glowstone' and not a.signs, f"clicking an operator's sign runs its command: {st} {a.signs}")
    a.move(x + 0.5, y, z - 3.5); a.pump(0.3)
    a.fresh()
    a.click(D, 4); a.pump(0.6)
    expect(not a.block((D[0], D[1] + 3, D[2])) and not a.signs, f'a sign without the operator flag does not: {a.block((D[0], D[1] + 3, D[2]))} {a.signs}')
    over = [e[1] for e in a.events if e[0] == 'chat' and e[2]]
    expect(any('click_actions_disabled' in t for t in over), f'  and says so above the hotbar: {over}')

    # ---- a sign item with text on it (what picking a sign with its data gives) ----
    front = b''.join(nbt_string(l) for l in ['Copied', '', '', '']) + b'\x00' + vi(11) + b'\x01'    # no filtered lines, blue, glowing
    a.move(x + 0.5, y, z - 5.5); a.pump(0.3)
    a.creative(36, 'oak_sign', 1, [(COMPONENT['sign_text_front'], front), (COMPONENT['waxed'], b'')]); a.pump(0.15)
    a.fresh()
    a.click((G[0], G[1] - 1, G[2]), 1, (0.5, 1.0, 0.5)); a.wait(lambda: a.entity(G), 1.0); a.pump(0.3)
    be = a.entity(G)
    expect(messages(be) == ['Copied', '', '', ''] and be[1]['front_text'].get('color') == 'blue' and be[1]['front_text'].get('has_glowing_text') == 1 and be[1].get('is_waxed') == 1,
           f'a sign item that carries text and wax is placed with them: {be and be[1]}')
    expect(not a.signs, f'  and, waxed, opens no editor: {a.signs}')
    a.move(x + 0.5, y, z - 3.5); a.pump(0.2)
    a.move(x + 0.5, y, z + 0.5); a.pump(0.3)     # phase 2 finds the signs from where the player logs out
    print('done')

if __name__ == '__main__':
    main()
