"""What a plugin keeps: small things by name, and a database."""

import json
import math
import re
import sys
from collections.abc import Mapping, MutableMapping
from dataclasses import is_dataclass
from enum import Enum, Flag

from . import _meant, _people, server
from ._convert import convert
from ._loop import failed, loop, looks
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


def _watched(value, where: str, row, lent=True):
    """A copy with all that is there after a restart, and every change to it calls `row`, however deep it is.
    `lent`: whoever gave it may still have it, and go on changing that."""
    if value is None or isinstance(value, (str, bool, int)) and not isinstance(value, Enum):
        return value
    if isinstance(value, float):
        if not math.isfinite(value):
            raise ValueError(f"{where} cannot be {value}, which is no number")
        return value
    if isinstance(value, (list, tuple)):
        copy = _List(value, where, row, lent)
    elif isinstance(value, Mapping):
        copy = _Dict(value, where, row, lent)
    else:
        # (A place, an item or a player. A player is kept as they are now, and not followed.)
        copy = _watched(_plain(value), where, row, lent := lent and not isinstance(value, _people.SOMEBODY))
    if lent and isinstance(copy, (_List, _Dict)) and not isinstance(value, (tuple, _List, _Dict)):
        _Lent(value, copy, row)
    return copy


# ----- What somebody has who put it into the storage -----
# `row = {"wins": 0}; wins[player] = row; row["wins"] = 1`, and `storage["log"] = log; log.append("...")`: what is changed there is
# what was given, and the storage has a copy, which hears of its changes. So the two are the same for as long as somebody has the
# first one: the storage looks whether it was changed, and changes it as well.


class _Lent:
    """What `copy`, a part of a row, was made of."""

    __slots__ = ("given", "copy", "row", "is_new")

    def __init__(self, given, copy, row):
        self.given, self.copy, self.row, self.is_new = given, copy, row, True
        object.__setattr__(copy, "_from", self)
        # (Whoever puts the same into a new row again and again leaves none of the old ones here.)
        others = [other for other in _copies.get(id(given), ()) if other.is_new or other.row.holds(other.copy) or other.drop()]
        _copies[id(given)] = [*others, self]
        row.lent[self] = _new[self] = True

    def drop(self) -> int:
        if self.copy._from is self:
            object.__setattr__(self.copy, "_from", None)
        for them in (self.row.lent, _new, _held):
            them.pop(self, None)
        if others := [other for other in _copies.pop(id(self.given), ()) if other is not self]:
            _copies[id(self.given)] = others
        return 0

    def is_over(self) -> bool:
        """Whether nobody else has what was given."""
        return sys.getrefcount(self.given) < _alone + len(_copies[id(self.given)])

    def follow(self) -> int:
        """Takes over what was changed. How much there was to look at, or 0 once nobody has it any more."""
        # (Of several copies those that were replaced since are left alone.)
        if self.copy._from is not self or self.is_new and len(_copies[id(self.given)]) > 1 and not self.row.holds(self.copy):
            return self.drop()
        # (Whoever had it may have changed it before they were gone.)
        is_over = self.is_over()
        copy, row, (where, _) = self.copy, self.row, self.copy._of
        parts = _parts(self.given)
        if isinstance(copy, _List):
            if len(parts) != len(copy) or not all(map(_is_as, parts, copy)):
                if not row.holds(copy):
                    return self.drop()
                there = [*copy, *[_NONE] * (len(parts) - len(copy))]
                new = self._made(lambda: [old if _is_as(one, old) else _watched(one, f"{where}[...]", row) for one, old in zip(parts, there)])
                list.__setitem__(copy, slice(None), new)
                row()
        else:
            other = [name for name, one in parts.items() if name not in copy or not _is_as(one, copy[name])]
            if other or len(parts) != len(copy):
                if not row.holds(copy):
                    return self.drop()
                new = self._made(lambda: {name: _watched(parts[name], f"{where}[{name!r}]", row) for name in other})
                for name in [name for name in copy if name not in parts]:
                    dict.__delitem__(copy, name)
                dict.update(copy, new)
                row()
        return self.drop() if is_over else len(parts) + 1

    def _made(self, make):
        try:
            return make()
        except Exception:
            # (That is told once.)
            self.drop()
            raise


