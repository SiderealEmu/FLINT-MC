"""Item menus whose clicks somebody waits for."""

from collections import deque
from typing import NamedTuple

from . import server
from ._loop import loop
from .types import MenuClick, Player


class SlotClick(NamedTuple):
    """A click on a slot of an item menu."""

    slot: int
    """Counted from 0 at the top left."""
    click: MenuClick


# Those on players' screens, by their numbers.
_shown = {}


class OpenMenu:
    """An item menu on a player's screen: see `open_menu`."""

    def __init__(self, player, menu):
        self.number: int = server.show_menu(player, menu)
        """What `on.menu_take` and `on.menu_change` know it by."""
        self._player = getattr(player, "id", player)
        self._clicks, self._left, self._news = deque(), None, None
        _shown[self.number] = self

    @property
    def items(self) -> list:
        """What is in its open slots, or was as it went from the screen."""
        return server.menu_items(self._player) if self._left is None else self._left

    async def click(self) -> SlotClick | None:
        """The next click. None: the menu is gone from the screen, because they closed it or left, another took
        its place, or of `close()`. Clicks that nobody waits for yet are kept."""
        while not self._clicks and self._left is None:
            self._news = self._news or loop.create_future()
            await self._news
        return self._clicks.popleft() if self._clicks else None

    def close(self) -> None:
        """Takes it from the screen."""
        if self._left is None:
            server.close_menu(self._player)

    async def __aiter__(self):
        while (click := await self.click()) is not None:
            yield click

    def _told(self):
        news, self._news = self._news, None
        if news and not news.done():
            news.set_result(None)


def open_menu(player, menu=None, **menu_of) -> OpenMenu:
    """Shows an item menu (an `ItemMenu`, or what is in one: `open_menu(player, title="Shop", items=["bread", "apple"])`),
    whose clicks can be waited for:

        async for click in open_menu(player, shop):
            if click.slot == 11: ...
    """
    return OpenMenu(player, menu_of if menu is None else menu)


Player.open_menu = open_menu


def clicked(number: int, slot: int, click) -> bool:
    menu = _shown.get(number)
    if menu:
        menu._clicks.append(SlotClick(slot, click))
        menu._told()
    return menu is not None


def closed(number: int, items: list) -> bool:
    menu = _shown.pop(number, None)
    if menu:
        menu._left = items
        menu._told()
    return menu is not None
