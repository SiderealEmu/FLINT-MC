package io.github.siderealemu.flint.companion;

/**
 * One animation of a player's body. {@code channels} has two for each bone, its turn (degrees)
 * and its place (sixteenths of a block), null where the animation leaves it alone.
 */
public record Move(float length, int end, Channel[] channels) {
    /** The bones by their numbers on the wire. */
    public static final int ROOT = 0;
    public static final int WAIST = 1;
    public static final int HEAD = 2;
    public static final int RIGHT_ARM = 3;
    public static final int LEFT_ARM = 4;
    public static final int RIGHT_LEG = 5;
    public static final int LEFT_LEG = 6;
    public static final int VIEW = 7;
    public static final int BONES = 8;

    /** What becomes of it at its end: it is over, it stays as it is, it begins again. */
    public static final int OVER = 0;
    public static final int STAYS = 1;
    public static final int AGAIN = 2;

    /** Moments: when, how each is come to and left, and whether in a curve (Catmull-Rom). */
    public record Channel(float[] at, float[][] before, float[][] after, boolean[] smooth) {
        /** As the server's own reader of such files has it ({@code plugin::shapes::sample}). */
        void sample(float t, float[] out) {
            int next = 0;
            while (next < at.length && at[next] <= t) {
                next++;
            }
            if (next == 0 || next == at.length) {
                System.arraycopy(next == 0 ? before[0] : after[next - 1], 0, out, 0, 3);
                return;
            }
            float f = (t - at[next - 1]) / (at[next] - at[next - 1]);
            float[] p1 = after[next - 1];
            float[] p2 = before[next];
            if (!smooth[next - 1] && !smooth[next]) {
                for (int i = 0; i < 3; i++) {
                    out[i] = p1[i] + (p2[i] - p1[i]) * f;
                }
                return;
            }
            float[] p0 = next >= 2 ? after[next - 2] : p1;
            float[] p3 = next + 1 < at.length ? before[next + 1] : p2;
            for (int i = 0; i < 3; i++) {
                float v0 = (p2[i] - p0[i]) * 0.5F;
                float v1 = (p3[i] - p1[i]) * 0.5F;
                out[i] = (2 * p1[i] - 2 * p2[i] + v0 + v1) * f * f * f + (-3 * p1[i] + 3 * p2[i] - 2 * v0 - v1) * f * f + v0 * f + p1[i];
            }
        }
    }
}