_copies: dict[int, list[_Lent]] = {}
# Those of now, and those that somebody still had later.
_new: dict[_Lent, bool] = {}
_held: dict[_Lent, bool] = {}
_NONE = object()


class _Row:
    """One row of a table, or one thing in the storage."""

    __slots__ = ("of", "key", "value", "lent")

    def __init__(self, of, key: str):
        self.of, self.key, self.value, self.lent = of, key, _NONE, {}

    def __call__(self):
        """Something in it was changed. (Who still has one that was deleted or replaced changes nothing.)"""
        if self.of._rows.get(self.key) is self:
            self.of._change(self.key)

    def holds(self, part) -> bool:
        there = [self.value] if self.of._rows.get(self.key) is self else []
        while there:
            one = there.pop()
            if one is part:
                return True
            if isinstance(one, _List):
                there += one
            elif isinstance(one, _Dict):
                there += one.values()
        return False

    def looked(self):
        """What is in it, for who asks now. (If much of it is held by somebody, that waits until whoever runs now is done.)"""
        if self.lent and len(self.lent) <= 16 and sum(len(lent.copy) for lent in self.lent) <= 100:
            for lent in reversed(list(self.lent)):
                lent.follow()
        return self.value

    def whole(self):
        """What is in it, to be kept."""
        for lent in reversed(list(self.lent)):
            _seen(lent)
        return self.value


def _parts(given):
    """What is in it, as its copy has it: a list, or a dict by texts."""
    if isinstance(given, list):
        return given
    if isinstance(given, Mapping):
        return given if all(type(name) is str for name in given) else {_key(name): given[name] for name in given}
    return _plain(given)


def _is_as(one, copy) -> bool:
    """Whether something and its copy are the same."""
    if one is copy:
        return True
    if isinstance(one, _people.SOMEBODY):
        return isinstance(copy, dict) and copy.get("uuid") == one.uuid
    if isinstance(copy, (_Dict, _List)):
        return copy._from is not None and copy._from.given is one or isinstance(one, (_Dict, _List, tuple)) and _watched(one, "", None, False) == copy
    if one is None or isinstance(one, (str, int, float)) and not isinstance(one, Enum):
        return type(one) is type(copy) and one == copy
    # (What cannot be kept is told by who makes a copy of it.)
    return (isinstance(one, Enum) or is_dataclass(one)) and _plain(one) == copy


def _catch_up(copy):
    """Before `copy` is changed: what was done to the other one comes first. (With a great many things in it, only what is seen at once.)"""
    lent = copy._from
    if len(copy) <= 100 or len(lent.given) != len(copy) or lent.is_over():
        lent.follow()


def _tell(copy, change):
    """What was done to `copy` is done to what it was made of as well, if somebody still has that."""
    if lent := copy._from:
        try:
            change(lent.given)
        except Exception:
            # (One that is frozen.)
            lent.drop()


def _set(given, name, value):
    if isinstance(given, Mapping):
        given[_its_own(given, name)] = value
    else:
        setattr(given, name, value)


def _its_own(given, name):
    """What a row calls "5" can be 5 where it was made."""
    return name if name in given else next((own for own in given if type(own) is not str and _key(own) == name), name)


def _original(copy):
    lent = getattr(copy, "_from", None)
    return copy if lent is None else lent.given


def _seen(lent) -> int:
    try:
        looked = lent.follow()
    except Exception as error:
        lent.drop()
        failed("keeping what is in the storage", error)
        return 1
    _new.pop(lent, None)
    lent.is_new = False
    if looked:
        _held[lent] = True
    return looked or 1


_debt = 0


def _look():
    """When whoever ran is done: at all that was given since, and at some of what is still held."""
    global _debt
    while _new:
        # (What it is in comes first: once that is gone, it may be, too.)
        _seen(next(reversed(_new)))
    if not _held:
        return
    _debt = max(_debt - 32, 0)
    for _ in range(len(_held)):
        if _debt >= 32 or not _held:
            break
        lent = next(iter(_held))
        del _held[lent]
        _debt += _seen(lent)


