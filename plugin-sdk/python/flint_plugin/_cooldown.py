"""`@command(cooldown="1d")`: how long each player waits until they can use a command again. It is kept in the plugin's
storage, so a restart changes nothing about it."""

import math
import time

from . import server

_UNITS = (("d", 86_400), ("h", 3_600), ("min", 60), ("s", 1))


def _in_words(seconds: float) -> str:
    """`1 d 3 h`, `5 min 3 s`, `42 s`."""
    left = math.ceil(seconds)
    first = next(i for i, (_, of) in enumerate(_UNITS) if left >= of)
    said = []
    for unit, of in _UNITS[first : first + 2]:
        many, left = divmod(left, of)
        said += [f"{many} {unit}"] if many else []
    return " ".join(said)


def _key(player, command: str) -> str:
    return f"cooldown:{command}:{player.uuid}"


def wait_for(player, command: str, ticks: int) -> str | None:
    """Lets a player use a command now, or says how long they have to wait."""
    now, whole = time.time(), ticks / 20
    # (It may have been made shorter since.)
    left = min(float(server.storage_get(_key(player, command)) or 0) - now, whole)
    if left > 0:
        return f"You can use /{command} again in {_in_words(left)}"
    server.storage_set(_key(player, command), str(now + whole))
    return None


def not_used(player, command: str) -> None:
    server.storage_delete(_key(player, command))
