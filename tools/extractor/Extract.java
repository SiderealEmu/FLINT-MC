import java.io.*;
import java.nio.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.StandingAndWallBlockItem;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * Dumps per-block-state game properties from the vanilla server into src/assets/blockinfo.bin.
 * Run with the vanilla server jar and its libraries on the classpath (see README).
 * A second argument also writes per-item and per-block facts as JSON lines (for gen_assets.py):
 *   {"item":id,"name":..,"class":..,"block":default state or -1,"wall":wall state or -1}
 *   {"block":id,"name":..,"class":..,"friction":..,"speed":..,"jump":..,"resistance":..,"loot":..}
 *
 * Format (little-endian):
 *   u32 state_count
 *   per state: u8 light_emission, u8 light_dampening, u16 flags, f32 destroy_speed, u16 shape_index
 *   u32 shape_count; per shape: u8 box_count, box_count * 6 f32 (minX minY minZ maxX maxY maxZ)
 */
public class Extract {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        int n = Block.BLOCK_STATE_REGISTRY.size();
        ByteArrayOutputStream states = new ByteArrayOutputStream();
        List<List<AABB>> shapes = new ArrayList<>();
        Map<List<AABB>, Integer> shapeIndex = new HashMap<>();
        ByteBuffer b = ByteBuffer.allocate(10).order(ByteOrder.LITTLE_ENDIAN);
        for (int id = 0; id < n; id++) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            int flags = 0;
            if (s.isAir()) flags |= 1;
            if (s.isSolid()) flags |= 1 << 1;
            if (s.propagatesSkylightDown()) flags |= 1 << 2;
            if (s.isSolidRender()) flags |= 1 << 3;
            if (s.canOcclude()) flags |= 1 << 4;
            if (s.canBeReplaced()) flags |= 1 << 5;
            if (s.hasBlockEntity()) flags |= 1 << 6;
            if (s.isRandomlyTicking()) flags |= 1 << 7;
            if (s.liquid()) flags |= 1 << 8;
            if (s.requiresCorrectToolForDrops()) flags |= 1 << 9;
            if (!s.getFluidState().isEmpty()) flags |= 1 << 10;
            if (s.useShapeForLightOcclusion()) flags |= 1 << 11;
            if (s.isRedstoneConductor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) flags |= 1 << 12;
            if (s.ignitedByLava()) flags |= 1 << 13;
            VoxelShape shape = s.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            List<AABB> boxes = shape.isEmpty() ? List.of() : shape.toAabbs();
            Integer si = shapeIndex.get(boxes);
            if (si == null) { si = shapes.size(); shapes.add(boxes); shapeIndex.put(boxes, si); }
            b.clear();
            b.put((byte) s.getLightEmission());
            b.put((byte) s.getLightDampening());
            b.putShort((short) flags);
            b.putFloat(s.getDestroySpeed(EmptyBlockGetter.INSTANCE, BlockPos.ZERO));
            states.write(b.array(), 0, 8);
            ByteBuffer t = ByteBuffer.allocate(2).order(ByteOrder.LITTLE_ENDIAN);
            t.putShort((short) (int) si);
            states.write(t.array());
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        ByteBuffer h = ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN);
        h.putInt(n); out.write(h.array());
        out.write(states.toByteArray());
        h.clear(); h.putInt(shapes.size()); out.write(h.array());
        for (List<AABB> boxes : shapes) {
            out.write(boxes.size());
            ByteBuffer bb = ByteBuffer.allocate(24 * boxes.size()).order(ByteOrder.LITTLE_ENDIAN);
            for (AABB a : boxes) {
                bb.putFloat((float) a.minX); bb.putFloat((float) a.minY); bb.putFloat((float) a.minZ);
                bb.putFloat((float) a.maxX); bb.putFloat((float) a.maxY); bb.putFloat((float) a.maxZ);
            }
            out.write(bb.array());
        }
        Files.write(Path.of(args[0]), out.toByteArray());
        if (args.length > 1) {
            StringBuilder j = new StringBuilder();
            for (Item item : BuiltInRegistries.ITEM) {
                int block = -1, wall = -1;
                if (item instanceof BlockItem bi) block = Block.getId(bi.getBlock().defaultBlockState());
                if (item instanceof StandingAndWallBlockItem sw) {
                    try {
                        java.lang.reflect.Field f = StandingAndWallBlockItem.class.getDeclaredField("wallBlock");
                        f.setAccessible(true);
                        wall = Block.getId(((Block) f.get(sw)).defaultBlockState());
                    } catch (ReflectiveOperationException e) { throw new RuntimeException(e); }
                }
                j.append("{\"item\":").append(BuiltInRegistries.ITEM.getId(item))
                 .append(",\"name\":\"").append(BuiltInRegistries.ITEM.getKey(item).getPath())
                 .append("\",\"class\":\"").append(item.getClass().getSimpleName())
                 .append("\",\"block\":").append(block).append(",\"wall\":").append(wall).append("}\n");
            }
            for (Block block : BuiltInRegistries.BLOCK) {
                j.append("{\"block\":").append(BuiltInRegistries.BLOCK.getId(block))
                 .append(",\"name\":\"").append(BuiltInRegistries.BLOCK.getKey(block).getPath())
                 .append("\",\"class\":\"").append(block.getClass().getSimpleName())
                 .append("\",\"friction\":").append(block.getFriction())
                 .append(",\"speed\":").append(block.getSpeedFactor())
                 .append(",\"jump\":").append(block.getJumpFactor())
                 .append(",\"resistance\":").append(block.getExplosionResistance())
                 .append(",\"loot\":\"").append(block.getLootTable().map(k -> k.identifier().getPath()).orElse("")).append("\"}\n");
            }
            Files.writeString(Path.of(args[1]), j.toString());
        }
        System.out.println("states=" + n + " shapes=" + shapes.size() + " bytes=" + out.size());
    }
}
