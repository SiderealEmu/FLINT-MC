// What this add-on does by itself: tests/ground.test plays it with a player of each edition.
import { CommandPermissionLevel, CustomCommandParamType, CustomCommandStatus, ItemStack, MolangVariableMap, system, world } from '@minecraft/server'
import { ActionFormData, MessageFormData, ModalFormData } from '@minecraft/server-ui'
import { runAll } from './ground.js'
import './checks.js'

// ----- its blocks and items, and a command -----

class Lamp {
  onPlayerInteract({ block, player }, { params }) {
    const { permutation } = block
    const charge = permutation.getState('ground:charge')
    block.setPermutation(charge < params.most ? permutation.withState('ground:charge', charge + 1) : permutation.withState('ground:lit', true))
    player.onScreenDisplay.setActionBar(`charge ${charge}`)
  }
  onPlace({ block, previousBlock }) {
    world.sendMessage(`a lamp at ${block.x} instead of ${previousBlock.type.id}`)
  }
  onPlayerBreak({ brokenBlockPermutation, player }) {
    world.sendMessage(`${player.name} broke a lamp of ${brokenBlockPermutation.getState('ground:charge')}`)
  }
}

system.beforeEvents.startup.subscribe(({ blockComponentRegistry, itemComponentRegistry, customCommandRegistry }) => {
  blockComponentRegistry.registerCustomComponent('ground:lamp', new Lamp())
  blockComponentRegistry.registerCustomComponent('ground:clock', {
    onTick({ block }) {
      const time = block.permutation.getState('ground:time')
      if (time < 7) block.setPermutation(block.permutation.withState('ground:time', time + 1))
    },
    onStepOn({ entity }) {
      entity.sendMessage?.('tick, tock')
    },
  })
  itemComponentRegistry.registerCustomComponent('ground:wand', {
    onUse({ source, itemStack }, { params }) {
      source.sendMessage(`${itemStack.typeId} of ${params.power}`)
    },
    onUseOn({ block, source }) {
      source.sendMessage(`the wand on ${block.typeId}`)
    },
  })

  customCommandRegistry.registerEnum('ground:colour', ['red', 'green'])
  customCommandRegistry.registerCommand(
    {
      name: 'ground:paint',
      description: 'Says what is painted',
      permissionLevel: CommandPermissionLevel.Any,
      mandatoryParameters: [{ name: 'ground:colour', type: CustomCommandParamType.Enum }, { name: 'who', type: CustomCommandParamType.PlayerSelector }],
      optionalParameters: [{ name: 'times', type: CustomCommandParamType.Integer }],
    },
    ({ sourceEntity }, colour, who, times = 1) => {
      system.run(() => sourceEntity.sendMessage(`${who.map(one => one.name).join(', ')} in ${colour}, ${times} times`))
      return { status: CustomCommandStatus.Success, message: 'It is painted' }
    },
  )
})

// ----- what it hears -----

world.beforeEvents.chatSend.subscribe(event => {
  if (event.message !== '!coins') return
  event.cancel = true
  system.run(() => event.sender.sendMessage(`${event.sender.name} has ${event.sender.getDynamicProperty('coins') ?? 0} coins`))
})
world.afterEvents.playerSpawn.subscribe(({ player, initialSpawn }) => {
  if (initialSpawn) player.sendMessage({ rawtext: [{ text: '§aWelcome, ' }, { selector: '@s' }] })
})
world.beforeEvents.playerBreakBlock.subscribe(event => {
  if (event.block.typeId === 'minecraft:bedrock' || event.block.typeId === 'minecraft:gold_block') event.cancel = true
})
world.afterEvents.playerBreakBlock.subscribe(({ player, brokenBlockPermutation }) => {
  player.setDynamicProperty('coins', (player.getDynamicProperty('coins') ?? 0) + 1)
  player.sendMessage(`a coin for ${brokenBlockPermutation.type.id}`)
})
world.afterEvents.entityDie.subscribe(({ deadEntity, damageSource }) => {
  if (deadEntity.typeId === 'minecraft:chicken') world.sendMessage(`a chicken died of ${damageSource.cause}, by ${damageSource.damagingEntity?.name}`)
}, { entityTypes: ['minecraft:chicken'] })
world.beforeEvents.entityHurt?.subscribe(event => {
  if (event.hurtEntity.nameTag === 'Safe') event.cancel = true
})

// ----- forms -----

async function ask(player) {
  const { selection, canceled } = await new ActionFormData().title('Stall').body('What will it be?').button('Apples').button('Nothing', 'textures/items/apple').show(player)
  if (canceled) return player.sendMessage('closed')
  if (selection === 1) return player.sendMessage('nothing then')
  const { formValues } = await new ModalFormData().title('Apples').slider('How many', 1, 10, { defaultValue: 4 }).toggle('Gift wrapped', { defaultValue: true }).textField('For whom', 'a name', { defaultValue: 'Kim' }).dropdown('Kind', ['red', 'green']).show(player)
  const [many, wrapped, whom, kind] = formValues
  player.getComponent('inventory').container.addItem(new ItemStack('minecraft:apple', many))
  const sure = await new MessageFormData().title('Sure?').body(`${many} for ${whom}`).button1('Yes').button2('No').show(player)
  player.sendMessage(`${many} ${wrapped ? 'wrapped' : 'plain'}, kind ${kind}, for ${whom}: ${sure.selection}`)
}

system.afterEvents.scriptEventReceive.subscribe(({ id, message, sourceEntity }) => {
  const [player] = world.getAllPlayers()
  if (id === 'ground:run') runAll(player, line => world.sendMessage(line))
  if (id === 'ground:ask') ask(sourceEntity)
  if (id === 'ground:puff') {
    const told = new MolangVariableMap()
    told.setColorRGBA('variable.tint', { red: 0.5, green: 1, blue: 0.5, alpha: 0.75 })
    told.setFloat('wide', 0.5)
    if (message === 'alone') player.spawnParticle('ground:Puff', player.location, told)
    else player.dimension.spawnParticle('ground:puff', { x: 0, y: -58, z: 0 }, told)
  }
  if (id === 'ground:say') world.sendMessage(`it says ${message}`)
}, { namespaces: ['ground'] })
