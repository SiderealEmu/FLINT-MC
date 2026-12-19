// Prints vanilla enchanting-table offers for a few items, seeds and bookshelf counts, to compare
// with Flint's (`cargo test enchant_dump -- --ignored --nocapture`). Run like Validate.java, with
// the server jar and its libraries on the class path: java -cp "$CP" EnchCheck
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.tags.EnchantmentTags;
import net.minecraft.util.RandomSource;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.enchantment.EnchantmentHelper;
import net.minecraft.world.item.enchantment.EnchantmentInstance;
import java.util.*;

public class EnchCheck {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var ra = Validate.fullRegistries();
        var reg = ra.lookupOrThrow(Registries.ENCHANTMENT);
        var ids = reg.asHolderIdMap();
        var tag = reg.get(EnchantmentTags.IN_ENCHANTING_TABLE).get();
        for (String name : new String[]{"diamond_sword", "book", "iron_pickaxe", "bow", "golden_helmet", "fishing_rod", "trident", "mace"}) {
            ItemStack st = new ItemStack(BuiltInRegistries.ITEM.getValue(Identifier.withDefaultNamespace(name)));
            for (int seed : new int[]{0, 12345, -987654, 42, 7777777}) {
                for (int books : new int[]{0, 7, 15}) {
                    RandomSource random = RandomSource.create();
                    random.setSeed(seed);
                    int[] costs = new int[3], clue = {-1, -1, -1}, level = {-1, -1, -1};
                    for (int i = 0; i < 3; i++) {
                        costs[i] = EnchantmentHelper.getEnchantmentCost(random, i, books, st);
                        if (costs[i] < i + 1) costs[i] = 0;
                    }
                    List<String> lists = new ArrayList<>();
                    for (int i = 0; i < 3; i++) {
                        if (costs[i] > 0) {
                            random.setSeed(seed + i);
                            List<EnchantmentInstance> l = EnchantmentHelper.selectEnchantment(random, st, costs[i], tag.stream());
                            if (st.is(Items.BOOK) && l.size() > 1) l.remove(random.nextInt(l.size()));
                            if (!l.isEmpty()) {
                                EnchantmentInstance e = l.get(random.nextInt(l.size()));
                                clue[i] = ids.getId(e.enchantment());
                                level[i] = e.level();
                            }
                            StringBuilder sb = new StringBuilder("[");
                            for (int k = 0; k < l.size(); k++) {
                                if (k > 0) sb.append(", ");
                                sb.append("(").append(ids.getId(l.get(k).enchantment())).append(", ").append(l.get(k).level()).append(")");
                            }
                            lists.add(sb.append("]").toString());
                        }
                    }
                    System.out.println(name + " " + seed + " " + books + " " + Arrays.toString(costs) + " " + Arrays.toString(clue) + " " + Arrays.toString(level) + (lists.isEmpty() ? "" : " " + String.join(" ", lists)));
                }
            }
        }
    }
}
