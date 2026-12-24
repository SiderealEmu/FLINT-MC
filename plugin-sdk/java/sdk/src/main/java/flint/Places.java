package flint;

import java.util.function.Consumer;

/** Looking for the nearest village, biome and the like. */
public final class Places {
    private Places() {}

    /** Looks for the nearest place of a kind, as {@code /locate} does. {@code then} gets what was found. */
    public static void find(BlockPos near, PlaceKind kind, String what, Consumer<FoundPlace> then) {
        Waiting.on(Waiting.PLACES, Server.findPlace(near, kind, what), 0, then);
    }
}
