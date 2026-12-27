"""What somebody meant who asked the server for something it does not have."""

import re
from difflib import get_close_matches


#: What to say to whoever wants what these do not have.
kept = {
    "db": "did you mean db.all(sql, ...) or db.get(sql, ...), which ask, or db.run(sql, ...), which changes something?",
    "storage": 'it is like a dict, and keeps itself, so did you mean storage["visits"] = 3, storage.get("visits", 0) or del storage["visits"]?',
}


def belongs(name: str) -> str | None:
    """Where events and commands go, for whoever has another server's way in mind."""
    word = name.lower().replace("_", "")
    if re.fullmatch(r"on|once|listener|listen|subscribe|events?|(add|register|plugin)(event)?(events|listeners?|handlers?)?|(event)(listener|handler)", word):
        return "an event is told to a function below its name, such as `@on.join` above `def join(player): ...`"
    if re.fullmatch(r"(add|register|create|define)?commands?|cmd|command(executor|handler)", word):
        return "`@command` above `def heal(player: Player): ...` makes /heal"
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
    if close := [f"server.{one}" for one in asked if one in known] or get_close_matches(name, given, 3, 0.75):
        return f"did you mean {', '.join(close)}?"
    return next(filter(None, (hint(one, (), table) for one in (*asked, name))), None)
