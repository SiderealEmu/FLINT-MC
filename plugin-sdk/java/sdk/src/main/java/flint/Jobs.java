package flint;

import java.util.function.Consumer;

/** Long work, on another core than the game's. */
public final class Jobs {
    private Jobs() {}

    /**
     * Has another copy of the plugin do something: its {@link Events#runJob} is called with this name and input. {@code then}
     * gets what it made, or why it did not.
     */
    public static void start(String name, byte[] input, Consumer<Result<byte[]>> then) {
        Waiting.on(Waiting.JOBS, Server.startJob(name, input), 0, then);
    }
}
