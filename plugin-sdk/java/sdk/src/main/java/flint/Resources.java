package flint;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/** The files in the project's {@code src/main/resources}, which are inside the plugin. */
public final class Resources {
    private Resources() {}

    /** A file, such as {@code "ruby.png"} or {@code "sounds/ping.ogg"}. */
    public static byte[] bytes(String name) {
        try (InputStream in = Resources.class.getClassLoader().getResourceAsStream(name)) {
            if (in == null) throw new IllegalArgumentException("there is no file " + name + " in src/main/resources");
            return in.readAllBytes();
        } catch (IOException e) {
            throw new IllegalStateException(name + " cannot be read", e);
        }
    }

    public static String text(String name) {
        return new String(bytes(name), StandardCharsets.UTF_8);
    }
}
