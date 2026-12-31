package flint;

import java.util.HashMap;
import java.util.Map;

/**
 * Words in braces that stand for something: {@code Hello {player}, you have {bank.balance}!}
 *
 * <p>Fill in only what an owner or a plugin wrote, never what a player typed: a player could ask about
 * others that way.
 */
public final class Words {
    /** What a word stands for. */
    @FunctionalInterface
    public interface Says {
        /**
         * What to put there, or null for nothing. {@code detail} is what stood behind a colon
         * ({@code {bank.richest:3}}), and mostly empty; {@code about} is the player the text is about, or null.
         */
        String say(String detail, Player about);
    }

    private static final Map<String, Says> OWN = new HashMap<>();

    private Words() {}

    /**
     * Adds a word that every plugin and the server's owner can write into their texts. Its name is the plugin's id, a dot,
     * and a name; the description is for owners who look for words.
     */
    public static void add(String name, String description, Says says) {
        Server.registerWord(new WordSpec(name, description));
        OWN.put(name, says);
    }

    /**
     * A text whose letters go from one colour to the next, each a number such as {@code 0xff8800}:
     * {@code Words.gradient("Welcome", 0xff0000, 0xffff00)}. (A single colour is a code: {@code "§#ff8800Hello"}.
     * Bedrock players see the nearest of the colours they have.)
     */
    public static String gradient(String text, int... colours) {
        int[] letters = text.codePoints().toArray();
        if (colours.length == 0) return text;
        double step = (colours.length - 1) / (double) Math.max(1, letters.length - 1);
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < letters.length; i++) {
            if (letters[i] != ' ') {
                int at = Math.min((int) (i * step), colours.length - 1), from = colours[at], to = colours[Math.min(at + 1, colours.length - 1)];
                out.append("§#");
                for (int shift = 20; shift >= 0; shift -= 4) out.append(Character.forDigit(mixed(from, to, i * step - at) >> shift & 15, 16));
            }
            out.appendCodePoint(letters[i]);
        }
        return out.toString();
    }

    private static int mixed(int from, int to, double part) {
        int out = 0;
        for (int shift = 16; shift >= 0; shift -= 8) {
            int a = from >> shift & 255, b = to >> shift & 255;
            out |= (int) Math.round(a + (b - a) * part) << shift;
        }
        return out;
    }

    static String said(String word, String detail, Player about) {
        Says says = OWN.get(word);
        return says == null ? null : says.say(detail, about);
    }

    /** Fills in the words of a text: the game's, other plugins' and this one's own. Those nobody knows stay as they are. */
    public static String fillIn(String text, Player about) {
        StringBuilder out = new StringBuilder();
        int done = 0;
        for (int from = text.indexOf('{'); from >= 0; from = text.indexOf('{', from + 1)) {
            int end = text.indexOf('}', from), next = text.indexOf('{', from + 1);
            if (end < 0) break;
            // (The last brace before the end is where a word may begin.)
            if (next >= 0 && next < end) continue;
            String inside = text.substring(from + 1, end), otherwise = "", detail = "";
            int bar = inside.indexOf('|');
            if (bar >= 0) {
                otherwise = inside.substring(bar + 1);
                inside = inside.substring(0, bar);
            }
            int colon = inside.indexOf(':');
            if (colon >= 0) {
                detail = inside.substring(colon + 1);
                inside = inside.substring(0, colon);
            }
            if (!OWN.containsKey(inside)) continue;
            String said = said(inside, detail, about);
            out.append(others(text.substring(done, from), about)).append(said == null ? otherwise : said);
            done = end + 1;
        }
        return out.append(others(text.substring(done), about)).toString();
    }

    private static String others(String text, Player about) {
        return text.indexOf('{') < 0 ? text : Server.fillIn(text, about == null ? null : (Integer) about.id());
    }
}
