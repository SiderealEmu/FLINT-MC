import java.io.*;
import java.nio.*;
import java.nio.file.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.MapColor;

/**
 * Dumps map colours into src/assets/map_colors.bin, for maps (vanilla MapItem.update):
 *   u32 state_count, then per state: u8 map colour id, u8 the colour a map shows when the
 *   state holds a fluid (vanilla getCorrectStateForFluidBlock: the fluid's own block unless
 *   the top face is sturdy); then 64 x u32 base RGB colours (MapColor.col, 0 for unused ids).
 * Run with the vanilla server jar and its libraries on the classpath (see README).
 */
public class MapColorDump {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        int n = Block.BLOCK_STATE_REGISTRY.size();
        ByteBuffer b = ByteBuffer.allocate(4 + n * 2 + 64 * 4).order(ByteOrder.LITTLE_ENDIAN);
        b.putInt(n);
        for (int id = 0; id < n; id++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            int own = s.getMapColor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).id;
            int fluid = own;
            if (!s.getFluidState().isEmpty() && !s.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.UP)) {
                fluid = s.getFluidState().createLegacyBlock().getMapColor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).id;
            }
            b.put((byte) own);
            b.put((byte) fluid);
        }
        for (int i = 0; i < 64; i++) {
            MapColor c = MapColor.byId(i);
            b.putInt(c == null ? 0 : c.col);
        }
        Files.write(Path.of(args[0]), b.array());
        System.out.println("states=" + n);
    }
}
