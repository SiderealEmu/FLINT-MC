    /** Its id, such as {@code minecraft:the_nether}. */
    public String id() {
        for (DimensionInfo one : Server.dimensions()) {
            if (one.dimension().equals(this)) return one.id();
        }
        return "minecraft:overworld";
    }

    /** The dimension with this id, {@code minecraft:} left out or not; null if the world has none. */
    public static Dimension named(String id) {
        for (DimensionInfo one : Server.dimensions()) {
            if (one.id().equals(id) || one.id().equals("minecraft:" + id)) return one.dimension();
        }
        return null;
    }

    public Location at(double x, double y, double z) {
        return new Location(this, x, y, z);
    }

    public BlockPos block(int x, int y, int z) {
        return new BlockPos(this, x, y, z);
    }
