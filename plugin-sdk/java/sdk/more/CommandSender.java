    /** The player's name, or {@code Server} for the console. */
    public String name() {
        return player() == null ? "Server" : player().name();
    }

    /** The console may do anything; a player needs this operator level. */
    public boolean isOp(int level) {
        return player() == null || player().opLevel() >= level;
    }
