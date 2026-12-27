"""What somebody meant who asked the server for something it does not have."""

import re
from difflib import get_close_matches


def hint(name: str, known, table: dict, call=lambda one: f"server.{one}") -> str | None:
    """What to say to somebody who asks for `name` of the functions `known`: what it is called here (`table` has
    other servers' names), or what is written like it."""
    word = name.lower().replace("_", "")
    short = re.sub("players?", "", word)

    def find(word):
        return next((meant for meant, theirs in table.items() if word in theirs.split()), None)

    found = find(word) or next((one for one in known if one.replace("_", "") == short), None) or find(short)
    if found and not re.fullmatch(r"[\w ]+", found):
        return found
    meant = found.split() if found else get_close_matches(name, known, 3)
    return f"did you mean {', '.join(map(call, meant))}?" if meant else None
