package flint;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

/**
 * Files in the plugin's folder on the server ({@code plugins/<id>}), which owners can look at and change.
 *
 * <p>{@code java.io.File} and its streams, readers and writers work there as well. The plugin sees no other folder.
 */
public final class Files {
    private Files() {}

    public static boolean exists(String name) {
        return new File(name).exists();
    }

    /** What is in a file, or null if there is none of this name. */
    public static byte[] bytes(String name) {
        if (!exists(name)) return null;
        try (FileInputStream in = new FileInputStream(name)) {
            return in.readAllBytes();
        } catch (IOException e) {
            throw new IllegalStateException(name + " cannot be read: " + e.getMessage(), e);
        }
    }

    /** The text in a file, or null if there is none of this name. */
    public static String text(String name) {
        byte[] bytes = bytes(name);
        return bytes == null ? null : new String(bytes, StandardCharsets.UTF_8);
    }

    /** Writes a file, with the folders that it is in. What was in it before is gone. */
    public static void write(String name, byte[] bytes) {
        File file = new File(name), folder = file.getAbsoluteFile().getParentFile();
        if (folder != null) folder.mkdirs();
        try (FileOutputStream out = new FileOutputStream(file)) {
            out.write(bytes);
        } catch (IOException e) {
            throw new IllegalStateException(name + " cannot be written: " + e.getMessage(), e);
        }
    }

    public static void write(String name, String text) {
        write(name, text.getBytes(StandardCharsets.UTF_8));
    }
}
