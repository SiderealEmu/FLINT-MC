// The scripts of an add-on: `@minecraft/server` and `@minecraft/server-ui`, on what Flint has.
import * as host from 'flint:script/source'
import { server } from '../../../sdk/server.js'
import { trace } from '../../../sdk/globals.js'
import { made, used } from '../../link.js'
import * as blocks from './blocks.js'
import { DEEDS, doDeed, familyTag, foresee, lineOf } from './commands.js'
import { capital, full, lacks, list, own, short } from './core.js'
import { Entity, entityFrom } from './entities.js'
import { asks, isWanted, told } from './events.js'
import { familiesOf } from './families.js'
import { entityOf, itemOf } from './ids.js'
import * as items from './items.js'
import { blockComponentRegistry, itemComponentRegistry, startParts } from './parts.js'
import * as players from './players.js'
import * as scores from './scores.js'
import { structures } from './buildings.js'
import { scriptEvent, system } from './system.js'
import { serverUi } from './ui.js'
import { before2, values } from './values.js'
import { Dimension, World, dimensionAt, ruleOf, ruleText, world } from './world.js'

own.rules = { of: ruleOf, text: ruleText }
Object.assign(own, { entityNamed: entityOf, itemNamed: itemOf, entityOf: entityFrom, dimensionAt, system, structures, scriptEvent, trace, uses: {} })

// ----- the modules -----

class CommandError extends Error {}
class MolangVariableMap {
  setColorRGB(name, colour) {
    this.colour = colour
  }
  setColorRGBA(name, colour) {
    this.colour = colour
  }
  setFloat() {}
  setSpeedAndDirection() {}
  setVector3() {}
}
const all = (kind, make) => ({ get: id => make(id), getAll: () => server.registry(kind).map(id => make(id)) })
/** A class with nothing but its name, for what scripts only name. */
const named = name => ({ [name]: class {} })[name]

const core = () => ({
  ...values,
  ...(own.version > 1 ? {} : before2),
  world, system, World, Entity, Dimension, CommandError, MolangVariableMap,
  Block: blocks.Block, BlockPermutation: blocks.BlockPermutation, BlockType: blocks.BlockType, BlockVolume: blocks.BlockVolume, ListBlockVolume: blocks.ListBlockVolume,
  ItemStack: items.ItemStack, ItemType: items.ItemType, Container: items.Container, ContainerSlot: items.ContainerSlot, EnchantmentType: items.EnchantmentType,
  Player: players.Player, ScreenDisplay: players.ScreenDisplay, Camera: players.Camera, ScoreboardObjective: scores.ScoreboardObjective, ScoreboardIdentity: scores.ScoreboardIdentity,
  EnchantmentTypes: all('enchantment', id => new items.EnchantmentType(id)),
  EffectTypes: all('mob_effect', id => ({ getName: () => short(id) })),
  EntityTypes: all('entity_type', id => ({ id: full(id), localizationKey: `entity.${short(id)}.name` })),
  BlockTypes: { get: id => new blocks.BlockType(full(id)), getAll: () => server.registry('block').map(id => new blocks.BlockType(id)) },
  ItemTypes: { get: id => own.addon.names.item(full(id)) && new items.ItemType(full(id)), getAll: () => server.items().map(({ id }) => new items.ItemType(id)) },
  DimensionTypes: { get: id => ({ typeId: full(id) }), getAll: () => server.dimensions().map(({ dimension }) => ({ typeId: dimensionAt(dimension).id })) },
  BiomeTypes: { get: id => ({ id: full(id) }), getAll: () => server.registry('worldgen/biome').map(id => ({ id })) },
  Potions: items.Potions, EffectType: named('EffectType'), EntityType: named('EntityType'),
  TicksPerSecond: 20, TicksPerDay: 24000, MoonPhaseCount: 8,
})

/** `DiamondBlock` of `MinecraftBlockTypes` is `minecraft:diamond_block`. */
const vanilla = prefix => new Proxy({}, { get: (_, name) => (typeof name === 'string' ? prefix + name.replace(/(?!^)([A-Z]|\d+)/g, '_$1').toLowerCase() : undefined) })
const modules = {
  '@minecraft/server': core,
  '@minecraft/server-ui': () => serverUi,
  '@minecraft/vanilla-data': () => Object.fromEntries([...['Block', 'Entity', 'Item', 'Dimension', 'Biome', 'Potion'].map(kind => [`Minecraft${kind}Types`, vanilla('minecraft:')]), ...['Effect', 'Enchantment'].map(kind => [`Minecraft${kind}Types`, vanilla('')]), ['MinecraftCameraPresetsTypes', vanilla('minecraft:')]]),
  '@minecraft/common': () => ({}),
  '@minecraft/server-admin': () => ({ transferPlayer: (player, { hostname, port }) => server.transfer(player.flint, hostname, port), variables: { get: () => undefined, names: [] }, secrets: { get: () => undefined, names: [] } }),
}

