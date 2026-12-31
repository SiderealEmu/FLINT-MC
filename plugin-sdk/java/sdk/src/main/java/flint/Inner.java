package flint;

import java.io.OutputStream;
import java.io.PrintStream;
import java.util.List;
import org.teavm.interop.Export;
import org.teavm.runtime.fs.VirtualFileSystemProvider;

/** What the SDK does itself, around what the plugin does. */
final class Inner {
    private static Plugin plugin;
    /** Why there is no plugin. It is told when it is to be enabled. */
    private static Throwable broken;

    private Inner() {}

    /** Where TeaVM begins to look for what a plugin needs. */
    public static void main(String[] args) {
        Memory.reset();
        Exports.begin();
    }

    static Plugin plugin() {
        if (plugin == null && broken == null) {
            VirtualFileSystemProvider.setInstance(new Disk());
            System.setOut(new PrintStream(new Lines(LogLevel.INFO), true));
            System.setErr(new PrintStream(new Lines(LogLevel.ERROR), true));
            try {
                plugin = About.made();
            } catch (Throwable t) {
                broken = t;
            }
        }
        // (Then nobody hears of the events.)
        return plugin != null ? plugin : new Plugin() {};
    }

    static PluginInfo about() {
        String authors = About.authors();
        return new PluginInfo(About.id(), About.name(), About.version()).withDescription(About.description()).withAuthors(authors.isEmpty() ? List.of() : List.of(authors.split("\n")));
    }

    static PluginInfo info() {
        try {
            return plugin().info();
        } catch (Throwable t) {
            broken = t;
            return about();
        }
    }

    static Content content() {
        try {
            return plugin().content();
        } catch (Throwable t) {
            broken = t;
            return new Content();
        }
    }

    @Export(name = "enable")
    static int enable() {
        Memory.reset();
        try {
            Plugin made = plugin();
            if (broken != null) throw broken;
            made.onEnable();
            return answer(null);
        } catch (Throwable t) {
            return answer(Trace.of(t));
        }
    }

    /** `result<_, string>`. */
    private static int answer(String error) {
        int back = Memory.alloc(12, 4);
        Memory.put8(back, error == null ? 0 : 1);
        if (error != null) Memory.put(back + 4, error);
        return back;
    }

    @Export(name = "disable")
    static void disable() {
        Memory.reset();
        try {
            plugin().onDisable();
        } catch (Throwable t) {
            failed("onDisable", t);
        }
    }

    /** Something in the plugin threw what nobody caught. The server goes on. */
    static void failed(String where, Throwable t) {
        Server.log(LogLevel.ERROR, where + ": " + Trace.of(t));
    }

    // ----- events the SDK hears of first: null or false for what is not its own -----

    static Outcome onCommand(CommandSender sender, String command, List<String> args) {
        return Command.typed(sender, command, args);
    }

    static List<String> onComplete(CommandSender sender, String command, List<String> args) {
        return Command.completed(sender, command, args);
    }

    static boolean onTimer(int task) {
        return Timers.due(task);
    }

    static boolean onFormResponse(Player player, int form, FormResponse response) {
        return Waiting.arrived(Waiting.FORMS, form, response);
    }

    static boolean onMenuClick(Player player, int menu, int slot, MenuClick click) {
        return Menus.clicked(menu, slot, click);
    }

    static boolean onMenuClose(Player player, int menu, List<MenuItem> items) {
        return Menus.closed(menu, items);
    }

    static boolean onHttpResponse(int request, Result<HttpResponse> response) {
        return Waiting.arrived(Waiting.WEB, request, response);
    }

    static boolean onPlaceFound(int request, FoundPlace found) {
        return Waiting.arrived(Waiting.PLACES, request, found);
    }

    static boolean onJobDone(int job, String name, Result<byte[]> end) {
        return Waiting.arrived(Waiting.JOBS, job, end);
    }

    static boolean onQuit(Player player) {
        Waiting.gone(player.id());
        return false;
    }

    static String onWord(String word, String detail, Player about) {
        return Words.said(word, detail, about);
    }

    /** What is printed goes to the server's log, line by line. */
    private static final class Lines extends OutputStream {
        private final LogLevel level;
        private byte[] line = new byte[128];
        private int length;

        Lines(LogLevel level) {
            this.level = level;
        }

        @Override
        public void write(int b) {
            if (b == '\n') {
                Server.log(level, new String(line, 0, length, java.nio.charset.StandardCharsets.UTF_8).stripTrailing());
                length = 0;
                return;
            }
            if (length == line.length) line = java.util.Arrays.copyOf(line, length * 2);
            line[length++] = (byte) b;
        }
    }
}
