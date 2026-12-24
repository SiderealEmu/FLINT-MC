package flint;

import java.util.ArrayList;
import java.util.List;
import org.teavm.interop.Import;

/** Where in the plugin something went wrong. */
final class Trace {
    private static boolean busy;

    private Trace() {}

    @Import(module = "flint:java/runtime", name = "trace")
    private static native void raw(int back);

    /** (Of {@code System}, whose own is a browser's.) */
    @Import(module = "flint:java/runtime", name = "nano-time")
    static native long nanoTime();

    /** The methods that are running now, the innermost first. {@code Throwable} asks for them (see `flint.tools.ForFlint`). */
    static StackTraceElement[] take() {
        if (busy) return new StackTraceElement[0];
        busy = true;
        long mark = Memory.mark();
        try {
            int back = Memory.alloc(8, 4);
            raw(back);
            List<StackTraceElement> out = new ArrayList<>();
            boolean inside = false;
            for (String frame : Memory.string(back).split("\n")) {
                int at = frame.indexOf("::");
                // (What TeaVM puts between two methods has an @ in its name.)
                if (at < 0 || frame.indexOf('@') >= 0) continue;
                String type = frame.substring(0, at), method = frame.substring(at + 2);
                // (What makes the exception is no news, nor how the server got here.)
                boolean making = method.equals("<init>") || method.equals("fillInStackTrace") || type.equals("flint.Trace") || type.startsWith("org.teavm.");
                if (!inside && making) continue;
                inside = true;
                if (type.equals("flint.Exports") || type.equals("flint.Inner")) break;
                out.add(new StackTraceElement(type, method, null, -1));
            }
            return out.toArray(new StackTraceElement[0]);
        } finally {
            Memory.release(mark);
            busy = false;
        }
    }

    /** What went wrong, where, and because of what. */
    static String of(Throwable t) {
        StringBuilder out = new StringBuilder();
        for (Throwable one = t; one != null && out.length() < 8000; one = one.getCause()) {
            if (one != t) out.append("\ncaused by ");
            // (The server says why in words for everybody.)
            out.append(one.getClass() == ServerError.class ? one.getMessage() : one.toString());
            for (StackTraceElement at : one.getStackTrace()) out.append("\n    at ").append(at.getClassName()).append(".").append(at.getMethodName());
        }
        return out.toString();
    }
}
