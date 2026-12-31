package flint;

import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;
import java.util.function.Consumer;

/** Questions whose answers come in a later event. */
final class Waiting {
    static final int FORMS = 0, WEB = 1, PLACES = 2, JOBS = 3;

    private record Asked(Consumer<Object> then, int player) {}

    private static final Map<Long, Asked> WAITING = new HashMap<>();

    private Waiting() {}

    private static long key(int kind, int number) {
        return (long) kind << 32 | number & 0xFFFFFFFFL;
    }

    @SuppressWarnings("unchecked")
    static <T> void on(int kind, int number, int player, Consumer<T> then) {
        WAITING.put(key(kind, number), new Asked((Consumer<Object>) then, player));
    }

    /** Hands an answer on. False: nobody here waits for that one. */
    static boolean arrived(int kind, int number, Object answer) {
        Asked asked = WAITING.remove(key(kind, number));
        if (asked == null) return false;
        asked.then.accept(answer);
        return true;
    }

    /** Whoever left answers no more. */
    static void gone(int player) {
        for (Iterator<Asked> all = WAITING.values().iterator(); all.hasNext(); ) {
            if (all.next().player == player) all.remove();
        }
    }
}
