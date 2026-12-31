"""Makes two things from the plugin API: the tables the SDK goes by inside a plugin (what each call
takes, what is filled in), and what editors and type checkers read."""

from __future__ import annotations

import json
import re
from collections.abc import Collection, Iterable

from .wit import Api, Member, Named, Type, capitals, pascal, snake

MISSING = object()

# The numbers of players and other entities: these take the player or the entity as well.
ENTITIES = {"attacker", "entity", "id", "ignore", "only", "owner", "player", "shooter", "target", "vehicle", "viewer", "who"}


def case_name(member: Member) -> str:
    """How a case of a variant is called: `OVERWORLD` with nothing in it, `Other` with something."""
    return pascal(member.name) if member.type else capitals(member.name)


def is_bytes(api: Api, type: Type) -> bool:
    return type.kind == "list" and api.real(type.of[0]).kind == "u8"


def is_numbers(api: Api, type: Type) -> bool:
    """A picture, a file, pixels: nothing that is empty unless one says so."""
    return re.match(r"[usf]\d", api.real(type.of[0]).kind) is not None


def when_left_out(api: Api, defaults: dict, record: Named, field: Member):
    """What a field is when it is left out; `MISSING` if it has to be given."""
    own = defaults.get(record.name, {}).get(field.name, MISSING)
    if own is not MISSING:
        return own
    type = api.real(field.type)
    if type.kind == "option":
        return None
    if type.kind == "list":
        return MISSING if is_numbers(api, type) else []
    if type.kind == "bool":
        return False
    if type.kind == "named" and api.known(type).kind == "flags":
        return []
    # A field that came later says what it is to plugins from before it.
    for line in field.doc:
        if older := re.search(r"@older: (\S+)$", line):
            return float(older[1]) if re.fullmatch(r"-?[\d.]+", older[1]) else older[1]
    return MISSING


def is_just_its_name(api: Api, defaults: dict, named: Named) -> bool:
    """Whether a record needs nothing but one text, and can be given as that: `enchantments="sharpness"`."""
    must = [field for field in named.members if when_left_out(api, defaults, named, field) is MISSING] if named.kind == "record" else []
    return len(must) == 1 and api.real(must[0].type).kind == "string"


def when_left_off(api: Api, defaults: dict, f) -> list:
    """What the last values of a call are when they are left out; `MISSING` for those that have to be given."""
    out = []
    for p in reversed(f.params):
        type = api.real(p.type)
        nothing = {"option": None, "bool": False}.get(type.kind, MISSING)
        if type.kind == "list" and not is_numbers(api, type):
            nothing = ()
        own = defaults.get("calls", {}).get(f.name, {}).get(p.name, nothing)
        if own is MISSING:
            break
        # (Nobody can change what a call begins with. A point is its three numbers, and other records say what is in them.)
        if isinstance(own, dict) and set(own) == {"x", "y", "z"}:
            own = list(own.values())
        out.insert(0, tuple(own) if isinstance(own, list) else in_python(own))
    return [MISSING] * (len(f.params) - len(out)) + out


def in_python(value):
    """A value of `defaults.json` with the names Python has for its fields."""
    if isinstance(value, dict):
        return {snake(name): in_python(inner) for name, inner in value.items()}
    return value


# ----- the tables -----


def compact(api: Api, type: Type | None):
    type = api.real(type)
    if type is None:
        return None
    if type.kind == "named":
        return pascal(type.name)
    if is_bytes(api, type):
        return "bytes"
    return (type.kind, *(compact(api, of) for of in type.of)) if type.of else type.kind


def compact_in(api: Api, defaults: dict, name: str, member):
    """The same of a field, a case or a value of a call: the ticks of a time can be said as `"10s"`, the game's data as dicts."""
    kind = compact(api, member.type)
    if member.name in defaults.get("data", {}).get(name, ()):
        return ("option", "snbt") if kind[0] == "option" else "snbt"
    if member.name not in defaults.get("times", {}).get(name, ()):
        return kind
    return ("option", ("time", kind[1])) if kind[0] == "option" else ("time", kind)


def about_what(api: Api, event) -> dict[str, tuple[int, str]]:
    """By which item, block or mob an event can be chosen (`@on.interact(item="stick")`): which of its values that is, and how."""
    kinds = [api.real(p.type) for p in event.params]
    kinds = [api.real(type.of[0]) if type.kind == "option" else type for type in kinds]
    names = [type.name if type.kind == "named" else type.kind for type in kinds]
    out = {}
    if "item-stack" in names:
        out["item"] = (names.index("item-stack"), "item")
    elif names[:1] == ["player"]:
        # (What a player does is done with what they hold.)
        out["item"] = (0, "held")
    called = {p.name: i for i, p in enumerate(event.params)}
    if "block" in called and names[called["block"]] == "string":
        out["block"] = (called["block"], "block")
    elif event.name == "on-interact":
        out["block"] = (called["block"], "place")
    if "entity" in names:
        out["mob"] = (names.index("entity"), "mob")
    return out


def briefly(name: str) -> str:
    """Whom it is about need not be said again: `mob.remove()` is `server.remove_entity(mob)`. (`player_address` stays
    as it is: it is a word for what a plugin may do.)"""
    return name if name == "player_address" else re.sub(r"(?<=[a-z])_(player|entity|as)(?=_|$)|^(player|entity)_", "", name)


