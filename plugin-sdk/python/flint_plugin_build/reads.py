"""What a plugin's functions read of what the server tells and gives them that is nowhere (`player.hp`), or compare with what it
never is (`block == "stone"`). Python says nothing of the second, and of the first only once it gets there."""

from __future__ import annotations

import ast
import re
from collections import Counter
from collections.abc import Callable, Iterator

from .wit import Api, Type, pascal, snake

# What is an id of the game, whole.
IDS = {("entity", "kind"), ("item-stack", "id"), ("effect", "id")}
# What the call of a command has, and a player has not.
OF_CALLS = {"player", "args", "given", "command", "sender", "reply", "refuse"}
OF_PYTHON = {"string": str, "f32": float, "f64": float, "list": list, "bool": bool} | dict.fromkeys(("s32", "u32", "u8", "u16", "s64", "u64"), int)


_INVENTORY = re.compile("(get_?)?(inventory|equipment|armou?r)", re.I)
# What wants a value and is given one, and never a function.
_OF_VALUES = {"all", "any", "dict", "enumerate", "float", "int", "iter", "len", "list", "max", "min", "next", "print", "reversed", "round", "set", "sorted", "str", "sum", "tuple", "zip"}


def as_values(tree: ast.AST) -> set[ast.Attribute]:
    """What stands where only a value makes sense: `player.inventory` in `for item in player.inventory`, which lacks its `()`."""
    found = []
    for node in ast.walk(tree):
        match node:
            case ast.For() | ast.AsyncFor() | ast.comprehension():
                found.append(node.iter)
            case ast.Call(func=ast.Name(id=name)) if name in _OF_VALUES:
                found += node.args
            case ast.FormattedValue() | ast.Subscript() | ast.Attribute():
                found.append(node.value)
            case ast.Compare():
                found += [node.left, *node.comparators]
            case ast.BinOp():
                found += [node.left, node.right]
            case ast.UnaryOp():
                found.append(node.operand)
            case ast.If() | ast.While() | ast.IfExp():
                found.append(node.test)
    return {node for node in found if isinstance(node, ast.Attribute)}


def handed_on(tree: ast.AST) -> set[ast.Attribute]:
    """What is given to a call, or kept by a name that nobody calls: `players = server.online_players`. (For what takes
    no values and gives something: a function that is meant itself, `after(20, server.save_world)`, gives nothing.)"""
    called = {node.func.id for node in ast.walk(tree) if isinstance(node, ast.Call) and isinstance(node.func, ast.Name)}
    found = []
    for node in ast.walk(tree):
        match node:
            case ast.Call():
                found += [*node.args, *(one.value for one in node.keywords)]
            case ast.Assign(targets=[ast.Name(id=name)]) | ast.AnnAssign(target=ast.Name(id=name)) if name not in called:
                found.append(node.value)
    return {node.value if isinstance(node, ast.Starred) else node for node in found if isinstance(node, (ast.Attribute, ast.Starred))}


def reads_in(tree: ast.AST, api: Api, reads: dict[str, dict[str, str]], asked: Callable[[str, str, str], str | None], block: Callable[[int, str, str], None]) -> Iterator[tuple[int, str]]:
    """What to say of a file, with the lines. `reads`: what others call what there is to read. `asked(sort, name, what)`:
    empty if a player or an entity can be asked that, or what somebody meant. `block(line, name, text)` hears of the blocks that something is compared with: only
    a server knows what is right for them."""
    events = {snake(event.name.removeprefix("on-")): event.params for event in api.events}
    stops = {snake(event.name.removeprefix("on-")) for event in api.events if re.search("can be (cancelled|denied)", " ".join(event.doc), re.I)}
    calls = {snake(name): one.result for one in api.functions for name in (one.name, *one.was)}
    own = {node.attr for node in ast.walk(tree) if isinstance(node, ast.Attribute) and isinstance(node.ctx, ast.Store)} - asked("Never", "", "")
    kept = _kept(tree, api, calls)
    inner = {id(one) for run in ast.walk(tree) if isinstance(run, (ast.FunctionDef, ast.AsyncFunctionDef)) for one in ast.walk(run) if one is not run}
    for run in ast.walk(tree):
        if not isinstance(run, (ast.FunctionDef, ast.AsyncFunctionDef)) or id(run) in inner:
            continue
        ons = [on.attr for on in run.decorator_list if isinstance(on, ast.Attribute) and isinstance(on.value, ast.Name) and on.value.id == "on" and on.attr in events]
        for event in ons or [None]:
            yield from _of(run, event, events.get(event, ()), event in stops, calls, api, reads, asked, block, own, kept)


