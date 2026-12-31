import it.unimi.dsi.fastutil.doubles.DoubleList;
import java.io.*;
import java.nio.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * Dumps where vanilla cuts each block's collision shape into cells, into
 * src/assets/shape_grids.bin (raw deflate of the table below). What is caught inside a block is
 * stopped at these cuts.
 *
 *   u16 grid_count, then per grid, for x, y and z: u8 cut_count, f32 per cut
 *   u32 state_count, then per state: u16 grid (0: the shape is empty or in one piece)
 */
public class ShapeGridDump {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        int n = Block.BLOCK_STATE_REGISTRY.size();
        List<List<List<Float>>> grids = new ArrayList<>();
        Map<List<List<Float>>, Integer> index = new HashMap<>();
        grids.add(List.of(List.of(), List.of(), List.of()));
        int[] of = new int[n];
        for (int id = 0; id < n; id++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            VoxelShape shape = s.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            if (shape.isEmpty()) continue;
            List<List<Float>> grid = new ArrayList<>();
            boolean cut = false;
            for (Direction.Axis a : Direction.Axis.values()) {
                DoubleList at = shape.getCoords(a);
                List<Float> cuts = new ArrayList<>();
                for (int i = 0; i < at.size(); i++) cuts.add((float) at.getDouble(i));
                cut |= cuts.size() > 2;
                grid.add(cuts);
            }
            if (!cut) continue;
            Integer i = index.get(grid);
            if (i == null) { i = grids.size(); grids.add(grid); index.put(grid, i); }
            of[id] = i;
        }
        ByteBuffer b = ByteBuffer.allocate(1 << 20).order(ByteOrder.LITTLE_ENDIAN);
        b.putShort((short) grids.size());
        for (var g : grids) for (var axis : g) {
            b.put((byte) axis.size());
            for (float c : axis) b.putFloat(c);
        }
        b.putInt(n);
        for (int g : of) b.putShort((short) g);
        Deflater d = new Deflater(9, true);
        d.setInput(b.array(), 0, b.position());
        d.finish();
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[65536];
        while (!d.finished()) out.write(buf, 0, d.deflate(buf));
        Files.write(Path.of(args[0]), out.toByteArray());
        System.out.println(n + " states, " + grids.size() + " grids, " + b.position() + " bytes -> " + out.size());
    }
}