def asked_of_them(api: Api, defaults: dict) -> dict[str, dict]:
    """What a player and what an entity is asked itself: `player.send_message("hi")` is `server.send_message(player, "hi")`.
    These are the calls that take whom it is about first, by the names they have there."""
    no = {of: names.split() for of, names in defaults.get("not-asked-of", {"entity": "", "player": ""}).items()}
    about = lambda *names: [f for f in api.functions if f.params and f.params[0].name in names and api.real(f.params[0].type).kind == "s32" and f.name not in no["entity"]]
    of_all = about("id", "entity", "shooter")
    # (By their name or their UUID: `player.add_score("kills", 1)`.)
    holders, people = ([f for f in api.functions if f.params and f.params[0].name in names and api.real(f.params[0].type).kind == "string"] for names in (("holder",), ("who", "uuid")))
    all = {"Player": [*about("player", "viewer"), *(f for f in (*of_all, *holders, *people) if f.name not in no["player"])], "Entity": [*of_all, *holders]}
    fields = {of: {snake(member.name) for member in api.types[of.lower()].members} for of in all if of.lower() in api.types}
    return {of: {brief: f for f in calls if (brief := briefly(snake(f.name))) not in fields.get(of, ())} for of, calls in all.items()}


def is_there(f) -> bool:
    """A call for a place that one player alone can hear or see: `player.play_sound("block.bell.use")`."""
    return {"at", "only"} <= {p.name for p in f.params}


def fails_as(f, defaults: dict) -> str:
    """What the answer of a call that can fail is about: whether it was done (`done`), or a value, which is not there if whom
    it was about is gone (`quiet`) or fails then as well (`gives`). Empty: it cannot fail."""
    if not f.fails:
        return ""
    return "done" if f.result.of[0] is None else "quiet" if f.name in defaults["gone-is-nothing"]["calls"] else "gives"


def tables(api: Api, defaults: dict, unnamed: Iterable[str] = ()) -> str:
    """The module `_flint_tables`, which the SDK imports inside a plugin. `unnamed`: the calls that
    this plugin's file does not name."""
    types = {}
    for named in api.types.values():
        if named.kind == "alias":
            continue
        if named.kind == "record":
            of = []
            for field in named.members:
                left = when_left_out(api, defaults, named, field)
                of.append((snake(field.name), compact_in(api, defaults, named.name, field), *(() if left is MISSING else (in_python(left),))))
        elif named.kind == "variant":
            of = [(case_name(m), pascal(m.name), compact_in(api, defaults, named.name, m)) for m in named.members]
        else:
            of = [capitals(m.name) for m in named.members]
        types[pascal(named.name)] = (named.kind, of)
    functions = {}
    for f in api.functions:
        params = [(snake(p.name), compact_in(api, defaults, f.name, p), *(() if left is MISSING else (left,))) for p, left in zip(f.params, when_left_off(api, defaults, f))]
        functions[snake(f.name)] = (params, fails_as(f, defaults))
    events = {snake(e.name.removeprefix("on-")): (snake(e.name), [snake(p.name) for p in e.params], compact(api, e.result)) for e in api.events}
    # What else plugins may call an event, as other servers do.
    others = {snake(word): [snake(one.removeprefix("on-")) for one in meant] for word, meant in defaults.get("elsewhere", {}).items()}
    about = {snake(e.name.removeprefix("on-")): of for e in api.events if (of := about_what(api, e))}
    theirs = {of: {brief: snake(f.name) for brief, f in calls.items()} for of, calls in asked_of_them(api, defaults).items()}
    there = [snake(f.name) for f in api.functions if is_there(f)]
    before = {snake(was): snake(f.name) for f in api.functions for was in f.was}
    parts = {"version": api.version, "before": before, "types": types, "functions": functions, "events": events, "about": about, "theirs": theirs, "there": there, "ids": [snake(name) for name in defaults.get("gives-ids", {}).get("of-entities", ())], "changes_them": frozenset(snake(name) for name in defaults.get("changes-them", {}).get("calls", ())), "others": others, "unnamed": frozenset(unnamed), "instead": instead_of(defaults), "otherwise": said_otherwise(api, defaults), "reads": read_otherwise(defaults), "speaks": {pascal(of): snake(field) for of, field in defaults.get("speaks-for", {}).items() if of in api.types}}
    return "".join(f"{name} = {value!r}\n" for name, value in parts.items())


def said_otherwise(api: Api, defaults: dict) -> dict[str, dict]:
    """What people call the fields of a record and what a call takes, with what is right (a name, or a sentence), or with a sample of where it belongs."""
    calls = {f.name for f in api.functions}

    def right(own):
        if isinstance(own, str):
            return in_our_names(own) if " " in own else snake(own)
        if isinstance(own, list):
            return [right(one) if isinstance(one, dict) else one for one in own]
        return {re.sub("(?<=[a-z])(?=[A-Z])", "_", key).lower(): right(one) if isinstance(one, (dict, list)) else one for key, one in own.items()}

    return {
        (snake if of in calls else pascal)(of): {name.replace("-", ""): right(own) for names, own in fields.items() for name in names.split()}
        for of, fields in defaults.get("said-otherwise", {}).items()
        if of in calls or of in api.types
    }


