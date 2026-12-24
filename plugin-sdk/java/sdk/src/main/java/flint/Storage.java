package flint;

import java.util.List;

/** The plugin's own small store of texts by their names, which stays when the server stops. */
public final class Storage {
    private Storage() {}

    /** What is kept under a name, or null. */
    public static String get(String key) {
        return Server.storageGet(key);
    }

    public static String get(String key, String otherwise) {
        String kept = get(key);
        return kept == null ? otherwise : kept;
    }

    /** A whole number that is kept under a name; {@code otherwise} if there is none. */
    public static int get(String key, int otherwise) {
        String kept = get(key);
        return kept == null ? otherwise : Integer.parseInt(kept);
    }

    public static void set(String key, String value) {
        Server.storageSet(key, value);
    }

    public static void set(String key, int value) {
        set(key, Integer.toString(value));
    }

    public static void delete(String key) {
        Server.storageDelete(key);
    }

    /** The names there are that begin with this. */
    public static List<String> keys(String prefix) {
        return Server.storageKeys(prefix);
    }
}
