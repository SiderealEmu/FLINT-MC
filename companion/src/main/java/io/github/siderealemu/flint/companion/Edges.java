package io.github.siderealemu.flint.companion;

import com.google.gson.JsonArray;
import com.google.gson.JsonDeserializationContext;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import java.util.ArrayList;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.renderer.block.dispatch.BlockStateModelPart;
import net.minecraft.client.resources.model.SimpleModelWrapper;
import net.minecraft.client.resources.model.cuboid.CuboidFace;
import net.minecraft.client.resources.model.cuboid.CuboidModelElement;
import net.minecraft.client.resources.model.cuboid.UnbakedCuboidGeometry;
import net.minecraft.client.resources.model.geometry.BakedQuad;
import net.minecraft.client.resources.model.geometry.QuadCollection;
import net.minecraft.client.resources.model.geometry.UnbakedGeometry;
import net.minecraft.client.resources.model.sprite.Material;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

/**
 * Edges of blocks that are left out beside the same block: the frame of a whole pane of glass. The game
 * can only leave a face out for one neighbour, and an edge has two that matter: the one before its
 * face and the one beside it. A model names such edges in a list of its own, {@code flint:edges},
 * which the game reads over without this mod.
 */
public final class Edges implements BlockStateModelPart {
    private static final String KEY = "flint:edges";
    private static final Direction[] SIDES = Direction.values();
    /** An edge goes through the baking with the side it looks at in place of a colour's number. */
    private static final int MARK = 0x464c4e00;
    /** Where the block stands that this thread is about to draw. */
    private static final ThreadLocal<Place> HERE = ThreadLocal.withInitial(Place::new);
    /** Whether there are such models at all: nearly everywhere there are none. */
    private static volatile boolean any;

    private static final class Place {
        Block block;
        final BlockPos.MutableBlockPos pos = new BlockPos.MutableBlockPos();
        /** Whose quads are being asked for side by side, and as what. */
        Edges asked;
        BlockStateModelPart as;
    }

    private final SimpleModelWrapper whole;
    /** The model for each set of sides with the same block, made when it is first seen. */
    private final BlockStateModelPart[] beside = new BlockStateModelPart[1 << SIDES.length];

    private Edges(SimpleModelWrapper whole) {
        this.whole = whole;
    }

    /** A model's boxes with its edges, if it has some. */
    public static UnbakedGeometry read(UnbakedGeometry boxes, JsonDeserializationContext context, JsonObject model) {
        if (!(boxes instanceof UnbakedCuboidGeometry(List<CuboidModelElement> elements)) || !(model.get(KEY) instanceof JsonArray edges)) {
            return boxes;
        }
        List<CuboidModelElement> all = new ArrayList<>(elements);
        for (JsonElement json : edges) {
            // (One that does not say what side it is beside is left out, as Flint does for Bedrock.)
            if (!(json instanceof JsonObject edge) || !(edge.get("beside") instanceof JsonPrimitive beside)) {
                continue;
            }
            Direction side = Direction.byName(beside.getAsString());
            if (side == null) {
                continue;
            }
            CuboidModelElement e = context.deserialize(edge, CuboidModelElement.class);
            Map<Direction, CuboidFace> faces = new EnumMap<>(Direction.class);
            e.faces().forEach((d, f) -> faces.put(d, new CuboidFace(f.cullForDirection(), MARK + side.ordinal(), f.texture(), f.uvs(), f.rotation())));
            all.add(new CuboidModelElement(e.from(), e.to(), faces, e.rotation(), e.shadeDirectionOverride(), e.lightEmission()));
        }
        any = true;
        return new UnbakedCuboidGeometry(all);
    }

    private static int mark(BakedQuad quad) {
        int side = quad.materialInfo().tintIndex() - MARK;
        return side >= 0 && side < SIDES.length ? side : -1;
    }

