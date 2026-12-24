"""Words in braces that stand for something: `Hello {player}, you have {bank.balance}!`."""

import re

from . import server
from ._loop import call
from .types import Player

words = {}  # the plugin's own, by what is behind its id and a dot
_id = [""]
_WORD = re.compile(r"\{([^{}|:]*)(?::([^{}|]*))?(?:\|([^{}]*))?\}")


def word(name: str, description: str | None = None):
    """Before a function: it says what stands for a word that anybody's texts can hold in braces.

        @word("balance", "how many coins they have")
        def balance(player, detail):
            return coins(player)

    In a plugin `bank` that is what `{bank.balance}` stands for. `player` is whom the text is about,
    if anybody, and `detail` what stood behind a colon (`{bank.richest:3}`), mostly nothing.
    Returning None: there is nothing to say."""

    def keep(say):
        if name in words:
            raise ValueError(f"there are two words `{name}`")
        words[name] = (say, (say.__doc__ or "").strip().partition("\n")[0] if description is None else description)
        return say

    if not isinstance(name, str):
        raise TypeError('@word goes before a function with the word\'s name: @word("balance")')
    return keep


def _own(name: str) -> str | None:
    """What a word is called here, if it is this plugin's."""
    id, _, rest = name.partition(".")
    return rest if id == _id[0] and rest in words else None


def belong_to(id: str):
    _id[0] = id


def register():
    for name, (_, description) in words.items():
        server.register_word({"name": f"{_id[0]}.{name}", "description": description})


def say(name: str, detail: str, about: Player | None) -> str | None:
    """What stands for one of the plugin's own words."""
    own = _own(name)
    said = None if own is None else call(f"the word {name}", words[own][0], about, detail)
    return None if said is None else str(said)


def fill(text: str, mine, others) -> str:
    """Puts in what `mine` gives (None: it is not one of those) and has `others` fill in the rest."""
    out, done = "", 0

    def rest(part):
        return others(part) if "{" in part else part

    # (The last brace before the end is where a word may begin.)
    for found in _WORD.finditer(text):
        name, detail, otherwise = found.groups(default="")
        if _own(name) is None:
            continue
        said = mine(name, detail)
        out += rest(text[done : found.start()]) + (otherwise if said is None else said)
        done = found.end()
    return out + rest(text[done:])


def fill_in(text: str, about: Player | int | None = None) -> str:
    """Fills in the words of a text: the game's, other plugins' and this one's own. `about`: the player
    it is about, if any. Words nobody knows stay as they are."""
    player = server.get_player(about) if isinstance(about, int) else about
    return fill(text, lambda name, detail: say(name, detail, player), lambda part: server.fill_in(part, player))
