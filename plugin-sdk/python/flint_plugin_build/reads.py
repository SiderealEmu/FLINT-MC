"""What a plugin's functions for events read of what they are told that is nowhere (`player.hp`), or compare with what it
never is (`block == "stone"`). Python says nothing of the second, and of the first only once it gets there."""

from __future__ import annotations

import ast
import re
from collections.abc import Callable, Iterator

from .wit import Api, Type, pascal, snake

# What is an id of the game, whole.
IDS = {("entity", "kind"), ("item-stack", "id"), ("effect", "id")}
OF_PYTHON = {"string": str, "f32": float, "f64": float, "list": list, "bool": bool} | dict.fromkeys(("s32", "u32", "u8", "u16", "s64", "u64"), int)


def reads_in(tree: ast.AST, api: Api, reads: dict[str, dict[str, str]], block: Callable[[int, str, str], None]) -> Iterator[tuple[int, str]]:
    """What to say of a file, with the lines. `reads`: what others call what there is to read. `block(line, name, text)`
    hears of the blocks that something is compared with: only a server knows what is right for them."""
    events = {snake(event.name.removeprefix("on-")): event.params for event in api.events}
    for run in ast.walk(tree):
        if not isinstance(run, (ast.FunctionDef, ast.AsyncFunctionDef)):
            continue
        for on in run.decorator_list:
            if isinstance(on, ast.Attribute) and isinstance(on.value, ast.Name) and on.value.id == "on" and on.attr in events:
                yield from _of_event(run, on.attr, events[on.attr], api, reads, block)


def _of_event(run, event: str, params, api: Api, reads, block):
    names = [snake(param.name) for param in params]
    takes = [one.arg for one in [*run.args.posonlyargs, *run.args.args, *run.args.kwonlyargs]]
    told = f" (on.{event} tells {', '.join(names)})"
    # (As `on.py` gives them out: by their names, and the rest in turn.)
    rest = iter([name for name in names if name not in takes])
    given = {one: params[names.index(name)] for one in takes if (name := one if one in names else next(rest, None))}
    stored = {node.id for node in ast.walk(run) if isinstance(node, ast.Name) and not isinstance(node.ctx, ast.Load)}
    stored |= {one.arg for inner in ast.walk(run) if inner is not run and hasattr(inner, "args") and isinstance(inner.args, ast.arguments) for one in [*inner.args.args, *inner.args.kwonlyargs]}

    def type_of(node) -> tuple[Type | None, str, bool | str] | None:
        """What a node is, how it is written, and whether that is a block or an id."""
        if isinstance(node, ast.Name) and node.id in given and node.id not in stored:
            return api.real(given[node.id].type), node.id, given[node.id].name in ("block", "old", "new")
        if not isinstance(node, ast.Attribute) or not (of := type_of(node.value)):
            return None
        type, name, _ = of
        type = _whole(api, type)
        if not type or type.kind != "named" or (known := api.known(type)).kind != "record":
            return None
        member = next((member for member in known.members if snake(member.name) == node.attr), None)
        return member and (api.real(member.type), f"{name}.{node.attr}", "id" if (known.name, member.name) in IDS else member.name == "block")

    for node in ast.walk(run):
        if isinstance(node, ast.Attribute) and isinstance(node.ctx, ast.Load) and (of := type_of(node.value)):
            if said := _missing(api, reads, _whole(api, of[0]), of[1], node.attr):
                yield node.lineno, said + ("" if "did you mean" in said else told)
        for side, texts in _compared(node):
            if not (of := type_of(side)):
                continue
            type, name, id = _whole(api, of[0]), of[1], of[2]
            if type and type.kind == "named":
                known = api.known(type)
                words = [snake(one.name) for one in known.members]
                if known.kind == "enum" and (wrong := next((text for text in texts if text.replace("-", "_").lower() not in words), None)) is not None:
                    yield node.lineno, f"{name} is never {wrong!r}, but one of {', '.join(words)}"
            elif id == "id":
                if wrong := next((text for text in texts if re.fullmatch(r"\w+", text)), None):
                    yield node.lineno, f"{name} is never {wrong!r}: it is the whole id, 'minecraft:{wrong}'"
            elif id:
                for text in texts:
                    block(node.lineno, name, text)


def _whole(api: Api, type: Type | None) -> Type | None:
    while type and type.kind == "option":
        type = api.real(type.of[0])
    return type


def _missing(api: Api, reads, type: Type | None, name: str, attr: str) -> str | None:
    if not type or attr.startswith("__"):
        return None
    said = f"there is no {name}.{attr}"
    if type.kind != "named":
        own = OF_PYTHON.get(type.kind)
        if own is None or hasattr(own, attr):
            return None
        is_id = type.kind == "s32" and (attr in reads["Entity"] or attr in ("name", "kind", "uuid", "location", "health"))
        what = {str: "a text", list: "a list"}.get(own, "a number")
        return f"{said}: {name} is {what}" + (f", the id of an entity: server.get_entity({name}) says who that is" if is_id else "")
    known = api.known(type)
    if known.kind != "record" or attr in (fields := [snake(member.name) for member in known.members]):
        return None
    if meant := reads.get(pascal(known.name), {}).get(attr.lower().replace("_", "")):
        return f"{said}: did you mean {name}.{meant}?"
    if name in ("event", "evt", "ev"):
        return f"{said}: there is no event object, and each value stands by itself"
    return f"{said}: it has {', '.join(fields)}"


def _compared(node) -> Iterator[tuple[ast.AST, list[str]]]:
    """What a node compares with texts that stand there."""
    texts = lambda all: [one.value for one in all if isinstance(one, ast.Constant) and isinstance(one.value, str)]
    if isinstance(node, ast.Compare) and len(node.ops) == 1:
        left, right = node.left, node.comparators[0]
        if isinstance(node.ops[0], (ast.Eq, ast.NotEq)):
            for one, other in ((left, right), (right, left)):
                if found := texts([other]):
                    yield one, found
        elif isinstance(node.ops[0], (ast.In, ast.NotIn)) and isinstance(right, (ast.Tuple, ast.List, ast.Set)) and (found := texts(right.elts)):
            yield left, found
    elif isinstance(node, ast.Match):
        if found := texts([one.value for case in node.cases for one in ast.walk(case.pattern) if isinstance(one, ast.MatchValue)]):
            yield node.subject, found
