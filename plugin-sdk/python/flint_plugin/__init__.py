"""Write plugins for the Flint Minecraft server in Python.

    from flint_plugin import command, on, server

    @on.join
    def welcome(player):
        server.send_message(player, f"§eWelcome, {player.name}!")

    @command("hello")
    def hello(call):
        call.reply("§aHello!")
"""

from pathlib import Path as _Path
from typing import Annotated, Literal

from . import on, server
from . import types as _types
from ._about import about, content
from ._area import Area
from ._building import building_parts
from ._commands import Command, CommandCall, Duration, Refuse, command
from ._convert import dimension_id
from ._data import item_data, snbt
from ._jobs import JobError, Work, job, progress
from ._keep import Database, Storage, db, storage
from ._land import Dice, LandChunk, Noise, land
from ._lines import Response, TcpLine, WebSocket, fetch, tcp, websocket
from ._menus import OpenMenu, SlotClick, open_menu
from ._parts import gradient
from ._settings import Settings, settings
from ._standing import hologram, npc
from ._time import Later, after, ask, every, find_place, sleep, when_loaded
from ._words import fill_in, word
from .server import ServerError
from .types import *


def file(name: str) -> bytes:
    """A file in the plugin's folder, such as a picture. It is read when the plugin is built, and is in it from then on."""
    from ._about import folder

    return _Path(folder(), name).read_bytes()


__all__ = [
    "about", "after", "Annotated", "Area", "ask", "building_parts", "Command", "command", "CommandCall", "content", "Database", "db", "Dice",
    "dimension_id", "Duration", "every", "fetch", "file", "fill_in", "find_place", "gradient", "hologram", "item_data", "job", "JobError", "land", "LandChunk", "Later", "Literal", "Noise", "npc", "on",
    "open_menu", "OpenMenu", "progress", "Refuse", "Response", "server", "ServerError", "Settings", "settings", "sleep", "SlotClick", "snbt",
    "Storage", "storage", "tcp", "TcpLine", "WebSocket", "websocket", "when_loaded", "word", "Work",
]
__all__ += _types.__all__
