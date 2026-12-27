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
    /** The twelve directions from the middle of a cube to its edges, four of them twice. */
    private static final double[][] DIRECTIONS = {
        {1, 1, 0}, {-1, 1, 0}, {1, -1, 0}, {-1, -1, 0}, {1, 0, 1}, {-1, 0, 1}, {1, 0, -1}, {-1, 0, -1},
        {0, 1, 1}, {0, -1, 1}, {0, 1, -1}, {0, -1, -1}, {1, 1, 0}, {0, -1, 1}, {-1, 1, 0}, {0, -1, -1},
    };

    /** A cube of the noise, from one whole number to the next: where its eight corners point. */
    private static final class Cube {
        int x, y, z;
        /** How many corners are known: none, the four below, or all eight. */
        int known;
        /** The x, y and z of each, by {@code dy * 4 + dz * 2 + dx}. */
        final double[] to = new double[24];
    }

    private final int[] seeds;
    /**
     * The cubes that were asked for last, sixteen for each octave. (Land is asked for block by block, and hundreds of them lie
     * in the same cube.)
     */
    private final Cube[] cubes;

    /**
     * {@code octaves} is how fine it gets: each next one is twice as fine as the one before and counts
     * half as much. One is round hills, four or five are rough ones.
     */
    public Noise(long seed, int octaves) {
        seeds = new int[Math.max(octaves, 1)];
        for (int i = 0; i < seeds.length; i++) seeds[i] = mix(fold(seed) + i * 0x9e3779b9);
        cubes = new Cube[seeds.length * 16];
    }

    /** On a plane. From one whole number to the next is about half a hill. */
    public double at(double x, double z) {
        return at(x, 0, z);
    }

    /** In space: caves are where this is near 0, or higher than something. */
    public double at(double x, double y, double z) {
        double sum = 0, most = 0, weight = 1, fine = 1;
        for (int i = 0; i < seeds.length; i++) {
            sum += weight * perlin(i, x * fine, y * fine, z * fine);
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

    private double perlin(int octave, double x, double y, double z) {
        double x0 = Math.floor(x), y0 = Math.floor(y), z0 = Math.floor(z);
        int ix = (int) (long) x0, iy = (int) (long) y0, iz = (int) (long) z0;
        x -= x0;
        y -= y0;
        z -= z0;
        // (On a plane there is nothing above to go towards.)
        int known = y == 0 ? 4 : 8;
        int at = octave * 16 + (ix + iy * 2 & 3) + (iz + iy & 3) * 4;
        Cube cube = cubes[at];
        if (cube == null) cube = cubes[at] = new Cube();
        if (cube.x != ix || cube.z != iz || cube.y != iy || cube.known < known) look(cube, seeds[octave], ix, iy, iz, known);
        double u = ease(x), w = ease(z);
        double low = floor(cube.to, 0, x, y, z, u, w);
        return known == 4 ? low : between(low, floor(cube.to, 12, x, y - 1, z, u, w), ease(y));
    }

    /** Gets to know so many corners. */
    private static void look(Cube cube, int seed, int x, int y, int z, int known) {
        cube.x = x;
        cube.y = y;
        cube.z = z;
        cube.known = known;
        for (int i = 0; i < known; i++) {
            int h = hash(seed, x + (i & 1), y + (i >> 2), z + (i >> 1 & 1)) & 15;
            System.arraycopy(DIRECTIONS[h], 0, cube.to, i * 3, 3);
        }
    }

    private static double floor(double[] to, int i, double x, double y, double z, double u, double w) {
        double near = between(to[i] * x + to[i + 1] * y + to[i + 2] * z, to[i + 3] * (x - 1) + to[i + 4] * y + to[i + 5] * z, u);
        double far = between(to[i + 6] * x + to[i + 7] * y + to[i + 8] * (z - 1), to[i + 9] * (x - 1) + to[i + 10] * y + to[i + 11] * (z - 1), u);
        return between(near, far, w);
    }

    private static double ease(double t) {
        return t * t * t * (t * (t * 6 - 15) + 10);
    }

    private static double between(double a, double b, double t) {
        return a + (b - a) * t;
    }
}
