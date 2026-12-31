"""Commands: functions whose parameters are what comes after the command's name."""

import inspect
import math
import re
import types as python_types
import typing
from collections.abc import Callable, Iterable, Mapping, Sequence
from dataclasses import replace

from . import _cooldown, _parts, server
from ._convert import convert, in_ticks
from ._time import ticks
from .types import BlockPos, CommandPart, CommandSender, CommandTakes, Dimension, Entity, ItemStack, Location, Player

commands: dict[str, "Command"] = {}


def of(name: str, args: list[str]) -> "Command | None":
    """The command somebody typed: a command's own name comes before another's alias, and `home set` before `home`."""
    all = [c for c in commands.values() if not c.words]
    whole = next((c for c in all if c.name.lower() == name), None) or next((c for c in all if name in map(str.lower, c.spec.aliases)), None)
    return whole and max((c for c in whole.parts if any(args[: len(way)] == way for way in c.ways)), key=lambda c: len(c.words), default=None)


def specs():
    """What the server is to know of them: each command with all that is behind it."""
    for command in list(commands.values()):
        if not command.words:
            yield command.whole()


_EMPTY = inspect.Parameter.empty


#: A length of time in a command, in ticks: `def mute(call, who: Player, long: Duration)` takes `30s`, `10m`, `1h30m` and `7d`.
Duration = typing.Annotated[int, "duration"]


class Refuse(Exception):
    """What somebody typed is not right: the text tells them so."""


class CommandCall:
    """A command that somebody runs."""

    def __init__(self, sender: CommandSender, command: str, args: list[str]):
        self.sender = sender
        self.command = command
        self.args = args
        #: The player who runs it; None: the console, a command block...
        self.player: Player | None = sender.value if type(sender) is CommandSender.Player else None
        #: What the parts of the command were given, by their names.
        self.given: dict[str, typing.Any] = {}
        self._now = True
        #: The command whose `cooldown` began with this call.
        self._used: str | None = None

    def __getattr__(self, name):
        # (Whoever has just the player in mind.)
        if hasattr(Player, name) or name in Player.__match_args__:
            raise AttributeError(f"a command is given its call first, which has no `{name}`: did you mean call.player.{name}? With `player: Player` there it is given the player")
        raise AttributeError(f"a command's call has no `{name}`, but player, args, given, command, sender, reply(...) and refuse(...)")

    def reply(self, message: str) -> None:
        """Answers whoever ran it, also later."""
        if self._now and not (self.player and _parts.clickable(message)):
            server.reply(message)
        elif self.player:
            server.send_message(self.player, message)
        else:
            server.log("info", message)

    def refuse(self, why: str) -> None:
        """Tells them in red why it cannot be done. It has failed, for command blocks too. (As `raise Refuse(why)` does.)"""
        self._not_used()
        if self._now:
            server.refuse(why)
        else:
            self.reply(f"§c{why}")

    def _not_used(self) -> None:
        """Nothing came of it: they need not wait until they can try again."""
        if self._used:
            _cooldown.not_used(self.player, self._used)
            self._used = None


#: What the server reads by itself, for parameters of these types.
_READ = {
    int: CommandTakes.Whole((-(2**31), 2**31 - 1)),
    float: CommandTakes.Number((-math.inf, math.inf)),
    bool: "yes-no",
    Player: "player",
    list[Player]: "players",
    Entity: "entity",
    list[Entity]: "entities",
    Location: "position",
    BlockPos: "block-position",
    ItemStack: "item",
    Dimension: "dimension",
}


def _takes(type):
    """What is to be typed for a parameter: something the server reads, or a word."""
    type, more = _one(type), ()
    if typing.get_origin(type) is typing.Annotated:
        type, *more = typing.get_args(type)
        type = _one(type)
    for hint in more:
        if type is int and isinstance(hint, range):
            return CommandTakes.Whole((min(hint), max(hint)))
        if type is str and isinstance(hint, str):
            return CommandTakes.Name(hint)
        if type is int and hint == "duration":
            return "text"
    if typing.get_origin(type) is typing.Literal:
        words = [str(choice) for choice in typing.get_args(type)]
        return CommandTakes.Choice(words) if all(re.fullmatch(r"[0-9A-Za-z_.+-]+", word) for word in words) else "text"
    try:
        return _READ.get(type, "text")
    except TypeError:
        return "text"


