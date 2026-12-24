package flint;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Supplier;

/**
 * The plugin's own SQLite database. Values take the place of the question marks:
 * {@code Db.execute("INSERT INTO homes VALUES (?, ?)", player.uuid(), "home")}. They can be texts, numbers, booleans,
 * bytes or null.
 */
public final class Db {
    private Db() {}

    /** Changes something. Returns how many rows it changed. */
    public static long execute(String sql, Object... values) {
        return Server.dbExecute(sql, all(values));
    }

    public static DbRows query(String sql, Object... values) {
        return Server.dbQuery(sql, all(values));
    }

    /** Several statements without values, such as those that make the tables. */
    public static void batch(String sql) {
        Server.dbBatch(sql);
    }

    /** The number SQLite gave the row that was inserted last. */
    public static long lastInsertId() {
        return Server.dbLastInsertId();
    }

    /** All or nothing: if {@code work} throws something, nothing of what it did to the database stays. */
    public static <T> T transaction(Supplier<T> work) {
        batch("BEGIN");
        boolean done = false;
        try {
            T made = work.get();
            batch("COMMIT");
            done = true;
            return made;
        } finally {
            if (!done) batch("ROLLBACK");
        }
    }

    private static List<DbValue> all(Object[] values) {
        List<DbValue> out = new ArrayList<>(values.length);
        for (Object value : values) out.add(value(value));
        return out;
    }

    private static DbValue value(Object of) {
        if (of == null) return DbValue.NULL;
        if (of instanceof DbValue value) return value;
        if (of instanceof String text) return DbValue.text(text);
        if (of instanceof byte[] bytes) return DbValue.blob(bytes);
        if (of instanceof Boolean yes) return DbValue.integer(yes ? 1 : 0);
        if (of instanceof Double || of instanceof Float) return DbValue.real(((Number) of).doubleValue());
        if (of instanceof Number number) return DbValue.integer(number.longValue());
        throw new IllegalArgumentException("the database takes texts, numbers, booleans, bytes and null, not " + of.getClass().getName());
    }
}
