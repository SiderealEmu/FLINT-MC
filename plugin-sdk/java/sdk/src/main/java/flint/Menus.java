package flint;

import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** Item menus whose clicks go to a function. */
public final class Menus {
    private static final Map<Integer, OpenMenu> SHOWN = new HashMap<>();

    private Menus() {}

    /** Shows a player an item menu: {@code OpenMenu shop = Menus.open(player, menu); shop.onClick(click -> ...);} */
    public static OpenMenu open(HasId player, ItemMenu menu) {
        OpenMenu open = new OpenMenu(player, Server.showMenu(player, menu));
        SHOWN.put(open.number(), open);
        return open;
    }

    static Outcome clicked(int menu, int slot, MenuClick click) {
        OpenMenu open = SHOWN.get(menu);
        if (open == null) return null;
        open.clicked(new SlotClick(slot, click));
        return Outcome.ALLOW;
    }

    static Outcome closed(int menu, List<MenuItem> items) {
        OpenMenu open = SHOWN.remove(menu);
        if (open == null) return null;
        open.closed(items);
        return Outcome.ALLOW;
    }
}
