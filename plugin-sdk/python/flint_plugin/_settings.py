"""What the server's owner can set about the plugin."""

from collections.abc import Callable, Mapping, Sequence
from functools import wraps
from typing import Any, TypeVar

from . import server
from ._time import ticks
from .types import ChoiceSetting, NumberSetting, SettingTakes, SettingValue, WholeSetting


#: What `settings.whole("homes", 3, description="...", min=1)` calls them here.
_ELSEWHERE = {
    **dict.fromkeys(("description", "comment", "help"), "about"),
    **dict.fromkeys(("min", "minimum"), "least"),
    **dict.fromkeys(("max", "maximum"), "most"),
    **dict.fromkeys(("choices", "values"), "options"),
    "default": "initial",
}
_F = TypeVar("_F", bound=Callable[..., Any])


def _as_elsewhere(add: _F) -> _F:
    @wraps(add)
    def added(self, *values, **named):
        return add(self, *values, **{_ELSEWHERE.get(name, name): value for name, value in named.items()})

    return added  # type: ignore[return-value]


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
    on, also in jobs and where land is made.

    `Settings(welcome="Hi", max_homes=3, sounds=True)` names several, whose first values say what they are (or
    `tax={"default": 0.05, "min": 0, "max": 1, "description": "..."}`), and `settings.max_homes` is `settings["max_homes"]`."""

    _kinds: dict[str, str]
    _said: list[dict[str, Any]]

    def __new__(cls, **initial: Any) -> "Settings":
        # (There is one for the whole plugin.)
        return globals().get("settings") or super().__new__(cls)

    def __init__(self, **initial: Any):
        if "_kinds" not in vars(self):
            vars(self).update(_kinds={}, _said=[])
        for name, first in initial.items():
            if isinstance(first, Mapping) and first.keys() & {"default", "initial", "options", "choices"} and first.keys() <= _OTHERS:
                self._as_others(name, dict(first))
                continue
            kind = next((kind for of, kind in _KINDS if isinstance(first, of)), None)
            if kind == "numbers" and first and all(isinstance(one, str) for one in first.values()):
                kind = "words"
            if kind is None:
                raise TypeError(f"the setting {name} is {first!r}, and has to be True or False, a number, a text, a list of texts, or a dict of numbers or texts")
            getattr(self, kind)(name, first)

    def _as_others(self, name: str, said: dict[str, Any]):
        """`{"type": "float", "default": 0.05, "min": 0, "max": 1, "description": "..."}`"""
        about = said.get("description") or said.get("about") or ""
        first = said.get("default", said.get("initial"))
        least, most = said.get("min", said.get("least")), said.get("max", said.get("most"))
        options = said.get("options") or said.get("choices")
        kind = said.get("type")
        kind = _TYPED.get(getattr(kind, "__name__", str(kind)).lower()) or next((kind for of, kind in _KINDS if isinstance(first, of)), None)
        if options:
            self.choice(name, options, about, initial=first)
        elif kind == "secret":
            self.secret(name, about)
        elif first is None or kind is None:
            raise TypeError(f"the setting {name} does not say what it is at first: {{'default': 5}}")
        elif kind in ("whole", "number"):
            whole = kind == "whole" if "type" in said else all(one is None or type(one) is int for one in (first, least, most))
            (self.whole if whole else self.number)(name, first, about, least=least, most=most)
        else:
            getattr(self, kind)(name, first, about)

    def __bool__(self) -> bool:
        return True

    def __getattr__(self, name: str) -> Any:
        if name in vars(self).get("_kinds", ()):
            return self[name]
        there = f", only {', '.join(self)}" if vars(self).get("_kinds") else ""
        if meant := {**_TYPED, **dict.fromkeys(("enum", "select", "option"), "choice")}.get(name):
            there = f": did you mean settings.{meant}(name, ...)?"
        raise AttributeError(f"there is no setting {name!r}{there}")

    def __setattr__(self, name: str, value: Any) -> None:
        if name not in self._kinds:
            raise AttributeError(f"there is no setting {name!r}: `settings.text({name!r}, ...)` at the top of the plugin makes one")
        self[name] = value

    def _add(self, name: str, about: str, kind: str, initial, secret: bool = False):
        if not isinstance(name, str):
            raise TypeError(f"a setting begins with its name, not with {name!r}")
        if name in self._kinds:
            raise ValueError(f"there are two settings {name!r}")
        # (A choice is a text once it is made.)
        self._kinds[name] = "Text" if kind == "Choice" else kind
        self._said.append({"name": name, "about": about, "takes": getattr(SettingTakes, kind)(initial), "secret": secret})

    @_as_elsewhere
    def toggle(self, name: str, initial: bool, about: str = ""):
        """On or off."""
        self._add(name, about, "Toggle", initial)

    @_as_elsewhere
    def whole(self, name: str, initial: int, about: str = "", *, least: int | None = None, most: int | None = None):
        """A number without a point."""
        self._add(name, about, "Whole", WholeSetting(initial, least, most))

    @_as_elsewhere
    def number(self, name: str, initial: float, about: str = "", *, least: float | None = None, most: float | None = None):
        """Any number."""
        self._add(name, about, "Number", NumberSetting(initial, least, most))

    @_as_elsewhere
    def text(self, name: str, initial: str = "", about: str = ""):
        self._add(name, about, "Text", initial)

    @_as_elsewhere
    def secret(self, name: str, about: str = ""):
        """A password, a token: a text that neither the game nor the log shows. It is empty at first."""
        self._add(name, about, "Text", "", True)

    @_as_elsewhere
    def choice(self, name: str, options: Sequence[str], about: str = "", *, initial: str | None = None):
        """One of these words: the first, unless `initial` says another."""
        options = list(options)
        self._add(name, about, "Choice", ChoiceSetting(initial if initial is not None else options[0], options))

    @_as_elsewhere
    def time(self, name: str, initial: str | int, about: str = ""):
        """`"30s"`, `"10m"`, `"1h 30m"`, `"7d"`, or a number of ticks (20 a second). It is read as ticks."""
        self._add(name, about, "Time", ticks(initial, f"the setting {name}"))

    @_as_elsewhere
    def texts(self, name: str, initial: Sequence[str] = (), about: str = ""):
        """A list of texts."""
        self._add(name, about, "Texts", initial)

    @_as_elsewhere
    def numbers(self, name: str, initial: Mapping[str, float] = {}, about: str = ""):
        """Names with a number each: prices of items. It is read as a dict."""
        self._add(name, about, "Numbers", initial)

    @_as_elsewhere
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
        server.set_setting(name, getattr(SettingValue, kind)(ticks(value, f"the setting {name}") if kind == "Time" else value))

    def __contains__(self, name) -> bool:
        return name in self._kinds

    def __iter__(self):
        return iter(self._kinds)

    def __len__(self) -> int:
        return len(self._kinds)

    def __repr__(self) -> str:
        return "settings"


# How others say a setting, and what they call its kinds.
_OTHERS = {"type", "default", "initial", "min", "max", "least", "most", "options", "choices", "description", "about"}
_TYPED = {
    **{kind: kind for kind in ("toggle", "whole", "number", "text", "secret", "time", "texts", "numbers", "words")},
    "bool": "toggle", "boolean": "toggle", "int": "whole", "integer": "whole", "float": "number", "str": "text", "string": "text", "password": "secret", "duration": "time", "list": "texts", "dict": "numbers",
}  # fmt: skip
# How a setting is made whose first value is one of these.
_KINDS = ((bool, "toggle"), (int, "whole"), (float, "number"), (str, "text"), ((list, tuple), "texts"), (Mapping, "numbers"))


settings = Settings()
