    /** Whether it is a success (200 to 299). */
    public boolean ok() {
        return status >= 200 && status < 300;
    }

    public String text() {
        return new String(body, java.nio.charset.StandardCharsets.UTF_8);
    }

    /** What a header says, or null. */
    public String header(String name) {
        for (Pair<String, String> header : headers) {
            if (header.first().equalsIgnoreCase(name)) return header.second();
        }
        return null;
    }
