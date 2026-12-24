    /** One more header. */
    public HttpRequest header(String name, String value) {
        java.util.List<Pair<String, String>> all = new java.util.ArrayList<>(headers);
        all.add(new Pair<>(name, value));
        return withHeaders(all);
    }

    /** A text to send. */
    public HttpRequest withBody(String body) {
        return withBody(body.getBytes(java.nio.charset.StandardCharsets.UTF_8));
    }

    /** JSON to send. */
    public HttpRequest json(String json) {
        return header("content-type", "application/json").withBody(json);
    }
