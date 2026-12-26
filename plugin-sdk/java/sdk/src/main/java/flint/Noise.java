package flint;

/**
 * Numbers between -1 and 1 that change smoothly from place to place, the same for the same seed: for
 * hills, caves, and whatever else has no edges (Perlin's noise). The SDKs for the other languages make
 * the same ones.
 *
 * <pre>{@code
 * var hills = new Noise(chunk.seed(), 4);
 * // Hills about 200 blocks wide and up to 40 high.
 * int top = 70 + (int) (hills.at(x / 200.0, z / 200.0) * 40);
 * }</pre>
 */
public final class Noise {
    private final int[] seeds;

    /**
     * {@code octaves} is how fine it gets: each next one is twice as fine as the one before and counts
     * half as much. One is round hills, four or five are rough ones.
     */
    public Noise(long seed, int octaves) {
        seeds = new int[Math.max(octaves, 1)];
        for (int i = 0; i < seeds.length; i++) seeds[i] = mix(fold(seed) + i * 0x9e3779b9);
    }

    /** On a plane. From one whole number to the next is about half a hill. */
    public double at(double x, double z) {
        return at(x, 0, z);
    }

    /** In space: caves are where this is near 0, or higher than something. */
    public double at(double x, double y, double z) {
        double sum = 0, most = 0, weight = 1, fine = 1;
        for (int seed : seeds) {
            sum += weight * perlin(seed, x * fine, y * fine, z * fine);
            most += weight;
            weight /= 2;
            fine *= 2;
        }
        return Math.max(-1, Math.min(1, sum / most));
    }

    /** The last step of a hash: every bit of {@code h} counts for all of what comes out. */
    private static int mix(int h) {
        h = (h ^ h >>> 16) * 0x85ebca6b;
        h = (h ^ h >>> 13) * 0xc2b2ae35;
        return h ^ h >>> 16;
    }

    /** A place and a seed as one number. */
    static int hash(int seed, int x, int y, int z) {
        return mix(seed ^ x * 0x8da6b343 ^ y * 0xd8163841 ^ z * 0xcb1ab31f);
    }

    static int fold(long seed) {
        return (int) seed ^ mix((int) (seed >> 32));
    }

    private static double perlin(int seed, double x, double y, double z) {
        double x0 = Math.floor(x), y0 = Math.floor(y), z0 = Math.floor(z);
        int ix = (int) (long) x0, iy = (int) (long) y0, iz = (int) (long) z0;
        x -= x0;
        y -= y0;
        z -= z0;
        double u = ease(x), v = ease(y), w = ease(z);
        double low = floor(seed, ix, iy, iz, 0, x, y, z, u, w);
        // (On a plane there is nothing above to go towards.)
        return y == 0 ? low : between(low, floor(seed, ix, iy, iz, 1, x, y, z, u, w), v);
    }

    private static double floor(int seed, int ix, int iy, int iz, int up, double x, double y, double z, double u, double w) {
        double near = between(corner(seed, ix, iy + up, iz, x, y - up, z), corner(seed, ix + 1, iy + up, iz, x - 1, y - up, z), u);
        double far = between(corner(seed, ix, iy + up, iz + 1, x, y - up, z - 1), corner(seed, ix + 1, iy + up, iz + 1, x - 1, y - up, z - 1), u);
        return between(near, far, w);
    }

    /** One of the twelve directions from the middle of a cube to its edges. */
    private static double corner(int seed, int ix, int iy, int iz, double x, double y, double z) {
        int h = hash(seed, ix, iy, iz) & 15;
        double u = h < 8 ? x : y, v = h < 4 ? y : h == 12 || h == 14 ? x : z;
        return ((h & 1) == 0 ? u : -u) + ((h & 2) == 0 ? v : -v);
    }

    private static double ease(double t) {
        return t * t * t * (t * (t * 6 - 15) + 10);
    }

    private static double between(double a, double b, double t) {
        return a + (b - a) * t;
    }
}
