// Version 1: `isValid()`, small letters in the names of values, `worldInitialize`, forms with their values one after the other.
import { world, system, ItemStack, GameMode, EquipmentSlot, Player, EntityDamageCause } from "@minecraft/server";
import { ModalFormData } from "@minecraft/server-ui";
import { MinecraftBlockTypes, MinecraftEffectTypes } from "@minecraft/vanilla-data";
import * as tools from "./tools/index";

world.beforeEvents.worldInitialize.subscribe((init) => {
  init.blockComponentRegistry.registerCustomComponent("old:bell", {
    onPlayerInteract(e) {
      const rung = e.block.permutation.getState("old:rung");
      e.block.setPermutation(e.block.permutation.withState("old:rung", (rung + 1) % 3));
      e.dimension.playSound("block.bell.hit", e.block.center());
      world.sendMessage(`ding ${rung}`);
    },
    onPlayerDestroy(e) {
      world.sendMessage(`no more ${e.destroyedBlockPermutation.type.id}`);
    },
  });
});

world.afterEvents.playerSpawn.subscribe(async ({ player, initialSpawn }) => {
  if (!initialSpawn) return;
  const wrong = [];
  const should = (is, what) => is || wrong.push(what);
  try {
    should(player.isValid(), "isValid");
    should(player instanceof Player, "instanceof");
    should(player.getGameMode() === GameMode.survival, "the game mode");
    should(EntityDamageCause.entityAttack === "entityAttack", "a cause");
    should(MinecraftBlockTypes.GrassBlock === "minecraft:grass_block", "the name of a block");
    should(MinecraftEffectTypes.NightVision === "night_vision" || MinecraftEffectTypes.NightVision === "minecraft:night_vision", "the name of an effect");
    should(tools.add(2, 3) === 5, "a file of its own");
    player.applyKnockback(0, 0, 0, 0.5);
    should((await player.runCommandAsync("tag @s add old")).successCount === 1, "runCommandAsync");
    should(player.hasTag("old"), "the tag");
    const cow = player.dimension.spawnEntity("minecraft:cow<minecraft:entity_born>", { x: 8.5, y: -60, z: 8.5 });
    cow.kill();
    await null;
    const item = new ItemStack("minecraft:stick");
    player.getComponent("minecraft:equippable").setEquipment(EquipmentSlot.Offhand, item);
    should(player.getComponent("equippable").getEquipment("Offhand").typeId === "minecraft:stick", "what is in the other hand");
    for (const objective of world.scoreboard.getObjectives()) should(objective.isValid(), "an objective");
  } catch (e) {
    wrong.push(`${e}`);
  }
  world.sendMessage(wrong.length ? `old: ${wrong.join(", ")}` : "old: all is well");
});

world.beforeEvents.itemUse.subscribe((e) => {
  if (e.itemStack.typeId !== "minecraft:compass") return;
  e.cancel = true;
  system.run(() => {
    new ModalFormData()
      .title("Where to?")
      .slider("Far", 1, 9, 2, 3)
      .toggle("Fast", true)
      .dropdown("Way", ["north", "south"], 1)
      .textField("Name", "yours", "Kim")
      .show(e.source)
      .then((r) => world.sendMessage(r.canceled ? "nowhere" : r.formValues.join(" ")))
      .catch((x) => console.error(x));
  });
});
