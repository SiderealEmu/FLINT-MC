"""What a plugin keeps: small things by name, and a database."""

import json
import re
from collections.abc import MutableMapping
from dataclasses import is_dataclass
from enum import Enum, Flag

from . import _meant, server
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
        raise AttributeError(f"there is no {name}: it has {', '.join(map(str, self))}")


class Storage(MutableMapping):
    """Small things to keep, by name, as in a dict: whatever JSON can say, and places, items and the like.

    `storage["round"] = 3`, `storage.get(player.uuid, 0)`, `storage["spawn"] = player.location`. A list or a dict that
    you change has to be put back to be kept.
    """

    def __getitem__(self, name: str):
        kept = server.storage_get(name)
        if kept is None:
            raise KeyError(name)
        try:
            return json.loads(kept, object_hook=Kept)
        except ValueError:
            return kept

    def __setitem__(self, name: str, value):
        server.storage_set(name, json.dumps(value, default=_plain, ensure_ascii=False, separators=(",", ":")))

    def __delitem__(self, name: str):
        if server.storage_get(name) is None:
            raise KeyError(name)
        server.storage_delete(name)

    def __contains__(self, name) -> bool:
        return server.storage_get(name) is not None

    def __iter__(self):
        return iter(server.storage_keys(""))

    def __len__(self) -> int:
        return len(server.storage_keys(""))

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