def look_at_all():
    """At all of it: nobody will look later."""
    for lent in [*reversed(_new), *_held]:
        _seen(lent)


looks.append(_look)


class _Dict(Kept):
    _from = None

    def __init__(self, given, where: str, row, lent=True):
        super().__init__()
        object.__setattr__(self, "_of", (where, row))
        for name in given:
            dict.__setitem__(self, _key(name), _watched(given[name], f"{where}[{_key(name)!r}]", row, lent))

    def __setitem__(self, name, value):
        name, (where, row) = _key(name), self._of
        if self._from:
            _catch_up(self)
        there = self.get(name)
        # (`row["list"] = row["list"]` stays the one there is, and so does what was given once more.)
        if value is None or value is not there and value is not _original(there):
            super().__setitem__(name, _watched(value, f"{where}[{name!r}]", row))
        if self._from:
            _tell(self, lambda given: _set(given, name, _original(self[name]) if value is there else value))
        row()

    def _without(self, name):
        if self._from:
            _tell(self, lambda given: given.pop(_its_own(given, name), None) if isinstance(given, Mapping) else delattr(given, name))
        self._of[1]()

    def __delitem__(self, name):
        if self._from:
            _catch_up(self)
        super().__delitem__(_key(name))
        self._without(_key(name))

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
        if self._from:
            _catch_up(self)
        out = super().pop(_key(name), *otherwise)
        self._without(_key(name))
        return out

    def popitem(self):
        if self._from:
            _catch_up(self)
        out = super().popitem()
        self._without(out[0])
        return out

    def clear(self):
        super().clear()
        if self._from:
            _tell(self, lambda given: given.clear())
        self._of[1]()

    def setdefault(self, name, otherwise=None):
        if name not in self:
            self[name] = otherwise
        return self[name]

    update = MutableMapping.update


class _List(list):
    _from = None

    def __init__(self, given, where: str, row, lent=True):
        self._of = (where, row)
        super().__init__(self._all(given, lent))

    def _all(self, values, lent=True):
        return [_watched(value, f"{self._of[0]}[...]", self._of[1], lent) for value in values]

    def __setitem__(self, at, value):
        if self._from:
            _catch_up(self)
        if isinstance(at, slice):
            given = list(value)
            value = self._all(given)
        else:
            given = value
            if value is not self[at]:
                value = self[at] if value is _original(self[at]) else self._all([value])[0]
        super().__setitem__(at, value)
        if self._from:
            _tell(self, lambda own: own.__setitem__(at, given))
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
        if self._from:
            _catch_up(self)
        out = does(self, *args, **more)
        if self._from:
            _tell(self, lambda own: own.__setitem__(slice(None), map(_original, self)))
        self._of[1]()
        return self if out is self else out

    change.__name__ = name
    return change


for _name in ("__delitem__", "__imul__", "pop", "remove", "clear", "sort", "reverse"):
    setattr(_List, _name, _then_told(_name))