def read_otherwise(defaults: dict) -> dict[str, dict[str, str]]:
    """What people call what they read of a player, an item..., with what it is here."""
    return {pascal(of): {name.replace("-", ""): snake(is_) for names, is_ in own.items() for name in names.split()} for of, own in defaults.get("read-otherwise", {}).items()}


def in_our_names(text: str) -> str:
    """Names of functions with spaces between them, or a sentence that has some, as Python writes them."""

    def name(found):
        what, one = found.groups()
        return snake(one) if what in (".", "+") else f"on.{snake(one)}" if what else f"server.{snake(one)}"

    return snake(text) if re.fullmatch("[a-z- ]+", text) else re.sub(r"\{([.!+]?)([a-z-]+)\}", name, text)


def instead_of(defaults: dict) -> dict[str, str]:
    """What does here what other servers' functions do: names of functions with spaces between them, or a sentence. With
    each the others' names for it, in small letters without `_`."""
    return {in_our_names(meant): theirs.replace("-", "") for meant, theirs in defaults.get("instead", {}).items()}


# ----- what editors read -----


class Stubs:
    def __init__(self, api: Api, defaults: dict) -> None:
        self.api = api
        self.defaults = defaults

    def of(self, type: Type | None, saying: bool) -> str:
        """The type as Python writes it: as plugins are told it, or as they may say it."""
        type = self.api.real(type)
        if type is None:
            return "None"
        kind = type.kind
        if kind == "named":
            return pascal(type.name) + ("Like" if saying and self.is_looser(self.api.known(type)) else "")
        if kind in ("string", "char"):
            return "str"
        if kind == "bool":
            return "bool"
        if kind == "option":
            return f"{self.of(type.of[0], saying)} | None"
        if kind == "tuple":
            shared = saying and len(type.of) == 2 and type.of[0].kind == "named" and type.of[1].kind in ("f32", "u32")
            return f"tuple[{', '.join(self.of(of, saying) for of in type.of)}]" + (f" | {self.of(type.of[0], True)}" if shared else "")
        if kind == "result":
            return f"Ok[{self.of(type.of[0], saying)}] | Err[{self.of(type.of[1], saying)}]"
        if kind == "list":
            if is_bytes(self.api, type):
                return "Bytes" if saying else "bytes"
            inner = self.api.real(type.of[0])
            if not saying:
                return f"list[{self.of(inner, False)}]"
            words = f"Sequence[{self.of(inner, True)}]"
            # Pairs can be written as a dict.
            pairs = inner.kind == "tuple" and len(inner.of) == 2 and inner.of[0].kind in ("string", "char")
            fields = self.api.types[inner.name].members if inner.kind == "named" and self.api.types[inner.name].kind == "record" else ()
            if len(fields) == 2 and (first := self.api.real(fields[0].type).kind) in ("string", "u32"):
                # What has a name or a number and one thing more can be written as a dict, too.
                return f"{words} | {self.of(inner, True)} | Mapping[{'str' if first == 'string' else 'int'}, {self.of(fields[1].type, True)}]"
            if inner.kind == "option":
                # Some of many slots.
                return f"{words} | Mapping[int, {self.of(inner, True)}]"
            if is_bytes(self.api, inner):
                return f"{words} | Bytes"
            if inner.kind == "named":
                # One alone will do.
                return f"{words} | {self.of(inner, True)}"
            return f"Mapping[str, {self.of(inner.of[1], True)}] | {words}" if pairs else words
        return "float" if kind.startswith("f") else "int"

    def timed(self, name: str, member) -> str:
        """What a plugin may say there: a time is ticks or `"10s"`, the game's data is a text or a dict."""
        said = self.of(member.type, True)
        if name == "button-form" and member.name == "buttons":
            return "Sequence[str | Mapping[str, str | ButtonPicture]]"
        if member.name == "spread" and "Vec3" in said:
            return f"float | {said}"
        if member.name == "color" and said.startswith("int"):
            return f"str | {said}"
        if (name, member.name) in (("follow-task", "whom"), ("fighter", "defends")):
            return f"Player | Entity | EntityId | {said}"  # (`BY_UUID` in flint_plugin/_convert.py.)
        if name == "template-placing" and member.name == "turn":
            return f"{said} | Literal[0, 90, 180, 270]"
        # (`_OF_WORDS` in flint_plugin/_convert.py; what is called a name is mostly no words, but an id.)
        words = member.name in ("message", "title", "subtitle", "lore", "reason", "header", "footer", "motd", "hover") or member.name == "name" and name in ("item-stack", "npc", "set-list-name", "set-entity-name")
        if words and "str" in said and not name.startswith("custom-") and name != "log":
            return f"Mapping[str, Any] | Sequence[str | Mapping[str, Any]] | {said}"
        if member.name in self.defaults.get("data", {}).get(name, ()):
            return f"Mapping[str, object] | {said}"
        return f"str | {said}" if member.name in self.defaults.get("times", {}).get(name, ()) else said

    def is_looser(self, named: Named) -> bool:
        """Whether a plugin may say it in more ways than it is told."""
        if named.kind in ("enum", "flags") or named.name in LOOSE or is_just_its_name(self.api, self.defaults, named):
            return True
        return named.kind == "variant" and (any(m.type is None for m in named.members) or bool(self.spoken_for(named)))

    def spoken_for(self, named: Named) -> list[str]:
        """Records that say by themselves which case of a variant they are."""
        held = [self.api.real(m.type).name for m in named.members if m.type and self.api.real(m.type).kind == "named"]
        return [pascal(name) for name in held if held.count(name) == 1 and self.api.types[name].kind == "record"]

    def default(self, type: Type, value) -> str:
        type = self.api.real(type)
        if value is None or isinstance(value, (bool, int, float)):
            return repr(value)
        if isinstance(value, str) and type.kind == "named" and self.api.known(type).kind == "variant" or isinstance(value, str):
            return repr(value)
        return "..."

    def doc(self, lines: list[str], indent: str) -> str:
        lines = [line for line in lines if not re.fullmatch(r"-----.*-----|@older: .*", line)]
        while lines and not lines[0]:
            lines = lines[1:]
        while lines and not lines[-1]:
            lines = lines[:-1]
        if not lines:
            return ""
        text = [line.replace("\\", "\\\\").replace('"""', "'''") for line in lines]
        if len(text) == 1 and not text[0].endswith('"'):
            return f'{indent}"""{text[0]}"""\n'
        return f'{indent}"""{text[0]}\n' + "".join(f"{indent}{line}\n" if line else "\n" for line in text[1:]) + f'{indent}"""\n'

    def named(self, named: Named) -> str:
        # (Here they are asked for again whenever they are looked at later: `_people.py`.)
        name, doc = pascal(named.name), self.doc([re.sub(", as (they were|it was) when the call was made", "", line) for line in named.doc], "    ")
        out = ""
        if named.kind == "enum":
            out = f"class {name}(Enum):\n{doc}"
            for m in named.members:
                out += f"    {capitals(m.name)} = ...\n{self.doc(m.doc, '    ')}"
        elif named.kind == "flags":
            out = f"class {name}(Flag):\n{doc}"
            for m in named.members:
                out += f"    {capitals(m.name)} = ...\n{self.doc(m.doc, '    ')}"
        elif named.kind == "variant":
            out = f"class {name}:\n{doc}"
            after = ""
            for m in named.members:
                if m.type is None:
                    out += f"    {case_name(m)}: ClassVar[{name}]\n"
                else:
                    own, told, said = f"_{name}_{case_name(m)}", self.of(m.type, False), self.of(m.type, True)
                    out += f"    {case_name(m)}: ClassVar[type[{own}]]\n"
                    after += f"\nclass {own}({name}):\n{self.doc(m.doc, '    ')}    __match_args__ = ('value',)\n    value: {told}\n    def __init__(self, value: {said}) -> None: ...\n"
                out += self.doc(m.doc, "    ")
            out += after
        else:
            out = f"class {name}:\n{doc}    __match_args__ = ({''.join(f'{snake(m.name)!r}, ' for m in named.members)})\n"
            for m in named.members:
                out += f"    {snake(m.name)}: {self.of(m.type, False)}\n{self.doc(m.doc, '    ')}"
            out += self.init(named)
            out += self.asked(name)
            if name in ("Player", "Entity"):
                out += "    def __eq__(self, other: object) -> bool:\n        \"\"\"Whether it is the same one, or their id.\"\"\"\n        ...\n"
            if name in ("Player", "Entity") or all(self.api.real(m.type).kind not in ("list", "option") for m in named.members):
                out += "    def __hash__(self) -> int: ...\n"
        if self.is_looser(named):
            words = [m.name for m in named.members if m.type is None] if named.kind in ("enum", "variant", "flags") else []
            ways = [name, *LOOSE.get(named.name, []), *(["str"] if is_just_its_name(self.api, self.defaults, named) else []), *(self.spoken_for(named) if named.kind == "variant" else [])]
            if words:
                ways.append(f"Literal[{', '.join(repr(word) for word in words)}]")
            if named.kind == "flags":
                ways.append(f"Collection[{ways[-1]}]")
            out += f"\n{name}Like: TypeAlias = {' | '.join(ways)}\n"
        return out

    def asked(self, name: str) -> str:
        """What players and entities are asked themselves: see `asked_of_them`."""
        out = ""
        those = asked_of_them(self.api, self.defaults)
        if name in OF_PLACES:
            return OF_PLACES[name]
        both = {**those.get("Player", {}), **those.get("Entity", {})} if name == "EntityId" else those.get(name, {})
        if name == "EntityId":
            fields = {}
            for member in (member for of in ("entity", "player") for member in self.api.types[of].members):
                is_ = self.of(member.type, False).removesuffix(" | None")
                fields.setdefault(snake(member.name), is_ if member.name == "id" else f"{is_} | None")
            out += "".join(f"    @property\n    def {field}(self) -> {is_}: ...\n" for field, is_ in fields.items())
        for brief, f in [*both.items(), *((snake(f.name), f) for f in self.api.functions if both and is_there(f))]:
            params = self.params(f, ("at", "only") if is_there(f) else (f.params[0].name,))
            doc = self.doc(self.said(f), "        ")
            if brief == "show_form":
                out += "    @overload\n    def show_form(self, **form: Any) -> int: ...\n    @overload\n"
            if brief == "set_equipment":
                out += "    @overload\n    def set_equipment(self, slot: Mapping[EquipmentSlotLike, ItemStackLike | str | None], /, *, drop_chance: float | None = None) -> bool: ...\n    @overload\n"
                out += f"    def set_equipment(self, *, {WORN}) -> bool: ...\n    @overload\n"
            if is_there(f):
                out += f"    @overload\n    def {brief}(self, {self.params(f, ('only',))}) -> bool: ...\n    @overload\n"
            out += f"    def {brief}(self{', ' if params else ''}{params}) -> {self.answer(f)}:" + (f"\n{doc}        ...\n" if doc else " ...\n")
            for was in f.was:
                out += f'    @deprecated("It is `{brief}` now.")\n    def {snake(was)}(self{", " if params else ""}{params}) -> {self.answer(f)}: ...\n'
        return out + (OF_PLAYERS if name in ("Player", "EntityId") else "")

    def gives_ids(self, f) -> bool:
        return f.name in self.defaults.get("gives-ids", {}).get("of-entities", ())

    def answer(self, f) -> str:
        """What a call gives back."""
        how = fails_as(f, self.defaults)
        if how == "done":
            return "bool"
        said = self.of(f.result.of[0] if f.result and f.result.kind == "result" else f.result, False)
        if self.gives_ids(f):
            said = of_ids(said)
        return f"{said} | None" if how == "quiet" and said != "bool" and "None" not in said else said

    def said(self, f) -> list[str]:
        """What is said of a call, with what comes of it if whom it is about is gone."""
        how = fails_as(f, self.defaults)
        nothing = "`False`" if self.answer(f) == "bool" else "`None`"
        return [*f.doc, *([] if how in ("", "gives") else ["", f"{nothing} if whom or what it is about is gone."])]

    def init(self, named: Named) -> str:
        fields = [(m, when_left_out(self.api, self.defaults, named, m)) for m in named.members]
        # In Python the dimension comes last: `BlockPos(1, 64, 3)`.
        if fields and fields[0][0].name == "dimension" and fields[0][1] is not MISSING:
            fields = [*fields[1:], fields[0]]
        params, starred = ["self"], False
        for i, (m, left) in enumerate(fields):
            if left is not MISSING and not starred and any(later is MISSING for _, later in fields[i + 1 :]):
                params.append("*")
                starred = True
            said = f"{snake(m.name)}: {self.timed(named.name, m)}"
            if isinstance(left, dict) and "same-as" in left:
                left = None
                said += " | None"
            params.append(said if left is MISSING else f"{said} = {self.default(m.type, left)}")
        if named.name == "item-stack":
            params += [*([] if starred else ["*"]), *(f"{name}: {type} = ..." for name, type in BESIDE_AN_ITEM.items())]
        if beside := {"camera-shot": "look_at: LocationLike = ...", "border": "center: LocationLike | tuple[float, float] = ..."}.get(named.name):
            params += [*([] if starred else ["*"]), beside]
        return f"    def __init__({', '.join(params)}) -> None: ...\n"

    def params(self, f, without: Collection[str] = ()) -> str:
        """What a call takes: whatever is empty, false, none or as usual at its end can be left out."""
        out = []
        for p, left in zip(f.params, when_left_off(self.api, self.defaults, f)):
            if p.name in without:
                continue
            type = self.api.real(p.type)
            inner = self.api.real(type.of[0]) if type.kind == "option" else type
            said = self.timed(f.name, p)
            if inner.kind == "s32" and (p.name in ENTITIES or p.name == "by" and type.kind == "option"):
                said = "HasId | None" if type.kind == "option" else "HasId"
            if p.name == "only":
                said = "HasId | Sequence[HasId] | None"
            if p.name == "seen-by":
                said = "str | Sequence[Player | str] | None"
            if p.name == "holder":
                said = "Player | Entity | str"
            if f.name == "get-player":
                said += " | str"
            if f.name == "set-time-of-day":
                said += ' | Literal["day", "noon", "sunset", "night", "midnight", "sunrise"]'
            if p.name in ("who", "uuid") and type.kind == "string" and f.name != "ask":
                said = "Player | str"
            if p.name in ("of", "players") and inner.kind == "list" and self.api.real(inner.of[0]).kind == "string":
                said = "Sequence[Player | str] | Player | str" + (" | None" if type.kind == "option" else "")
            if type.kind == "named" and self.api.known(type).kind == "flags" and left is not MISSING:
                shown = " | ".join(f"{pascal(type.name)}.{capitals(flag)}" for flag in left)
            else:
                shown = "..." if isinstance(left, dict) else repr(left)
            out.append(f"{snake(p.name)}: {said}{'' if left is MISSING else f' = {shown}'}")
        # (`player.give_item("bread", 3)`, `player.add_effect("speed", "10s")`, `player.show_toast(title="Hi", icon="bread")`)
        last = f.params and self.api.real(f.params[-1].type)
        last = last and self.api.real(last.of[0]) if last and last.kind == "option" else last
        if last and last.kind == "named" and self.api.known(last).kind == "record" and last.name not in ("block-pos", "location", "vec3"):
            if " = " not in out[-1]:
                out[-1] += " | str | Mapping[str, Any] = ..."
            out.append({"item-stack": "*count: int, ", "effect": "*duration_and_amplifier: int | str, "}.get(last.name, "") + "**rest: Any")
        # (`server.set_block(pos, "oak_stairs", facing="east")`)
        if len(f.params) > 1 and f.params[-1].name == "block" and last.kind == "string":
            out.append("**state: str | int | bool")
        # (`server.spawn_entity("zombie", at, name="Bob", health=40)`)
        if len(f.params) > 1 and f.params[-1].name in self.defaults.get("data", {}).get(f.name, ()):
            if " = " not in out[-1]:
                out[-1] += " = ..."
            out.append("**rest: Any")
        if f.name == "hide-player":
            out.append("*, only: Sequence[Player | str] | Player | str | None = None")
        return ", ".join(out)

    def types(self) -> str:
        all = ["EntityId", "Ok", "Err", *(pascal(named.name) for named in self.api.types.values() if named.kind != "alias")]
        parts = [HEAD, TYPES.replace("__all__ = []", f"__all__ = {all!r}")]
        parts += [self.named(named) for named in self.api.types.values() if named.kind != "alias"]
        about = "The number of an entity, as `server.spawn_entity(...)` gives it. It is asked what the entity is asked: `boss.add_effect('speed', '10s')`. What it is like, `boss.health`, is asked for anew each time, and is `None` once it is gone."
        parts.append(f'class EntityId(int):\n    """{about}"""\n{self.asked("EntityId")}')
        return "\n".join(parts)

    def with_types(self, parts: list[str]) -> str:
        """The parts of a file, with the types that are named in it (instead of `...`)."""
        text = "\n".join(parts)
        words = set(re.findall(r"\b[A-Z]\w+", re.sub(r'""".*?"""', "", text, flags=re.S)))
        named = {"HasId", "EntityId", "Bytes", "Ok", "Err", *(pascal(name) for name in self.api.types)}
        used = [word for word in sorted(words) if word in named or word.removesuffix("Like") in named]
        return text.replace("from .types import ...", f"from .types import ({', '.join(used)})", 1)

    def server(self) -> str:
        parts = [HEAD, '"""Everything a plugin can ask the server for. What cannot be done raises a `ServerError` that says why."""\n\nfrom collections.abc import Mapping, Sequence\nfrom typing import Any, Literal, overload\n\nfrom typing_extensions import deprecated\n\nfrom .types import ...\n\nclass ServerError(Exception):\n    """The server cannot do that; the text says why."""\n    kind: ErrorKind\n    """`error.kind == "gone"`: whom or what it was about is not there (any more)."""\n    def __init__(self, message: str, kind: ErrorKindLike = "other") -> None: ...\n']
        for f in self.api.functions:
            doc = self.doc(self.said(f), "    ")
            if f.name == "log":
                # (`server.log("Ready")`)
                parts.append("@overload\ndef log(*what: object) -> None: ...\n@overload")
            if f.name == "show-form":
                parts.append("@overload\ndef show_form(player: HasId, /, **form: Any) -> int: ...\n@overload")
            if f.name == "highest-block":
                parts.append("@overload\ndef highest_block(pos: BlockPosLike, /) -> int | None: ...\n@overload\ndef highest_block(x: float, z: float, /) -> int | None: ...\n@overload")
            if f.name == "set-equipment":
                parts.append("@overload\ndef set_equipment(id: HasId, slot: Mapping[EquipmentSlotLike, ItemStackLike | str | None], /, *, drop_chance: float | None = None) -> bool: ...\n@overload")
                parts.append(f"def set_equipment(id: HasId, /, *, {WORN}) -> bool: ...\n@overload")
            parts.append(f"def {snake(f.name)}({self.params(f)}) -> {self.answer(f)}:" + (f"\n{doc}    ...\n" if doc else " ...\n"))
            # (As it was called before.)
            parts += [f'@deprecated("It is `{snake(f.name)}` now.")\ndef {snake(was)}({self.params(f)}) -> {self.answer(f)}: ...\n' for was in f.was]
        return self.with_types(parts)

    def on(self) -> str:
        parts = [HEAD, ON]
        for e in self.api.events:
            # (Who is told only the id of somebody asks the same.)
            told = [of_ids(self.of(p.type, False)) if p.name in IDS else self.of(p.type, False) for p in e.params]
            names = ", ".join(snake(p.name) for p in e.params)
            answer = self.of(e.result, True)
            if (is_ := self.api.real(e.result)).kind == "named":
                # (What a case takes says by itself that it is meant: `return amount / 2`.)
                cases = [m.type for m in self.api.known(is_).members if m.type is not None] if self.api.known(is_).kind == "variant" else []
                for sort in (r"[fsu]\d+", "string", "list"):
                    answer += next((f" | {self.of(type, True)}" for type in cases if re.fullmatch(sort, self.api.real(type).kind)), "")
                answer += " | bool"
            # (Nobody waits for an answer to what only tells.)
            answer = "object" if is_.kind == "named" and is_.name == "heard" else answer.removesuffix(" | None") + " | None"
            doc = [f"`def ...({names})`", "", *(self.doc(e.doc, "").strip().strip('"').strip().split("\n"))]
            answer += "" if answer == "object" else " | Coroutine[Any, Any, Any]"
            # (A function can leave out what it does not need.)
            run = " | ".join(f"Callable[[{', '.join(told[:n])}], {answer}]" for n in range(len(told), -1, -1))
            name, about = snake(e.name.removeprefix("on-")), about_what(self.api, e)
            if about:
                # (`@on.interact(item="stick")`)
                parts.append(f"@overload\ndef {name}(*, {', '.join(f'{one}: str | Sequence[str] | None = None' for one in about)}) -> Callable[[Callable[..., Any]], Callable[..., Any]]: ...\n@overload")
            parts.append(f"def {name}(run: {run}, /) -> Callable[..., Any]:\n{self.doc(doc, '    ')}    ...\n")
        return self.with_types(parts)


