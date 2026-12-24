    public Vec3 plus(Vec3 other) {
        return new Vec3(x + other.x, y + other.y, z + other.z);
    }

    public Vec3 minus(Vec3 other) {
        return new Vec3(x - other.x, y - other.y, z - other.z);
    }

    public Vec3 times(double by) {
        return new Vec3(x * by, y * by, z * by);
    }

    public double length() {
        return Math.sqrt(x * x + y * y + z * z);
    }

    public double distance(Vec3 other) {
        return minus(other).length();
    }

    /** The same way, one block long. (Nothing at all stays as it is.) */
    public Vec3 normalized() {
        double length = length();
        return length == 0 ? this : times(1 / length);
    }