def _part(part):
    """`"give"` is that word, `{"count": {"whole": (1, 64)}}` has a name and what it takes."""
    if isinstance(part, str):
        return {"name": part}
    if isinstance(part, Mapping) and len(part) == 1:
        ((name, takes),) = part.items()
        if isinstance(takes, Mapping) and len(takes) == 1:
            ((kind, value),) = takes.items()
            takes = getattr(CommandTakes, str(kind).capitalize(), str)(value)
        return {"name": name, "takes": takes}
    return part


def _form(form):
    """`"list all"` is these two words; a list has parts."""
    if not isinstance(form, str):
        return [_part(part) for part in form]
    if odd := re.search(r"[<>\[\]]", form):
        raise TypeError(f"forms: there is a {odd[0]} in {form!r}: what is typed is said by the function's parameters, or by {{'to': 'player'}} in a list")
    return [{"name": word} for word in form.split()]


def _one(type):
    """`int | None` is about an `int`."""
    if typing.get_origin(type) in (typing.Union, python_types.UnionType):
        rest = [one for one in typing.get_args(type) if one is not python_types.NoneType]
        return rest[0] if len(rest) == 1 else str
    return type


def _read(word: str, type):
    """A word as what the function wants, where the server has not read it. `ValueError`: it is no such thing."""
    type = _one(type)
    if type == Duration:
        if (found := in_ticks(word)) is None:
            raise Refuse(f'"{word}" is not a time such as 30s, 10m, 1h30m or 7d')
        return found
    if typing.get_origin(type) is typing.Annotated:
        type = _one(typing.get_args(type)[0])
    if type in (int, float):
        return type(word)
    if type is Player:
        player = server.find_player(word)
        if player is None:
            raise Refuse(f"There is no player called {word} here")
        return player
    if typing.get_origin(type) is typing.Literal:
        for choice in typing.get_args(type):
            if str(choice).lower() == word.lower():
                return choice
        raise ValueError(word)
    return word


def _choices(type, typed: str) -> list[str]:
    """Words a parameter could be."""
    type = _one(type)
    if type == Duration:
        return [typed + unit for unit in "smhd"] if typed.isdigit() else ["30s", "10m", "1h", "1d", "7d"]
    if type is Player:
        return [player.name for player in server.online_players()]
    return [str(choice) for choice in typing.get_args(type)] if typing.get_origin(type) is typing.Literal else []


def _named(p) -> str:
    """What a parameter is called where players see it."""
    return p.name.strip("_").replace("_", "-") or p.name


def call_name(run) -> str:
    """What a function calls the `CommandCall`."""
    return next(iter(inspect.signature(run).parameters), "call")


# What others say for whom something is.
_levels = {"everyone": 0, "everybody": 0, "all": 0, "true": 0, "op": 2, "ops": 2, "operator": 2, "operators": 2, "admin": 4, "admins": 4, "false": 4}


# What somebody calls who runs a command, even if they say that it is a text.
_runners = {"player", "sender", "call", "who", "source", "ctx", "context", "user", "p", "executor", "caller"}


