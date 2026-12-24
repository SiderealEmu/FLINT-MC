    public Location(Dimension dimension, double x, double y, double z) {
        this(x, y, z);
        this.dimension = dimension;
    }

    public Location(Dimension dimension, Vec3 at) {
        this(dimension, at.x(), at.y(), at.z());
    }

    /** The same place, moved by this much. */
    public Location offset(double dx, double dy, double dz) {
        return withX(x + dx).withY(y + dy).withZ(z + dz);
    }

    /** The way its yaw and pitch look, one block long. */
    public Vec3 direction() {
        double turn = Math.toRadians(yaw), tilt = Math.toRadians(pitch);
        return new Vec3(-Math.sin(turn) * Math.cos(tilt), -Math.sin(tilt), Math.cos(turn) * Math.cos(tilt));
    }

    /** The same place, turned to look at a point (of the same dimension). */
    public Location facing(Vec3 at) {
        double dx = at.x() - x, dy = at.y() - y, dz = at.z() - z;
        return withYaw((float) Math.toDegrees(Math.atan2(-dx, dz))).withPitch((float) Math.toDegrees(Math.atan2(-dy, Math.sqrt(dx * dx + dz * dz))));
    }

    public Vec3 point() {
        return new Vec3(x, y, z);
    }

    /** The block it is in. */
    public BlockPos block() {
        return new BlockPos(dimension, (int) Math.floor(x), (int) Math.floor(y), (int) Math.floor(z));
    }

    /** How far away another place is, in blocks: endlessly far if it is in another dimension. */
    public double distance(Location other) {
        return dimension.equals(other.dimension) ? point().distance(other.point()) : Double.POSITIVE_INFINITY;
    }
