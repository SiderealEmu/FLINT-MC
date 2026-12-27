"""What a plugin keeps: small things by name, and a database."""

import json
import math
import re
from collections.abc import Mapping, MutableMapping
from dataclasses import is_dataclass
from enum import Enum, Flag

from . import _meant, server
from ._convert import convert
from ._loop import failed, loop
from .types import DbValue, Dimension


def _plain(value):
    """A place, an item or a player as JSON can say it: `{"dimension": "minecraft:overworld", "x": 1.5, ...}`."""
    if type(value) in Dimension._cases or isinstance(value, Enum) and not isinstance(value, Flag):
        return str(value)
    if is_dataclass(value):
        of, _, case = type(value).__qualname__.partition(".")
        held = {name: getattr(value, name) for name in value.__dataclass_fields__}
        return held if not case else {case.lower(): held["value"]} if held else case.lower()
    raise TypeError(f"storage keeps numbers, texts, lists, dicts and what the server gives, not {value!r}")


class Kept(dict):
    """A dict out of `storage`. What it holds can be read as that of a place or an item: `home.x` is `home["x"]`."""

    def __getattr__(self, name):
        if name in self:
            return self[name]
        # (A place is asked what every other is: `home.distance(player.location)`.)
        if not name.startswith("_") and {"dimension", "x", "y", "z"} <= self.keys():
            place = convert("Location" if any(isinstance(self[at], float) for at in "xyz") else "BlockPos", self, "a place that was kept")
            if hasattr(place, name):
                return getattr(place, name)
        raise AttributeError(f"there is no {name}: it has {', '.join(map(str, self))}")


def _read(text: str):
    return json.loads(text, object_hook=Kept)


def _read_any(text: str):
    # (What `server.storage_set` put there need not be JSON.)
    try:
        return _read(text)
    except ValueError:
        return text


def _key(of) -> str:
    """What a row is called: a player's by their uuid."""
    name = of if isinstance(of, str) else getattr(of, "uuid", str(of) if type(of) is int else None)
    if not isinstance(name, str):
        raise TypeError(f"a table's rows have texts, numbers or players for names, not {of!r}")
    return name


def _watched(value, where: str, changed):
    """A copy with all that is there after a restart, and every change to it calls `changed`, however deep it is."""
    if value is None or isinstance(value, (str, bool, int)) and not isinstance(value, Enum):
        return value
    if isinstance(value, float):
        if not math.isfinite(value):
            raise ValueError(f"{where} cannot be {value}, which is no number")
        return value
    if isinstance(value, (list, tuple)):
        return _List(value, where, changed)
    if isinstance(value, Mapping):
        return _Dict(value, where, changed)
    # (A place, an item or a player.)
    return _watched(_plain(value), where, changed)


class _Dict(Kept):
    def __init__(self, given, where: str, changed):
        super().__init__()
        object.__setattr__(self, "_of", (where, changed))
        for name in given:
            dict.__setitem__(self, _key(name), _watched(given[name], f"{where}[{_key(name)!r}]", changed))

    def __setitem__(self, name, value):
        name, (where, changed) = _key(name), self._of
        # (`row["list"] = row["list"]` stays the one there is.)
        if value is not self.get(name) or value is None:
            super().__setitem__(name, _watched(value, f"{where}[{name!r}]", changed))
        changed()

    def __delitem__(self, name):
        super().__delitem__(_key(name))
        self._of[1]()

    def __missing__(self, name):
        # (`row[5]`, `row[player]`: a text is one already.)
        if isinstance(name, str):
            raise KeyError(name)
        return self[_key(name)]

    def __contains__(self, name) -> bool:
        return super().__contains__(_key(name))

    def get(self, name, otherwise=None):
        return super().get(_key(name), otherwise)

    def __setattr__(self, name, value):
        self[name] = value

    def __delattr__(self, name):
        del self[name]

    def __ior__(self, other):
        self.update(other)
        return self

    # (A copy, and what goes to a job, is a dict like others.)
    def __reduce__(self):
        return Kept, (dict(self),)

    def pop(self, name, *otherwise):
        out = super().pop(_key(name), *otherwise)
        self._of[1]()
        return out

    def popitem(self):
        out = super().popitem()
        self._of[1]()
        return out

    def clear(self):
        super().clear()
        self._of[1]()

    def setdefault(self, name, otherwise=None):
        if name not in self:
            self[name] = otherwise
        return self[name]

    update = MutableMapping.update


class _List(list):
    def __init__(self, given, where: str, changed):
        self._of = (where, changed)
        super().__init__(self._all(given))

    def _all(self, values):
        return [_watched(value, f"{self._of[0]}[...]", self._of[1]) for value in values]

    def __setitem__(self, at, value):
        if isinstance(at, slice):
            value = self._all(value)
        elif value is not self[at]:
            [value] = self._all([value])
        super().__setitem__(at, value)
        self._of[1]()

    def insert(self, at, value):
        self[at:at] = [value]

    def append(self, value):
        self[len(self) :] = [value]

    def extend(self, values):
        self[len(self) :] = values

    def __iadd__(self, values):
        self.extend(values)
        return self

    def __reduce__(self):
        return list, (list(self),)


