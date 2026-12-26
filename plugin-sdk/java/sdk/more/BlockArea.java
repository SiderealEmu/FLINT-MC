    /** An area in which no block is said yet: put down like this it changes nothing. */
    public BlockArea(int width, int height, int depth) {
        this(width, height, depth, new int[width * height * depth]);
        palette = new java.util.ArrayList<>(java.util.List.of(""));
    }

    /** All blocks from one corner to the other, up to 1,048,576, with what is in them. */
    public static BlockArea read(BlockPos from, BlockPos to) {
        return Server.readBlocks(from, to);
    }

    /** Another one with the same blocks. (The {@code with} methods make areas that share theirs with this one.) */
    public BlockArea duplicate() {
        BlockArea made = new BlockArea(width, height, depth, blocks.clone());
        made.palette = new java.util.ArrayList<>(palette);
        made.data = new java.util.ArrayList<>(data);
        return made;
    }

    /** {@code stone} and {@code minecraft:stone} are the same. */
    private static String full(String block) {
        return block.isEmpty() || block.contains(":") ? block : "minecraft:" + block;
    }

    private static String kindOf(String block) {
        int at = block.indexOf('[');
        return at < 0 ? block : block.substring(0, at);
    }

    private int place(int x, int y, int z) {
        return x < 0 || y < 0 || z < 0 || x >= width || y >= height || z >= depth ? -1 : x + (z + y * depth) * width;
    }

    /** The number a block has in {@link #blocks()}: looking up a name takes longer than putting down a number. */
    public int kind(String block) {
        String name = full(block);
        int at = palette.indexOf(name);
        if (at >= 0) return at;
        if (!(palette instanceof java.util.ArrayList)) palette = new java.util.ArrayList<>(palette);
        palette.add(name);
        return palette.size() - 1;
    }

    /** The block at a place, counted from the corner with the smallest x, y and z; "" where none is said or outside. */
    public String get(int x, int y, int z) {
        int at = place(x, y, z);
        return at < 0 ? "" : palette.get(blocks[at]);
    }

    /**
     * Puts a block at a place: {@code stone}, {@code oak_stairs[facing=east]}. {@code ""} leaves what the world has
     * there. Nothing happens outside the area.
     */
    public void set(int x, int y, int z, String block) {
        int at = place(x, y, z);
        if (at < 0) return;
        blocks[at] = kind(block);
        forget(at, null);
    }

    /** What is in a block is gone with it; another is said, if any is. */
    private void forget(int at, String instead) {
        if (!(data instanceof java.util.ArrayList)) data = new java.util.ArrayList<>(data);
        data.removeIf(d -> d.first() == at);
        if (instead != null) data.add(new Pair<>(at, instead));
    }

    /** Makes one block of all. */
    public void fill(String block) {
        java.util.Arrays.fill(blocks, kind(block));
        data = new java.util.ArrayList<>();
    }

    /**
     * Puts another block in the place of some. {@code old} names them all ({@code minecraft:oak_stairs}) or only those that
     * are just so ({@code minecraft:oak_stairs[facing=east,half=bottom,...]}). Gives back how many there were.
     */
    public int replace(String old, String by) {
        String name = full(old);
        boolean[] olds = new boolean[palette.size()];
        boolean any = false;
        for (int i = 0; i < olds.length; i++) {
            String has = palette.get(i);
            olds[i] = has.equals(name) || !name.contains("[") && kindOf(has).equals(name);
            any |= olds[i];
        }
        if (!any) return 0;
        int now = kind(by), count = 0;
        boolean[] changed = data.isEmpty() ? null : new boolean[blocks.length];
        for (int i = 0; i < blocks.length; i++) {
            if (blocks[i] < olds.length && olds[blocks[i]]) {
                blocks[i] = now;
                count++;
                if (changed != null) changed[i] = true;
            }
        }
        if (changed != null) {
            data = new java.util.ArrayList<>(data);
            data.removeIf(d -> changed[d.first()]);
        }
        return count;
    }

    /** How many there are of each block, by its name without its properties, the most first. */
    public java.util.List<Pair<String, Integer>> count() {
        int[] each = new int[palette.size()];
        for (int block : blocks) each[block]++;
        var sums = new java.util.TreeMap<String, Integer>();
        for (int i = 0; i < each.length; i++) {
            if (each[i] > 0 && !palette.get(i).isEmpty()) sums.merge(kindOf(palette.get(i)), each[i], Integer::sum);
        }
        var list = new java.util.ArrayList<Pair<String, Integer>>();
        sums.forEach((block, n) -> list.add(new Pair<>(block, n)));
        list.sort((a, b) -> Integer.compare(b.second(), a.second()));
        return list;
    }

    /** What a chest holds, a sign says and the like, as SNBT; null if nothing. */
    public String contents(int x, int y, int z) {
        int at = place(x, y, z);
        for (var d : data) {
            if (d.first() == at) return d.second();
        }
        return null;
    }

    /** Says what is in the chest at a place, as SNBT: {@code {Items:[{Slot:0b,id:"minecraft:bread",count:3}]}}. */
    public void setContents(int x, int y, int z, String data) {
        int at = place(x, y, z);
        if (at >= 0) forget(at, data);
    }

    /** A piece of it, from a corner of so many blocks along x, y and z. What would be outside is left out. */
    public BlockArea part(int x, int y, int z, int width, int height, int depth) {
        x = Math.min(Math.max(x, 0), this.width);
        y = Math.min(Math.max(y, 0), this.height);
        z = Math.min(Math.max(z, 0), this.depth);
        BlockArea out = new BlockArea(Math.min(width, this.width - x), Math.min(height, this.height - y), Math.min(depth, this.depth - z));
        out.palette = new java.util.ArrayList<>();
        // Only the names it needs, each with its new number.
        int[] numbers = new int[palette.size()];
        int at = 0;
        for (int up = 0; up < out.height; up++) {
            for (int back = 0; back < out.depth; back++) {
                int row = x + (z + back + (y + up) * this.depth) * this.width;
                for (int i = row; i < row + out.width; i++) {
                    if (numbers[blocks[i]] == 0) {
                        out.palette.add(palette.get(blocks[i]));
                        numbers[blocks[i]] = out.palette.size();
                    }
                    out.blocks[at++] = numbers[blocks[i]] - 1;
                }
            }
        }
        var inside = new java.util.ArrayList<Pair<Integer, String>>();
        for (var d : data) {
            int i = d.first();
            int to = out.place(i % this.width - x, i / (this.width * this.depth) - y, i / this.width % this.depth - z);
            if (to >= 0) inside.add(new Pair<>(to, d.second()));
        }
        out.data = inside;
        return out;
    }

    /**
     * Puts it into the world, its corner with the smallest x, y and z at {@code at}, and gives back how many blocks
     * changed. All stays just as it was put (water does not flow) until something touches it.
     */
    public int place(BlockPos at) {
        return place(at, new AreaPlacing());
    }

    /** The same, turned, mirrored or with updates. */
    public int place(BlockPos at, AreaPlacing how) {
        return Server.setBlocks(at, this, how);
    }