def _given_by(node, api: Api, calls) -> tuple[Type, str, bool] | None:
    """What `server.block(pos)` gives, how that is written, and whether it is a block."""
    if not (isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute) and isinstance(node.func.value, ast.Name) and node.func.value.id == "server"):
        return None
    type = api.real(calls.get(node.func.attr))
    type = api.real(type.of[0]) if type and type.kind == "result" else type
    return type and (type, f"server.{node.func.attr}(...)", node.func.attr in ("block", "get_block"))


def _kept(tree: ast.AST, api: Api, calls) -> dict[str, tuple[Type, str, bool]]:
    """What a plugin keeps in `self.mob` and in `boss`, a name of the whole file: what is put there is always one thing that the server gives, or None."""
    kept, scopes = {}, [(tree, None)]

    def keeps(target, value, of_all):
        for inner in ast.walk(target):
            name = inner.id if isinstance(inner, ast.Name) else f"self.{inner.attr}" if isinstance(inner, ast.Attribute) and isinstance(inner.value, ast.Name) and inner.value.id == "self" else None
            if not isinstance(getattr(inner, "ctx", None), ast.Store) or not name or (isinstance(inner, ast.Name) and of_all is not None and name not in of_all):
                continue
            if isinstance(value, ast.Constant) and value.value is None:
                continue
            given = _given_by(value, api, calls) if inner is target else None
            kept[name] = (given[0], name, given[2]) if given and kept.get(name, given)[:1] == given[:1] else (None, name, False)

    while scopes:
        scope, of_all = scopes.pop()
        for node in ast.iter_child_nodes(scope):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.Lambda, ast.ClassDef)):
                scopes.append((node, {name for one in ast.walk(node) if isinstance(one, ast.Global) for name in one.names}))
                continue
            scopes.append((node, of_all))
            if isinstance(node, ast.Assign):
                for target in node.targets:
                    keeps(target, node.value, of_all)
            elif isinstance(node, (ast.AnnAssign, ast.AugAssign, ast.NamedExpr, ast.For, ast.comprehension)):
                # (`boss: Entity = None` says nothing yet, and `self.count += 1` is a number.)
                keeps(node.target, getattr(node, "value", None) if isinstance(node, (ast.AnnAssign, ast.NamedExpr)) else None, of_all)
            elif isinstance(node, ast.withitem) and node.optional_vars:
                keeps(node.optional_vars, None, of_all)
    return {name: of for name, of in kept.items() if of[0]}


