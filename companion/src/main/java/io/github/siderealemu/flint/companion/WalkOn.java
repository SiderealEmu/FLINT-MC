package io.github.siderealemu.flint.companion;

/** Whether the player walks on into another dimension, with no loading screen on the way. */
public final class WalkOn {
    private static boolean on;

    private WalkOn() {
    }

    /** The server says so just before the respawn packet that brings the other dimension. */
    static void take() {
        on = true;
    }

    /** Whether to leave out the loading screen that would come now. It holds for that one. */
    public static boolean now() {
        boolean now = on;
        on = false;
        return now;
    }

    public static void forget() {
        on = false;
    }
}
