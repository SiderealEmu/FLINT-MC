"""Reads the plugin API (`plugin-sdk/wit/flint.wit`): its types, functions and events with their
comments. Only what that file uses of the WIT language is known here."""

from __future__ import annotations

import keyword
import re
from collections.abc import Callable
from dataclasses import dataclass, field


def snake(name: str) -> str:
    """`block-pos` as Python names it: `block_pos`. A word that Python keeps for itself gets a `_`."""
    name = name.replace("-", "_")
    return f"{name}_" if keyword.iskeyword(name) else name


def pascal(name: str) -> str:
    """`block-pos` as a type is named: `BlockPos`."""
    return "".join(word[:1].upper() + word[1:] for word in name.split("-"))


def capitals(name: str) -> str:
    """`main-hand` as a case with nothing in it is named: `MAIN_HAND`."""
    return name.replace("-", "_").upper()


@dataclass(frozen=True)
class Type:
    """`string`, `bool`, `u8` and so on; `list` and `option` of one, `tuple` of several; `result`
    of two, either of which can be None; or `named`."""

    kind: str
    name: str = ""
    of: tuple[Type | None, ...] = ()


@dataclass
class Member:
    """A field of a record, a case of a variant or an enum, or a flag."""

    name: str
    doc: list[str]
    type: Type | None = None


@dataclass
class Named:
    kind: str  # record, variant, enum, flags or alias
    name: str
    doc: list[str]
    members: list[Member] = field(default_factory=list)
    type: Type | None = None


@dataclass
class Function:
    name: str
    doc: list[str]
    params: list[Member]
    result: Type | None
    was: list[str] = field(default_factory=list)  # what it was called before

    @property
    def fails(self) -> bool:
        """Whether it can fail with an error of the API's own, which says of what kind it is."""
        return self.result is not None and self.result.kind == "result" and self.result.of[1] == Type("named", "error")


class Api:
    def __init__(self) -> None:
        self.version = ""
        self.types: dict[str, Named] = {}
        self.functions: list[Function] = []
        self.events: list[Function] = []

    def known(self, type: Type) -> Named:
        return self.types[type.name]

    def real(self, type: Type | None) -> Type | None:
        """The type itself, where it is only another name for one."""
        while type and type.kind == "named" and self.known(type).kind == "alias":
            type = self.known(type).type
        return type


SIMPLE = re.compile(r"[us](8|16|32|64)|f32|f64|bool|char|string")
TOKENS = re.compile(r"//([^\n]*)|->|%?[A-Za-z_][\w-]*|\d[\w.]*|\S")


class _Reader:
    def __init__(self, text: str) -> None:
        self.tokens = list(TOKENS.finditer(text.replace("\r\n", "\n")))
        self.at = 0
        self.doc: list[str] = []

    def peek(self) -> str:
        """The next token that is no comment; the `///` lines before it are kept in `doc`."""
        while self.at < len(self.tokens):
            comment = self.tokens[self.at][1]
            if comment is None:
                return self.tokens[self.at][0]
            if comment.startswith("/"):
                self.doc.append(comment[1:].removeprefix(" "))
            else:
                self.doc = []
            self.at += 1
        return ""

    def next(self) -> str:
        token = self.peek()
        self.at += 1
        return token

    def take(self) -> list[str]:
        lines, self.doc = self.doc, []
        return lines

    def expect(self, what: str) -> None:
        if (got := self.next()) != what:
            line = self.tokens[self.at - 1].string.count("\n", 0, self.tokens[self.at - 1].start()) + 1
            raise ValueError(f'flint.wit, line {line}: "{what}" expected, not "{got}"')

    def given(self, what: str) -> bool:
        if self.peek() != what:
            return False
        self.at += 1
        return True

    def name(self) -> str:
        return self.next().removeprefix("%")

    def type(self) -> Type | None:
        word = self.name()
        if word == "_":
            return None
        if not self.given("<"):
            return Type(word) if SIMPLE.fullmatch(word) else Type("named", word)
        of = []
        while not self.given(">"):
            of.append(self.type())
            self.given(",")
        return Type(word, of=(*of, None)[:2] if word == "result" else tuple(of))

    def signature(self, name: str, doc: list[str]) -> Function:
        """`(a: x, b: y) -> z`"""
        self.expect("(")
        params = []
        while not self.given(")"):
            param = self.name()
            self.expect(":")
            params.append(Member(param, [], self.type()))
            self.given(",")
        # (What it was called before is no part of what is said about it.)
        was = [line.removeprefix("@was: ") for line in doc if line.startswith("@was: ")]
        return Function(name, [line for line in doc if not line.startswith("@was: ")], params, self.type() if self.given("->") else None, was)

    def members(self, kind: str) -> list[Member]:
        """What stands between `{` and `}`, one after another."""
        out = []
        self.expect("{")
        while self.peek() != "}":
            member = Member(doc=self.take(), name=self.name())
            if kind == "record":
                self.expect(":")
                member.type = self.type()
            elif kind == "variant" and self.given("("):
                member.type = self.type()
                self.expect(")")
            out.append(member)
            self.take()
            self.given(",")
        self.expect("}")
        return out

    def interface(self, api: Api, functions: list[Function]) -> None:
        self.expect("{")
        while self.peek() != "}":
            doc = self.take()
            word = self.name()
            if word == "use":
                # (Every type is known by its name everywhere; only another name for one is news.)
                last = ""
                while (word := self.next()) != ";":
                    if word == "as":
                        name = self.peek()
                        api.types[name] = Named("alias", name, [], type=Type("named", last))
                    last = word
            elif word in ("record", "variant", "enum", "flags"):
                name = self.name()
                api.types[name] = Named(word, name, doc, self.members(word))
            elif word == "type":
                name = self.name()
                self.expect("=")
                api.types[name] = Named("alias", name, doc, type=self.type())
                self.expect(";")
            else:
                self.expect(":")
                self.expect("func")
                functions.append(self.signature(word, doc))
                self.expect(";")
            self.take()
        self.expect("}")
        self.take()


def read_wit(text: str) -> Api:
    api, read = Api(), _Reader(text)
    read.expect("package")
    words = []
    while (word := read.next()) != ";":
        words.append(word)
    api.version = "".join(words).split("@")[1]
    while read.peek():
        read.take()
        word, name = read.next(), read.name()
        if word == "world":
            break
        if word != "interface":
            raise ValueError(f'flint.wit: "{word}" is not known here')
        read.interface(api, {"server": api.functions, "events": api.events}.get(name, []))
    return api


def wit_of(text: str, kept: Callable[[str], bool]) -> str:
    """The same file without the calls whose names `kept` does not take. What a plugin asks the server for
    is told to the server's owner by the calls that its file names."""
    text = text.replace("\r\n", "\n")
    start = text.index("\ninterface server {")
    end = text.index("\n}\n", start) + 1
    calls = re.sub(r"(?:^ +//[^\n]*\n)*^ +%?([\w-]+): func\([^;]*;[^\n]*\n", lambda call: call[0] if kept(call[1]) else "", text[start:end], flags=re.M)
    return text[:start] + calls + text[end:]
