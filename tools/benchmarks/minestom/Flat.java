import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Locale;
import java.util.Scanner;
import java.util.UUID;

import net.minestom.server.Auth;
import net.minestom.server.MinecraftServer;
import net.minestom.server.coordinate.Pos;
import net.minestom.server.entity.GameMode;
import net.minestom.server.entity.Player;
import net.minestom.server.event.player.AsyncPlayerConfigurationEvent;
import net.minestom.server.event.server.ServerTickMonitorEvent;
import net.minestom.server.instance.LightingChunk;
import net.minestom.server.instance.block.Block;
import net.minestom.server.network.player.GameProfile;

/**
 * The smallest Minestom server that can take part in compare.py: vanilla's superflat world with
 * light, survival mode, and `tick query` and `stop` on the console, answered as vanilla does.
 * Minestom is a library and brings no game of its own: no mobs, no terrain, no saved worlds.
 *
 * Usage: Flat PORT
 */
public final class Flat {
    private static final double[] TICKS = new double[100];
    private static int ticks;

    public static void main(String[] args) {
        long start = System.nanoTime();
        MinecraftServer server = MinecraftServer.init(new Auth.Offline());
        var world = MinecraftServer.getInstanceManager().createInstanceContainer();
        world.setChunkSupplier(LightingChunk::new);
        world.setGenerator(unit -> {
            unit.modifier().fillHeight(-64, -63, Block.BEDROCK);
            unit.modifier().fillHeight(-63, -61, Block.DIRT);
            unit.modifier().fillHeight(-61, -60, Block.GRASS_BLOCK);
        });
        // Offline players get their id from their name, as on every other server.
        MinecraftServer.getConnectionManager().setPlayerProvider((connection, profile) -> {
            UUID id = UUID.nameUUIDFromBytes(("OfflinePlayer:" + profile.name()).getBytes(StandardCharsets.UTF_8));
            return new Player(connection, new GameProfile(id, profile.name()));
        });
        var events = MinecraftServer.getGlobalEventHandler();
        events.addListener(AsyncPlayerConfigurationEvent.class, e -> {
            e.setSpawningInstance(world);
            e.getPlayer().setRespawnPoint(new Pos(0.5, -60, 0.5));
            e.getPlayer().setGameMode(GameMode.SURVIVAL);
        });
        events.addListener(ServerTickMonitorEvent.class, e -> {
            synchronized (TICKS) {
                TICKS[ticks++ % TICKS.length] = e.getTickMonitor().getTickTime();
            }
        });
        server.start("127.0.0.1", Integer.parseInt(args[0]));
        System.out.printf(Locale.ROOT, "Done (%.3fs)!%n", (System.nanoTime() - start) / 1e9);
        for (Scanner in = new Scanner(System.in); in.hasNextLine(); ) {
            switch (in.nextLine().strip()) {
                case "tick query" -> tickQuery();
                case "stop" -> {
                    MinecraftServer.stopCleanly();
                    System.exit(0);
                }
                default -> System.out.println("Unknown command");
            }
        }
    }

    private static void tickQuery() {
        double[] t;
        synchronized (TICKS) {
            t = Arrays.copyOf(TICKS, Math.min(ticks, TICKS.length));
        }
        Arrays.sort(t);
        System.out.printf(Locale.ROOT, "Average time per tick: %.1fms (Target: 50.0ms)%n", Arrays.stream(t).average().orElse(0));
        System.out.printf(Locale.ROOT, "Percentiles: P50: %.1fms P95: %.1fms P99: %.1fms. Sample: %d%n", at(t, 0.5), at(t, 0.95), at(t, 0.99), t.length);
    }

    private static double at(double[] sorted, double share) {
        return sorted.length == 0 ? 0 : sorted[Math.min(sorted.length - 1, (int) (sorted.length * share))];
    }
}
