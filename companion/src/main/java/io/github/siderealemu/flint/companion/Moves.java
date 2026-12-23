package io.github.siderealemu.flint.companion;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.world.entity.HumanoidArm;

/** The server's animations for players' bodies, and who plays which. */
public final class Moves {
    /** Seconds an animation takes to take the body over, and to give it back before its end. */
    private static final float FADE_IN = 0.08F;
    private static final float FADE_OUT = 0.15F;

    private static List<Move> known = List.of();
    private static final Map<Integer, Playing> PLAYING = new HashMap<>();

    /** An animation since when (nanoseconds), from what pose on. {@code move} null: back to none. */
    private record Playing(Move move, long since, BodyPose from) {
    }

    private Moves() {
    }

    /** Take the server's animations. False when they are of a version this mod cannot read. */
    public static boolean take(MovesPayload payload) {
        forget();
        if (payload.version() != MovesPayload.VERSION) {
            return false;
        }
        known = List.copyOf(payload.moves());
        return true;
    }

    /** Forget those of the last server. */
    public static void forget() {
        known = List.of();
        PLAYING.clear();
    }

    /** A player begins one, or is done. */
    public static void play(MovePayload payload) {
        long now = System.nanoTime();
        Playing was = PLAYING.get(payload.entity());
        BodyPose from = was == null ? null : pose(was, now);
        Move move = payload.move() >= 0 && payload.move() < known.size() ? known.get(payload.move()) : null;
        if (move == null && from == null) {
            PLAYING.remove(payload.entity());
        } else {
            PLAYING.put(payload.entity(), new Playing(move, now, from));
        }
        // (Whoever is gone has nobody to say so.)
        PLAYING.values().removeIf(p -> pose(p, now) == null && now - p.since > 1_000_000L);
    }

    /** How a player's bones stand now, or null when no animation moves them. */
    public static BodyPose of(int entity, HumanoidArm mainArm) {
        Playing playing = PLAYING.get(entity);
        BodyPose pose = playing == null ? null : pose(playing, System.nanoTime());
        return pose != null && mainArm == HumanoidArm.LEFT ? pose.mirrored() : pose;
    }

    private static BodyPose pose(Playing playing, long now) {
        float t = (now - playing.since) / 1.0E9F;
        Move move = playing.move;
        if (move == null) {
            return t >= FADE_OUT ? null : blended(playing.from, null, t / FADE_OUT, 0.0F);
        }
        if (move.end() == Move.OVER && t >= move.length()) {
            return null;
        }
        float in = Math.min(t / FADE_IN, 1.0F);
        float out = move.end() == Move.OVER ? Math.min((move.length() - t) / FADE_OUT, 1.0F) : 1.0F;
        float at = move.end() == Move.AGAIN ? t % move.length() : Math.min(t, move.length());
        BodyPose there = new BodyPose();
        for (int b = 0; b < Move.BONES; b++) {
            Move.Channel turn = move.channels()[b * 2];
            Move.Channel place = move.channels()[b * 2 + 1];
            if (turn != null) {
                turn.sample(at, there.turn[b]);
            }
            if (place != null) {
                place.sample(at, there.place[b]);
            }
            there.weight[b] = turn != null || place != null ? 1.0F : 0.0F;
        }
        return blended(playing.from, there, in, out);
    }

    /** From one pose to another, either of which may be none; {@code out} of it is left. */
    private static BodyPose blended(BodyPose from, BodyPose to, float f, float out) {
        BodyPose pose = new BodyPose();
        for (int b = 0; b < Move.BONES; b++) {
            float a = from == null ? 0.0F : from.weight[b] * (1.0F - f);
            float c = to == null ? 0.0F : to.weight[b] * f;
            float all = a + c;
            if (all <= 0.0F) {
                continue;
            }
            for (int i = 0; i < 3; i++) {
                pose.turn[b][i] = ((a > 0 ? from.turn[b][i] * a : 0) + (c > 0 ? to.turn[b][i] * c : 0)) / all;
                pose.place[b][i] = ((a > 0 ? from.place[b][i] * a : 0) + (c > 0 ? to.place[b][i] * c : 0)) / all;
            }
            pose.weight[b] = to == null ? all : all * out;
        }
        return pose;
    }
}
