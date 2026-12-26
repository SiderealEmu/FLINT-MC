package flint;

import java.util.List;
import java.util.function.Consumer;

/** An item menu on a player's screen ({@link Menus#open}). */
public final class OpenMenu {
    private final HasId player;
    private final int number;
    private Consumer<SlotClick> click = one -> {};
    private Consumer<List<MenuItem>> close = items -> {};
    private List<MenuItem> left;

    OpenMenu(HasId player, int number) {
        this.player = player;
        this.number = number;
    }

    /** What {@code onMenuTake} and {@code onMenuChange} know it by. */
    public int number() {
        return number;
    }

    /** What a click does. */
    public OpenMenu onClick(Consumer<SlotClick> then) {
        click = then;
        return this;
    }

    /**
     * What is to be done when it is gone from the screen: they closed it or left, another took its place, or {@link #close}.
     * It gets what was in the open slots.
     */
    public OpenMenu onClose(Consumer<List<MenuItem>> then) {
        close = then;
        return this;
    }

    /** What is in its open slots, or was as it went from the screen. */
    public List<MenuItem> items() {
        return left == null ? Server.menuItems(player) : left;
    }

    /** Takes it from the screen. */
    public void close() {
        if (left == null) Server.closeMenu(player);
    }

    void clicked(SlotClick one) {
        click.accept(one);
    }

    void closed(List<MenuItem> items) {
        left = items;
        close.accept(items);
    }
}
