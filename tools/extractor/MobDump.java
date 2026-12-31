import java.io.*;
import java.lang.reflect.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.EntityDataSerializer;
import net.minecraft.network.syncher.EntityDataSerializers;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.SpawnPlacementTypes;
import net.minecraft.world.entity.SpawnPlacements;
import net.minecraft.world.entity.ai.attributes.Attribute;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;
import net.minecraft.world.entity.ai.attributes.RangedAttribute;

/**
 * Dumps entity facts from the vanilla server as JSON lines (input for tools/gen_mobs.py).
 * Run with the vanilla server jar and its libraries on the classpath (Java 25):
 *   {"serializer":id,"name":field name}
 *   {"attribute":id,"name":..,"default":..,"min":..,"max":..}
 *   {"entity":id,"name":..,"class":..,"category":..,"width":..,"height":..,"eye":..,"passenger":[[x,y,z]..],
 *    "vehicle":[[x,y,z]],"fire_immune":..,
 *    "tracking":..,"interval":..,"deltas":..,"summon":..,"save":..,"peaceful":..,"far":..,"loot":..,
 *    "placement":..,"heightmap":..,"attributes":{name:base},"data":[[class,field,id,serializer]..]}
 * A second argument writes src/assets/mob_blocks.bin: per block state (Java state id order) one byte
 * with the static PathType (WalkNodeEvaluator.getPathTypeFromState) and one byte of flags:
 *   1 pathfindable LAND, 2 pathfindable WATER, 4 pathfindable AIR, then isValidSpawn for
 *   8 a zombie (ordinary mobs), 16 a magma cube (fire immune), 32 an ocelot, 64 a polar bear,
 *   128 a parrot.
 */
