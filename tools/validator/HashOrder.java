import java.util.*;
import net.minecraft.core.BlockPos;

// Prints random BlockPos sets: "S" + insertion order, then "O" + HashSet iteration order.
public class HashOrder {
    public static void main(String[] args) {
        Random r = new Random(Long.parseLong(args[0]));
        int n = Integer.parseInt(args[1]);
        StringBuilder sb = new StringBuilder();
        for (int t = 0; t < n; t++) {
            List<BlockPos> ins = new ArrayList<>();
            int kind = t % 3;
            int bx = r.nextInt(64) - 32, by = r.nextInt(120) - 64, bz = r.nextInt(64) - 32;
            if (kind == 0) { // staircase patch
                int rad = 2 + r.nextInt(9), sx = r.nextInt(3) - 1, sz = r.nextInt(3) - 1;
                for (int dx = -rad; dx <= rad; dx++) for (int dz = -rad; dz <= rad; dz++)
                    if (r.nextFloat() < 0.9f) ins.add(new BlockPos(bx + dx, by + dx * sx + dz * sz + (r.nextFloat() < 0.2f ? 1 : 0), bz + dz));
            } else if (kind == 1) { // random box
                int m = 10 + r.nextInt(400);
                for (int i = 0; i < m; i++) ins.add(new BlockPos(bx + r.nextInt(17) - 8, by + r.nextInt(30), bz + r.nextInt(17) - 8));
            } else { // tree-ish: blobs of leaves around columns
                int h = 4 + r.nextInt(25);
                for (int y = 0; y < h; y++) ins.add(new BlockPos(bx, by + y, bz));
                int rad = 1 + r.nextInt(5);
                for (int y = h - 4; y <= h + 1; y++) for (int dx = -rad; dx <= rad; dx++) for (int dz = -rad; dz <= rad; dz++)
                    if (r.nextFloat() < 0.8f) ins.add(new BlockPos(bx + dx, by + y, bz + dz));
            }
            Set<BlockPos> set = new HashSet<>();
            sb.append('S');
            for (BlockPos p : ins) if (set.add(p)) sb.append(' ').append(p.getX()).append(',').append(p.getY()).append(',').append(p.getZ());
            sb.append("\nO");
            for (BlockPos p : set) sb.append(' ').append(p.getX()).append(',').append(p.getY()).append(',').append(p.getZ());
            sb.append('\n');
        }
        System.out.print(sb);
    }
}
