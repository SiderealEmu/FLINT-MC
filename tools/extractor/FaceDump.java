import java.io.*;
import java.nio.*;
import java.nio.file.*;
import java.util.zip.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.SupportType;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;

/**
 * Dumps per-block-state face and fluid facts used by world generation into
 * src/assets/block_faces.bin (raw deflate of the table below).
 *
 *   u32 state_count, then per state (little-endian):
 *   u32 faces: bits 0-5 isFaceSturdy FULL, 6-11 CENTER, 12-17 RIGID (Direction order down, up,
 *       north, south, west, east), 18-23 collision shape face full, 24 collision shape is a full
 *       block, 25-30 collision shape face not empty
 *   u8 fluid: bits 0-2 type (0 empty, 1 water, 2 lava), bits 3-6 amount (1-8), bit 7 source
 *   u8 occlusion: bits 0-5 getFaceOcclusionShape(direction) is a full block
 */
public class FaceDump {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        int n = Block.BLOCK_STATE_REGISTRY.size();
        ByteBuffer b = ByteBuffer.allocate(4 + n * 6).order(ByteOrder.LITTLE_ENDIAN);
        b.putInt(n);
        var g = EmptyBlockGetter.INSTANCE;
        var p = BlockPos.ZERO;
        for (int id = 0; id < n; id++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            int f = 0;
            for (Direction d : Direction.values()) {
                int i = d.ordinal();
                if (s.isFaceSturdy(g, p, d, SupportType.FULL)) f |= 1 << i;
                if (s.isFaceSturdy(g, p, d, SupportType.CENTER)) f |= 1 << (6 + i);
                if (s.isFaceSturdy(g, p, d, SupportType.RIGID)) f |= 1 << (12 + i);
                if (Block.isFaceFull(s.getCollisionShape(g, p), d)) f |= 1 << (18 + i);
                if (!s.getCollisionShape(g, p).getFaceShape(d).isEmpty()) f |= 1 << (25 + i);
            }
            if (s.isCollisionShapeFullBlock(g, p)) f |= 1 << 24;
            b.putInt(f);
            FluidState fs = s.getFluidState();
            int t = fs.isEmpty() ? 0 : fs.getType() == Fluids.WATER ? 1 : 2;
            int fl = t | (fs.getAmount() << 3);
            if (!fs.isEmpty() && fs.isSource()) fl |= 0x80;
            b.put((byte) fl);
            int oc = 0;
            for (Direction d : Direction.values()) if (Block.isShapeFullBlock(s.getFaceOcclusionShape(d))) oc |= 1 << d.ordinal();
            b.put((byte) oc);
        }
        Deflater d = new Deflater(9, true);
        d.setInput(b.array());
        d.finish();
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[65536];
        while (!d.finished()) out.write(buf, 0, d.deflate(buf));
        Files.write(Path.of(args[0]), out.toByteArray());
        System.out.println(n + " states, " + b.array().length + " bytes -> " + out.size());
    }
}
