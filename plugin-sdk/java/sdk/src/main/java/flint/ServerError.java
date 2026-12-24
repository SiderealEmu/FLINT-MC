package flint;

/** The server cannot do what it was asked for; the message says why. */
public class ServerError extends RuntimeException {
    public ServerError(String why) {
        super(why);
    }
}
