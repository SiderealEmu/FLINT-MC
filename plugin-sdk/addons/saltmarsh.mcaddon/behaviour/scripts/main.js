import { EquipmentSlot, ItemStack, system, world } from '@minecraft/server'

// A heron takes a salted cod and gives a piece of amber for it, but only one a day.
world.beforeEvents.playerInteractWithEntity.subscribe(event => {
  const { player, target: heron, itemStack } = event
  if (heron.typeId !== 'marsh:heron' || itemStack?.typeId !== 'marsh:salted_cod') return
  event.cancel = true
  system.run(() => {
    if (heron.getDynamicProperty('marsh:gave') === world.getDay()) {
      player.onScreenDisplay.setActionBar('The heron has had enough for today')
      return
    }
    heron.setDynamicProperty('marsh:gave', world.getDay())
    const hand = player.getComponent('minecraft:equippable').getEquipmentSlot(EquipmentSlot.Mainhand)
    if (hand.amount > 1) hand.amount--
    else hand.setItem(undefined)
    heron.dimension.spawnItem(new ItemStack('marsh:amber'), heron.location)
    heron.dimension.playSound('mob.marsh.heron.call', heron.location)
  })
})