/** The things of a module, and for each that Flint does not have something that says so when it is used. */
function moduleOf(name) {
  if (!modules[name]) lacks(`the module ${name}`)
  const there = modules[name]?.() ?? {}
  return new Proxy(there, {
    has: () => true,
    get(_, what) {
      if (what in there || typeof what !== 'string') return there[what]
      if (what === 'default') return there
      lacks(`${what} of ${name}`)
      return (there[what] = named(what))
    },
  })
}

/** The file that `./lamp` or `./lamp.js` is in another one. */
function pathOf(from, needed) {
  if (/^@minecraft\//.test(needed)) return needed
  // (What begins with no dot is looked for from the pack's scripts.)
  const folder = own.scripts.map(pack => pack.folder).find(folder => from.startsWith(folder)) ?? ''
  const base = needed.startsWith('.') ? from.split('/').slice(0, -1) : [...folder.split('/').filter(Boolean), 'scripts']
  for (const part of needed.split('/')) {
    if (part === '..') base.pop()
    else if (part !== '.' && part) base.push(part)
  }
  const path = base.join('/')
  const found = [path, `${path}.js`, `${path}/index.js`].find(one => own.addon.known.has(one))
  if (!found) throw new TypeError(`${from}: there is no ${needed}`)
  return found
}

/** Reads the scripts, so that they are known when the plugin starts: the time for that is short. */
export function prepare() {
  host.keep(JSON.stringify(made(entries(), pathOf)))
}
const entries = () => own.scripts.map(({ folder, script }) => folder + script)

// ----- its commands -----

const takes = {
  BlockType: 'block', Boolean: 'yes-no', EntitySelector: 'entities', EntityType: 'word', Float: { number: [-3e7, 3e7] }, Integer: { whole: [-2147483648, 2147483647] }, ItemType: 'item', Location: 'position', PlayerSelector: 'players', String: 'text',
}
const enums = new Map()
const commands = new Map()
const customCommandRegistry = {
  registerEnum: (name, values) => void enums.set(name, values.map(String)),
  registerCommand({ name, description, permissionLevel = 0, mandatoryParameters = [], optionalParameters = [] }, run) {
    const called = short(name).replace(/^.*:/, '')
    const part = ({ name, type }) => ({ name: name.replace(/^.*:/, ''), takes: type === 'Enum' ? { choice: enums.get(name) ?? ['?'] } : (takes[type] ?? 'text') })
    const [must, may] = [mandatoryParameters.map(part), optionalParameters.map(part)]
    const forms = Array.from({ length: may.length + 1 }, (_, i) => [...must, ...may.slice(0, i)])
    commands.set(called, { run, parts: [...mandatoryParameters, ...optionalParameters] })
    server.registerCommand({ name: called, description: description ?? '', usage: '', aliases: [], opLevel: permissionLevel > 0 ? 2 : 0, permission: undefined, forms: forms.length === 1 && !forms[0].length ? [[]] : forms })
  },
}
const givenAs = ({ tag, val }) => {
  if (tag === 'players') return val.map(entityFrom)
  if (tag === 'entities') return val.map(entityFrom)
  if (tag === 'position') return { x: val.x, y: val.y, z: val.z }
  if (tag === 'item') return new items.ItemType(items.stackOf(val).typeId)
  if (tag === 'block') return blocks.BlockPermutation.of(val).type
  return val
}
export function command(sender, name, args) {
  if (name === DEEDS) {
    doDeed(args[0])
    return true
  }
  if (name === 'scriptevent') {
    const { entity } = server.getOrigin()
    const by = sender.tag === 'player' ? entityFrom(sender.val) : entityFrom(entity)
    scriptEvent({ id: args[0] ?? '', message: args.slice(1).join(' '), sourceType: by ? 'Entity' : 'Server', sourceEntity: by })
    return true
  }
  const found = commands.get(name)
  if (!found) return undefined
  const given = new Map(server.commandValues().map(one => [one.name, givenAs(one.value)]))
  const { entity, block } = server.getOrigin()
  const by = sender.tag === 'player' ? entityFrom(sender.val) : entityFrom(entity)
  const origin = { sourceType: by ? 'Entity' : block ? 'Block' : 'Server', sourceEntity: by, sourceBlock: block && blocks.blockAt(block.dimension, block), initiator: undefined }
  const result = found.run(origin, ...found.parts.map(part => given.get(part.name.replace(/^.*:/, ''))))
  if (result?.message) result.status ? server.refuse(result.message) : server.reply(result.message)
  return true
}

// ----- running them -----

/** What the scripts know of the add-on. */
export function about({ addon, names, scripts, drops, sounds, items, blocks, mobs, states, projectiles, icons }) {
  Object.assign(own, { addon, scripts, items, blocks, mobs, projectiles, icons, loot: drops })
  // (`1.12.0-beta`: the names of many things changed from version 1 to 2.)
  const wanted = scripts.flatMap(({ manifest }) => manifest.dependencies ?? []).find(one => one.module_name === '@minecraft/server')?.version
  own.functions = new Map()
  own.version = Array.isArray(wanted) ? wanted[0] : /^1\./.test(wanted) ? 1 : 2
  Object.assign(addon, { names, sounds, states })
  own.structuresInPacks = new Map(addon.behaviours.flatMap(pack => pack.below('structures', '.mcstructure').map(file => {
    const parts = file.slice('structures/'.length, -'.mcstructure'.length).split('/')
    return [parts.length > 1 ? `${parts[0]}:${parts.slice(1).join('/')}` : `mystructure:${parts[0]}`, pack.folder + file]
  })))
}

/**
 * The add-on's functions as those of a data pack: `functions/tricks/jump.mcfunction` is `gems:tricks/jump`. `all`: `[[name, text]]`; with the predicates
 * that they and the scripts (`code`) ask with.
 */
export function functionsOf(all, everyTick, code) {
  const { id } = own.addon.names
  const nameOf = name => `${id}:${name.toLowerCase().replace(/[^a-z0-9_./-]/g, '_')}`
  own.functions = new Map(all.map(([name]) => [name.toLowerCase(), nameOf(name)]))
  const files = all.map(([name, text]) => {
    const lines = text.split(/\r?\n/).map((line, i) => own.addon.try(`line ${i + 1} of the function ${name}`, () => lineOf(line)) ?? '')
    return { path: `${nameOf(name).replace(':', '/function/')}.mcfunction`, contents: lines.join('\n') }
  })
  const ticking = everyTick.flatMap(name => own.functions.get(String(name).toLowerCase()) ?? [])
  if (ticking.length) files.push({ path: 'minecraft/tags/function/tick.json', contents: { values: ticking } })
  foresee(code)
  return [...files, ...[...own.predicates].map(([contents, name]) => ({ path: `${name.replace(':', '/predicate/')}.json`, contents }))]
}

/** The tags of all mobs of a family, for selectors in commands: as a plugin's content has them. `text`: where those are. */
export function familyTags(text) {
  const wanted = new Set([...text.matchAll(/\bfamily\s*=\s*!?\s*"?(\w+)/g)].map(([, family]) => family.toLowerCase()))
  // (Which one it is may only be known later.)
  const any = /\bfamily\s*=\s*!?\s*(\$\{|["'`]\s*\+)/.test(text)
  const all = new Map()
  const put = (family, mob) => all.set(family, [...(all.get(family) ?? []), mob])
  for (const id of vanillaMobs) for (const family of familiesOf(id)) put(family, entityOf(id))
  for (const [id, { components, groups, begins }] of own.mobs) for (const family of list(Object.assign({}, components, ...begins.map(name => groups[name]))['minecraft:type_family']?.family)) put(family, own.addon.names.mobs.get(id.toLowerCase()) ?? entityOf(id))
  return [...all].filter(([family]) => any || wanted.has(String(family).toLowerCase())).map(([family, members]) => ({ kind: 'entity-type', tag: familyTag(String(family)).slice(1), members: [...new Set(members)] }))
}
const vanillaMobs = 'allay armadillo axolotl bat bee blaze bogged breeze camel cat cave_spider chicken cod copper_golem cow creaking creeper dolphin donkey drowned elder_guardian ender_dragon enderman endermite evocation_illager fox frog ghast glow_squid goat guardian happy_ghast hoglin horse husk iron_golem llama magma_cube mooshroom mule ocelot panda parrot phantom pig piglin piglin_brute pillager player polar_bear pufferfish rabbit ravager salmon sheep shulker silverfish skeleton skeleton_horse slime sniffer snow_golem spider squid stray strider tadpole trader_llama tropicalfish turtle vex villager_v2 vindicator wandering_trader warden witch wither wither_skeleton wolf zoglin zombie zombie_horse zombie_pigman zombie_villager_v2 armor_stand boat chest_boat minecart chest_minecart hopper_minecart tnt_minecart tnt'.split(' ')

export function start() {
  own.running = true
  server.registerCommand({ name: DEEDS, description: 'What commands of the add-on do that Flint has none for', usage: '', aliases: [], opLevel: 2, permission: undefined, forms: [] })
  if (!own.scripts.length) return
  const use = used(JSON.parse(host.kept()), pathOf, name => (/^@minecraft\//.test(name) ? moduleOf(name) : undefined))
  for (const entry of entries()) use(entry)
  const dimensionRegistry = { registerCustomDimension: () => lacks('dimensions of its own') }
  const worldClockRegistry = { registerWorldClock: () => lacks('clocks of its own') }
  system.beforeEvents.startup.tell({ blockComponentRegistry, itemComponentRegistry, customCommandRegistry, dimensionRegistry, worldClockRegistry })
  // (That was its name in version 1.)
  if (Object.hasOwn(world.beforeEvents, 'worldInitialize')) world.beforeEvents.worldInitialize.tell({ blockComponentRegistry, itemComponentRegistry })
  startParts()
  if (system.afterEvents.scriptEventReceive.heard) {
    try {
      server.registerCommand({ name: 'scriptevent', description: 'Tells scripts of add-ons something', usage: '/scriptevent <id> <message>', aliases: [], opLevel: 2, permission: undefined, forms: [] })
    } catch (error) {
      server.log('warn', `/scriptevent is another add-on's: ${error.message ?? error}`)
    }
  }
}
export function stop() {
  system.beforeEvents.shutdown.tell({ cancel: false })
}
export { asks, capital, isWanted, own, told }