    /** What is drawn for a model that is ready: itself, or one that looks at what is beside it. */
    public static BlockStateModelPart of(BlockStateModelPart part) {
        if (!any || !(part instanceof SimpleModelWrapper(QuadCollection quads, boolean corners, Material.Baked bits))) {
            return part;
        }
        return quads.getAll().stream().anyMatch(q -> mark(q) >= 0) ? new Edges(new SimpleModelWrapper(quads, corners, bits)) : part;
    }

    /** A thread asks for the seed of a block at a place: it is about to draw it. */
    public static void drawing(BlockState state, BlockPos pos) {
        if (any) {
            Place here = HERE.get();
            here.block = state.getBlock();
            here.pos.set(pos);
            here.asked = null;
        }
    }

    /** A block is about to be drawn that stands nowhere in the world, such as one in a display. */
    public static void drawingNowhere() {
        if (any) {
            Place here = HERE.get();
            here.block = null;
            here.asked = null;
        }
    }

    /** As it is drawn at the place that was asked for last, or by itself if none was. (A block may have several parts, which all ask.) */
    public BlockStateModelPart here() {
        Place here = HERE.get();
        Block block = here.block;
        // (The land of a section is drawn again after each change in it or right beside it, so what
        // is read here while the game goes on is never old for long.)
        ClientLevel level = block == null ? null : Minecraft.getInstance().level;
        int sides = 0;
        if (level != null) {
            BlockPos.MutableBlockPos at = new BlockPos.MutableBlockPos();
            for (Direction side : SIDES) {
                if (level.getBlockState(at.setWithOffset(here.pos, side)).is(block)) {
                    sides |= 1 << side.ordinal();
                }
            }
        }
        return with(sides);
    }

    private BlockStateModelPart with(int sides) {
        BlockStateModelPart made = beside[sides];
        if (made == null) {
            QuadCollection.Builder quads = new QuadCollection.Builder();
            for (BakedQuad quad : whole.getQuads(null)) {
                if (stays(quad, sides)) {
                    quads.addUnculledFace(plain(quad));
                }
            }
            for (Direction side : SIDES) {
                for (BakedQuad quad : whole.getQuads(side)) {
                    if (stays(quad, sides)) {
                        quads.addCulledFace(side, plain(quad));
                    }
                }
            }
            // (Two threads may make the same one: either will do.)
            made = new SimpleModelWrapper(quads.build(), whole.useAmbientOcclusion(), whole.particleMaterial());
            beside[sides] = made;
        }
        return made;
    }

    private static boolean stays(BakedQuad quad, int sides) {
        int side = mark(quad);
        return side < 0 || (sides & 1 << side) == 0;
    }

    /** The same without the mark. */
    private static BakedQuad plain(BakedQuad q) {
        if (mark(q) < 0) {
            return q;
        }
        BakedQuad.MaterialInfo m = q.materialInfo();
        BakedQuad.MaterialInfo info = new BakedQuad.MaterialInfo(
            m.sprite(), m.layer(), m.itemRenderType(), m.itemGlintRenderType(), m.itemGlintSpecialRenderType(), CuboidFace.NO_TINT, m.shadeDirectionOverride(), m.lightEmission());
        return new BakedQuad(q.position0(), q.position1(), q.position2(), q.position3(), q.packedUV0(), q.packedUV1(), q.packedUV2(), q.packedUV3(), q.direction(), info);
    }

    /** (Fabric's own way to draw, which Sodium goes too, asks the part itself, for each side and last for none.) */
    @Override
    public List<BakedQuad> getQuads(Direction side) {
        Place here = HERE.get();
        if (here.asked != this) {
            here.as = here();
            here.asked = this;
        }
        List<BakedQuad> quads = here.as.getQuads(side);
        if (side == null) {
            here.asked = null;
        }
        return quads;
    }

    @Override
    public boolean useAmbientOcclusion() {
        return whole.useAmbientOcclusion();
    }

    @Override
    public Material.Baked particleMaterial() {
        return whole.particleMaterial();
    }

    @Override
    public int materialFlags() {
        return whole.materialFlags();
    }
}
