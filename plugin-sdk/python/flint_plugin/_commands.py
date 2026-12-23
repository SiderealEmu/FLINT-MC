"""Commands: functions whose parameters are what comes after the command's name."""

import inspect
import types as python_types
import typing
from collections.abc import Callable, Iterable, Sequence

from . import server
from ._convert import convert
from .types import CommandSender, Player

commands: dict[str, "Command"] = {}
_EMPTY = inspect.Parameter.empty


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
        self._now = True

    def reply(self, message: str) -> None:
        """Answers whoever ran it, also later."""
        if self._now:
            server.reply(message)
        elif self.player:
            server.send_message(self.player, message)
        else:
            server.log("info", message)


def _one(type):
    """`int | None` is about an `int`."""
    if typing.get_origin(type) in (typing.Union, python_types.UnionType):
        rest = [one for one in typing.get_args(type) if one is not python_types.NoneType]
        return rest[0] if len(rest) == 1 else str
    return type


def _read(word: str, type):
    """A word as what the function wants. `ValueError`: it is no such thing."""
    type = _one(type)
    if type in (int, float):
        return type(word)
    if type is bool:
        yes = {"true": True, "yes": True, "on": True, "false": False, "no": False, "off": False}
        if word.lower() not in yes:
            raise ValueError(word)
        return yes[word.lower()]
    if type is Player:
        player = server.find_player(word)
        if player is None:
            raise Refuse(f"§cThere is no player called {word} here")
        return player
    if typing.get_origin(type) is typing.Literal:
        for choice in typing.get_args(type):
            if str(choice).lower() == word.lower():
                return choice
        raise ValueError(word)
    return word


def _choices(type) -> list[str]:
    """Words a parameter could be."""
    type = _one(type)
    if type is Player:
        return [player.name for player in server.online_players()]
    if type is bool:
        return ["true", "false"]
    return [str(choice) for choice in typing.get_args(type)] if typing.get_origin(type) is typing.Literal else []


class Command:
    def __init__(self, run, name=None, *, description=None, usage=None, aliases=(), op_level=0, permission=None, complete=None):
        self.run = run
        self.name = name or run.__name__.strip("_").replace("_", "-")
        self.completes = complete
        self.__doc__ = run.__doc__
        first, *self.params = inspect.signature(run, eval_str=True).parameters.values()
        self.kinds = [str if p.annotation is _EMPTY else p.annotation for p in self.params]
        doc = (inspect.getdoc(run) or "").partition("\n")[0]
        spec = {"name": self.name, "description": doc if description is None else description, "usage": usage or self._usage(), "aliases": aliases, "op_level": op_level, "permission": permission}
        self.spec = convert("CommandSpec", spec, f"the command {self.name}")
        if self.name in commands:
            raise ValueError(f"there are two commands `{self.name}`")
        commands[self.name] = self

    def complete(self, run):
        """`@home.complete` before a function: it gives the words that could stand where the last of `args` is."""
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

    def start(self, call: CommandCall):
        """Runs it with the words as its parameters. False: they do not fit."""
        words, given, named = list(call.args), [], {}
        try:
            for p, type in zip(self.params, self.kinds):
                if p.kind is p.VAR_POSITIONAL:
                    given += [_read(word, type) for word in words]
                    words = []
                elif p.kind is p.KEYWORD_ONLY:
                    if words:
                        named[p.name] = _read(" ".join(words), type)
                        words = []
                    elif p.default is _EMPTY:
                        return False
                elif words:
                    given.append(_read(words.pop(0), type))
                elif p.default is _EMPTY:
                    return False
                else:
                    given.append(p.default)
            if words:
                return False
        except ValueError:
            return False
        except Refuse as refused:
            return call.reply(str(refused))
        try:
            result = self.run(call, *given, **named)
        except Refuse as refused:
            return call.reply(str(refused))
        return self._waits(call, result) if inspect.iscoroutine(result) else result

    async def _waits(self, call: CommandCall, result):
        try:
            await result
        except Refuse as refused:
            call.reply(str(refused))

    def candidates(self, call: CommandCall):
        if self.completes:
            return self.completes(call)
        at = max(len(call.args) - 1, 0)
        if self.params and self.params[-1].kind is inspect.Parameter.VAR_POSITIONAL:
            at = min(at, len(self.params) - 1)
        return _choices(self.kinds[at]) if at < len(self.params) else []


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
    permission: str | None = None,
    complete: Callable[[CommandCall], Iterable[str] | None] | None = None,
) -> Callable[[Callable[..., typing.Any]], Command]: ...
def command(name=None, /, **more):
    """Makes a command of a function, whose parameters are the words that come after the command's name:

        @command("home", op_level=2)
        def home(call, name: str = "home"): ...

    Its name and description are those of the function where none are said. The words become what
    the parameters are said to be: `int`, `float`, `bool`, `Player` (somebody who is here), or one of
    a `Literal["on", "off"]`; a parameter after `*` gets all the rest as one text. What does not
    fit, and a function that returns False, shows how the command is used.
    """
    if callable(name):
        return Command(name)
    if name is not None and not isinstance(name, str):
        raise TypeError("@command takes the command's name")
    return lambda run: Command(run, name, **more)
