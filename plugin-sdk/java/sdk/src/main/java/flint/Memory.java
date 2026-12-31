package flint;

import java.util.Collections;
import java.util.EnumSet;
import java.util.Set;
import org.teavm.interop.Address;
import org.teavm.interop.Export;
import org.teavm.runtime.heap.Heap;

/**
 * The memory a plugin shares with the server. Java's objects are elsewhere: what the server is to have is
 * written here, and what it says is read from here, so nothing in it is needed for longer than one
 * call.
 */
final class Memory {
    private static final int FIRST = 1 << 16;
    /** Pieces that are larger than this do not stay. */
    private static final int MUCH = 1 << 22;
    private static int count, piece, used;
    /** How long what {@link #place} put last is. */
    static int length;

    /**
     * Where the pieces are, and how large. ({@link #more} makes these lists: the server may ask for room before anything
     * else has run, for the name of a job in a new copy of the plugin, and then no initializer has.)
     */
    private static int[] pieces, sizes;

    private Memory() {}

    // ----- room -----

    static int alloc(int size, int align) {
        while (true) {
            if (piece < count) {
                int at = pieces[piece] + used + align - 1 & -align;
                if (at + size <= pieces[piece] + sizes[piece] && size >= 0) {
                    used = at + size - pieces[piece];
                    return at;
                }
                if (used > 0 || piece + 1 < count) {
                    piece++;
                    used = 0;
                    continue;
                }
            }
            more(size + 8);
        }
    }

    private static void more(int size) {
        if (pieces == null) {
            pieces = new int[32];
            sizes = new int[32];
        }
        int wanted = Math.max(size, count == 0 ? FIRST : Math.min(sizes[count - 1] * 2, MUCH));
        Address made = size < 0 || count == pieces.length ? null : Heap.alloc(wanted);
        if (made == null) throw new OutOfMemoryError("what the server is told or asked for is too large");
        pieces[count] = made.toInt();
        sizes[count] = wanted;
        piece = count++;
        used = 0;
    }

    /** Where the memory in use ends now. */
    static long mark() {
        return (long) piece << 32 | used;
    }

    /** All that came after this is not needed any more. */
    static void release(long mark) {
        piece = (int) (mark >> 32);
        used = (int) mark;
        for (; count > piece + 1 && sizes[count - 1] > MUCH; count--) Heap.release(Address.fromInt(pieces[count - 1]));
    }

    static void reset() {
        release(0);
    }

    /** Where the server puts what it hands over. */
    @Export(name = "cabi_realloc")
    static int realloc(int old, int size, int align, int wanted) {
        int at = alloc(wanted, align);
        for (int i = 0; i < Math.min(size, wanted); i++) put8(at + i, u8(old + i));
        return at;
    }

    static ServerError error(int at, long mark) {
        ErrorKind kind = ErrorKind.ALL[u8(at)];
        String why = string(at + 4);
        release(mark);
        return new ServerError(kind, why);
    }

    /** False if the call was for somebody who is not there. Everything else is thrown. */
    static boolean gone(int at, long mark) {
        ServerError error = error(at, mark);
        if (error.kind() != ErrorKind.GONE) throw error;
        return false;
    }

    static int[] ids(HasId... of) {
        return of == null ? null : ids(java.util.Arrays.asList(of));
    }

    static int[] ids(java.util.Collection<? extends HasId> of) {
        if (of == null) return null;
        int[] out = new int[of.size()];
        int i = 0;
        for (HasId one : of) out[i++] = one.id();
        return out;
    }

    /** A value that has to be there. */
    static <T> T given(T value, String name) {
        if (value == null) throw new NullPointerException(name + " is null");
        return value;
    }

    // ----- numbers -----

    static int u8(int at) {
        return Address.fromInt(at).getByte() & 0xFF;
    }

    static int s8(int at) {
        return Address.fromInt(at).getByte();
    }

    static int u16(int at) {
        return Address.fromInt(at).getShort() & 0xFFFF;
    }

    static int s16(int at) {
        return Address.fromInt(at).getShort();
    }

    static int i32(int at) {
        return Address.fromInt(at).getInt();
    }

    static long i64(int at) {
        return Address.fromInt(at).getLong();
    }

    static float f32(int at) {
        return Address.fromInt(at).getFloat();
    }

    static double f64(int at) {
        return Address.fromInt(at).getDouble();
    }

    static void put8(int at, int value) {
        Address.fromInt(at).putByte((byte) value);
    }

    static void put16(int at, int value) {
        Address.fromInt(at).putShort((short) value);
    }

    static void put32(int at, int value) {
        Address.fromInt(at).putInt(value);
    }

    static void put64(int at, long value) {
        Address.fromInt(at).putLong(value);
    }

    static void putf32(int at, float value) {
        Address.fromInt(at).putFloat(value);
    }

