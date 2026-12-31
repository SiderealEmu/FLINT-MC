"""Item menus whose clicks somebody waits for."""

from collections import deque
from collections.abc import Mapping
from typing import NamedTuple

from . import _convert, on, server
from ._loop import call, loop
from .types import EntityId, ItemMenu, MenuClick, Player


class SlotClick(NamedTuple):
    """A click on a slot of an item menu."""

    slot: int
    """Counted from 0 at the top left."""
    click: MenuClick


# Those on players' screens, by their numbers, and the last one that each player was shown.
_shown, _newest = {}, {}

# What is told of a click and of the end of a menu: a function names of it what it wants.
_TOLD = {"on_click": ["player", "slot", "click", "item", "menu"], "on_close": ["player", "items", "menu"]}


def _doing(run, name: str):
    found = on._fitted(run, _TOLD[name]) if callable(run) else None
    if found is None:
        raise TypeError(f"open_menu: {name} has to be a function that takes some of {', '.join(_TOLD[name])}")
    return found


def _plain(slot: int, one, does: dict):
    """An item of a menu without its `on_click`, which goes into `does`."""
    if not isinstance(one, Mapping):
        return one
    if "on_click" in one:
        does[slot] = _doing(one["on_click"], "on_click")
    one = {key: value for key, value in one.items() if key != "on_click"}
    return {**one, "item": _plain(slot, one["item"], does)} if "item" in one else one


def _shows(menu, does: dict):
    """What a menu shows, without what is to be done when somebody clicks it: that goes into `does`, by slot, and for all others by name."""
    if not isinstance(menu, Mapping):
        return menu
    does |= {name: _doing(menu[name], name) for name in _TOLD if menu.get(name) is not None}
    menu = {key: value for key, value in menu.items() if key not in _TOLD}

    plain = lambda slot, one: _plain(slot, one, does)
    items = menu.get("items")
    if isinstance(items, Mapping) and "item" not in items:
        menu["items"] = {slot: plain(slot, one) for slot, one in items.items()}
    elif isinstance(items, (list, tuple, Mapping)):
        items = [items] if isinstance(items, Mapping) else items
        menu["items"] = [plain(one.get("slot", i), one) if isinstance(one, Mapping) else one for i, one in enumerate(items)]
    return menu


class OpenMenu:
    """An item menu on a player's screen: see `open_menu`."""

    def __init__(self, player, menu):
        self._does = {}
        menu = _convert.convert("ItemMenu", _shows(menu, self._does), "open_menu: menu")
        self.number: int = server.show_menu(player, menu)
        """What `on.menu_take` and `on.menu_change` know it by."""
        self._player = getattr(player, "id", player)
        self._items = {one.slot: _convert.in_full(one.item) for one in menu.items}
        self._clicks, self._left, self._news = deque(), None, None
        _shown[self.number] = _newest[self._player] = self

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

    def _is_there(self) -> bool:
        # (The server changes the menu that is on the screen, which may be another one by now.)
        return self._left is None and _newest.get(self._player) is self

    def set_item(self, slot: int, item=None, **more) -> None:
        """Puts something else into a slot, with what a click on it does (`on_click`), or empties it. The menu stays open.
        Once it is gone, nothing happens."""
        if not self._is_there():
            return
        does = {}
        if item is not None:
            # (`shop.set_item(4, lot.item, lore="Sold", on_click=buy)`)
            item = _convert.with_more(item, more) if more else item
            item = _convert.convert("ItemStack", _plain(slot, item, does), "set_item: item")
        server.set_menu_item(self._player, slot, item)
        self._does.pop(slot, None)
        self._does |= does
        self._items.pop(slot, None)
        if item is not None:
            self._items[slot] = _convert.in_full(item)

    def set_title(self, title: str, pictures=()) -> None:
        """Another title, for the next page: `server.set_menu_title` has the rest."""
        if self._is_there():
            server.set_menu_title(self._player, title, list(pictures))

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


def open_menu(player, menu=None, *more, **menu_of) -> OpenMenu:
    """Shows an item menu (an `ItemMenu`, or what is in one: `open_menu(player, title="Shop", items=["bread", "apple"])`,
    `open_menu(player, "Shop", ["bread", "apple"])`), whose clicks can be waited for:

        async for click in open_menu(player, shop):
            if click.slot == 11: ...

    What is given as `on_click` does what a click does, `items={11: {"id": "bread", "on_click": sell}}` for one item and
    `on_click=sell` for all others: `def sell(player, slot, item)` names what it wants of `player`, `slot`, `click`, `item`
    and `menu`. `on_close` hears of the end of the menu: `player`, `items`, `menu`.
    """
    if isinstance(menu, str):
        # (What else there is says by what it is what it is for.)
        beside = {"on_click" if callable(one) else "rows" if isinstance(one, int) else "items": one for one in more}
        menu, menu_of = None, {"title": menu, **beside, **menu_of}
    elif menu is not None and menu_of:
        menu, menu_of = None, {**(menu if isinstance(menu, Mapping) else vars(menu)), **menu_of}
    return OpenMenu(player, menu_of if menu is None else menu)


Player.open_menu = EntityId.open_menu = open_menu


def clicked(player, number: int, slot: int, click) -> bool:
    menu = _shown.get(number)
    if menu and (run := menu._does.get(slot) or menu._does.get("on_click")):
        call(f"the click on slot {slot}", run, player, slot, click, menu._items.get(slot), menu)
    elif menu:
        menu._clicks.append(SlotClick(slot, click))
        menu._told()
    return menu is not None


def closed(player, number: int, items: list) -> bool:
    menu = _shown.pop(number, None)
    if menu:
        menu._left = items
        if _newest.get(menu._player) is menu:
            del _newest[menu._player]
        menu._told()
        if run := menu._does.get("on_close"):
            call("the end of a menu", run, player, items, menu)
    return menu is not None