def _then_told(name: str):
    does = getattr(list, name)

    def change(self, *args, **more):
        out = does(self, *args, **more)
        self._of[1]()
        return self if out is self else out

    change.__name__ = name
    return change


for _name in ("__delitem__", "__imul__", "pop", "remove", "clear", "sort", "reverse"):
    setattr(_List, _name, _then_told(_name))

_NONE = object()


class Table(MutableMapping):
    """A table that keeps itself (`storage.table`), a dict whose rows go into the storage when whoever changed them is done."""

    def __init__(self, name: str, fresh=_NONE):
        self._name, self._fresh = name, fresh
        # Rows that were looked at. (There is one of each, or what one part of the plugin does to it would be lost to the others.)
        self._rows = {}
        self._due = {}
        # What all of them are called, once somebody asked.
        self._all = None

    def _names(self) -> dict:
        if self._all is None:
            self._all = {key[len(self._name) + 1 :]: True for key in server.storage_keys(f"{self._name}/")}
        return self._all

    def _where(self, key: str) -> str:
        return f"{self._name}[{key!r}]"

    def _hold(self, key: str, value):
        mark = object()

        def changed():
            # (Who still has one that was deleted or replaced changes nothing.)
            if self._rows.get(key, (None, None))[0] is mark:
                self._change(key)

        self._rows[key] = mark, _watched(value, self._where(key), changed)
        return self._rows[key][1]

    def _change(self, key: str):
        if self._rows[key][1] is _NONE:
            self._names().pop(key, None)
        else:
            self._names()[key] = True
        if not self._due:
            loop.call_soon(self._save)
        self._due[key] = True

    def _save(self):
        while self._due:
            key, _ = self._due.popitem()
            value = self._rows[key][1]
            if value is _NONE:
                del self._rows[key]
                server.storage_delete(f"{self._name}/{key}")
                continue
            try:
                server.storage_set(f"{self._name}/{key}", json.dumps(value, ensure_ascii=False, separators=(",", ":")))
            except server.ServerError as error:
                failed(f"keeping {self._where(key)}", error)

    def __getitem__(self, key):
        key = _key(key)
        if key in self._rows:
            if (value := self._rows[key][1]) is not _NONE:
                return value
        elif (self._all is None or key in self._all) and (text := server.storage_get(f"{self._name}/{key}")) is not None:
            return self._hold(key, _read(text))
        if self._fresh is _NONE:
            raise KeyError(key)
        value = self._fresh() if callable(self._fresh) else self._fresh
        return self._hold(key, value) if isinstance(value, (Mapping, list, tuple)) or is_dataclass(value) else value

    def __setitem__(self, key, value):
        key = _key(key)
        # (`homes[player] = home`, by somebody who has it from here and thinks of saving.)
        if key not in self._rows or value is not self._rows[key][1]:
            self._hold(key, value)
        self._change(key)

    def setdefault(self, key, otherwise=None):
        if key not in self:
            self[key] = otherwise
        return self[key]

    def __delitem__(self, key):
        key = _key(key)
        if key not in self:
            raise KeyError(key)
        self._rows[key] = None, _NONE
        self._change(key)

    def __contains__(self, key) -> bool:
        return _key(key) in self._names()

    def __iter__(self):
        return iter(self._names())

    def __len__(self) -> int:
        return len(self._names())

    def __repr__(self) -> str:
        return repr(dict(self))

    def __getattr__(self, name):
        raise AttributeError(f"a table has no `{name}`: a row of it is `{self.__dict__.get('_name', 'table')}[{name!r}]`")


_tables = {}


def _text(value) -> str:
    return json.dumps(value, default=_plain, ensure_ascii=False, separators=(",", ":"))


