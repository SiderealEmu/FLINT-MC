"""Who the plugin is, and what it adds to the game."""

from collections.abc import Mapping

from . import _convert, _own
from .types import Content

_said = {}
_adds = {}
_folder = ["."]
_TAGS = {"block": "block", "item": "item", "entity-type": "entity_type", "fluid": "fluid", "biome": "worldgen/biome", "damage-type": "damage_type", "structure": "worldgen/structure"}
_lists = {name: kind[1] for name, kind, *_ in _convert.tables.types["Content"][1] if kind[0] == "list"}


def folder() -> str:
    return _folder[0]


def about(**info) -> None:
    """Says more of the plugin than `pyproject.toml` does: `name` (what players see), `needs`, `clashes`,
    `offers`, `asked`, `updates`; and its `id`, `version`, `description` and `authors`, where there is no such file."""
    known = [name for name, *_ in _convert.tables.types["PluginInfo"][1]]
    for name in info:
        if name not in known:
            raise TypeError(f"about() knows no {name!r}, only {', '.join(known)}")
    _said.update(info)


def content(*, tags=(), pictures=None, own_body=None, **lists) -> None:
    """Adds things to the game: `content(items=[CustomItem(...)], recipes=[...])`, or `items={"ruby": {...}}`, under
    their names. It can be called several times. What there is, is put together once, when the plugin is built.

    An item can have `on_use`, `on_hit`, `on_eat` and so on, functions that are called when that is done with it; a block
    `on_use`, `on_hit`, `on_break` and `on_place`; a mob `on_use`, `on_spawn`, `on_damage` and `on_death`.

    `tags` puts blocks, items and other things into tags, the game's or your own:
    `tags={"block": {"minecraft:logs": ["my-plugin:log"]}}`.
    """
    for name, more in lists.items():
        if name not in _lists:
            raise TypeError(f"content() has no {name!r}: {_convert.meant_by('Content', name, [*_lists, 'pictures', 'own_body', 'tags'])}")
        more = _own.without(name, more)
        more = _convert.under_names(_lists[name], more) or _convert.by_names(_lists[name], more) or more
        _adds.setdefault(name, []).extend([more] if isinstance(more, dict) or not hasattr(more, "__iter__") else more)
    if pictures is not None:
        _adds["pictures"] = pictures
    if own_body is not None:
        _adds["own_body"] = own_body
    for kind, named in dict(tags).items():
        if kind.replace("_", "-") not in _TAGS:
            raise TypeError(f"content() has tags for {', '.join(_TAGS)}, not for {kind!r}")
        for tag, members in named.items():
            _adds.setdefault("tags", {}).setdefault((_TAGS[kind.replace("_", "-")], tag.removeprefix("#")), []).extend([members] if isinstance(members, str) else members)


def info_of(project: dict):
    from ._settings import settings

    said = {"settings": settings._said, **project, **_said}
    return _convert.convert("PluginInfo", {"name": said.get("id"), **said}, "the plugin")


def all_content() -> Content:
    adds = dict(_adds)
    files = list(adds.get("world_files", ()))
    for (kind, tag), members in adds.pop("tags", {}).items():
        namespace, _, name = tag.rpartition(":")
        files.append({"path": f"{namespace or 'minecraft'}/tags/{kind}/{name}.json", "contents": {"values": members}})
    if isinstance(adds.get("recipes"), (list, tuple)):
        adds["recipes"] = _with_names(adds["recipes"])
    return _convert.convert("Content", {**adds, "world_files": files}, "content")


def _with_names(recipes) -> list:
    """Recipes that are given no name are called by what they make: `ruby`, `ruby_2`."""
    recipes = [_convert.as_recipe(one) if isinstance(one, Mapping) else one for one in recipes]
    names = {one.get("name") if isinstance(one, Mapping) else getattr(one, "name", None) for one in recipes}
    out = []
    for one in recipes:
        if isinstance(one, Mapping) and "name" not in one:
            if isinstance(made := one.get("output"), str):
                word = made.rpartition(":")[2]
                name = next(name for n in range(1, len(names) + 2) if (name := word if n == 1 else f"{word}_{n}") not in names)
                names.add(name)
                one = {**one, "name": name}
        out.append(one)
    return out
