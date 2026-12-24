package flint.tools;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Reads JSON: as maps, lists, texts, {@link Double}s, booleans and null. */
final class Json {
    private final String text;
    private int at;

    private Json(String text) {
        this.text = text;
    }

    static Object read(String text) {
        return new Json(text).value();
    }

    private char peek() {
        while (Character.isWhitespace(text.charAt(at))) at++;
        return text.charAt(at);
    }

    private boolean given(char c) {
        if (peek() != c) return false;
        at++;
        return true;
    }

    private Object value() {
        switch (peek()) {
            case '{' -> {
                Map<String, Object> out = new LinkedHashMap<>();
                at++;
                while (!given('}')) {
                    String key = string();
                    if (!given(':')) throw new IllegalStateException("JSON: a colon is missing after " + key);
                    out.put(key, value());
                    given(',');
                }
                return out;
            }
            case '[' -> {
                List<Object> out = new ArrayList<>();
                at++;
                while (!given(']')) {
                    out.add(value());
                    given(',');
                }
                return out;
            }
            case '"' -> {
                return string();
            }
            default -> {
                int from = at;
                while (at < text.length() && "+-.".indexOf(text.charAt(at)) >= 0 || at < text.length() && Character.isLetterOrDigit(text.charAt(at))) at++;
                String word = text.substring(from, at);
                return switch (word) {
                    case "true" -> true;
                    case "false" -> false;
                    case "null" -> null;
                    default -> Double.valueOf(word);
                };
            }
        }
    }

    private String string() {
        peek();
        StringBuilder out = new StringBuilder();
        for (at++; text.charAt(at) != '"'; at++) {
            char c = text.charAt(at);
            if (c == '\\') {
                c = text.charAt(++at);
                switch (c) {
                    case 'n' -> c = '\n';
                    case 't' -> c = '\t';
                    case 'u' -> {
                        c = (char) Integer.parseInt(text.substring(at + 1, at + 5), 16);
                        at += 4;
                    }
                    default -> {}
                }
            }
            out.append(c);
        }
        at++;
        return out.toString();
    }
}
