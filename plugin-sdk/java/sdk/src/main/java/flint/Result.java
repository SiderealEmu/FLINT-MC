package flint;

/** What came of something that can go wrong: a value, or why there is none. */
public record Result<T>(T value, String error) {
    public boolean worked() {
        return error == null;
    }

    /** The value. Throws a {@link ServerError} if there is none. */
    public T get() {
        if (error != null) throw new ServerError(error);
        return value;
    }
}