IDS = ("attacker", "by", "entity", "killer", "shooter", "source", "thrower")


def of_ids(said: str) -> str:
    return re.sub(r"\bint\b", "EntityId", said)


HEAD = "# Made by `flint-plugin types` from flint.wit: do not change it here.\n"
# (`mob.set_equipment(head="iron_helmet")`)
# What stands among an item's components, and can be said beside the rest (`component_of` in _convert.py).
BESIDE_AN_ITEM = {
    "unbreakable": "bool", "color": "int | str", "glow": "bool", "rarity": 'Literal["common", "uncommon", "rare", "epic"]', "potion": "str", "max_stack_size": "int", "max_damage": "int", "item_model": "str",
    "custom_model_data": "int | float | Mapping[str, Any]", "hide_tooltip": "bool", "profile": "str | Mapping[str, Any]", "attributes": "Sequence[Mapping[str, Any]]", "trim": "Mapping[str, Any]", "custom_data": "Mapping[str, Any]",
}  # fmt: skip
WORN = ", ".join(f"{slot}: ItemStackLike | str | None = ..." for slot in ("hand", "off_hand", "head", "chest", "legs", "feet"))
# What the SDK itself can do for a player.
OF_PLACES = {
    "Location": '''\
    def distance(self, to: LocationLike) -> float:
        """How many blocks it is to there. Infinite if that is another dimension."""
        ...
    @overload
    def offset(self, x: float = 0, y: float = 0, z: float = 0) -> Location:
        """The same place, moved by this much: `player.location.offset(0, 2, 0)`."""
        ...
    @overload
    def offset(self, by: Vec3 | tuple[float, float, float], /) -> Location: ...
    def direction(self) -> Vec3:
        """The way its `yaw` and `pitch` look, one block long."""
        ...
    def facing(self, to: LocationLike) -> Location:
        """The same place, turned to look there."""
        ...
    def block(self) -> BlockPos:
        """The block it is in."""
        ...
''',
    "BlockPos": '''\
    def distance(self, to: LocationLike) -> float:
        """How many blocks it is to there. Infinite if that is another dimension."""
        ...
    @overload
    def offset(self, x: int = 0, y: int = 0, z: int = 0) -> BlockPos:
        """The same block, moved by this much: `pos.offset(0, 1, 0)` is the one above it."""
        ...
    @overload
    def offset(self, by: Vec3 | tuple[float, float, float], /) -> BlockPos: ...
    def next(self, side: DirectionLike, blocks: int = 1) -> BlockPos:
        """The block next to it that way, or so many blocks that way."""
        ...
    def center(self) -> Location:
        """The middle of the block."""
        ...
''',
}
OF_PLAYERS = '''\
    async def ask(self, form: FormLike | Mapping[str, Any] | str | None = None, buttons: Sequence[str | Mapping[str, Any]] | None = None, **form_of: Any) -> Any:
        """Asks them something, and waits for the answer: `await player.ask("Sure?")`, see `ask`."""
        ...
    def open_menu(self, menu: ItemMenu | Mapping[str, Any] | str | None = None, *more: Any, **menu_of: Any) -> OpenMenu:
        """Shows them an item menu, whose clicks can be waited for: `player.open_menu("Shop", ["bread"])`, see `open_menu`."""
        ...
    def clear_inventory(self) -> None:
        """Takes everything they have, what they wear too."""
        ...
    def looking_at(self, range: float = 5) -> RayHit | None:
        """What they look at, up to `range` blocks away (a player reaches 4.5): a block or an entity, whichever is nearer."""
        ...
    def target_block(self, range: float = 5) -> RayBlock | None:
        """The block they look at, through whoever stands in between."""
        ...
    def target_entity(self, range: float = 5) -> Entity | None:
        """The player, mob or whatever else they look at, unless a block is in the way."""
        ...
'''
TYPES = '''"""The shapes the server and plugins share."""

__all__ = []

from collections.abc import Collection, Mapping, Sequence
from enum import Enum, Flag
from typing import Any, ClassVar, Generic, Literal, Protocol, TypeAlias, TypeVar, overload

from typing_extensions import deprecated

from ._area import Area
from ._menus import OpenMenu

T = TypeVar("T")

class _HasId(Protocol):
    @property
    def id(self) -> int: ...

class _IsSomewhere(Protocol):
    @property
    def location(self) -> "Location": ...

HasId: TypeAlias = int | _HasId
"""A player or another entity, or its number."""

Bytes: TypeAlias = bytes | bytearray | memoryview | str | Mapping[str, Any] | Sequence[Any]
"""A file: its bytes, a text, or a dict or list that becomes JSON."""

class Ok(Generic[T]):
    """What came of something that worked."""
    __match_args__ = ("value",)
    value: T
    def __init__(self, value: T) -> None: ...

class Err(Generic[T], Exception):
    """Why something did not work."""
    __match_args__ = ("value",)
    value: T
    def __init__(self, value: T) -> None: ...
'''
ON = '''"""What a plugin can be told of: `@on.join` before a function has it called whenever a player joins.

Returning False stops what is about to happen, where the event can be cancelled; returning nothing
lets it happen. An `async` function cannot stop anything."""

from collections.abc import Callable, Coroutine, Mapping, Sequence
from typing import Any, overload

from .types import ...

def enable(run: Callable[[], Any], /) -> Callable[..., Any]:
    """`def ...()`

    The server starts, or the plugin is loaded again. If this raises something, the plugin does not run.
    """
    ...

def disable(run: Callable[[], Any], /) -> Callable[..., Any]:
    """`def ...()`

    The server stops, or the plugin is loaded again: the last chance to save something.
    """
    ...
'''

