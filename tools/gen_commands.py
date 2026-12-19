#!/usr/bin/env python3
"""Generate Flint's command assets from vanilla 26.4.1.

  java -cp <server classpath> tools/validator/CmdDump.java <out>
  python3 tools/gen_commands.py <out> <en_us.json>

<out> holds CmdDump's output: commands_dedicated.json (the dedicated server's command tree,
as vanilla's command report writes it) and commands_level<N>.bin (the exact `commands`
packet a player of permission level N receives; kept as test fixtures).
<en_us.json> is assets/minecraft/lang/en_us.json from the server jar: the English text of
the translation keys commands use, for Bedrock players and the console.
"""
import json, shutil, sys, zlib, os

out, lang = sys.argv[1], sys.argv[2]
root = os.path.join(os.path.dirname(__file__), '..')
tree = json.load(open(os.path.join(out, 'commands_dedicated.json')))
blob = json.dumps(tree, separators=(',', ':')).encode()
open(os.path.join(root, 'assets/commands.json.z'), 'wb').write(zlib.compress(blob, 9))

KEEP = ('commands.', 'command.', 'argument.', 'arguments.', 'parsing.', 'gameMode.', 'multiplayer.',
        'chat.', 'death.', 'team.', 'permissions.', 'gamerule.', 'options.difficulty', 'item.minecraft.',
        'block.minecraft.', 'entity.minecraft.', 'effect.minecraft.', 'enchantment.', 'attribute.',
        'biome.', 'container.', 'filled_map', 'slot.', 'particle.', 'connect.', 'disconnect.',
        'advancements.', 'snbt.', 'color.minecraft.', 'difficulty.', 'generator.', 'stat.', 'stat_type.',
        'clear.', 'mirror.', 'rotation.', 'dataPack.', 'pack.', 'selectWorld.gameMode', 'jukebox_song.',
        'painting.', 'trim_', 'instrument.', 'sleep.', 'gui.', 'menu.', 'title.', 'potion.', 'item_modifier.',
        'predicate.', 'translation.', 'filled_map.', 'structure_block.', 'test', 'world_clock', 'timeline')
d = json.load(open(lang))
sel = {k: v for k, v in d.items() if k.startswith(KEEP)}
open(os.path.join(root, 'assets/lang_en.json.z'), 'wb').write(zlib.compress(json.dumps(sel, separators=(',', ':')).encode(), 9))

fx = os.path.join(root, 'tests/fixtures')
for lvl in (0, 2, 4):
    shutil.copy(os.path.join(out, f'commands_level{lvl}.bin'), os.path.join(fx, f'commands_level{lvl}.bin'))
print(f'tree {len(blob)} bytes, {len(sel)} translations')
