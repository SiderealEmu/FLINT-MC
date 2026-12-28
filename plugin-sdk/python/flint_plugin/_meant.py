"""What somebody meant who asked the server for something it does not have."""

import re
from difflib import get_close_matches


#: What to say to whoever wants what these do not have.
kept = {
    "db": "did you mean db.all(sql, ...) or db.get(sql, ...), which ask, or db.run(sql, ...), which changes something?",
    "storage": 'it is like a dict, and keeps itself, so did you mean storage["visits"] = 3, storage.get("visits", 0) or del storage["visits"]?',
}


#: What there is in place of the names that other servers and languages have, by those without a `_`.
instead_of = {
    "`server` does it, and a place says in which world: `server.set_block(Location(0, 64, 0, dimension=\"overworld\"), \"stone\")`": "world level overworld",
    "a place is `(0, 64, 0)`, `BlockPos(0, 64, 0)` or a `Location`": "vector vector3 vec3 vec3d position pos",
    'blocks, items, mobs, sounds, effects and the like are their ids: `"diamond_sword"`': "material materials block blocks blocktype blocktypes item items itemtype itemtypes entitytype entitytypes "
    "sound sounds particle particles potioneffect potioneffecttype effecttype enchantment enchantments biome",
    'an item is its id, or `ItemStack("diamond", 3, name="§bGem")`': "itembuilder itemmeta",
    'colours are codes in the text, `"§aGreen"`, or `{"text": "Green", "color": "green"}`': "chatcolor color colors colour textformat textcolor namedtextcolor formatting",
    'a text is just that, `{"text": "[Yes]", "color": "green", "click": "/yes"}` if more belongs to it, and a list of them makes one line': "component textcomponent text rawtext "
    "rawmessage minimessage button clickable",
    '`action: Literal["on", "off"]` (with `from typing import Literal`) is a parameter that takes one of these words': "choice choices oneof option options greedy",
    '`player.open_menu(title="Shop", rows=1, items={0: "diamond", 8: "bread"})` shows a chest to click in': "menu inventory inventorymenu inventoryholder gui chestgui chestmenu itemmenu menubuilder "
    "createinventory",
    '`await player.ask("Where to?", ["Home", "Spawn"])` asks with a form': "form actionform modalform simpleform customform actionformdata modalformdata messageformdata formbuilder",
    '`player.set_sidebar("Title", ["one", "two"])` shows lines at the edge of the screen': "scoreboard sidebar scoreboardmanager",
    '`player.set_boss_bar("wave", "Wave 3")` shows one, and `player.remove_boss_bar("wave")` takes it away': "bossbar createbossbar",
    "`server` does what the game does": "bukkit minecraft minecraftserver mc game api mcapi bot",
    "`await sleep(20)` waits so many ticks, `after(20, f)` runs something then, and `@every(20)` above a function again and again": "wait delay timer scheduler schedule bukkitrunnable runtask "
    "runtasklater runtasktimer",
    "`asyncio.create_task(turn())` starts a function that waits, and what is outside of functions runs at the start": "run start main create_task createtask spawn ensure_future ensurefuture gather loop",
}


def belongs(name: str) -> str | None:
    """Where events and commands go, for whoever has another server's way in mind."""
    word = name.lower().replace("_", "")
    if re.fullmatch(r"on|once|listener|listen|subscribe|events?|(add|register|plugin)(event)?(events|listeners?|handlers?)?|(event)(listener|handler)", word):
        return "an event is told to a function below its name, such as `@on.join` above `def join(player): ...`"
    if re.fullmatch(r"(add|register|create|define)?commands?|cmd|command(executor|handler)", word):
        return "`@command` above `def heal(player: Player): ...` makes /heal"
    if re.fullmatch(r"(command|usage|argument|player|user)\w*(error|exception)", word):
        return '`raise Refuse("Not now")` tells whoever typed a command why not, in red'
    return None


def hint(name: str, known, table: dict, call=lambda one: f"server.{one}") -> str | None:
    """What to say to somebody who asks for `name` of the functions `known`: what it is called here (`table` has
    other servers' names), or what is written like it."""
    word = name.lower().replace("_", "")
    short = re.sub("players?", "", word)

    def find(word):
        return next((meant for meant, theirs in table.items() if word in theirs.split()), None)

    found = find(word) or next((one for one in known if one.replace("_", "") in (short, f"get{word}")), None) or find(short) or find(f"get{word}")
    if found and not re.fullmatch(r"[\w ]+", found):
        return found
    # (`server.border`: they may want to read it or to set it.)
    read = [one for one in known if one.replace("_", "") == f"get{word}"]
    meant = list(dict.fromkeys((*read, *found.split()))) if found else get_close_matches(name, known, 3)
    return f"did you mean {', '.join(map(call, meant))}?" if meant else None


# What sets what the server said of somebody.
_CHANGES = {"health": "set_health", "food": "set_food", "level": "set_experience", "game_mode": "set_game_mode", "location": "teleport", "held_item": "set_slot"}


# What nobody calls something of their own that they keep with a player.
NEVER = {"hp": "health", "hunger": "food", "food_level": "food", "gamemode": "game_mode", "position": "location"}


def only_said(name: str, of: str = "") -> str:
    """What to write for `player.health = 20`, which changes nothing: it is only what the server said."""
    whose = f"{of}." if of else ""
    if name in NEVER:
        return f"there is no {whose}{name}, and to set it changes nothing in the game: {only_said(NEVER[name], of).split(': ')[1]}"
    does = f"server.set_operator({of or 'player'}.name, ...)" if name == "op_level" else name in _CHANGES and f"{whose}{_CHANGES[name]}(...)"
    return f"{whose}{name} is only what the server said, and to set it changes nothing in the game{f': {does} does' if does else ''}"


def of_inventory(word: str, known, table: dict, call) -> str | None:
    """`player.inventory.add("bread")`: what somebody has is no thing of its own, but asked of them."""
    name = word if re.search("item|inventory|hand|slot|contents|helmet|chestplate|leggings|boots|armou?r|full$|^first", word, re.I) else f"{word}_{'inventory' if word in ('clear', 'empty', 'get') else 'item'}"
    return f"did you mean {call(name)}?" if name in known else hint(name, (), table, call)


def nameless(name: str, line: str, given, known, table: dict) -> str | None:
    """What somebody meant who wrote a name that there is not in that line: `broadcast(...)`, `world.set_block(...)`.
    `given`: the names of this package."""
    if name in given:
        return f"write `from flint_plugin import {name}` at the top"
    if name.lower() == "plugin":
        return '`about(name="Rubies", version="1.0.0")` says what the plugin is called, and needs no `plugin`'
    if name.lower().strip("_") in ("log", "logger", "logging", "console"):
        return '`print(...)` writes into the log, and `server.log("warn", ...)` a warning'
    if said := belongs(name):
        return said
    if called := [name] if name in known else get_close_matches(name, known, 2, 0.88):
        return f"did you mean {', '.join(f'server.{one}' for one in called)}?"
    asked = re.findall(rf"\b{re.escape(name)}\.(\w+)", line)
    if close := [f"server.{one}" for one in asked if one in known]:
        return f"did you mean {', '.join(close)}?"
    word = name.lower().replace("_", "")
    if said := next(filter(None, (hint(one, (), table) for one in asked)), None) or next((said for said, theirs in instead_of.items() if word in theirs.split()), None):
        return said
    if close := get_close_matches(name, given, 3, 0.75):
        return f"did you mean {', '.join(close)}?"
    return hint(name, (), table)
