"""Data as the game writes it (SNBT): `{NoAI:1b,Items:[{id:"minecraft:bread",count:3}]}`."""

import re

_blank = re.compile(r"\s*")
_word = re.compile(r"[^\s{}\[\],:;\"']+")
_plain = re.compile(r"[^\"'\\]+")
_whole = re.compile(r"[-+]?\d+[bslBSL]?")
_part = re.compile(r"[-+]?(\d+(\.\d*)?|\.\d+)([eE][-+]?\d+)?[fdFD]?")
_numbers = re.compile(r"\[\s*[BIL]\s*;")
_signs = {"b": "\b", "s": " ", "t": "\t", "n": "\n", "f": "\f", "r": "\r"}
_codes = {"x": 2, "u": 4, "U": 8}


class _Reader:
    def __init__(self, text):
        self.text, self.at = text, 0

    def wrong(self, wanted):
        at = self.at
        raise ValueError(f"snbt: {wanted} belongs at {at}: {self.text[max(0, at - 20):at]}>>>{self.text[at:at + 20]}")

    def next(self):
        self.at = _blank.match(self.text, self.at).end()
        return self.text[self.at : self.at + 1]

    def match(self, what):
        found = what.match(self.text, self.at)
        if found is None:
            return None
        self.at = found.end()
        return found.group()

    def quoted(self):
        quote, out = self.text[self.at], []
        self.at += 1
        while True:
            out.append(self.match(_plain) or "")
            sign = self.text[self.at : self.at + 1]
            if not sign:
                self.wrong(f"a {quote}")
            self.at += 1
            if sign == quote:
                return "".join(out)
            if sign == "\\":
                sign = self.text[self.at : self.at + 1]
                self.at += 1
                if length := _codes.get(sign):
                    code, self.at = self.text[self.at : self.at + length], self.at + length
                    sign = chr(int(code, 16)) if re.fullmatch("[0-9a-fA-F]+", code) and int(code, 16) < 0x110000 else "\ufffd"
                sign = _signs.get(sign, sign)
            out.append(sign)

    def name(self):
        return self.quoted() if self.next() in ('"', "'") else self.match(_word) or self.wrong("a name")

    def members(self, end, one):
        self.at += 1
        while (sign := self.next()) != end:
            one()
            sign = self.next()
            if sign == ",":
                self.at += 1
            elif sign != end:
                self.wrong(f"a , or {end}")
        self.at += 1

    def value(self):
        first = self.next()
        if first == "{":
            out = {}

            def one():
                key = self.name()
                if self.next() != ":":
                    self.wrong("a :")
                self.at += 1
                out[key] = self.value()

            self.members("}", one)
            return out
        if first == "[":
            # `[I;1,2]`: numbers of one kind.
            if numbers := _numbers.match(self.text, self.at):
                self.at = numbers.end() - 1
            several = []
            self.members("]", lambda: several.append(self.value()))
            return several
        if first in ('"', "'") and first:
            return self.quoted()
        said = self.match(_word) or self.wrong("a value")
        if said in ("true", "false"):
            return int(said == "true")
        if _whole.fullmatch(said):
            return int(said.rstrip("bslBSL"))
        return float(said.rstrip("fdFD")) if _part.fullmatch(said) else said


def snbt(text: str):
    """What data of the game says, as Python's own values: dicts, lists, texts and numbers (`true` is 1)."""
    if not isinstance(text, str):
        raise TypeError("snbt takes a text, such as what server.entity_data(...) says")
    reader = _Reader(text)
    value = reader.value()
    if reader.next():
        reader.wrong("nothing more")
    return value


def item_data(item) -> dict:
    """What a plugin keeps on an item: what stands under `custom_data` in its `components`, or an empty dict."""
    components = getattr(item, "components", None)
    own = snbt(components).get("minecraft:custom_data") if components else None
    return own if isinstance(own, dict) else {}
