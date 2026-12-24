package flint;

import java.util.HashMap;
import java.util.Map;

/** Things to do later, or again and again. Times are in ticks: 20 are a second. */
public final class Timers {
    private static final Map<Integer, Timers> RUNNING = new HashMap<>();
    private final int task;
    private final boolean again;
    private final Runnable run;

    private Timers(int task, boolean again, Runnable run) {
        this.task = task;
        this.again = again;
        this.run = run;
        RUNNING.put(task, this);
    }

    /** Does something once, after so many ticks. */
    public static Timers after(int ticks, Runnable run) {
        return new Timers(Server.schedule(ticks, 0), false, run);
    }

    /** Does something again and again, every so many ticks. */
    public static Timers every(int ticks, Runnable run) {
        return new Timers(Server.schedule(ticks, Math.max(ticks, 1)), true, run);
    }

    /** It is not done any more. */
    public void cancel() {
        if (RUNNING.remove(task) != null) Server.cancelTask(task);
    }

    static Outcome due(int task) {
        Timers due = RUNNING.get(task);
        if (due == null) return null;
        if (!due.again) RUNNING.remove(task);
        due.run.run();
        return Outcome.ALLOW;
    }
}