public class MobDump {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new FileOutputStream(args[0]), false, "UTF-8");
        Map<EntityDataSerializer<?>, Integer> serIds = new IdentityHashMap<>();
        for (Field f : EntityDataSerializers.class.getDeclaredFields()) {
            if (!Modifier.isStatic(f.getModifiers()) || !EntityDataSerializer.class.isAssignableFrom(f.getType())) continue;
            f.setAccessible(true);
            EntityDataSerializer<?> s = (EntityDataSerializer<?>) f.get(null);
            int id = EntityDataSerializers.getSerializedId(s);
            serIds.put(s, id);
            out.println("{\"serializer\":" + id + ",\"name\":\"" + f.getName() + "\"}");
        }
        for (Attribute a : BuiltInRegistries.ATTRIBUTE) {
            int id = BuiltInRegistries.ATTRIBUTE.getId(a);
            String name = BuiltInRegistries.ATTRIBUTE.getKey(a).getPath();
            double min = Double.NaN, max = Double.NaN;
            if (a instanceof RangedAttribute r) { min = r.getMinValue(); max = r.getMaxValue(); }
            out.println("{\"attribute\":" + id + ",\"name\":\"" + name + "\",\"default\":" + num(a.getDefaultValue()) + ",\"min\":" + num(min) + ",\"max\":" + num(max) + "}");
        }
        // Each type's entity class, from the generic type of its EntityTypes field.
        Map<EntityType<?>, Class<?>> classes = new IdentityHashMap<>();
        for (Field f : net.minecraft.world.entity.EntityTypes.class.getDeclaredFields()) {
            if (!Modifier.isStatic(f.getModifiers()) || f.getType() != EntityType.class) continue;
            if (!(f.getGenericType() instanceof ParameterizedType pt)) continue;
            Type arg = pt.getActualTypeArguments()[0];
            if (arg instanceof ParameterizedType p2) arg = p2.getRawType();
            if (!(arg instanceof Class<?> c)) continue;
            f.setAccessible(true);
            classes.put((EntityType<?>) f.get(null), c);
        }
        for (EntityType<?> t : BuiltInRegistries.ENTITY_TYPE) {
            int id = BuiltInRegistries.ENTITY_TYPE.getId(t);
            String name = BuiltInRegistries.ENTITY_TYPE.getKey(t).getPath();
            Class<?> cls = classes.getOrDefault(t, t.getBaseClass());
            StringBuilder sb = new StringBuilder();
            sb.append("{\"entity\":").append(id).append(",\"name\":\"").append(name).append("\"");
            sb.append(",\"class\":\"").append(cls.getName()).append("\"");
            sb.append(",\"supers\":[");
            boolean firstSuper = true;
            for (Class<?> c = cls.getSuperclass(); c != null && c != Object.class; c = c.getSuperclass()) {
                sb.append(firstSuper ? "" : ",").append("\"").append(c.getSimpleName()).append("\"");
                firstSuper = false;
            }
            for (Class<?> i : allInterfaces(cls)) {
                sb.append(firstSuper ? "" : ",").append("\"").append(i.getSimpleName()).append("\"");
                firstSuper = false;
            }
            sb.append("]");
            sb.append(",\"category\":\"").append(t.getCategory().getName()).append("\"");
            sb.append(",\"width\":").append(num(t.getWidth())).append(",\"height\":").append(num(t.getHeight()));
            sb.append(",\"eye\":").append(num(t.getDimensions().eyeHeight()));
            // Riding attachment points (EntityAttachments: PASSENGER seats, VEHICLE offset).
            Field af = net.minecraft.world.entity.EntityAttachments.class.getDeclaredField("attachments");
            af.setAccessible(true);
            @SuppressWarnings("unchecked")
            Map<net.minecraft.world.entity.EntityAttachment, List<net.minecraft.world.phys.Vec3>> am =
                (Map<net.minecraft.world.entity.EntityAttachment, List<net.minecraft.world.phys.Vec3>>) af.get(t.getDimensions().attachments());
            for (var e : new Object[][] {{"passenger", net.minecraft.world.entity.EntityAttachment.PASSENGER}, {"vehicle", net.minecraft.world.entity.EntityAttachment.VEHICLE}}) {
                sb.append(",\"").append(e[0]).append("\":[");
                boolean firstPoint = true;
                for (var v : am.get((net.minecraft.world.entity.EntityAttachment) e[1])) {
                    sb.append(firstPoint ? "" : ",").append("[").append(num(v.x)).append(",").append(num(v.y)).append(",").append(num(v.z)).append("]");
                    firstPoint = false;
                }
                sb.append("]");
            }
            sb.append(",\"fire_immune\":").append(t.fireImmune());
            sb.append(",\"tracking\":").append(t.clientTrackingRange());
            sb.append(",\"interval\":").append(t.updateInterval());
            sb.append(",\"deltas\":").append(t.trackDeltas());
            sb.append(",\"summon\":").append(t.canSummon());
            sb.append(",\"save\":").append(t.canSerialize());
            sb.append(",\"peaceful\":").append(t.isAllowedInPeaceful());
            sb.append(",\"far\":").append(t.canSpawnFarFromPlayer());
            sb.append(",\"loot\":\"").append(t.getDefaultLootTable().map(k -> k.identifier().getPath()).orElse("")).append("\"");
            var pt = SpawnPlacements.getPlacementType(t);
            String placement = pt == SpawnPlacementTypes.ON_GROUND ? "on_ground" : pt == SpawnPlacementTypes.IN_WATER ? "in_water" : pt == SpawnPlacementTypes.IN_LAVA ? "in_lava" : "none";
            sb.append(",\"placement\":\"").append(placement).append("\"");
            sb.append(",\"heightmap\":\"").append(SpawnPlacements.getHeightmapType(t).getSerializedName()).append("\"");
            if (DefaultAttributes.hasSupplier(t)) {
                @SuppressWarnings("unchecked")
                AttributeSupplier sup = DefaultAttributes.getSupplier((EntityType) t);
                sb.append(",\"attributes\":{");
                boolean first = true;
                for (Attribute a : BuiltInRegistries.ATTRIBUTE) {
                    Holder<Attribute> h = BuiltInRegistries.ATTRIBUTE.wrapAsHolder(a);
                    if (!sup.hasAttribute(h)) continue;
                    if (!first) sb.append(",");
                    first = false;
                    sb.append("\"").append(BuiltInRegistries.ATTRIBUTE.getKey(a).getPath()).append("\":").append(num(sup.getBaseValue(h)));
                }
                sb.append("}");
            }
            // Synched data accessors along the class hierarchy, base class first.
            List<Class<?>> chain = new ArrayList<>();
            for (Class<?> c = cls; c != null && c != Object.class; c = c.getSuperclass()) chain.add(0, c);
            sb.append(",\"data\":[");
            boolean first = true;
            for (Class<?> c : chain) {
                List<Object[]> rows = new ArrayList<>();
                for (Field f : c.getDeclaredFields()) {
                    if (!Modifier.isStatic(f.getModifiers()) || f.getType() != EntityDataAccessor.class) continue;
                    f.setAccessible(true);
                    EntityDataAccessor<?> acc = (EntityDataAccessor<?>) f.get(null);
                    rows.add(new Object[] { acc.id(), f.getName(), serIds.getOrDefault(acc.serializer(), -1) });
                }
                rows.sort(Comparator.comparingInt(r -> (Integer) r[0]));
                for (Object[] r : rows) {
                    if (!first) sb.append(",");
                    first = false;
                    sb.append("[\"").append(c.getSimpleName()).append("\",\"").append(r[1]).append("\",").append(r[0]).append(",").append(r[2]).append("]");
                }
            }
            sb.append("]}");
            out.println(sb);
        }
        out.close();
        if (args.length > 1) {
            fullRegistries(); // binds block and fluid tags, which path types depend on
            dumpBlocks(args[1]);
        }
    }

    static void fullRegistries() throws Exception {
        var repo = net.minecraft.server.packs.repository.ServerPacksSource.createVanillaTrustedRepository();
        var pack = new net.minecraft.server.WorldLoader.PackConfig(repo, net.minecraft.world.level.WorldDataConfiguration.DEFAULT, false, true);
        var init = new net.minecraft.server.WorldLoader.InitConfig(pack, net.minecraft.commands.Commands.CommandSelection.DEDICATED, net.minecraft.server.permissions.LevelBasedPermissionSet.OWNER);
        java.util.concurrent.Executor ex = Runnable::run;
        net.minecraft.server.WorldLoader.<Object, net.minecraft.core.RegistryAccess.Frozen>load(init,
            ctx -> new net.minecraft.server.WorldLoader.DataLoadOutput<>(new Object(), ctx.datapackDimensions()),
            (rm, res, layers, d) -> { res.updateComponentsAndStaticRegistryTags(); return layers.compositeAccess(); },
            ex, ex).get();
    }

    /** A world holding one block at the origin and air elsewhere. */
    static java.util.Set<Class<?>> allInterfaces(Class<?> c) {
        java.util.Set<Class<?>> out = new java.util.LinkedHashSet<>();
        for (; c != null; c = c.getSuperclass()) {
            java.util.ArrayDeque<Class<?>> q = new java.util.ArrayDeque<>(java.util.Arrays.asList(c.getInterfaces()));
            while (!q.isEmpty()) {
                Class<?> i = q.poll();
                if (out.add(i)) q.addAll(java.util.Arrays.asList(i.getInterfaces()));
            }
        }
        return out;
    }

    static final class One implements net.minecraft.world.level.BlockGetter {
        net.minecraft.world.level.block.state.BlockState state;
        public net.minecraft.world.level.block.entity.BlockEntity getBlockEntity(net.minecraft.core.BlockPos p) { return null; }
        public net.minecraft.world.level.block.state.BlockState getBlockState(net.minecraft.core.BlockPos p) {
            return p.equals(net.minecraft.core.BlockPos.ZERO) ? state : net.minecraft.world.level.block.Blocks.AIR.defaultBlockState();
        }
        public net.minecraft.world.level.material.FluidState getFluidState(net.minecraft.core.BlockPos p) { return getBlockState(p).getFluidState(); }
        public int getMinY() { return -64; }
        public int getHeight() { return 384; }
    }

    static void dumpBlocks(String path) throws Exception {
        Method m = net.minecraft.world.level.pathfinder.WalkNodeEvaluator.class.getDeclaredMethod("getPathTypeFromState", net.minecraft.world.level.BlockGetter.class, net.minecraft.core.BlockPos.class);
        m.setAccessible(true);
        One one = new One();
        var reg = net.minecraft.world.level.block.Block.BLOCK_STATE_REGISTRY;
        int n = reg.size();
        byte[] outb = new byte[n * 2];
        EntityType<?>[] spawnTypes = { net.minecraft.world.entity.EntityTypes.ZOMBIE, net.minecraft.world.entity.EntityTypes.MAGMA_CUBE,
            net.minecraft.world.entity.EntityTypes.OCELOT, net.minecraft.world.entity.EntityTypes.POLAR_BEAR, net.minecraft.world.entity.EntityTypes.PARROT };
        for (int id = 0; id < n; id++) {
            var st = reg.byId(id);
            one.state = st;
            var pt = (net.minecraft.world.level.pathfinder.PathType) m.invoke(null, one, net.minecraft.core.BlockPos.ZERO);
            int flags = 0;
            if (st.isPathfindable(net.minecraft.world.level.pathfinder.PathComputationType.LAND)) flags |= 1;
            if (st.isPathfindable(net.minecraft.world.level.pathfinder.PathComputationType.WATER)) flags |= 2;
            if (st.isPathfindable(net.minecraft.world.level.pathfinder.PathComputationType.AIR)) flags |= 4;
            for (int k = 0; k < spawnTypes.length; k++) {
                if (st.isValidSpawn(one, net.minecraft.core.BlockPos.ZERO, spawnTypes[k])) flags |= 8 << k;
            }
            outb[id * 2] = (byte) pt.ordinal();
            outb[id * 2 + 1] = (byte) flags;
        }
        try (FileOutputStream f = new FileOutputStream(path)) { f.write(outb); }
    }

    static String num(double d) {
        if (Double.isNaN(d)) return "null";
        if (Double.isInfinite(d)) return d > 0 ? "1e308" : "-1e308";
        return Double.toString(d);
    }
}
