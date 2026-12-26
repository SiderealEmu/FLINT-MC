// Events of the add-on's own mobs, as their files have them: `entity.triggerEvent('my:grow_up')`.
import { server } from '../../../sdk/server.js'
import { full, lacks, list, number, own, safely, short } from './core.js'
import { runAs } from './commands.js'
import { entityOf, particleOf, soundOf } from './ids.js'
import { afterwards, tellSoon } from './signals.js'

const either = (a, b, test) => ({ '==': a === b, '=': a === b, equals: a === b, '!=': a !== b, not: a !== b, '<': a < b, '>': a > b, '<=': a <= b, '>=': a >= b, '<>': a !== b })[test ?? '=='] ?? a === b

const asked = {
  has_component: (it, value) => componentsOf(it)[value] !== undefined || it.hasComponent(value),
  is_family: (it, value) => it.getComponent('type_family').hasTypeFamily(value),
  has_tag: (it, value) => it.hasTag(value),
  is_baby: it => it.hasComponent('is_baby'),
  is_sneaking: it => it.isSneaking,
  is_riding: it => it.hasComponent('riding'),
  has_target: it => server.attackTarget(it.flint) !== undefined,
  in_water: it => it.isInWater,
  is_underwater: it => it.isInWater,
  on_ground: it => it.isOnGround,
  on_fire: it => it.hasComponent('onfire'),
  is_daytime: () => server.timeOfDay() % 24000 < 12542,
  clock_time: () => (server.timeOfDay() % 24000) / 24000,
  hourly_clock_time: () => server.timeOfDay() % 24000,
  random_chance: (it, value) => Math.floor(Math.random() * value) === 0,
  has_biome_tag: (it, value) => it.dimension.getBiome(it.location).hasTags([value]),
  is_biome: (it, value) => it.dimension.getBiome(it.location).id === full(value),
  is_block: (it, value) => it.dimension.getBlock(it.location)?.typeId === full(value),
  is_game_rule: (it, value) => server.gameRule(own.rules.of(value) ?? value) === 'true',
  actor_health: it => it.now.health,
  is_variant: it => it.getComponent('variant')?.value ?? 0,
  is_mark_variant: it => it.getComponent('mark_variant')?.value ?? 0,
  has_equipment: (it, value) => Object.values(['Mainhand', 'Offhand', 'Head', 'Chest', 'Legs', 'Feet']).some(slot => it.getComponent('equippable')?.getEquipment(slot)?.typeId === full(value)),
  is_raining: () => server.getWeather() !== 'clear',
  weather: () => server.getWeather(),
}
// (Of these the answer is compared with the value, of the others with true.)
const compared = new Set(['clock_time', 'hourly_clock_time', 'actor_health', 'is_variant', 'is_mark_variant', 'weather'])

/** Whether a filter of Bedrock's lets it through, as things are now. */
export function filtered(filter, it, other) {
  if (!filter) return true
  if (Array.isArray(filter)) return filter.every(one => filtered(one, it, other))
  if (filter.all_of && !list(filter.all_of).every(one => filtered(one, it, other))) return false
  if (filter.any_of && !list(filter.any_of).some(one => filtered(one, it, other))) return false
  if (filter.none_of && list(filter.none_of).some(one => filtered(one, it, other))) return false
  if (!filter.test) return true
  const who = ['other', 'player', 'target', 'damager'].includes(filter.subject) ? other : it
  if (!who) return false
  if (/^(bool|int|float|enum)_property$/.test(filter.test)) return either(who.getProperty(filter.domain), filter.value ?? true, filter.operator)
  const test = asked[filter.test]
  if (!test) {
    lacks(`the test ${filter.test}`)
    return true
  }
  const found = test(who, filter.value)
  if (compared.has(filter.test)) return either(found, filter.value, filter.operator)
  // (A test that takes a word is about that word, the others are true or false.)
  return either(Boolean(found), typeof filter.value === 'boolean' ? filter.value : true, filter.operator)
}

// ----- the parts a mob has now -----

const on = it => ({ entity: it.flint })
export const groupsOf = it => JSON.parse(server.getData(on(it), 'groups') ?? 'null') ?? own.mobs.get(it.typeId)?.begins ?? []
export const componentsOf = it => Object.assign({}, it.about?.components, ...groupsOf(it).map(name => it.about?.groups?.[name]))