# How often something is spoken of that only one `_Lent` has.
_probe = _Lent.__new__(_Lent)
_probe.given, _probe.copy = [], _Dict({}, "", None)
_alone = 0
_alone = (lambda lent: sys.getrefcount(lent.given))(_probe)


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

    def _hold(self, key: str, value, lent=False):
        row = _Row(self, key)
        row.value = _watched(value, self._where(key), row, lent)
        self._rows[key] = row
        return row.value

    def _change(self, key: str):
        if self._rows[key].value is _NONE:
            self._names().pop(key, None)
        else:
            self._names()[key] = True
        if not self._due:
            loop.call_soon(self._save)
        self._due[key] = True

    def _save(self):
        while self._due:
            key, _ = self._due.popitem()
            value = self._rows[key].whole()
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
            if (value := self._rows[key].looked()) is not _NONE:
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
        there = self._rows[key].value if key in self._rows else _NONE
        if there is _NONE or value is not there and value is not _original(there):
            self._hold(key, value, True)
        self._change(key)

    def setdefault(self, key, otherwise=None):
        if key not in self:
            self[key] = otherwise
        return self[key]

    def __delitem__(self, key):
        key = _key(key)
        if key not in self:
            raise KeyError(key)
        self._rows[key] = _Row(self, key)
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
        # Lists and dicts that were looked at or put there, and those that were changed since they were kept. (There is one of
        # each, or what one part of the plugin does to it would be lost to the others.)
        self._rows = {}
        self._due = {}
        # What was put there while the plugin was built.
        self._begun = {}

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
            return self._rows[name].looked()
        kept = server.storage_get(name)
        if kept is None:
            raise KeyError(name)
        value = _read_any(kept)
        if not isinstance(value, (dict, list)):
            return value
        return self._hold(name, value)

    def _hold(self, name: str, value, lent=False):
        row = _Row(self, name)
        row.value = _watched(value, f"storage[{name!r}]", row, lent)
        self._rows[name] = row
        return row.value

    def _change(self, name: str):
        if not server._state["running"]:
            return
        if not self._due:
            loop.call_soon(self._save)
        self._due[name] = True

    def _save(self):
        while self._due:
            name, _ = self._due.popitem()
            try:
                server.storage_set(name, _text(self._rows[name].whole()))
            except server.ServerError as error:
                failed(f"keeping storage[{name!r}]", error)

    def __setitem__(self, name: str, value):
        name = _key(name)
        server.storage_set(name, _text(value))
        self._due.pop(name, None)
        # (`storage["wins"] = wins`, by somebody who has it from here and thinks of saving.)
        there = self._rows[name].value if name in self._rows else None
        if there is None or value is not there and value is not _original(there):
            self._rows.pop(name, None)
            if isinstance(value, (list, tuple, Mapping)) or is_dataclass(value) and isinstance(_plain(value), dict):
                try:
                    self._hold(name, value, True)
                except ValueError:
                    # (A number that is none: Python's own JSON has it.)
                    pass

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
        if not server._state["running"] and isinstance(otherwise, (dict, list)):
            # (`lots = storage.setdefault("lots", [])` at the top of a file, where no server is: `begin` finds out what was kept.)
            if name not in self._begun:
                self._begun[_key(name)] = self._hold(_key(name), otherwise)
            return self._begun[name]
        if name not in self:
            self[name] = otherwise
        return self[name]

    def _begin(self):
        """The plugin runs in a server now: what somebody has since the top of a file becomes what was kept."""
        for name, given in self._begun.items():
            text = server.storage_get(name)
            kept = given if text is None else _read_any(text)
            if text is None:
                self._change(name)
            elif isinstance(kept, dict) and isinstance(given, dict):
                dict.clear(given)
                dict.update(given, _watched(kept, given._of[0], self._rows[name]))
            elif isinstance(kept, list) and isinstance(given, list):
                list.__setitem__(given, slice(None), _watched(kept, given._of[0], self._rows[name]))
            else:
                del self._rows[name]
        self._begun = {}

    def keys(self, prefix: str = ""):
        return server.storage_keys(prefix)

    def __repr__(self) -> str:
        return "storage"

    # (`storage.round = 3`)
    def __getattr__(self, name):
        if not name.startswith("_") and name in self:
            return self[name]
        raise AttributeError(f"storage has no `{name}`: {_meant.kept['storage']}")

    def __setattr__(self, name, value):
        if name.startswith("_"):
            object.__setattr__(self, name, value)
        elif hasattr(type(self), name):
            raise TypeError(f"storage.{name} is a function: storage[{name!r}] = ... keeps something by that name")
        else:
            self[name] = value

    def __delattr__(self, name):
        if name.startswith("_") or name not in self:
            raise AttributeError(f"storage has no `{name}`")
        del self[name]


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


# `db.run("CREATE TABLE ...")` at the top of a plugin, where no server is: done as it is enabled, each time.
_statements = []


def _change(run):
    if server._state["running"]:
        return run()
    _statements.append(run)


def _begin():
    while _statements:
        _statements.pop(0)()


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
        given = _placed(sql, values)
        return _change(lambda: server.db_execute(sql, given))

    def batch(self, sql: str) -> None:
        """Several statements at once, such as those that make the tables."""
        _change(lambda: server.db_batch(sql))

    def __getattr__(self, name):
        raise AttributeError(f"db has no `{name}`: {_meant.kept['db']}")


storage = Storage()
db = Database()
