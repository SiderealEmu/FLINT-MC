import java.io.*;
import java.lang.reflect.Field;
import java.nio.*;
import java.nio.file.*;
import it.unimi.dsi.fastutil.objects.Object2IntMap;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.material.PushReaction;

/**
 * Dumps the per-state facts Flint's block behaviour needs (redstone, pistons, fluids, fire)
 * into src/assets/behavior.bin. Run like Extract (vanilla server jar + libraries on the classpath).
 *
 * Format (little-endian):
 *   u32 state_count
 *   per state: u8 fluid (bits 0-1 type: 0 empty, 1 water, 2 lava; bit 2 source; bits 3-6 amount),
 *              u8 sturdy FULL faces, u8 sturdy CENTER faces, u8 sturdy RIGID faces (bit = Direction ordinal),
 *              u8 flags (bits 0-2 push reaction ordinal; 3 signal source; 4 analog output;
 *                 5 collision shape is the full block; 6 collision shape is empty),
 *              u8 note block instrument ordinal,
 *              u8 flags2 (0 isSolid, 1 isAir, 2 canBeReplaced, 3 isSolidRender, 4 liquid)
 *   u16 block_count
 *   per block: u8 ignite odds, u8 burn odds, u8 class flags (0 LiquidBlockContainer, 1 BucketPickup,
 *              2 dynamic shape, 4 ignited by lava)
 */
public class BehaviorDump {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var g = EmptyBlockGetter.INSTANCE;
        var p = BlockPos.ZERO;
        int n = Block.BLOCK_STATE_REGISTRY.size();
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        ByteBuffer h = ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN);
        h.putInt(n);
        out.write(h.array());
        for (int id = 0; id < n; id++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            FluidState f = s.getFluidState();
            int type = f.isEmpty() ? 0 : f.getType() == Fluids.WATER ? 1 : 2;
            out.write(type | (f.isSource() ? 4 : 0) | (f.getAmount() << 3));
            for (SupportType t : new SupportType[] { SupportType.FULL, SupportType.CENTER, SupportType.RIGID }) {
                int m = 0;
                for (Direction d : Direction.values()) if (s.isFaceSturdy(g, p, d, t)) m |= 1 << d.ordinal();
                out.write(m);
            }
            int flags = s.getPistonPushReaction().ordinal();
            if (s.isSignalSource()) flags |= 1 << 3;
            if (s.hasAnalogOutputSignal()) flags |= 1 << 4;
            var shape = s.getCollisionShape(g, p);
            if (shape == net.minecraft.world.phys.shapes.Shapes.block()) flags |= 1 << 5;
            if (shape.isEmpty()) flags |= 1 << 6;
            out.write(flags);
            out.write(s.instrument().ordinal());
            int f2 = 0;
            if (s.isSolid()) f2 |= 1;
            if (s.isAir()) f2 |= 2;
            if (s.canBeReplaced()) f2 |= 4;
            if (s.isSolidRender()) f2 |= 8;
            if (s.liquid()) f2 |= 16;
            out.write(f2);
        }
        FireBlock fire = (FireBlock) Blocks.FIRE;
        Field fi = FireBlock.class.getDeclaredField("igniteOdds");
        Field fb = FireBlock.class.getDeclaredField("burnOdds");
        fi.setAccessible(true);
        fb.setAccessible(true);
        @SuppressWarnings("unchecked") Object2IntMap<Block> ign = (Object2IntMap<Block>) fi.get(fire);
        @SuppressWarnings("unchecked") Object2IntMap<Block> burn = (Object2IntMap<Block>) fb.get(fire);
        ByteBuffer c = ByteBuffer.allocate(2).order(ByteOrder.LITTLE_ENDIAN);
        c.putShort((short) BuiltInRegistries.BLOCK.size());
        out.write(c.array());
        for (Block b : BuiltInRegistries.BLOCK) {
            out.write(ign.getInt(b));
            out.write(burn.getInt(b));
            int cf = 0;
            if (b instanceof LiquidBlockContainer) cf |= 1;
            if (b instanceof BucketPickup) cf |= 2;
            if (b.hasDynamicShape()) cf |= 4;
            if (b.defaultBlockState().ignitedByLava()) cf |= 16;
            out.write(cf);
        }
        Files.write(Path.of(args[0]), out.toByteArray());
        System.out.println("states=" + n + " bytes=" + out.size() + " push=" + java.util.Arrays.toString(PushReaction.values()));
    }
}
