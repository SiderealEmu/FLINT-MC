package flint;

/** What the project says about the plugin. The build writes the answers in (`flint.tools.ForFlint`). */
final class About {
    private About() {}

    static native Plugin made();

    static native String id();

    static native String name();

    static native String version();

    static native String description();

    /** One in each line. */
    static native String authors();
}
