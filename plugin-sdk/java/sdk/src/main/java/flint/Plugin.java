package flint;

/**
 * A plugin: a class with a constructor that takes nothing, named in {@code build.gradle}.
 *
 * <p>It has the methods of {@link Events} it wants to hear of. Where one returns something, that decides what
 * happens: {@code Outcome.ALLOW} lets it go on, {@code Outcome.CANCEL} stops it. An event
 * that a plugin has no method for is not sent to it.
 *
 * <p>Everything runs on the server's game thread, one event after another, so nothing here has to be
 * locked, and nothing should take long.
 */
public abstract class Plugin extends Events {
    /** The server starts, or the plugin is loaded again. If this throws something, the plugin does not run. */
    public void onEnable() throws Exception {}

    /** The server stops, or the plugin is loaded again: the last chance to save something. */
    public void onDisable() throws Exception {}

    /**
     * Who the plugin is. Its id, version and description are the project's; what {@code build.gradle} does not say can
     * be added here: {@code return super.info().withNeeds(new PluginNeed("bank"));}
     */
    public PluginInfo info() {
        return Inner.about();
    }

    /** The items, blocks, recipes, mobs and whatever else the plugin adds to the game. Asked for once, before it is enabled. */
    public Content content() {
        return new Content();
    }
}
