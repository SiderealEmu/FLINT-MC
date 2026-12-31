import java.io.*;
import java.nio.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.Direction;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.lighting.LightEngine;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * Dumps the face shapes the light engine uses into src/assets/light_faces.bin (raw deflate of the
 * table below), so Flint's light stops at faces a block covers the way vanilla's does
 * (LightEngine.shapeOccludes, ChunkSkyLightSources.isEdgeOccluded).
 *
 *   u32 state_count, then per state 6 x u16 (Direction order down, up, north, south, west,
 *       east): the face LightEngine.getOcclusionShape(state, direction) gives, as
 *       0 empty, 1 a full face, 2 + i the partial face i
 *   u32 partial_count, then for each partial face i a row of partial_count bits (LSB first,
 *       rows padded to whole bytes): bit j = Shapes.faceShapeOccludes(face i, face j). Faces
 *       on different axes never meet; their bits are 0.
 *
 * Build and run (server jar unpacked from the bundler, libraries on the class path):
 *   javac -cp "server.jar:libs/*" -d out LightDump.java
 *   java -cp "out:server.jar:libs/*" LightDump src/assets/light_faces.bin
 */
public class LightDump {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        int n = Block.BLOCK_STATE_REGISTRY.size();
        Direction[] dirs = Direction.values();
        Map<String, Integer> ids = new HashMap<>();
        List<VoxelShape> partial = new ArrayList<>();
        List<Direction.Axis> axes = new ArrayList<>();
        ByteBuffer b = ByteBuffer.allocate(4 + n * 12).order(ByteOrder.LITTLE_ENDIAN);
        b.putInt(n);
        for (int id = 0; id < n; id++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            for (Direction d : dirs) {
                VoxelShape f = LightEngine.getOcclusionShape(s, d);
                int v;
                if (f.isEmpty()) v = 0;
                else if (Shapes.faceShapeOccludes(f, Shapes.empty())) v = 1;
                else {
                    String key = d.getAxis() + ":" + footprint(f, d.getAxis());
                    Integer i = ids.get(key);
                    if (i == null) {
                        i = partial.size();
                        ids.put(key, i);
                        partial.add(f);
                        axes.add(d.getAxis());
                    }
                    v = 2 + i;
                }
                b.putShort((short) v);
            }
        }
        int p = partial.size();
        int row = (p + 7) / 8;
        ByteBuffer m = ByteBuffer.allocate(4 + p * row).order(ByteOrder.LITTLE_ENDIAN);
        m.putInt(p);
        for (int i = 0; i < p; i++) {
            byte[] bits = new byte[row];
            for (int j = 0; j < p; j++) {
                if (axes.get(i) == axes.get(j) && Shapes.faceShapeOccludes(partial.get(i), partial.get(j))) bits[j >> 3] |= (byte) (1 << (j & 7));
            }
            m.put(bits);
        }
        ByteArrayOutputStream raw = new ByteArrayOutputStream();
        raw.write(b.array());
        raw.write(m.array());
        Deflater d = new Deflater(9, true);
        d.setInput(raw.toByteArray());
        d.finish();
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[65536];
        while (!d.finished()) out.write(buf, 0, d.deflate(buf));
        Files.write(Path.of(args[0]), out.toByteArray());
        System.out.println(n + " states, " + p + " partial faces, " + raw.size() + " bytes -> " + out.size());
    }

    /** The face's boxes seen along its axis, sorted, as a key. */
    static String footprint(VoxelShape f, Direction.Axis a) {
        List<String> r = new ArrayList<>();
        for (AABB x : f.toAabbs()) {
            double u0, v0, u1, v1;
            switch (a) {
                case X -> { u0 = x.minY; v0 = x.minZ; u1 = x.maxY; v1 = x.maxZ; }
                case Y -> { u0 = x.minX; v0 = x.minZ; u1 = x.maxX; v1 = x.maxZ; }
                default -> { u0 = x.minX; v0 = x.minY; u1 = x.maxX; v1 = x.maxY; }
            }
            r.add(u0 + "," + v0 + "," + u1 + "," + v1);
        }
        Collections.sort(r);
        return String.join(";", r);
    }
}