class Storage(MutableMapping):
    """Small things to keep, by name, as in a dict: whatever JSON can say, and places, items and the like.

    `storage["round"] = 3`, `storage.get(player.uuid, 0)`, `storage["spawn"] = player.location`. A list or a dict from
    there keeps itself, like the row of a `table`: `storage.setdefault("wins", {})[player] = 1`.
    """

    def __init__(self):
        # Lists and dicts that were looked at: `(mark, the row)`, and those that were changed since they were kept. (There is one of
        # each, or what one part of the plugin does to it would be lost to the others.)
        self._rows = {}
        self._due = {}

    def table(self, name: str, fresh=_NONE) -> Table:
        """A table that keeps itself, for the top of a file: what you change in it is there after a restart, without
        saving anything. `homes = storage.table("homes", {})`, and then `homes[player]["cave"] = player.location`.

        It is used like any dict: `del homes[player]`, `player in homes`, `homes.items()`. A player's row goes by their
        uuid. `fresh` is what a row is that is not there yet: `0`, `{"coins": 0}`, or what makes one, such as `list`;
        without it that is a `KeyError`.
        """
        if not isinstance(name, str) or not name:
            raise TypeError('storage.table: it takes a name, `homes = storage.table("homes", {})`')
        if name not in _tables:
            _tables[name] = Table(name, fresh)
        return _tables[name]

    def __getitem__(self, name: str):
        name = _key(name)
        if name in self._rows:
            return self._rows[name][1]
        kept = server.storage_get(name)
        if kept is None:
            raise KeyError(name)
        value = _read_any(kept)
        if not isinstance(value, (dict, list)):
            return value
        mark = object()

        def changed():
            # (Who still has one that was deleted or replaced changes nothing.)
            if self._rows.get(name, (None, None))[0] is mark:
                if not self._due:
                    loop.call_soon(self._save)
                self._due[name] = True

        self._rows[name] = mark, _watched(value, f"storage[{name!r}]", changed)
        return self._rows[name][1]

    def _save(self):
        while self._due:
            name, _ = self._due.popitem()
            try:
                server.storage_set(name, _text(self._rows[name][1]))
            except server.ServerError as error:
                failed(f"keeping storage[{name!r}]", error)

    def __setitem__(self, name: str, value):
        name = _key(name)
        server.storage_set(name, _text(value))
        self._due.pop(name, None)
        # (`storage["wins"] = wins`, by somebody who has it from here and thinks of saving.)
        if name in self._rows and self._rows[name][1] is not value:
            del self._rows[name]

    def __delitem__(self, name: str):
        name = _key(name)
        if server.storage_get(name) is None:
            raise KeyError(name)
        self._rows.pop(name, None)
        self._due.pop(name, None)
        server.storage_delete(name)

    def __contains__(self, name) -> bool:
        return server.storage_get(_key(name)) is not None

    def __iter__(self):
        return iter(server.storage_keys(""))

    def __len__(self) -> int:
        return len(server.storage_keys(""))

    def setdefault(self, name: str, otherwise=None):
        if name not in self:
            self[name] = otherwise
        return self[name]

    def keys(self, prefix: str = ""):
        return server.storage_keys(prefix)

    def __repr__(self) -> str:
        return "storage"

    def __getattr__(self, name):
        raise AttributeError(f"storage has no `{name}`: {_meant.kept['storage']}")


def _to_db(value):
    if value is None:
        return DbValue.NULL
    if isinstance(value, int):
        return DbValue.Integer(int(value))
    if isinstance(value, float):
        return DbValue.Real(value)
    if isinstance(value, str):
        return DbValue.Text(value)
    if isinstance(value, (bytes, bytearray, memoryview)):
        return DbValue.Blob(bytes(value))
    raise TypeError(f"the database keeps None, numbers, texts and bytes, not {value!r}" + (": `json.dumps(...)` makes a text of it, and `json.loads(...)` the other way" if isinstance(value, (dict, list, tuple)) else ""))


def _placed(sql: str, values: tuple) -> list:
    """What belongs to the `?` of a statement. All of it can be one tuple, and one dict for places with names (`:owner`)."""
    if len(values) == 1 and isinstance(values[0], (tuple, list)):
        values = values[0]
    elif len(values) == 1 and isinstance(values[0], dict):
        given, names = values[0], re.findall(r"""'[^']*'|"[^"]*"|--[^\n]*|/\*(?s:.*?)\*/|[:@$]([A-Za-z_]\w*)""", sql)
        names = dict.fromkeys(filter(None, names))
        if missing := next((name for name in names if name not in given), None):
            raise TypeError(f"the statement asks for :{missing}, and there is only {', '.join(given) or 'nothing'}")
        values = [given[name] for name in names] or values
    return [_to_db(value) for value in values]


class Row(dict):
    """A row of the database: what is in its columns, by their names (`row["coins"]`, `row.coins`), or by their places (`row[0]`)."""

    def __missing__(self, key):
        if isinstance(key, int) and -len(self) <= key < len(self):
            return list(self.values())[key]
        raise KeyError(f"{key}: the row has {', '.join(self)}")

    def __getattr__(self, name):
        if name in self:
            return self[name]
        raise AttributeError(f"the row has no {name}: it has {', '.join(self)}")


class Database:
    """The plugin's own database (SQLite): `db.all("SELECT * FROM homes WHERE owner = ?", player.uuid)`."""

    def all(self, sql: str, *values) -> list[dict]:
        """Every row a query finds, as a dict with its columns."""
        found = server.db_query(sql, _placed(sql, values))
        return [Row(zip(found.columns, [getattr(value, "value", None) for value in row])) for row in found.rows]

    def get(self, sql: str, *values) -> dict | None:
        """The first row a query finds."""
        rows = self.all(sql, *values)
        return rows[0] if rows else None

    def run(self, sql: str, *values) -> int:
        """Changes something; returns how many rows."""
        return server.db_execute(sql, _placed(sql, values))

    def batch(self, sql: str) -> None:
        """Several statements at once, such as those that make the tables."""
        server.db_batch(sql)

    def __getattr__(self, name):
        raise AttributeError(f"db has no `{name}`: {_meant.kept['db']}")


storage = Storage()
db = Database()
