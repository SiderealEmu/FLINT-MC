# Bedrock test clients

Scripted Bedrock 1.26.70 clients (PrismarineJS bedrock-protocol) that drive a running Flint
server in offline mode and print PASS/FAIL lines.

    npm install
    node bsurv.js 19132       # survival: mining, pickup, placing, stack requests, combat, void death, respawn
    node bdrop.js 19132 25575 x  # the drop key (D-pad down): items leave the inventory, lie there, are picked up again (rcon)
    node bcreative.js 19132   # creative: creative-inventory picks and destroy (server in creative mode)
    node bcraft.js 19132      # crafting: 2x2 grid, crafting table, recipe book (server in creative mode)
    node bstore.js 19132      # storage: chests, double chests, barrels, ender chests, shulker boxes, hoppers (creative)
    node bfurnace.js 19132    # blast furnace, furnace and brewing stand: slots, fuel, progress bars, output, brewing (creative)
    node bhopper.js 19132     # a hopper on a chest passing items down, its open screen updating (creative)
    node bcampfire.js 19132   # food on a campfire in its block actor data, a shovel putting it out (creative)
    node bsign.js 19132       # signs: the editor, text, dye, glow ink, wax, hanging signs (creative)
    node bcake.js 19132       # cake and candle cake, a composter filling and ripening, plants in flower pots (creative)
    node bjukebox.js 19132    # a disc playing and popping out, the "Now playing" popup, a chest on top as a playlist (creative)
    node blooks.js 19132 <console file>   # blocks a resource pack gives a look of their own; `node blooks.js make <plugins folder>` writes the pack first (creative, flat)
    node bshelf.js 19132      # decorated pots (block actor, wobble, sounds), chiseled bookshelves, shelves (creative)
    node bbook.js 19132 <console file>   # a book and quill edited and signed, the Lectern block actor, page turns, a punch taking the book (creative; the server reads console commands from that file)
    node bredstone.js 19132   # lever, wire and lamp, Bedrock power/note sounds, note particles (creative)
    node bsculk.js 19132      # watcher for tools/sculk_bot.py: sensor states, vibration signals, shrieks, darkness, warden, catalyst (creative; start it 3 s before the Java bot)
    node bspawner.js 19132    # watcher for tools/spawner_bot.py: the MobSpawner block actor, mobs, flames, countdown restart (creative; start it 5 s before the Java bot)
    node bstats.js 19132 <world folder>   # statistics: walks, jumps, sneaks, mines, places, drops, dies, leaves, then reads the saved statistics file (survival, fresh flat world)
    node btrial.js 19132      # watcher for tools/trial_bot.py: trial spawner and vault block actors, particles, animations, sounds, mobs, rewards (creative; start it 3 s before the Java bot)
    node bmannequin.js 19132 <rcon port>   # mannequins as player figures: body, skin on the player list and off it, poses, new profiles, hurt and death (creative)
    node bseat.js 19132 <rcon port> x   # the hearts of a mount: none on seats (displays, armor stands, boats, minecarts), there on horses; /hud besides; the jump key leaves no seat, sneaking does
    node bhead.js 19132 <rcon port> <skin port>   # heads with a skin of their own: their stand-ins on the floor and on walls, other profiles, far away, the Nether, a hall full of them (creative; serves the skins itself, see its first lines)
    node bwatch.js 19132 45   # watcher for a mixed run while tools/survival_bot.py drives Java players
    node bupgrade.js 19132 <server log> [enc]   # two bots stay connected through two live updates (see docs/live-updates.md)
    node brejoin.js <flint> <cache folder> <new folder> 19132   # live updates that change the list of blocks: the players join again by themselves (starts Flint itself)

Run the server with `online_mode = false`.
