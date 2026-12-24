package flint;

import java.util.function.Consumer;

/** Requests to web services (those that the server's owner allows, see "The web" in the guide). */
public final class Http {
    private Http() {}

    /** Sends a request. {@code then} gets the answer, or why there is none. */
    public static void send(HttpRequest request, Consumer<Result<HttpResponse>> then) {
        Waiting.on(Waiting.WEB, Server.httpSend(request), 0, then);
    }
}