    static void putf64(int at, double value) {
        Address.fromInt(at).putDouble(value);
    }

    // ----- texts -----

    static String string(int at) {
        return string(i32(at), i32(at + 4));
    }

    static String string(int at, int length) {
        char[] out = new char[length];
        int n = 0;
        for (int end = at + length; at < end; ) {
            int b = u8(at++);
            if (b < 0x80) {
                out[n++] = (char) b;
            } else if (b < 0xE0) {
                out[n++] = (char) ((b & 0x1F) << 6 | u8(at++) & 0x3F);
            } else if (b < 0xF0) {
                out[n++] = (char) ((b & 0xF) << 12 | (u8(at) & 0x3F) << 6 | u8(at + 1) & 0x3F);
                at += 2;
            } else {
                int c = (b & 7) << 18 | (u8(at) & 0x3F) << 12 | (u8(at + 1) & 0x3F) << 6 | u8(at + 2) & 0x3F;
                at += 3;
                out[n++] = Character.highSurrogate(c);
                out[n++] = Character.lowSurrogate(c);
            }
        }
        return new String(out, 0, n);
    }

    /** Writes a text and tells where; its length is {@link #length}. */
    static int place(String text) {
        given(text, "a text");
        int n = text.length(), start = alloc(n * 3, 1), at = start;
        for (int i = 0; i < n; i++) {
            int c = text.charAt(i);
            if (c < 0x80) {
                put8(at++, c);
                continue;
            }
            if (c < 0x800) {
                put8(at++, 0xC0 | c >> 6);
            } else {
                if (c >= 0xD800 && c < 0xE000) {
                    // (Half of a character is none.)
                    boolean whole = c < 0xDC00 && i + 1 < n && Character.isLowSurrogate(text.charAt(i + 1));
                    c = whole ? Character.toCodePoint((char) c, text.charAt(++i)) : 0xFFFD;
                }
                if (c >= 0x10000) {
                    put8(at++, 0xF0 | c >> 18);
                    put8(at++, 0x80 | c >> 12 & 0x3F);
                } else {
                    put8(at++, 0xE0 | c >> 12);
                }
                put8(at++, 0x80 | c >> 6 & 0x3F);
            }
            put8(at++, 0x80 | c & 0x3F);
        }
        length = at - start;
        used -= n * 3 - length;
        return start;
    }

    static void put(int at, String text) {
        put32(at, place(text));
        put32(at + 4, length);
    }

    // ----- lists of numbers -----

    static byte[] u8s(int at, int length) {
        byte[] out = new byte[length];
        copy(at, out, 0, length);
        return out;
    }

    static void copy(int from, byte[] to, int at, int length) {
        for (int i = 0; i < length; i++) to[at + i] = Address.fromInt(from + i).getByte();
    }

    static void copy(byte[] from, int at, int to, int length) {
        for (int i = 0; i < length; i++) Address.fromInt(to + i).putByte(from[at + i]);
    }

    static int[] u16s(int at, int length) {
        int[] out = new int[length];
        for (int i = 0; i < length; i++) out[i] = u16(at + i * 2);
        return out;
    }

    static int[] s32s(int at, int length) {
        int[] out = new int[length];
        for (int i = 0; i < length; i++) out[i] = i32(at + i * 4);
        return out;
    }

    static int[] u32s(int at, int length) {
        return s32s(at, length);
    }

    static int place(byte[] all) {
        int at = alloc(all.length, 1);
        copy(all, 0, at, all.length);
        return at;
    }

    static int place(int[] all) {
        int at = alloc(all.length * 4, 4);
        for (int i = 0; i < all.length; i++) put32(at + i * 4, all[i]);
        return at;
    }

    /** Numbers of two bytes each. */
    static int place(int[] all, int bytes) {
        int at = alloc(all.length * bytes, bytes);
        for (int i = 0; i < all.length; i++) put16(at + i * bytes, all[i]);
        return at;
    }

    static void put(int at, byte[] all) {
        put32(at, place(all));
        put32(at + 4, all.length);
    }

    static void put(int at, int[] all) {
        put32(at, place(all));
        put32(at + 4, all.length);
    }

    static void put(int at, int[] all, int bytes) {
        put32(at, place(all, bytes));
        put32(at + 4, all.length);
    }

    // ----- flags -----

    static <E extends Enum<E>> Set<E> flags(E[] all, int bits, Class<E> type) {
        Set<E> out = EnumSet.noneOf(type);
        for (E one : all) {
            if ((bits >> one.ordinal() & 1) != 0) out.add(one);
        }
        return Collections.unmodifiableSet(out);
    }

    static int bits(Set<? extends Enum<?>> of) {
        int bits = 0;
        for (Enum<?> one : of) bits |= 1 << one.ordinal();
        return bits;
    }
}
