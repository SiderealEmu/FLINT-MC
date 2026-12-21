import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;

public class BeDump {
    public static void main(String[] a) {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        for (Block b : BuiltInRegistries.BLOCK) {
            if (b instanceof EntityBlock eb && b.defaultBlockState().hasBlockEntity()) {
                String block = BuiltInRegistries.BLOCK.getKey(b).getPath();
                try {
                    BlockEntity be = eb.newBlockEntity(BlockPos.ZERO, b.defaultBlockState());
                    if (be == null) continue;
                    System.out.println(block + " " + BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(be.getType()).getPath());
                } catch (Throwable t) {
                    // Some block entities (the vault, whose default key item needs data
                    // components) cannot be made this early: ask the types instead.
                    for (var type : BuiltInRegistries.BLOCK_ENTITY_TYPE) {
                        if (type.isValid(b.defaultBlockState())) {
                            System.out.println(block + " " + BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(type).getPath());
                        }
                    }
                }
            }
        }
    }
}
