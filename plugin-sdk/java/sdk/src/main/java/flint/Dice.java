package flint;

import java.util.List;

/** Dice that fall the same way each time they are thrown in the same place of the same world. */
public final class Dice {
    private int state;

    /** Dice for a place: a chunk, a block, a cell of a maze. Another {@code salt} for other things there. */
    public Dice(long seed, int x, int z, int salt) {
        state = Noise.hash(Noise.fold(seed), x, salt, z);
    }

    /** Any number there is, below zero too. */
    public int roll() {
        state += 0x6d2b79f5;
        int t = (state ^ state >>> 15) * (state | 1);
        t ^= t + (t ^ t >>> 7) * (t | 61);
        return t ^ t >>> 14;
    }

    /** One of 0 up to {@code n}, without {@code n}. */
    public int below(int n) {
        return (int) (((roll() & 0xffffffffL) * (n & 0xffffffffL)) >>> 32);
    }

    /** Between two numbers, both included. */
    public int between(int low, int high) {
        return low + below(Math.max(high - low, 0) + 1);
    }

    /** True so often: 0.25 is one time in four. */
    public boolean chance(double p) {
        return (roll() & 0xffffffffL) / 4294967296.0 < p;
    }

    /** One of a list. */
    public <T> T pick(List<T> of) {
        return of.get(below(of.size()));
    }
}
