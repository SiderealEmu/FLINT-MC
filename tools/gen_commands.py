#!/usr/bin/env python3
"""Generate Flint's command assets from vanilla 26.4.1.

  java -cp <server classpath> tools/validator/CmdDump.java <out>
  python3 tools/gen_commands.py <out>

<out> holds CmdDump's output: commands_dedicated.json (the dedicated server's command tree,
as vanilla's command report writes it) and commands_level<N>.bin (the exact `commands`
packet a player of permission level N receives; kept as test fixtures).
(The English text of the translation keys is not shipped: Flint reads en_us.json from
Mojang's server jar at first start, see src/vanilla.rs.)
"""
import json, shutil, sys, zlib, os

out = sys.argv[1]
root = os.path.join(os.path.dirname(__file__), '..')
tree = json.load(open(os.path.join(out, 'commands_dedicated.json')))
blob = json.dumps(tree, separators=(',', ':')).encode()
open(os.path.join(root, 'src/assets/commands.json.z'), 'wb').write(zlib.compress(blob, 9))

fx = os.path.join(root, 'src/test_data')
for lvl in (0, 2, 4):
    shutil.copy(os.path.join(out, f'commands_level{lvl}.bin'), os.path.join(fx, f'commands_level{lvl}.bin'))
print(f'tree {len(blob)} bytes')
