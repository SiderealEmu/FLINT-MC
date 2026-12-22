package io.github.siderealemu.flint.companion;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import java.util.Optional;
import java.util.Properties;
import net.minecraft.client.Minecraft;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * The server's look: with Iris installed, the mod's shaders come on when a player joins a
 * server that has one, and what the player had before comes back when they leave. Without Iris
 * nothing happens. A player who uses other shaders keeps them, and one who turns ours off (in
 * Iris' screen or with its key) has them off the next time too.
 */
public final class Looks {
    private static final Logger LOG = LoggerFactory.getLogger("Flint companion");
    /** Whether the player wants the look, and what to put back if the game ends while it is on. */
    private static final Path MEMORY = Path.of("config", "flint_companion.properties");
    private static boolean on;

    private Looks() {
    }

    /** The server has a look. */
    public static void take(LookPayload look) {
        if (look.version() != LookPayload.VERSION) {
            LOG.warn("The server's look is of version {}; this mod reads version {}. Update the mod to see it.", look.version(), LookPayload.VERSION);
            return;
        }
        Optional<Iris> iris = Iris.find();
        if (iris.isEmpty()) {
            LOG.info("The server has a look of its own: install Iris and Sodium to see it");
            return;
        }
        try {
            start(iris.get(), look.settings());
        } catch (IOException | ReflectiveOperationException e) {
            LOG.error("Cannot show the server's look", e);
        }
    }

    private static void start(Iris iris, Map<String, String> settings) throws IOException, ReflectiveOperationException {
        Properties memory = load();
        String now = iris.pack();
        boolean ours = LookPack.NAME.equals(now);
        if (!ours && now != null && iris.enabled()) {
            LOG.info("The server has a look of its own; the shaders \"{}\" stay on", now);
            return;
        }
        boolean fresh = LookPack.write(Minecraft.getInstance().gameDirectory.toPath().resolve("shaderpacks").resolve(LookPack.NAME), settings);
        boolean wanted = !"off".equals(memory.getProperty("look"));
        if (!ours) {
            memory.setProperty("pack_before", now == null ? "" : now);
            memory.setProperty("enabled_before", String.valueOf(iris.enabled()));
            save(memory);
        }
        if (fresh || !ours || iris.enabled() != wanted) {
            iris.use(LookPack.NAME, wanted);
        }
        on = true;
        LOG.info("The server's look is {}", wanted ? "on" : "off, as you left it");
    }

    /** The player leaves the server: what they had before comes back. */
    public static void stop() {
        if (!on) {
            return;
        }
        on = false;
        try {
            Iris iris = Iris.find().orElseThrow();
            Properties memory = load();
            if (LookPack.NAME.equals(iris.pack())) {
                memory.setProperty("look", iris.enabled() ? "on" : "off");
                String before = memory.getProperty("pack_before", "");
                iris.use(before.isEmpty() ? null : before, Boolean.parseBoolean(memory.getProperty("enabled_before", "true")));
            }
            save(memory);
        } catch (IOException | ReflectiveOperationException e) {
            LOG.error("Cannot put the shaders back", e);
        }
    }

    private static Properties load() throws IOException {
        Properties p = new Properties();
        Path file = Minecraft.getInstance().gameDirectory.toPath().resolve(MEMORY);
        if (Files.exists(file)) {
            try (InputStream in = Files.newInputStream(file)) {
                p.load(in);
            }
        }
        return p;
    }

    private static void save(Properties p) throws IOException {
        Path file = Minecraft.getInstance().gameDirectory.toPath().resolve(MEMORY);
        Files.createDirectories(file.getParent());
        try (OutputStream out = Files.newOutputStream(file)) {
            p.store(out, "Flint companion");
        }
    }

    /** What the mod needs of Iris, found by name: the mod works without it. */
    private record Iris(Class<?> main, Object config) {
        static Optional<Iris> find() {
            try {
                Class<?> main = Class.forName("net.irisshaders.iris.Iris");
                Object config = main.getMethod("getIrisConfig").invoke(null);
                return Optional.ofNullable(config).map(c -> new Iris(main, c));
            } catch (ClassNotFoundException e) {
                return Optional.empty();
            } catch (ReflectiveOperationException e) {
                LOG.error("This version of Iris is not one the mod knows", e);
                return Optional.empty();
            }
        }

        String pack() throws ReflectiveOperationException {
            Object name = ((Optional<?>) config.getClass().getMethod("getShaderPackName").invoke(config)).orElse(null);
            return name == null || name.toString().isEmpty() ? null : name.toString();
        }

        boolean enabled() throws ReflectiveOperationException {
            return (Boolean) config.getClass().getMethod("areShadersEnabled").invoke(config);
        }

        void use(String pack, boolean enabled) throws ReflectiveOperationException {
            config.getClass().getMethod("setShaderPackName", String.class).invoke(config, pack);
            config.getClass().getMethod("setShadersEnabled", boolean.class).invoke(config, enabled);
            config.getClass().getMethod("save").invoke(config);
            main.getMethod("reload").invoke(null);
        }
    }
}