/** What a component that is given to a mob in the world does to it. */
const given = {
  'minecraft:health': (it, { value, max }) => {
    const most = max ?? (Array.isArray(value) ? value[1] : value?.range_max ?? value)
    if (!number(most, 0)) return
    server.setAttribute(it.flint, 'minecraft:max_health', most)
    server.setHealth(it.flint, most)
  },
  'minecraft:movement': (it, { value }) => server.setAttribute(it.flint, 'minecraft:movement_speed', number(value?.range_max ?? value)),
  'minecraft:attack': (it, { damage }) => server.setAttribute(it.flint, 'minecraft:attack_damage', number(Array.isArray(damage) ? damage[1] : damage)),
  'minecraft:knockback_resistance': (it, { value }) => server.setAttribute(it.flint, 'minecraft:knockback_resistance', number(value)),
  'minecraft:scale': (it, { value }) => server.setAttribute(it.flint, 'minecraft:scale', number(value, 1)),
  'minecraft:is_baby': it => server.setBaby(it.flint, 24000),
  'minecraft:variant': (it, { value }) => server.setData(on(it), 'minecraft:variant', String(value ?? 0)),
  'minecraft:mark_variant': (it, { value }) => server.setData(on(it), 'minecraft:mark_variant', String(value ?? 0)),
  'minecraft:instant_despawn': it => it.remove(),
  'minecraft:explode': (it, { power = 3, causes_fire = false, breaks_blocks = true, fuse_length = 0 }) => {
    const goOff = () => {
      if (!it.isThere) return
      const { dimension, location } = it
      it.remove()
      dimension.createExplosion(location, power, { causesFire: causes_fire, breaksBlocks: breaks_blocks })
    }
    const fuse = Array.isArray(fuse_length) ? fuse_length[0] : fuse_length
    if (fuse > 0) own.system.runTimeout(goOff, fuse * 20)
    else goOff()
  },
  'minecraft:transformation': (it, { into }) => {
    const id = typeof into === 'string' ? into : into?.id
    if (!id) return
    const { dimension, location, nameTag } = it
    const { y } = it.getRotation()
    it.remove()
    const made = dimension.spawnEntity(id, location, { initialRotation: y })
    if (nameTag) made.nameTag = nameTag
  },
  'minecraft:spell_effects': (it, { add_effects = [], remove_effects = [] }) => {
    for (const { effect, duration = 10, amplifier = 0 } of add_effects) it.addEffect(effect, duration * 20, { amplifier })
    for (const effect of list(remove_effects)) it.removeEffect(effect)
  },
}

function change(it, add, remove) {
  const groups = it.about?.groups ?? {}
  const before = groupsOf(it)
  const now = [...new Set([...before.filter(name => !remove.includes(name)), ...add.filter(name => groups[name])])]
  server.setData(on(it), 'groups', JSON.stringify(now))
  if (remove.some(name => groups[name]?.['minecraft:is_baby'] && before.includes(name))) server.setBaby(it.flint, undefined)
  for (const name of add) for (const [component, about] of Object.entries(groups[name] ?? {})) if (it.isThere) given[component]?.(it, about ?? {})
}

/** One step of an event: what it holds happens in this order. */
function step(it, what, other) {
  if (!what || !it.isThere || !filtered(what.filters, it, other)) return
  for (const one of what.sequence ?? []) step(it, one, other)
  if (what.randomize) {
    let left = Math.random() * what.randomize.reduce((sum, { weight = 1 }) => sum + weight, 0)
    step(it, what.randomize.find(({ weight = 1 }) => (left -= weight) < 0), other)
  }
  for (const [id, value] of Object.entries(what.set_property ?? {})) if (typeof value !== 'string' || it.about?.properties?.[id]?.type === 'enum') it.setProperty(id, value)
  if (what.remove || what.add) change(it, list(what.add?.component_groups), list(what.remove?.component_groups))
  for (const line of list(what.queue_command?.command)) runAs(it, line)
  if (what.play_sound?.sound) it.dimension.playSound(what.play_sound.sound, it.location)
  if (what.emit_particle?.particle && particleOf(what.emit_particle.particle)) it.dimension.spawnParticle(what.emit_particle.particle, it.location)
  if (what.trigger) trigger(it, typeof what.trigger === 'string' ? what.trigger : what.trigger.event, other)
}

let deep = 0
export function trigger(it, name, other) {
  const event = it.about?.events?.[name]
  if (!event) return
  if (deep > 16) throw new Error(`the event ${name} calls itself again and again`)
  deep++
  safely(`the event ${name} of ${it.typeId}`, () => step(it, event, other))
  deep--
  if (afterwards.dataDrivenEntityTrigger) tellSoon('dataDrivenEntityTrigger', () => ({ entity: it, eventId: name, getModifiers: () => [] }))
}
export { entityOf, short, soundOf }