class Command:
    def __init__(self, run, name=None, *, description=None, usage=None, aliases=(), op_level=0, op=False, permission=None, default=None, complete=None, forms=None, cooldown=0):
        self.run = run
        op_level = op_level or (2 if op is True else int(op))
        # (`permission="staff.mute", default="op"`)
        if default is not None:
            word = default if type(default) is int else _levels.get(str(default).lower())
            if word is None:
                raise TypeError(f"@command: default is {default!r}, not 'everyone', 'op' or the operator level that has it (0 to 4)")
            op_level = op_level or word
        # (`permission="op"`: no permission is called so.)
        if permission == "op" or type(permission) is int:
            op_level, permission = op_level or (2 if permission == "op" else permission), None
        self.name = " ".join(name.split()) if name else run.__name__.strip("_").replace("_", "-")
        if odd := re.match(r"([^<\[]*?)\s*[<\[]", self.name):
            raise TypeError(f'@command("{name}"): what is typed behind /{odd[1]} are the parameters of its function, such as `def {run.__name__}(player, to: Player, amount: int = 1)`')
        self.cooldown = ticks(cooldown or 0, f"the cooldown of {self.name}")
        #: `home set` is the word `set` of `/home`: the words, and all ways to type them.
        root, *self.words = self.name.split(" ")
        self.ways = [[*self.words[:-1], word] for word in (self.words[-1], *([aliases] if isinstance(aliases, str) else aliases))] if self.words else [[]]
        #: Itself, and all that is behind it.
        self.parts = [self]
        self.completes, self.completes_of = complete, {}
        self.__doc__ = run.__doc__
        takes = [*inspect.signature(run, eval_str=True).parameters.values()]
        #: The first is who runs it. (`def rules():` need not know.)
        self.who, self.params = takes[:1], takes[1:]
        #: `def heal(player: Player)` is given the player, and nobody else can run it. With `Player | None` they can.
        #: (`def heal(player)` means the same.)
        of = next((Player if first.annotation is _EMPTY and first.name == "player" else first.annotation for first in self.who), None)
        if (_one(of) in (int, float, str, bool) or typing.get_origin(_one(of)) is typing.Literal) and self.who[0].name not in _runners:
            # (`def heal(amount: int = 5)` need not know who runs it either.)
            self.who, self.params, of = [], takes, None
        elif _one(of) in (int, float, str, bool):
            raise TypeError(f"the first parameter of a command is who runs it, and `{self.who[0]}` comes after that: `def {run.__name__}(player, {self.who[0]})`")
        self.for_player, self.for_players = _one(of) is Player, of is Player
        self.kinds = [str if p.annotation is _EMPTY else p.annotation for p in self.params]
        doc = (inspect.getdoc(run) or "").partition("\n")[0]
        spec = {"name": self.name, "description": doc if description is None else description, "usage": usage or ("" if forms else self._usage()), "aliases": aliases, "op_level": op_level, "permission": permission}
        spec["forms"] = self._forms() if forms is None else [_form(form) for form in ([forms] if isinstance(forms, str) else forms)]
        self.spec = convert("CommandSpec", {**spec, "name": root}, f"the command {self.name}")
        if self.name in commands and not commands[self.name].empty:
            raise ValueError(f"there are two commands `{self.name}`")
        if self.name in commands:
            self.parts += commands[self.name].parts[1:]
        self.empty = False
        commands[self.name] = self
        if self.words:
            if root not in commands:
                Command(_nothing, root, description="").empty = True
            commands[root].parts.append(self)

    def whole(self):
        """What the server is to know of a command: also all ways to write what is behind it."""
        if len(self.parts) == 1:
            return self.spec
        word = lambda name: CommandPart(name, CommandTakes.WORD)
        forms = [[*map(word, way), *form] for part in self.parts for way in part.ways for form in part.spec.forms or [[]]]
        return replace(self.spec, usage="", forms=forms)

    def refused(self, call: "CommandCall") -> bool:
        """Whether a player may not use what is behind the command. (The server asks for what the whole command needs.)"""
        if not self.words or not call.player:
            return False
        node = self.spec.permission
        if server.has_permission(call.player, node) if node else call.player.op_level >= self.spec.op_level:
            return False
        server.refuse(f"You may not use /{self.name}")
        return True

    def complete(self, run=None):
        """`@home.complete` before a function: it gives the words that could stand where the last of `args` is. It may take the
        `call`, the `player` and what is `typed` so far. `@home.complete("name")` is for one parameter only."""
        if run is None:
            return self.complete
        if isinstance(run, str):
            of = next((p for p in self.params if run in (p.name, _named(p))), None)
            if of is None:
                raise TypeError(f"@{self.run.__name__}.complete({run!r}): what is typed for /{self.name} is {', '.join(p.name for p in self.params) or 'nothing'}")

            def completes(run):
                self.completes_of[of.name] = run
                return run

            return completes
        if not callable(run):
            raise TypeError(f"@{self.run.__name__}.complete stands above a function that gives the words that could stand there: `def words(call): return [...]`")
        self.completes = run
        return run

    def __call__(self, *args, **named):
        return self.run(*args, **named)

    def _usage(self) -> str:
        words = [f"/{self.name}"]
        for p, type in zip(self.params, self.kinds):
            name = p.name.strip("_").replace("_", " ") + ("..." if p.kind in (p.VAR_POSITIONAL, p.KEYWORD_ONLY) else "")
            if typing.get_origin(_one(type)) is typing.Literal:
                name = "|".join(map(str, typing.get_args(_one(type))))
            words.append(f"<{name}>" if p.default is _EMPTY and p.kind is not p.VAR_POSITIONAL else f"[{name}]")
        return " ".join(words)

    @property
    def ends_in_text(self) -> bool:
        last = self.params[-1] if self.params else None
        return last is not None and last.kind is last.POSITIONAL_OR_KEYWORD and last.annotation is not _EMPTY and _one(self.kinds[-1]) is str

    def _forms(self):
        """The ways to write it: with all parameters, and with fewer where some have a default."""
        parts, least, rest = [], 0, None
        for p, type in zip(self.params, self.kinds):
            if p.kind in (p.VAR_POSITIONAL, p.KEYWORD_ONLY):
                rest = rest or (p, {"name": _named(p), "takes": "rest"})
                continue
            parts.append({"name": _named(p), "takes": _takes(type)})
            least = len(parts) if p.default is _EMPTY else least
        # A text at the end takes all that is typed there: `def warn(call, who: Player, reason: str)`.
        if self.ends_in_text:
            parts[-1] = {**parts[-1], "takes": "rest"}
        forms = [parts[:n] for n in range(least, len(parts) + 1)]
        if rest:
            p, part = rest
            forms = [*([] if p.kind is p.KEYWORD_ONLY and p.default is _EMPTY else forms), [*parts, part]]
        return forms

    def start(self, call: CommandCall):
        """Runs it with what its parts were given as its parameters. False: they do not fit."""
        call.args = call.args[len(self.words) :]
        call.given = {part.name: part.value.value for part in server.command_values()[len(self.words) :]} if self.params else {}
        given, named = [], {}
        if self.for_players and not call.player:
            return call.refuse("A player is required to run this command here")
        if self.cooldown and call.player:
            if wait := _cooldown.wait_for(call.player, self.name, self.cooldown):
                return call.refuse(wait)
            call._used = self.name
        try:
            done = self._run(call, given, named)
        except BaseException:
            call._not_used()
            raise
        if done is False:
            call._not_used()
        return done

    def _run(self, call: CommandCall, given: list, named: dict):
        try:
            for p, type in zip(self.params, self.kinds):
                there = call.given.get(_named(p), _EMPTY)
                if there is not _EMPTY and isinstance(there, str) and p.kind is not p.VAR_POSITIONAL:
                    if self.ends_in_text and p is self.params[-1]:
                        there = re.sub(r'^"([^"]*)"$', r"\1", there)
                    there = _read(there, type)
                if p.kind is p.VAR_POSITIONAL:
                    given += [_read(word, type) for word in there.split()] if there is not _EMPTY else []
                elif there is not _EMPTY:
                    if p.kind is p.KEYWORD_ONLY:
                        named[p.name] = there
                    else:
                        given.append(there)
                elif p.kind is not p.KEYWORD_ONLY:
                    given.append(None if p.default is _EMPTY else p.default)
        except ValueError:
            return False
        except Refuse as refused:
            return call.refuse(str(refused))
        try:
            result = self.run(*[call.player if self.for_player else call for _ in self.who], *given, **named)
        except Refuse as refused:
            return call.refuse(str(refused))
        except (AttributeError, TypeError) as error:
            raise self._no_player(call, error)
        if inspect.iscoroutine(result):
            return self._waits(call, result)
        return self._said(call, result)

    @staticmethod
    def _said(call: CommandCall, result):
        # A text that comes back is the answer, and so are several, each a line.
        lines = [result] if isinstance(result, str) or _parts.are_words(result) else result
        if not isinstance(lines, (list, tuple)) or not all(isinstance(line, str) or _parts.are_words(line) for line in lines):
            return result
        for line in lines:
            call.reply(line)
        return None

    async def _waits(self, call: CommandCall, result):
        try:
            said = await result
            if said is False:
                call._not_used()
            return self._said(call, said)
        except Refuse as refused:
            call.refuse(str(refused))
        except Exception as error:
            call._not_used()
            raise self._no_player(call, error) if isinstance(error, (AttributeError, TypeError)) else error

    def _no_player(self, call: CommandCall, error: Exception) -> Exception:
        """Whoever wrote the command thought of players only."""
        if not call.player and re.search(r"NoneType|: (player|entity|id) is None", str(error)):
            error.args = (f"{error} (no player ran /{self.name}: `{call_name(self.run)}{'' if self.for_player else '.player'}` is None then)",)
        return error

    def candidates(self, call: CommandCall):
        call.args = call.args[len(self.words) :]
        at = max(len(call.args) - 1, 0)
        if self.params and (self.params[-1].kind is inspect.Parameter.VAR_POSITIONAL or self.params[-1].name in self.completes_of):
            at = min(at, len(self.params) - 1)
        if run := at < len(self.params) and self.completes_of.get(self.params[at].name) or self.completes:
            # (`def words(): ...`, `def words(text): ...`, `def words(player, typed): ...`)
            words, given = ("text", "word", "typed", "prefix", "current", "partial", "incomplete"), []
            for p in inspect.signature(run).parameters.values():
                for_player = p.name == "player" or p.annotation in (Player, "Player")
                if for_player and not call.player:
                    return []
                given.append((call.args[-1] if call.args else "") if p.name in words else call.player if for_player else call)
            return run(*given)
        return _choices(self.kinds[at], call.args[at] if at < len(call.args) else "") if at < len(self.params) else []