def _of(run, event: str | None, params, can_stop: bool, calls, api: Api, reads, asked, block, own: set[str], kept):
    names = [snake(param.name) for param in params]
    args = [*run.args.posonlyargs, *run.args.args, *run.args.kwonlyargs]
    takes = [one.arg for one in args]
    told = f" (on.{event} tells {', '.join(names)})"
    # (As `on.py` gives them out: by their names, and the rest in turn.)
    rest = iter([name for name in names if name not in takes])
    given = {one: params[names.index(name)] for one in takes if (name := one if one in names else next(rest, None))}
    things = {one: (api.real(param.type), one, param.name in ("block", "old", "new")) for one, param in given.items()}
    # (`who: Player` of a command, and `call.player`.)
    things |= {one.arg: (Type("named", name="player"), one.arg, False) for one in args if isinstance(one.annotation, ast.Name) and one.annotation.id == "Player"}
    is_command = any("command" in ast.unparse(one).split("(")[0] for one in run.decorator_list)
    # (`def heal(player)` means the player, too.)
    by_name = is_command and bool(args) and args[0].arg == "player" and args[0].annotation is None
    if by_name:
        things["player"] = (Type("named", name="player"), "player", False)
    times = Counter(node.id for node in ast.walk(run) if isinstance(node, ast.Name) and not isinstance(node.ctx, ast.Load))
    times.update(one.arg for inner in ast.walk(run) if inner is not run and hasattr(inner, "args") and isinstance(inner.args, ast.arguments) for one in [*inner.args.args, *inner.args.kwonlyargs])
    things = {name: of for name, of in things.items() if name not in times}
    of_all = {name for one in ast.walk(run) if isinstance(one, ast.Global) for name in one.names}
    things |= {name: of for name, of in kept.items() if name not in takes and (name not in times or name in of_all)}

    def type_of(node) -> tuple[Type | None, str, bool | str] | None:
        """What a node is, how it is written, and whether that is a block or an id."""
        if isinstance(node, ast.Name):
            return things.get(node.id)
        if given := _given_by(node, api, calls):
            return given
        if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id == "self" and f"self.{node.attr}" in things:
            return things[f"self.{node.attr}"]
        if isinstance(node, ast.Subscript) and isinstance(node.slice, (ast.Constant, ast.UnaryOp)):
            return one_of(node.value, ast.unparse(node.slice))
        if is_command and takes and isinstance(node, ast.Attribute) and node.attr == "player" and isinstance(node.value, ast.Name) and node.value.id == takes[0] and takes[0] not in times:
            return Type("named", name="player"), f"{takes[0]}.player", False
        if not isinstance(node, ast.Attribute) or not (of := type_of(node.value)):
            return None
        type, name, _ = of
        for record in _records(api, _whole(api, type), name):
            if member := next((member for member in record.members if snake(member.name) == node.attr), None):
                return api.real(member.type), f"{name}.{node.attr}", "id" if (record.name, member.name) in IDS else member.name == "block"
        return None

    def one_of(node, at: str):
        of = type_of(node)
        type = of and _whole(api, of[0])
        return (api.real(type.of[0]), f"{of[1]}[{at}]", False) if type and type.kind == "list" else None

    def stands_for(target, of):
        if of and isinstance(target, ast.Name) and times[target.id] == 1:
            things[target.id] = (of[0], target.id, of[2])

    # What the server gave by a name of the plugin's.
    for node in ast.walk(run):
        if isinstance(node, ast.Assign) and len(node.targets) == 1:
            stands_for(node.targets[0], type_of(node.value))
        elif isinstance(node, ast.NamedExpr):
            stands_for(node.target, type_of(node.value))
        elif isinstance(node, (ast.For, ast.comprehension)):
            stands_for(node.target, one_of(node.iter, ""))

    values = as_values(run)
    # (`player.inventory.add_item("bread")`, `player.get_inventory().clear()`)
    whose = set()
    for node in ast.walk(run):
        had = isinstance(node, ast.Attribute) and (node.value.func if isinstance(node.value, ast.Call) else node.value)
        if isinstance(had, ast.Attribute) and _INVENTORY.fullmatch(had.attr) and (of := type_of(had.value)) and of[0].kind == "named" and of[0].name == "player":
            if said := asked("Inventory", of[1], node.attr):
                whose.add(had)
                yield node.lineno, f"there is no {of[1]}.{had.attr}.{node.attr}: {said}"
    call = takes[0] if is_command and takes and takes[0] not in things and takes[0] not in times else None
    ofs = {snake(member.name) for member in api.types["player"].members}
    no_event = event and next((one for one in takes if one in ("event", "evt", "ev", "e") and one in given and not names[takes.index(one)].startswith(one)), None)
    if no_event and any(isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id == no_event for node in ast.walk(run)):
        things.pop(no_event, None)
        stops = ", and `return False` stops it" if can_stop else ""
        yield run.lineno, f"there is no event object: each value stands by itself, def {run.name}({', '.join(names)}){stops}"
    for node in ast.walk(run):
        if by_name and "player" in things and isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id == "player" and node.attr in OF_CALLS:
            yield node.lineno, f"player is who runs /{run.name}, and has no `{node.attr}`: `def {run.name}(call)` is given the call, which has it, and call.player"
            continue
        if call and isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id == call and (node.attr in ofs or asked("Player", call, node.attr) == ""):
            yield node.lineno, f"{call} is the call of /{run.name}, which has no `{node.attr}`: did you mean `def {run.name}({call}: Player)`, which is given the player?"
        # (`player.health = 20`)
        if isinstance(node, ast.Attribute) and isinstance(node.ctx, ast.Store) and (of := type_of(node.value)):
            if node.attr in asked("Never", "", "") and _records(api, _whole(api, of[0]), of[1]) or any(snake(member.name) == node.attr for record in _records(api, _whole(api, of[0]), of[1]) if record.name in ("player", "entity") for member in record.members):
                yield node.lineno, asked("Said", of[1], node.attr)
        if isinstance(node, ast.Attribute) and isinstance(node.ctx, ast.Load) and node not in whose and (of := type_of(node.value)):
            if node.attr not in own and (said := _missing(api, reads, asked, _whole(api, of[0]), of[1], node.attr, of[2] is True)):
                # (`def death(player, killer):`)
                words = (of[1], node.attr, "killer" if node.attr == "attacker" else "") if event and names[0] == "player" and of[1] in given and "did you mean" not in said else ()
                says = next((one for one in words if one.isidentifier() and one != "player" and asked("Player", "player", one) == ""), None)
                yield node.lineno, said + ("" if "did you mean" in said or not event or of[1].split(".")[0] not in given else told) + (f", and player.{says}() says that" if says else "")
            elif node in values and _is_asked(api, asked, _whole(api, of[0]), of[1], node.attr):
                yield node.lineno, f"{of[1]}.{node.attr} is a function, and what it gives is {of[1]}.{node.attr}()"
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


