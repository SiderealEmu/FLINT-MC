    /** The step this way along x: 1 for east, -1 for west. */
    public int x() {
        return this == EAST ? 1 : this == WEST ? -1 : 0;
    }

    /** 1 for up, -1 for down. */
    public int y() {
        return this == UP ? 1 : this == DOWN ? -1 : 0;
    }

    /** 1 for south, -1 for north. */
    public int z() {
        return this == SOUTH ? 1 : this == NORTH ? -1 : 0;
    }

    public Direction opposite() {
        return switch (this) {
            case DOWN -> UP;
            case UP -> DOWN;
            case NORTH -> SOUTH;
            case SOUTH -> NORTH;
            case WEST -> EAST;
            case EAST -> WEST;
        };
    }