def _nothing(call):
    """A command that only has something behind it: it shows how it is used."""
    return False


@typing.overload
def command(name: Callable[..., typing.Any], /) -> Command: ...
@typing.overload
def command(
    name: str | None = None,
    /,
    *,
    description: str | None = None,
    usage: str | None = None,
    aliases: Sequence[str] = (),
    op_level: int = 0,
    op: bool = False,
    permission: str | None = None,
    default: str | int | bool | None = None,
    complete: Callable[[CommandCall], Iterable[str] | None] | None = None,
    forms: str | Iterable[str | Iterable[str | Mapping[str, typing.Any]]] | None = None,
    cooldown: int | str = 0,
) -> Callable[[Callable[..., typing.Any]], Command]: ...
def command(name=None, /, **more):
    """Makes a command of a function, whose parameters are what comes after the command's name:

        @command("home", op_level=2)
        def home(call, name: str = "home"): ...

    Its name and description are those of the function where none are said. The server reads the
    parts as what the parameters are said to be, and both editions show and complete them: `int` (or
    `Annotated[int, range(1, 65)]`), `float`, `bool`, `Duration` (`10m`, in ticks), `Player` (somebody who is here), `list[Player]`
    (`@a`), `Entity`, `list[Entity]`, `Location` (`~ ~1 ~`), `BlockPos`, `ItemStack`, `Dimension`, one of
    a `Literal["on", "off"]`, a word as `str`, or one from a list of `server.set_command_names` as
    `Annotated[str, "places"]`. A `str` at the end, or after a `*`, gets all the rest as one text. A function that
    returns False shows how the command is used.

    What comes first is the call: `call.player`, `call.args`, `call.reply(...)`. If it is called `player`
    or said to be a `Player` (`def heal(player)`, `def heal(who: Player)`), it is the player who runs it, and nobody else can.

    `@command("home set")` is the word `set` behind `/home`, a command of its own with all that one can have.

    `op=True` is the same as `op_level=2`: for operators. `permission="staff.mute"` is for who has that permission, and
    `default="op"` (or `"everyone"`, or an operator level) says who has it from the start.

    `cooldown="1d"` is how long each player waits until they can use it again. They are told how long that still is. It outlasts a
    restart, and does not begin when the function returns False, refuses or fails. The console never waits.

    `forms` are other ways to write it, where the parameters do not say them: lists of words
    (`"give"`) and of names with what is typed there (`{"to": "players"}`, `{"count": {"whole": (1, 64)}}`).
    Parameters whose part was not typed have their default, or None.
    """
    if callable(name):
        return Command(name)
    if name is not None and not isinstance(name, str):
        raise TypeError("@command takes the command's name")
    if odd := next((one for one in ("args", "arguments", "params", "options") if one in more), None):
        raise TypeError(f'@command takes no {odd}=...: what is typed behind /{name} are the parameters of its function, such as `def {(name or "pay").split(" ")[-1]}(player, to: Player, amount: int = 1)`')
    if odd := next((one for one in more if one not in _known), None):
        raise TypeError(f"@command takes no {odd}=...: what can be named there is {', '.join(_known)}")
    return lambda run: Command(run, name, **more)


_known = [*inspect.signature(Command).parameters][2:]
