"""What the server's owner can set about the plugin."""

import re
from collections.abc import Mapping, Sequence

from . import server
from .types import ChoiceSetting, NumberSetting, SettingTakes, SettingValue, WholeSetting

_LONG = {"t": 1, "s": 20, "m": 1200, "h": 72_000, "d": 1_728_000, "w": 12_096_000}
_PART = r"\d+(?:\.\d+)?\s*[tsmhdw]"


def ticks(time: str | int, name: str) -> int:
    """So many ticks: a number of them, or `"30s"`, `"10m"`, `"1h 30m"`."""
    if isinstance(time, str):
        if not re.fullmatch(rf"\s*(?:{_PART}\s*)+", time):
            raise ValueError(f"the setting {name} is {time!r}, not a time such as '30s', '10m' or '1h 30m'")
        return round(sum(float(part[:-1]) * _LONG[part[-1]] for part in re.findall(_PART, time)))
    return time


class Settings(Mapping):
    """What the server's owner can set. Say which there are at the top of the plugin, and ask for one
    whenever it matters: what the owner changes counts at once.

        settings.toggle("welcome", True, "Greet players who join.")
        settings.whole("homes.most", 3, "How many homes a player may have.", least=1, most=20)

        @on.join
        def greet(player):
            if settings["welcome"]:
                ...

    `"homes.most"` is `most` in the table `[homes]` of the file. Flint writes `plugins/<id>/config.toml`,
    checks what is put there, and lets operators change it in the game (`/plugins settings <id>`).
    `settings["welcome"] = False` changes one, in the owner's file, too. They are there from `on.enable`
    on, also in jobs and where land is made."""

    def __init__(self):
        self._kinds = {}
        self._said = []

    def _add(self, name: str, about: str, kind: str, initial, secret: bool = False):
        if not isinstance(name, str):
            raise TypeError(f"a setting begins with its name, not with {name!r}")
        if name in self._kinds:
            raise ValueError(f"there are two settings {name!r}")
        # (A choice is a text once it is made.)
        self._kinds[name] = "Text" if kind == "Choice" else kind
        self._said.append({"name": name, "about": about, "takes": getattr(SettingTakes, kind)(initial), "secret": secret})

    def toggle(self, name: str, initial: bool, about: str = ""):
        """On or off."""
        self._add(name, about, "Toggle", initial)

    def whole(self, name: str, initial: int, about: str = "", *, least: int | None = None, most: int | None = None):
        """A number without a point."""
        self._add(name, about, "Whole", WholeSetting(initial, least, most))

    def number(self, name: str, initial: float, about: str = "", *, least: float | None = None, most: float | None = None):
        """Any number."""
        self._add(name, about, "Number", NumberSetting(initial, least, most))

    def text(self, name: str, initial: str = "", about: str = ""):
        self._add(name, about, "Text", initial)

    def secret(self, name: str, about: str = ""):
        """A password, a token: a text that neither the game nor the log shows. It is empty at first."""
        self._add(name, about, "Text", "", True)

    def choice(self, name: str, options: Sequence[str], about: str = "", *, initial: str | None = None):
        """One of these words: the first, unless `initial` says another."""
        options = list(options)
        self._add(name, about, "Choice", ChoiceSetting(initial if initial is not None else options[0], options))

    def time(self, name: str, initial: str | int, about: str = ""):
        """`"30s"`, `"10m"`, `"1h 30m"`, `"7d"`, or a number of ticks (20 a second). It is read as ticks."""
        self._add(name, about, "Time", ticks(initial, name))

    def texts(self, name: str, initial: Sequence[str] = (), about: str = ""):
        """A list of texts."""
        self._add(name, about, "Texts", initial)

    def numbers(self, name: str, initial: Mapping[str, float] = {}, about: str = ""):
        """Names with a number each: prices of items. It is read as a dict."""
        self._add(name, about, "Numbers", initial)

    def words(self, name: str, initial: Mapping[str, str] = {}, about: str = ""):
        """Names with a text each: servers and their addresses. It is read as a dict."""
        self._add(name, about, "Words", initial)

    def __getitem__(self, name: str):
        if name not in self._kinds:
            raise KeyError(name)
        value = server.get_setting(name).value
        return dict(value) if self._kinds[name] in ("Numbers", "Words") else value

    def __setitem__(self, name: str, value):
        """Changes one, in the owner's file, too. It is an error if the setting cannot be that."""
        kind = self._kinds.get(name)
        if kind is None:
            raise KeyError(name)
        server.set_setting(name, getattr(SettingValue, kind)(ticks(value, name) if kind == "Time" else value))

    def __contains__(self, name) -> bool:
        return name in self._kinds

    def __iter__(self):
        return iter(self._kinds)

    def __len__(self) -> int:
        return len(self._kinds)

    def __repr__(self) -> str:
        return "settings"


settings = Settings()
