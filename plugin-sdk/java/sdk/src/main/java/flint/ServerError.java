package flint;

/** The server cannot do what it was asked for; the message says why, and the kind what a plugin can do about it. */
public class ServerError extends RuntimeException {
    private final ErrorKind kind;

    public ServerError(String why) {
        this(ErrorKind.OTHER, why);
    }

    public ServerError(ErrorKind kind, String why) {
        super(why);
        this.kind = kind;
    }

    public ErrorKind kind() {
        return kind;
    }
}
