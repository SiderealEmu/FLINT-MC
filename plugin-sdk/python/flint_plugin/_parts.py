"""Words as the game's `/tellraw` has them, `{"text": "[yes]", "color": "green", "click_event": {...}}`: here they are texts
with `§` codes, and pieces for `server.send_parts` where a click on them does something."""

import json
import re
from collections.abc import Mapping
from typing import NamedTuple

_COLOURS = ["black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple", "gold", "gray", "dark_gray", "blue", "green", "aqua", "red", "light_purple", "yellow", "white"]
_LOOKS = {"bold": "l", "italic": "o", "underlined": "n", "strikethrough": "m", "obfuscated": "k"}
_CLICK, _HOVER = ("click", "clickEvent", "click_event"), ("hover", "hoverEvent", "hover_event")
_FIELDS = {"text", "extra", "color", "colour", *_LOOKS, *_CLICK, *_HOVER, "font", "insertion", "type"}
_DOES = {"run_command": "run_command", "suggest_command": "suggest_command", "open_url": "open_url", "copy_to_clipboard": "copy"}


class _Piece(NamedTuple):
    codes: str
    text: str
    click: object = None
    hover: object = None

    def part(self) -> dict:
        return {"text": self.codes + self.text, **({"click": self.click} if self.click is not None else {}), **({"hover": self.hover} if self.hover is not None else {})}


def is_words(value) -> bool:
    """Whether this is one of them: a text with nothing beside it that they do not have."""
    return isinstance(value, Mapping) and isinstance(value.get("text"), str) and value.keys() <= _FIELDS


def _is_part(value) -> bool:
    return type(value).__name__ == "MessagePart"


def are_words(value) -> bool:
    """One of them, or a list of texts and at least one of them."""
    if isinstance(value, (list, tuple)):
        return any(is_words(one) or _is_part(one) for one in value) and all(isinstance(one, str) or is_words(one) or _is_part(one) for one in value)
    return is_words(value)


def _code_of(colour) -> str:
    """The code of a colour: by its name, or `#eb7010`, which is a code as well."""
    if (name := re.sub("[- ]", "_", str(colour)).lower()) in _COLOURS:
        return f"{_COLOURS.index(name):x}"
    if not _is_any_colour(colour):
        raise TypeError(f"color is {colour!r}, and texts have {', '.join(_COLOURS)} or '#ff8800'")
    return colour.lower()


def _is_any_colour(value) -> bool:
    return re.fullmatch("#[0-9a-fA-F]{6}", str(value)) is not None


def gradient(text: str, *through: str) -> str:
    """A text whose letters go from one colour to the next: `gradient("Welcome", "#ff0000", "#ffff00")`. (A single colour is a
    code: `"§#ff8800Hello"`. Bedrock players see the nearest of the colours they have.)"""
    if not through or not all(map(_is_any_colour, through)):
        raise TypeError(f"gradient goes from one colour to others, such as '#ff8800', and they are {through!r}")
    stops = [bytes.fromhex(colour[1:]) for colour in through]
    step, out = (len(stops) - 1) / max(1, len(text) - 1), []
    for i, letter in enumerate(text):
        at = min(int(i * step), len(stops) - 1)
        to = stops[min(at + 1, len(stops) - 1)]
        mixed = bytes(round(one + (other - one) * (i * step - at)) for one, other in zip(stops[at], to))
        out.append(letter if letter == " " else f"§#{mixed.hex()}{letter}")
    return "".join(out)


def _click_of(value):
    """What a click does, as `send_parts` wants it."""
    if isinstance(value, str):
        return {"run_command": value} if value.startswith("/") else {"open_url": value} if re.match("https?:", value) else value
    if not isinstance(value, Mapping) or not isinstance(value.get("action"), str):
        return value
    action, what = _DOES.get(value["action"]), next((value[name] for name in ("value", "command", "url") if value.get(name) is not None), None)
    if action is None or what is None:
        raise TypeError(f"a click has the action {value['action']!r}, and here one can {', '.join(_DOES)}, with its `value`")
    return {action: str(what)}


def _hover_of(value):
    """What is said while the mouse is on it."""
    if isinstance(value, Mapping) and isinstance(value.get("action"), str):
        if value["action"] != "show_text":
            raise TypeError(f"hover has the action {value['action']!r}, and here it can show_text, with its `value`")
        value = next((value[name] for name in ("value", "contents", "text") if value.get(name) is not None), None)
    return in_codes(value)


def pieces_of(value, above: Mapping = {}) -> list[_Piece]:
    """The pieces they are made of, each with its codes: what is in `extra` is like what it is in, unless it says otherwise."""
    if isinstance(value, str):
        return [_Piece(above.get("codes", ""), value, above.get("click"), above.get("hover"))] if value else []
    if _is_part(value):
        return [_Piece("", value.text, value.click, value.hover)]
    if isinstance(value, (list, tuple)):
        # (All that follows the first of a list is in it.)
        if value and is_words(value[0]):
            return pieces_of({**value[0], "extra": [*(value[0].get("extra") or ()), *value[1:]]}, above)
        return [piece for one in value for piece in pieces_of(one, above)]
    if not is_words(value):
        raise TypeError(f"{json.dumps(value, ensure_ascii=False, default=repr)} is no text: a text, or {{'text': ..., 'color': ..., 'extra': [...]}}")
    style = {**above, **{name: value[name] for name in _LOOKS if isinstance(value.get(name), bool)}}
    if (colour := value.get("color") or value.get("colour")) is not None:
        style["colour"] = _code_of(colour)
    click, hover = (next((value[name] for name in names if value.get(name) is not None), None) for names in (_CLICK, _HOVER))
    if click is not None:
        style["click"] = _click_of(click)
    if hover is not None:
        style["hover"] = _hover_of(hover)
    style["codes"] = "".join(f"§{code}" for code in [style.get("colour"), *(code for name, code in _LOOKS.items() if style.get(name))] if code)
    return [piece for one in (value["text"], *(value.get("extra") or ())) for piece in pieces_of(one, style)]


def in_codes(value):
    """Them as a text with codes; whatever else it is as it is."""
    if not are_words(value):
        return value
    out = last = ""
    for piece in pieces_of(value):
        out += piece.text if piece.codes == last else ("§r" if last else "") + piece.codes + piece.text
        # (A text can have codes of its own.)
        last = "§" if "§" in piece.text else piece.codes
    return out


def clickable(message) -> list[dict] | None:
    """What `send_parts` is given for a message, if a click on it does something or there is more to say of it."""
    if not are_words(message):
        return None
    pieces = pieces_of(message)
    return [piece.part() for piece in pieces] if any(piece.click is not None or piece.hover is not None for piece in pieces) else None


def as_parts(pieces):
    """The same for the pieces that `send_parts` has been given: each is by itself."""
    if is_words(pieces):
        pieces = [pieces]
    if not isinstance(pieces, (list, tuple)):
        return pieces
    return [part for one in pieces for part in ([piece.part() for piece in pieces_of(one)] if is_words(one) else [one])]