def brought_in(tree: ast.AST) -> set[str]:
    """The names of the items, blocks and mobs that stand in a file's `content(...)`."""
    names = []
    for node in ast.walk(tree):
        if not (isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and node.func.id == "content"):
            continue
        for all in (word.value for word in node.keywords if word.arg in ("items", "blocks", "mobs")):
            for one in [all, *getattr(all, "elts", ())]:
                if isinstance(one, ast.Dict):
                    # (`{"ruby": {...}}`, and `[{"name": "ruby", ...}]`)
                    names += one.keys if one is all else (value for key, value in zip(one.keys, one.values) if getattr(key, "value", None) == "name")
                elif isinstance(one, ast.Call):
                    names += one.args[:1] or (word.value for word in one.keywords if word.arg == "name")
    return {name.value for name in names if isinstance(name, ast.Constant) and isinstance(name.value, str)}


# (A name that a plugin gave, what a call gave, or a field with somebody's id.)
_OF_SOMEBODY = re.compile(r"^(self\.)?\w+$|[)\]]$|\.(id|by|cloud|dragon|source|target|thrower)$")


def _whole(api: Api, type: Type | None) -> Type | None:
    while type and type.kind == "option":
        type = api.real(type.of[0])
    return type


def _records(api: Api, type: Type | None, name: str) -> list:
    """The records whose fields something of this type has."""
    if type and type.kind == "s32" and _OF_SOMEBODY.search(name):
        # (`killer.name`, `boss.location.x`: whoever has only the id asks the same.)
        return [api.types["entity"], api.types["player"]]
    return [record] if type and type.kind == "named" and (record := api.known(type)).kind == "record" else []


def _is_asked(api: Api, asked, type: Type | None, name: str, attr: str) -> bool:
    """Whether that is a function of theirs, and nothing that is just there."""
    records = _records(api, type, name)
    return not any(snake(member.name) == attr for record in records for member in record.members) and any(asked(pascal(record.name), name, attr) == "" for record in records)


def _missing(api: Api, reads, asked, type: Type | None, name: str, attr: str, is_block: bool = False) -> str | None:
    if not type or attr.startswith("__"):
        return None
    said = f"there is no {name}.{attr}"
    if type.kind != "named":
        own = bytes if type.kind == "list" and type.of[0].kind == "u8" else OF_PYTHON.get(type.kind)
        if own is None or hasattr(own, attr):
            return None
        if type.kind == "s32" and "" in (asked("Entity", name, attr), asked("Player", name, attr)):
            return None  # (`server.spawn_entity("zombie", at).add_effect("speed")`: whoever has only the id asks the same.)
        if theirs := _records(api, type, name):
            if any(snake(member.name) == attr for record in theirs for member in record.members):
                return None
            word = attr.lower().replace("_", "")
            if meant := reads["Entity"].get(word) or reads["Player"].get(word):
                return f"{said}: did you mean {name}.{meant}?"
            if meant := asked("Entity", name, attr):
                return f"{said}: {meant}"  # (`attacker.heal(4)`)
        if own is str and is_block:
            return f'{said}: a block is a text, "minecraft:oak_stairs[facing=north,half=bottom]", so {name}.startswith("minecraft:oak_stairs") or "half=bottom" in {name}'
        return f"{said}: {name} is {({str: 'a text', list: 'a list', bytes: 'bytes'}.get(own, 'a number'))}"
    known = api.known(type)
    if known.kind != "record" or attr in (fields := [snake(member.name) for member in known.members]):
        return None
    if meant := reads.get(pascal(known.name), {}).get(attr.lower().replace("_", "")):
        # (`item.data`: `item_data(item)`.)
        return f"{said}: did you mean {f'{meant[:-1]}{name})' if meant.endswith('()') else f'{name}.{meant}'}?"
    # (`for p in server.entities_near(at, 10): p.send_title("Hi")`)
    if known.name == "entity" and asked("Entity", name, attr) and asked("Player", name, attr) == "":
        return f"{said}: only players have it, and server.get_player({name}.id) is the player, if it is one"
    if (meant := asked(pascal(known.name), name, attr)) is not None:
        return meant and f"{said}: {meant}"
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
