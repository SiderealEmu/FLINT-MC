    public BlockPos(Dimension dimension, int x, int y, int z) {
        this(x, y, z);
        this.dimension = dimension;
    }

    /** The same place, moved by this much. */
    public BlockPos offset(int dx, int dy, int dz) {
        return new BlockPos(dimension, x + dx, y + dy, z + dz);
    }

    /** The place beside it. */
    public BlockPos next(Direction to) {
        return offset(to.x(), to.y(), to.z());
    }

    /** The middle of the block. */
    public Location center() {
        return new Location(dimension, x + 0.5, y + 0.5, z + 0.5);
    }

    /** The block that is there, such as {@code minecraft:oak_stairs[facing=east,...]}; null where the land is not loaded. */
    public String block() {
        return Server.getBlock(this);
    }

    public void setBlock(String block) {
        Server.setBlock(this, block);
    }
