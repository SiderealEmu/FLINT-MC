package contest;

import flint.*;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** One contest: who has dug how much, and the bar with the time that is left. */
final class Contest {
    interface Over {
        /** The winner, or null, and how much they dug. */
        void over(Player winner, int count);
    }

    private record Score(String name, int count) {}

    /** The block that counts, or null for any. */
    private final String block;
    private final int ticks;
    private final Over then;
    private final Map<String, Score> scores = new HashMap<>();
    private final Timers clock;
    private int left;

    Contest(String block, int ticks, Over then) {
        // (Without its properties: every log is a log.)
        this.block = block == null ? null : block.split("\\[")[0];
        this.ticks = ticks;
        this.then = then;
        left = ticks;
        clock = Timers.every(20, this::second);
        second();
    }

    String what() {
        return block == null ? "blocks" : block.substring(block.indexOf(':') + 1).replace('_', ' ');
    }

    void dug(Player player, String what) {
        if (block != null && !what.split("\\[")[0].equals(block)) return;
        scores.merge(player.uuid(), new Score(player.name(), 1), (old, one) -> new Score(player.name(), old.count + 1));
    }

    private List<Score> best() {
        List<Score> all = new ArrayList<>(scores.values());
        all.sort(Comparator.comparingInt(Score::count).reversed().thenComparing(Score::name));
        return all;
    }

    /** The standings, best first. */
    List<String> lines() {
        if (scores.isEmpty()) return List.of("Nobody has dug any " + what() + " yet.");
        return best().stream().limit(10).map(score -> score.name + ": " + score.count).toList();
    }

    private void second() {
        if (left <= 0) {
            end();
            return;
        }
        String first = scores.isEmpty() ? "" : "  ·  " + lines().get(0);
        BossBar bar = new BossBar("Most " + what() + ": " + left / 1200 + ":" + String.format("%02d", left / 20 % 60) + first)
            .withProgress((float) left / ticks)
            .withColor(BarColor.YELLOW);
        for (Player player : Server.onlinePlayers()) player.setBossBar("contest", bar);
        left -= 20;
    }

    void end() {
        clock.cancel();
        for (Player player : Server.onlinePlayers()) player.removeBossBar("contest");
        List<Score> best = best();
        // (A winner who has left gets nothing.)
        for (Score score : best) {
            for (Player player : Server.onlinePlayers()) {
                if (player.name().equals(score.name)) {
                    then.over(player, score.count);
                    return;
                }
            }
        }
        then.over(null, 0);
    }
}