# What stands for these as well.
LOOSE = {
    "block-drops": ["Sequence[BlockDropLike]", "str"],
    "leftover": ["str"],
    "npc-skin": ["str"],
    "world-ground": ["str"],
    "block-area": ["Area"],
    "button-picture": ["str"],
    "dimension": ["str"],
    "block-pos": ["Location", "_IsSomewhere", "tuple[float, float, float]", "tuple[float, float, float, DimensionLike]"],
    "flight": ["bool"],
    "open-slot": ["int"],
    "chunk-pos": ["tuple[int, int]", "tuple[int, int, DimensionLike]"],
    "vec3": ["Location", "BlockPos", "_IsSomewhere", "tuple[float, float, float]"],
    "location": ["BlockPos", "_IsSomewhere", "tuple[float, float, float]", "tuple[float, float, float, DimensionLike]"],
}


def stray_defaults(api: Api, defaults: dict) -> list[str]:
    """Names in `defaults.json` that the API does not have, for the tests."""
    all = {t.name: {m.name for m in t.members} for t in api.types.values() if t.kind == "record"}
    timed = {t.name: [m.name for m in t.members] for t in api.types.values()} | {f.name: [p.name for p in f.params] for f in api.functions}
    stray = [f"{name}.{one}" for name, own in [*defaults.get("times", {}).items(), *defaults.get("data", {}).items()] for one in own if one not in timed.get(name, ())]
    stray += [f"{type}.{field}" for type, fields in defaults.items() if type not in ("calls", "times", "data", "elsewhere", "instead", "not-asked-of", "said-otherwise", "read-otherwise", "speaks-for", "gives-ids", "changes-them", "gone-is-nothing") for field in fields if field not in all.get(type, ())]
    stray += [f"gives-ids {name}" for names in defaults.get("gives-ids", {}).values() for name in names if name not in {f.name for f in api.functions}]
    stray += [f"{of} {name}" for of in ("changes-them", "gone-is-nothing") for name in defaults.get(of, {}).get("calls", ()) if name not in {f.name for f in api.functions}]
    stray += [f"not-asked-of {name}" for names in defaults.get("not-asked-of", {}).values() for name in names.split() if name not in {f.name for f in api.functions}]
    for of, fields in defaults.get("said-otherwise", {}).items():
        own = timed.get(of, ())
        if of in (speaks := defaults.get("speaks-for", {})):
            field = next(m for m in api.types[of].members if m.name == speaks[of])
            own = [*own, *(m.name for m in api.known(field.type).members)]
        stray += [f"{of}.{one}" for names, right in fields.items() for one in [*([right] if isinstance(right, str) and " " not in right and right not in own else ()), *(name for name in names.split() if name in own)]]
    for of, fields in defaults.get("read-otherwise", {}).items():
        stray += [f"{of}.{one}" for names, is_ in fields.items() for one in [*([] if is_.split(".")[0] in all[of] or is_.endswith("()") else [is_]), *(name for name in names.split() if name in all[of])]]
    told = {e.name for e in api.events} | {"enable", "disable", "every"}
    stray += [f"{word}: {one}" for word, meant in defaults.get("elsewhere", {}).items() for one in meant if one not in told or f"on-{word}" in told]
    calls, happens = {f.name for f in api.functions}, {e.name for e in api.events}
    for meant, theirs in defaults.get("instead", {}).items():
        ours = meant.split() if re.fullmatch("[a-z- ]+", meant) else re.findall(r"\{([a-z-]+)\}", meant)
        stray += [one for one in ours if one not in calls] + [one for one in theirs.split() if one in calls]
        stray += [one for one in re.findall(r"\{!([a-z-]+)\}", meant) if f"on-{one}" not in happens]
    # (Only the last values of a call can be left out.)
    last = {f.name: {p.name for p, left in zip(f.params, when_left_off(api, defaults, f)) if left is not MISSING} for f in api.functions}
    return stray + [f"{call}({value})" for call, values in defaults.get("calls", {}).items() for value in values if value not in last.get(call, ())]


def read_defaults(text: str) -> dict:
    return json.loads(text)
