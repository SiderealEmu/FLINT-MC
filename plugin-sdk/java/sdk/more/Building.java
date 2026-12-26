    /** Reads a file of any of the {@link BuildingFormat}s. */
    public static Building read(byte[] file) {
        return Server.readBuilding(file);
    }

    /** The bytes of a file with it. */
    public byte[] write(BuildingFormat format) {
        return Server.writeBuilding(this, format);
    }

    /** Keeps it as the template {@code <plugin>:<name>}. */
    public void save(String name) {
        Server.saveBuilding(name, this);
    }

    /**
     * Puts it into the world, its corner with the smallest x, y and z at {@code at}, and gives back how many blocks changed.
     * One of more than 1,048,576 blocks goes in {@link #parts}.
     */
    public int place(BlockPos at) {
        return place(at, new AreaPlacing());
    }

    /** The same, turned, mirrored or with updates. */
    public int place(BlockPos at, AreaPlacing how) {
        return Server.placeBuilding(at, this, how);
    }

    /** A piece of a large building, and where its lowest corner goes. */
    public record Piece(BlockPos at, Building what) {}

    /** How wide, high and deep a piece is at most: chunks and their sections are 16 wide, so none cuts one in two. */
    private static final int PIECE = 32;

    /**
     * A large one cut into pieces to put down over several ticks, so that the game goes on smoothly: each with the
     * place where its own lowest corner goes when the whole is put down at {@code at} like this. Place them all in this
     * order with the same {@code how}: the last ones hold what lives in it, which needs its walls.
     */
    public java.util.List<Piece> parts(BlockPos at, AreaPlacing how) {
        var out = new java.util.ArrayList<Piece>();
        var living = new java.util.ArrayList<Piece>();
        boolean aside = how.turn() == TemplateTurn.RIGHT || how.turn() == TemplateTurn.LEFT;
        int width = area.width(), depth = area.depth();
        for (int[] y : pieces(at.y(), area.height())) {
            for (int[] z : pieces(at.z(), aside ? width : depth)) {
                for (int[] x : pieces(at.x(), aside ? depth : width)) {
                    // Back to how it lies in the area: turned first, then mirrored.
                    int wide = aside ? z[1] : x[1], deep = aside ? x[1] : z[1];
                    int left = switch (how.turn()) {
                        case NONE -> x[0];
                        case RIGHT -> z[0];
                        case AROUND -> width - x[0] - x[1];
                        case LEFT -> width - z[0] - z[1];
                    };
                    int back = switch (how.turn()) {
                        case NONE -> z[0];
                        case RIGHT -> depth - x[0] - x[1];
                        case AROUND -> depth - z[0] - z[1];
                        case LEFT -> x[0];
                    };
                    if (how.mirror() == TemplateMirror.LEFT_RIGHT) back = depth - back - deep;
                    if (how.mirror() == TemplateMirror.FRONT_BACK) left = width - left - wide;
                    out.add(new Piece(at.offset(x[0], y[0], z[0]), new Building(area.part(left, y[0], back, wide, y[1], deep))));
                    if (y[0] > 0) continue;
                    // What lives above this piece of its floor.
                    var here = new java.util.ArrayList<BuildingEntity>();
                    for (BuildingEntity e : entities) {
                        if (lies(e.x(), left, wide, width) && lies(e.z(), back, deep, depth)) here.add(e.withX(e.x() - left).withZ(e.z() - back));
                    }
                    if (!here.isEmpty()) living.add(new Piece(at.offset(x[0], 0, z[0]), new Building(new BlockArea(wide, 1, deep)).withEntities(here)));
                }
            }
        }
        out.addAll(living);
        return out;
    }

    /** The pieces of one side: where each begins, counted from the start of the side, and how long it is. */
    private static java.util.List<int[]> pieces(int from, int size) {
        var out = new java.util.ArrayList<int[]>();
        for (int start = from; start < from + size; ) {
            int next = Math.min((Math.floorDiv(start, PIECE) + 1) * PIECE, from + size);
            out.add(new int[] {start - from, next - start});
            start = next;
        }
        return out;
    }

    /** (What hangs over the edge is of the edge.) */
    private static boolean lies(double v, int from, int size, int whole) {
        int cell = Math.min((int) Math.max(v, 0), whole - 1);
        return cell >= from && cell < from + size;
    }
