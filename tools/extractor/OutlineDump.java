import java.io.*;
import java.lang.reflect.Method;
import java.nio.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * Dumps every block state's outline (BlockState.getShape: what the player aims at, and what
 * cushions rest on) into src/assets/block_outlines.bin (raw deflate of the table below). Flint's
 * blockinfo.bin holds collision shapes only, and the two differ for fences, walls, plants,
 * snow layers, soul sand, cactus and many more.
 *
 * Blocks whose outline moves with a random offset (flowers, bamboo, pointed dripstone) are
 * dumped without it: Flint moves the outline by BlockBehaviour's XZ or XYZ offset for each
 * position. Short grass and small dripleaf have an offset that moves only their model.
 *
 *   u32 state_count, then per state: u16 shape index, u8 offset (0 none, 1 XZ, 2 XYZ), and
 *       for an offset f32 max horizontal, f32 max vertical (getMaxHorizontalOffset,
 *       getMaxVerticalOffset)
 *   u32 shape_count; per shape: u16 box_count, box_count * 6 f32 (minX minY minZ maxX maxY maxZ)
 *
 * Build and run (server jar unpacked from the bundler, libraries on the class path):
 *   javac -cp "server.jar:libs/*" -d out OutlineDump.java
 *   java -cp "out:server.jar:libs/*" OutlineDump src/assets/block_outlines.bin
 */
public class OutlineDump {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        Method maxH = BlockBehaviour.class.getDeclaredMethod("getMaxHorizontalOffset");
        Method maxV = BlockBehaviour.class.getDeclaredMethod("getMaxVerticalOffset");
        maxH.setAccessible(true);
        maxV.setAccessible(true);
        int n = Block.BLOCK_STATE_REGISTRY.size();
        List<List<AABB>> shapes = new ArrayList<>();
        Map<List<AABB>, Integer> shapeIndex = new HashMap<>();
        ByteArrayOutputStream raw = new ByteArrayOutputStream();
        ByteBuffer h = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN);
        h.putInt(n);
        raw.write(h.array(), 0, 4);
        int offsets = 0;
        for (int i = 0; i < n; i++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(i);
            VoxelShape shape = s.getShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            int offset = 0;
            // Only some blocks with an offset move their outline by it (flowers do, short
            // grass and small dripleaf do not): see whether the outline moves at all.
            boolean moves = false;
            for (int x = 1; x < 16 && s.hasOffsetFunction() && !shape.isEmpty() && !moves; x++) {
                moves = !s.getShape(EmptyBlockGetter.INSTANCE, new BlockPos(x, 0, x * 7)).bounds().equals(shape.bounds());
            }
            if (moves) {
                Vec3 at = s.getOffset(BlockPos.ZERO);
                shape = shape.move(-at.x, -at.y, -at.z);
                offset = 1;
                // The y offset is 0 for XZ and below 0 for most positions with XYZ.
                for (int x = 0; x < 16 && offset == 1; x++) {
                    if (s.getOffset(new BlockPos(x, 0, x * 7)).y != 0.0) offset = 2;
                }
                // The outline anywhere is the base moved by the offset there.
                for (int x = -40; x < 40; x++) {
                    BlockPos p = new BlockPos(x * 13, x, x * -29);
                    AABB want = shape.move(s.getOffset(p)).bounds(), got = s.getShape(EmptyBlockGetter.INSTANCE, p).bounds();
                    if (!near(want, got))
                        throw new IllegalStateException(s + " at " + p + ": " + want + " != " + got);
                }
                offsets++;
            }
            List<AABB> boxes = shape.isEmpty() ? List.of() : shape.toAabbs();
            Integer si = shapeIndex.get(boxes);
            if (si == null) {
                si = shapes.size();
                shapes.add(boxes);
                shapeIndex.put(boxes, si);
            }
            ByteBuffer b = ByteBuffer.allocate(11).order(ByteOrder.LITTLE_ENDIAN);
            b.putShort((short) (int) si);
            b.put((byte) offset);
            if (offset != 0) {
                b.putFloat((Float) maxH.invoke(s.getBlock()));
                b.putFloat((Float) maxV.invoke(s.getBlock()));
            }
            raw.write(b.array(), 0, b.position());
        }
        h.clear();
        h.putInt(shapes.size());
        raw.write(h.array(), 0, 4);
        for (List<AABB> boxes : shapes) {
            ByteBuffer b = ByteBuffer.allocate(2 + boxes.size() * 24).order(ByteOrder.LITTLE_ENDIAN);
            b.putShort((short) boxes.size());
            for (AABB a : boxes) {
                b.putFloat((float) a.minX).putFloat((float) a.minY).putFloat((float) a.minZ);
                b.putFloat((float) a.maxX).putFloat((float) a.maxY).putFloat((float) a.maxZ);
            }
            raw.write(b.array());
        }
        Deflater d = new Deflater(9, true);
        d.setInput(raw.toByteArray());
        d.finish();
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[65536];
        while (!d.finished()) out.write(buf, 0, d.deflate(buf));
        Files.write(Path.of(args[0]), out.toByteArray());
        System.out.println("states=" + n + " shapes=" + shapes.size() + " offsets=" + offsets + " raw=" + raw.size() + " bytes=" + out.size());
    }

    static boolean near(AABB a, AABB b) {
        double[] x = {a.minX - b.minX, a.minY - b.minY, a.minZ - b.minZ, a.maxX - b.maxX, a.maxY - b.maxY, a.maxZ - b.maxZ};
        for (double d : x) if (Math.abs(d) > 1e-6) return false;
        return true;
    }
}
