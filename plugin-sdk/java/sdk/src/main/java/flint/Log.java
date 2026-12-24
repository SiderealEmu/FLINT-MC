package flint;

/** The server's log. ({@code System.out.println} goes there as well.) */
public final class Log {
    private Log() {}

    public static void debug(String message) {
        Server.log(LogLevel.DEBUG, message);
    }

    public static void info(String message) {
        Server.log(LogLevel.INFO, message);
    }

    public static void warn(String message) {
        Server.log(LogLevel.WARN, message);
    }

    public static void error(String message) {
        Server.log(LogLevel.ERROR, message);
    }

    /** With where it happened, and why. */
    public static void error(String message, Throwable t) {
        error(message + ": " + Trace.of(t));
    }
}
