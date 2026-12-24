package flint;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * What the server's owner can set about the plugin. {@link Plugin#info} says which there are, and whoever needs one asks for it
 * whenever it matters, as what the owner changes counts at once:
 *
 * <pre>{@code
 * public PluginInfo info() {
 *     return super.info().withSettings(
 *         Settings.toggle("welcome", true, "Greet players who join."),
 *         Settings.whole("homes.most", 3, 1, 20, "How many homes a player may have."));
 * }
 *
 * if (Settings.toggle("welcome")) ...
 * }</pre>
 *
 * <p>{@code homes.most} is {@code most} in the table {@code [homes]} of the file. Flint writes
 * {@code plugins/<id>/config.toml}, checks what is put there, and lets operators change it in the game
 * ({@code /plugins settings <id>}); {@link Events#onSettingsChange} tells of it. The settings are there everywhere but in
 * {@code info()} and the constructor, also in {@code content()}, in jobs and where land is made.
 */
public final class Settings {
    private Settings() {}

    // ----- which there are -----

    private static Setting setting(String name, SettingTakes takes, String about) {
        return new Setting(name, takes).withAbout(about);
    }

    /** On or off. */
    public static Setting toggle(String name, boolean initial, String about) {
        return setting(name, SettingTakes.toggle(initial), about);
    }

    /** A number without a point. */
    public static Setting whole(String name, long initial, String about) {
        return setting(name, SettingTakes.whole(new WholeSetting(initial)), about);
    }

    /** A number without a point, from {@code least} to {@code most}. */
    public static Setting whole(String name, long initial, long least, long most, String about) {
        return setting(name, SettingTakes.whole(new WholeSetting(initial).withLeast(least).withMost(most)), about);
    }

    /** Any number. */
    public static Setting number(String name, double initial, String about) {
        return setting(name, SettingTakes.number(new NumberSetting(initial)), about);
    }

    /** A number from {@code least} to {@code most}. */
    public static Setting number(String name, double initial, double least, double most, String about) {
        return setting(name, SettingTakes.number(new NumberSetting(initial).withLeast(least).withMost(most)), about);
    }

    public static Setting text(String name, String initial, String about) {
        return setting(name, SettingTakes.text(initial), about);
    }

    /** A password, a token: a text that neither the game nor the log shows. It is empty at first. */
    public static Setting secret(String name, String about) {
        return text(name, "", about).withSecret(true);
    }

    /** One of these words, the first unless the owner says another. It is read as a {@link #text(String) text}. */
    public static Setting choice(String name, String about, String... options) {
        return setting(name, SettingTakes.choice(new ChoiceSetting(options[0]).withOptions(options)), about);
    }

    /** {@code "30s"}, {@code "10m"}, {@code "1h 30m"} or {@code "7d"}. It is read as ticks, 20 a second. */
    public static Setting time(String name, String initial, String about) {
        return setting(name, SettingTakes.time(ticks(name, initial)), about);
    }

    /** A list of texts. */
    public static Setting texts(String name, List<String> initial, String about) {
        return setting(name, SettingTakes.texts(initial), about);
    }

    /** Names with a number each, such as prices of items. */
    public static Setting numbers(String name, Map<String, Double> initial, String about) {
        return setting(name, SettingTakes.numbers(pairs(initial)), about);
    }

    /** Names with a text each, such as servers and their addresses. */
    public static Setting words(String name, Map<String, String> initial, String about) {
        return setting(name, SettingTakes.words(pairs(initial)), about);
    }

    // ----- what they are now -----

    private static <T> T held(String name, T value, String kind) {
        if (value == null) throw new IllegalArgumentException("the setting " + name + " is no " + kind);
        return value;
    }

    private static SettingValue get(String name) {
        SettingValue value = Server.getSetting(name);
        if (value == null) throw new IllegalArgumentException("info() names no setting " + name);
        return value;
    }

    public static boolean toggle(String name) {
        return held(name, get(name).toggle(), "toggle");
    }

    public static int whole(String name) {
        return Math.toIntExact(held(name, get(name).whole(), "whole number"));
    }

    public static double number(String name) {
        return held(name, get(name).number(), "number");
    }

    /** A text, a secret or the word that was chosen. */
    public static String text(String name) {
        return held(name, get(name).text(), "text");
    }

    /** A time in ticks. */
    public static int time(String name) {
        return held(name, get(name).time(), "time");
    }

    public static List<String> texts(String name) {
        return held(name, get(name).texts(), "list of texts");
    }

    public static Map<String, Double> numbers(String name) {
        return map(held(name, get(name).numbers(), "table of numbers"));
    }

    public static Map<String, String> words(String name) {
        return map(held(name, get(name).words(), "table of texts"));
    }

    // ----- changing them, in the owner's file, too -----

    /** Changes one: {@code Settings.set("prices", SettingValue.numbers(...))}. It is an error if it cannot be that. */
    public static void set(String name, SettingValue value) {
        Server.setSetting(name, value);
    }

    public static void set(String name, boolean value) {
        set(name, SettingValue.toggle(value));
    }

    public static void set(String name, long value) {
        set(name, SettingValue.whole(value));
    }

    public static void set(String name, double value) {
        set(name, SettingValue.number(value));
    }

    public static void set(String name, String value) {
        set(name, SettingValue.text(value));
    }

    public static void set(String name, List<String> value) {
        set(name, SettingValue.texts(value));
    }

    public static void setTime(String name, int ticks) {
        set(name, SettingValue.time(ticks));
    }

    public static void setNumbers(String name, Map<String, Double> value) {
        set(name, SettingValue.numbers(pairs(value)));
    }

    public static void setWords(String name, Map<String, String> value) {
        set(name, SettingValue.words(pairs(value)));
    }

    // ----- inside -----

    private static <T> List<Pair<String, T>> pairs(Map<String, T> map) {
        List<Pair<String, T>> all = new ArrayList<>();
        map.forEach((name, value) -> all.add(new Pair<>(name, value)));
        return all;
    }

    /** (In the order of the owner's file.) */
    private static <T> Map<String, T> map(List<Pair<String, T>> all) {
        Map<String, T> map = new LinkedHashMap<>();
        all.forEach(entry -> map.put(entry.first(), entry.second()));
        return map;
    }

    private static int ticks(String name, String time) {
        double ticks = 0;
        int at = 0;
        String text = time.replace(" ", "");
        while (at < text.length()) {
            int from = at;
            while (at < text.length() && (Character.isDigit(text.charAt(at)) || text.charAt(at) == '.')) at++;
            int unit = at < text.length() ? "tsmhdw".indexOf(text.charAt(at)) : -1;
            if (unit < 0 || from == at) throw wrongTime(name, time);
            int[] longs = {1, 20, 1200, 72_000, 1_728_000, 12_096_000};
            ticks += Double.parseDouble(text.substring(from, at)) * longs[unit];
            at++;
        }
        if (text.isEmpty()) throw wrongTime(name, time);
        return (int) Math.round(ticks);
    }

    private static IllegalArgumentException wrongTime(String name, String time) {
        return new IllegalArgumentException("the setting " + name + " is \"" + time + "\", not a time such as 30s, 10m or 1h 30m");
    }
}
