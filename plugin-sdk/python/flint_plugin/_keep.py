"""What a plugin keeps: small things by name, and a database."""

import json
from collections.abc import MutableMapping

from . import server
from .types import DbValue


class Storage(MutableMapping):
    """Small things to keep, by name, as in a dict: whatever JSON can say.

    `storage["round"] = 3`, `storage.get(player.uuid, 0)`. A list or a dict that you change has to
    be put back to be kept.
    """

    def __getitem__(self, name: str):
        kept = server.storage_get(name)
        if kept is None:
            raise KeyError(name)
        try:
            return json.loads(kept)
        except ValueError:
            return kept

    def __setitem__(self, name: str, value):
        server.storage_set(name, json.dumps(value, ensure_ascii=False, separators=(",", ":")))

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
        raise AttributeError(f"storage has no `{name}`: it is like a dict, so did you mean storage[\"visits\"] = 3, storage.get(\"visits\", 0) or del storage[\"visits\"]?")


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
    raise TypeError(f"the database keeps None, numbers, texts and bytes, not {value!r}")


class Database:
    """The plugin's own database (SQLite): `db.all("SELECT * FROM homes WHERE owner = ?", player.uuid)`."""

    def all(self, sql: str, *values) -> list[dict]:
        """Every row a query finds, as a dict with its columns."""
        found = server.db_query(sql, [_to_db(value) for value in values])
        return [dict(zip(found.columns, [getattr(value, "value", None) for value in row])) for row in found.rows]

    def get(self, sql: str, *values) -> dict | None:
        """The first row a query finds."""
        rows = self.all(sql, *values)
        return rows[0] if rows else None

    def run(self, sql: str, *values) -> int:
        """Changes something; returns how many rows."""
        return server.db_execute(sql, [_to_db(value) for value in values])

    def batch(self, sql: str) -> None:
        """Several statements at once, such as those that make the tables."""
        server.db_batch(sql)

    def __getattr__(self, name):
        raise AttributeError(f"db has no `{name}`: did you mean db.all(sql, ...) or db.get(sql, ...), which ask, or db.run(sql, ...), which changes something?")


storage = Storage()
db = Database()
