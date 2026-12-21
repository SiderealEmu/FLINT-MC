package io.github.siderealemu.flint.companion;

/** What the mod adds to every block state: the plugin block it carries, if any. */
public interface StateAccess {
    FlintBlock flint$block();

    void flint$setBlock(FlintBlock block);
}
