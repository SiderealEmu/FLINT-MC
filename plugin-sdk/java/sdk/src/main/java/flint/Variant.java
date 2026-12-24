package flint;

/**
 * One of several things, some of which hold something: a {@link Dimension} is {@code Dimension.NETHER} or
 * {@code Dimension.other(5)}.
 *
 * <p>What it is can be asked for with {@code ==} where it holds nothing, and with the method of the
 * same name where it does ({@code dimension.other()} is null if it is none), or with a
 * {@code switch}: {@code case Dimension.Other other -> other.value()}.
 */
public abstract class Variant {
    final int tag;
    final Object held;
    private final String called;

    Variant(int tag, String called, Object held) {
        this.tag = tag;
        this.called = called;
        this.held = held;
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof Variant o && called.equals(o.called) && tag == o.tag && java.util.Objects.equals(held, o.held);
    }

    @Override
    public int hashCode() {
        return called.hashCode() * 31 + java.util.Objects.hashCode(held);
    }

    @Override
    public String toString() {
        return held == null ? called : called + "(" + held + ")";
    }
}
