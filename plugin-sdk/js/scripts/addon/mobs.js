// The mobs of an add-on. Each is made like one of the game's, the one that behaves most as its files ask for, and has
// the add-on's look, movements, strengths, drops, sounds and places.
import * as host from 'flint:script/source'
import { biomesOf, eachBiome } from './biomes.js'
import { molang } from './molang.js'
import { javaMobs } from './entities.js'
import { title } from './files.js'
import { alike } from './json.js'
import { Look, controllersOf } from './looks.js'
import { cuesOf, movement, usualLength, variablesOf } from './moves.js'

const component = (all, name) => all[`minecraft:${name}`]
const list = value => (value === undefined ? [] : Array.isArray(value) ? value : [value])
const average = value => (value === null || typeof value !== 'object' ? value : Array.isArray(value) ? (value[0] + value.at(-1)) / 2 : ((value.range_min ?? value.min ?? 0) + (value.range_max ?? value.max ?? 0)) / 2)

const roles = [
  ['death', /death|die|dying/],
  ['hurt', /hurt|damage/],
  ['attack', /attack|bite|strike|melee|punch/],
  ['walk', /walk/],
  ['walk', /move|run|fly|swim|crawl/],
  ['idle', /idle|stand|breath|default|general|base|main/],
]

/** The movements of some bones, and of others those that have no times of their own and that the first do not have. */
function together(first, others) {
  const all = Object.fromEntries(Object.entries(first).map(([bone, channels]) => [bone, { ...channels }]))
  for (const [bone, channels] of Object.entries(others)) {
    for (const [channel, value] of Object.entries(channels)) if (Array.isArray(value)) (all[bone] ??= {})[channel] ??= value
  }
  return all
}

/** What two animations give off that play together, by the moment. */
const both = (first = {}, others = {}) => Object.fromEntries([...new Set([...Object.keys(first), ...Object.keys(others)])].map(time => [time, [...(first[time] ?? []), ...(others[time] ?? [])]]))

/**
 * How the see-through pixels of a mob's picture are meant, by the material it is drawn with. In many, how much of a pixel is there
 * says something else: how much it glows, or takes on a colour.
 */
function solidity(material) {
  if (/blend|translucent|glass|ghost|outer/.test(material)) return 'whole'
  if (/alphatest/.test(material)) return 'cut'
  return /emissive/.test(material) && !/alpha/.test(material) ? 'full' : 'any'
}

/** What of a spawn rule for the mob `of` is `id`: a rule can bring others in its place now and then. */
function share(rule, of, id) {
  const kinds = list(component(rule, 'permute_type'))
  if (!kinds.length) return of === id ? 1 : 0
  const weight = some => some.reduce((all, kind) => all + (kind.weight ?? 0), 0)
  return weight(kinds.filter(kind => String(kind.entity_type ?? of).replace(/<.*$/, '') === id)) / (weight(kinds) || 1)
}

/** How many come at once by a spawn rule: the least and the most. */
function herd(rule) {
  const { min_size: min = 1, max_size: max = min } = list(component(rule, 'herd'))[0] ?? {}
  return [min, Math.max(min, max)].map(size => Math.min(64, Math.max(1, Math.round(size))))
}

/** By biome how often spawn rules for a mob bring it there (all together, and the one that does most) and how many at once. */
function placesOf(rules, id) {
  const places = new Map()
  for (const rule of rules) {
    const weight = (component(rule, 'weight')?.default ?? 0) * share(rule, id, id)
    if (weight <= 0) continue
    for (const biome of eachBiome(component(rule, 'biome_filter'))) {
      const { sum = 0, most = 0, size } = places.get(biome) ?? {}
      places.set(biome, { sum: sum + weight, most: Math.max(most, weight), size: weight > most ? herd(rule) : size })
    }
  }
  return places
}

/** What spawn rules ask for besides the biome, how often and how many, by the name of the condition. */
function asks(rules) {
  const all = {}
  for (const rule of rules) for (const [key, value] of Object.entries(rule)) (all[key.replace(/^minecraft:/, '')] ??= new Set()).add(JSON.stringify(value))
  for (const taken of ['biome_filter', 'weight', 'herd', 'permute_type']) delete all[taken]
  return Object.fromEntries(Object.entries(all).map(([key, values]) => [key, [...values].sort()]))
}

/** Where Mojang's own file of a mob lies. */
const gamesFile = id => `entities/${id === 'minecraft:cod' ? 'fish' : id.slice('minecraft:'.length)}.json`
const gamesRules = id => `spawn_rules/${id.slice('minecraft:'.length)}.json`

export class Mobs {
  constructor(addon, names, shapes, loot, sounds, items, particles, trades) {
    Object.assign(this, { addon, names, shapes, loot, sounds, items, particles, trades })
    const of = (folder, key) => new Map(addon.all(addon.resources, folder).flatMap(([, file]) => Object.entries(file[key] ?? {})))
    this.looks = new Map(addon.all(addon.resources, 'entity').flatMap(([, file]) => {
      const about = file['minecraft:client_entity']?.description
      return about ? [[about.identifier, about]] : []
    }))
    this.animations = of('animations', 'animations')
    this.movement = full => this.animations.get(full) ?? addon.game.animation(full)
    this.controllers = of('animation_controllers', 'animation_controllers')
    this.drawn = controllersOf(addon)
    this.heard = addon.merged('sounds.json', file => file.entity_sounds?.entities ?? {})
    this.rules = new Map(addon.all(addon.behaviours, 'spawn_rules').flatMap(([, file]) => {
      const rules = file['minecraft:spawn_rules']
      return rules ? [[rules.description?.identifier, rules.conditions ?? []]] : []
    }))
  }

  /** The components a new one has: its own, and those of the groups that its first event adds. `begins`: gets the names of those. */
  components(entity, begins = []) {
    const groups = entity.component_groups ?? {}
    const events = entity.events ?? {}
    const all = { ...entity.components }
    // Whether a filter holds for a new mob; what depends on the place or the time is taken as not so.
    const holds = (filter) => {
      if (Array.isArray(filter)) return filter.every(holds)
      if (filter.all_of) return filter.all_of.every(holds)
      if (filter.any_of) return filter.any_of.some(holds)
      if (filter.none_of) return !filter.none_of.some(holds)
      if (filter.test !== 'has_component') return false
      return (filter.value in all) !== ['!=', '<>', 'not'].includes(filter.operator)
    }
    const comes = step => !step.filters || holds(step.filters)
    const run = (event, depth = 0) => {
      if (!event || depth > 8) return
      for (const name of list(event.add?.component_groups)) {
        Object.assign(all, groups[name])
        begins.push(name)
      }
      for (const step of event.sequence ?? []) if (comes(step)) run(step, depth + 1)
      const chances = (event.randomize ?? []).filter(comes)
      if (chances.length) run(chances.reduce((most, one) => ((one.weight ?? 1) > (most.weight ?? 1) ? one : most)), depth + 1)
      const next = typeof event.trigger === 'string' ? event.trigger : event.trigger?.event
      if (next) run(events[next], depth + 1)
    }
    run(events['minecraft:entity_spawned'])
    return all
  }

  /** Which of the game's mobs it is most like. */
  like(all, runtime) {
    if (runtime?.startsWith('minecraft:') && host.mobHas(runtime, 'minecraft:max_health')) return { mob: runtime }
    const does = name => Object.keys(all).some(key => key.startsWith(`minecraft:behavior.${name}`))
    const has = name => component(all, name) !== undefined
    const families = list(component(all, 'type_family')?.family)
    const targets = list(component(all, 'behavior.nearest_attackable_target')?.entity_types ?? component(all, 'behavior.nearest_prioritized_attackable_target')?.entity_types)
    const huntsPlayers = JSON.stringify(targets).includes('"player"') || (families.includes('monster') && does('nearest'))
    const strikes = does('melee') || does('stomp_attack') || does('delayed_attack') || does('leap_at_target') || does('ram_attack') || does('charge_attack') || does('swoop_attack')
    const flies = has('can_fly') || has('movement.fly') || has('navigation.fly') || has('movement.hover') || has('navigation.hover') || has('movement.glide')
    const swims = has('navigation.swim') || has('movement.sway') || (component(all, 'breathable')?.breathes_water && component(all, 'breathable').breathes_air === false)
    const speed = component(all, 'movement')
    const moves = speed !== undefined && average(speed.value ?? 0.1) !== 0 && (Object.keys(all).some(key => key.startsWith('minecraft:navigation.')) || Object.keys(all).some(key => key.startsWith('minecraft:behavior.')))
    const { height = 1 } = component(all, 'collision_box') ?? {}
    const seat = component(all, 'rideable')

    if (has('economy_trade_table') || has('trade_table')) return { mob: 'minecraft:villager', friendly: true }
    // (Somebody to talk to, who looks for no work.)
    if (has('npc')) return { mob: 'minecraft:villager', data: '{VillagerData:{type:"minecraft:plains",profession:"minecraft:nitwit",level:1}}', friendly: true }
    if (!moves) return { mob: 'minecraft:pig', data: '{NoAI:1b,Silent:1b,PersistenceRequired:1b}', still: true, seat, friendly: true }
    if (does('swell') || does('explode')) return { mob: 'minecraft:creeper' }
    if (does('ranged_attack') || has('shooter')) {
      if (flies) return { mob: 'minecraft:blaze' }
      return huntsPlayers ? { mob: 'minecraft:skeleton' } : { mob: 'minecraft:llama' }
    }
    if (flies) return huntsPlayers && strikes ? { mob: 'minecraft:vex' } : { mob: strikes ? 'minecraft:bee' : 'minecraft:parrot', friendly: !strikes }
    if (swims) return huntsPlayers && strikes ? { mob: 'minecraft:drowned' } : { mob: strikes ? 'minecraft:dolphin' : 'minecraft:cod', friendly: !strikes }
    if (huntsPlayers && strikes) return { mob: 'minecraft:zombie', data: '{IsBaby:0b,CanPickUpLoot:0b}' }
    if (strikes) return has('tameable') ? { mob: 'minecraft:wolf' } : JSON.stringify(targets).includes('"monster"') ? { mob: 'minecraft:iron_golem' } : { mob: 'minecraft:polar_bear' }
    if (seat && (has('input_ground_controlled') || does('player_ride_tamed') || does('controlled_by_player') || has('horse.jump_strength'))) {
      return { mob: 'minecraft:horse', data: has('tameable') || has('tamemount') ? undefined : '{Tame:1b,equipment:{saddle:{id:"minecraft:saddle",count:1}}}', friendly: true }
    }
    return { mob: height < 0.6 ? 'minecraft:rabbit' : height > 1.1 ? 'minecraft:cow' : 'minecraft:pig', friendly: true, seat }
  }

  /** A mob, as `content.mobs` takes it, and what is to be known of it besides: `{ mob, seat }`. */
  mob(file) {
    const { description } = file
    const id = description.identifier
    const name = this.names.nameOf(id)
    const all = this.components(file)
    const like = this.like(all, description.runtime_identifier)
    const about = this.looks.get(id)
    const number = (part, key = 'value') => {
      const value = component(all, part)?.[key]
      return value === undefined ? undefined : average(value)
    }
    const scale = (number('scale') ?? 1) * (Number(about?.scripts?.scale) || 1)
    const attributes = {
      'minecraft:max_health': number('health', 'max') ?? number('health'),
      'minecraft:movement_speed': like.still ? undefined : number('movement'),
      'minecraft:attack_damage': like.friendly ? undefined : average(component(all, 'attack')?.damage),
      'minecraft:follow_range': number('follow_range'),
      'minecraft:knockback_resistance': number('knockback_resistance') ?? (like.still ? 1 : undefined),
      'minecraft:scale': scale === 1 ? undefined : Math.min(16, Math.max(0.0625, scale)),
    }
    const table = component(all, 'loot')?.table
    const displayName = this.addon.named([`entity.${id}.name`], `entity.${name}`, title(name))
    const mob = {
      name,
      displayName,
      madeLike: like.mob,
      look: (about && this.addon.try(`the look of ${id}`, () => this.look(name, id, about, new Look(about, this.drawn, all, description.properties)))) ?? 'same',
      attributes: Object.entries(attributes).filter(([attribute, value]) => Number.isFinite(value) && host.mobHas(like.mob, attribute)),
      data: like.data,
      // (Nothing by itself: the file below says it, with all it asks about who killed the mob.)
      drops: [],
      experience: this.experience(id, all),
      fireproof: component(all, 'fire_immune') !== undefined && component(all, 'fire_immune') !== false,
      burnsInDaylight: component(all, 'burns_in_daylight') !== undefined && component(all, 'burns_in_daylight') !== false,
      sounds: this.soundsOf(id),
      spawns: host.mobHas(like.mob, 'spawns') ? this.spawns(id) : [],
      egg: description.is_spawnable === false ? undefined : this.egg(about?.spawn_egg),
    }
    if (table) {
      const value = this.loot.named(table)
      if (value) this.loot.standIn(`entities/${name}`, value, this.names.id)
      else this.addon.note(`${id} drops nothing: there is no ${table}`)
    }
    const goods = (component(all, 'economy_trade_table') ?? component(all, 'trade_table'))?.table
    if (goods) this.trades.own(id, name, goods, JSON.stringify(file).includes('"minecraft:trade_resupply"'))
    return { mob, id, seat: like.seat, like: like.mob }
  }

  /** Mojang's own files of these mobs will be asked for. */
  compare(files) {
    this.addon.game.ready([...files.map(({ description }) => gamesFile(description.identifier)), ...this.rulesOfTheGames().map(gamesRules)].map(file => `behavior_pack/${file}`))
  }

  /** The game's own mobs that the add-on has spawn rules for. */
  rulesOfTheGames() {
    return [...this.rules.keys()].filter(id => id?.startsWith('minecraft:'))
  }

  /**
   * Where one of the game's own mobs turns up, as far as the add-on's rules for it are not Mojang's: as much more often or more rarely
   * than in Java as they say it is on Bedrock, biome by biome.
   */
  changedPlaces(id) {
    const short = id.slice('minecraft:'.length)
    const java = `minecraft:${javaMobs[short] ?? short}`
    const rules = this.rules.get(id)
    const before = this.addon.game.behaviour(gamesRules(id))?.['minecraft:spawn_rules']
    if (before && alike(before.conditions ?? [], rules)) return undefined
    if (!host.mobHas(java, 'spawns')) return void this.addon.note(`${id}: its spawn rules are not taken, because no such mob turns up by itself in Flint`)
    this.usualPlaces ??= host.gameSpawns()
    const usual = new Map()
    for (const [mob, biome, weight, min, max] of this.usualPlaces) if (mob === java) usual.set(biome, { weight: weight + (usual.get(biome)?.weight ?? 0), size: [min, max] })
    if (!before && usual.size) return void this.addon.note(`${id} turns up where it did: Mojang's own rules, to compare the add-on's with, are not there`)
    const both = [rules, before?.conditions ?? []]
    const [now, was] = both.map(some => placesOf(some, id))
    const [asked, usually] = both.map(asks)
    const rest = Object.keys({ ...asked, ...usually }).filter(part => !alike(asked[part], usually[part]))
    if (before && now.size && rest.length) this.addon.note(`${id}: what its spawn rules change of ${rest.join(', ')} is not taken, only where, how often and how many`)
    const told = new Map()
    let elsewhere = 0
    for (const biome of new Set([...was.keys(), ...now.keys()])) {
      const [here, there, inJava] = [now.get(biome), was.get(biome), usual.get(biome)]
      if (alike(here, there)) continue
      // (In Java it comes there in another way, such as with a structure, or not at all.)
      if (there && !inJava) {
        elsewhere++
        continue
      }
      const weight = !here ? 0 : there ? (inJava.weight * here.sum) / there.sum : here.most
      const size = here && !(there && alike(here.size, there.size)) ? here.size : (inJava?.size ?? [1, 1])
      const place = JSON.stringify([here ? Math.min(65535, Math.max(1, Math.round(weight))) : 0, ...size])
      if (!told.has(place)) told.set(place, [])
      told.get(place).push(biome)
    }
    if (elsewhere && !told.size) return void this.addon.note(`${id} turns up as it did: in Java it does not come by its biome`)
    if (!told.size) return undefined
    return { mob: java, spawns: [...told].map(([place, biomes]) => [JSON.parse(place), biomes]).map(([[weight, min, max], biomes]) => ({ biomes, weight, min, max })) }
  }

  /**
   * What an add-on's file for one of the game's own mobs changes of it, as `content.mobChanges` takes it. Such a file is a copy of
   * Mojang's with something different in it, and only what differs counts.
   */
  change(file) {
    const id = file.description.identifier
    const short = id.slice('minecraft:'.length)
    const java = `minecraft:${javaMobs[short] ?? short}`
    if (host.mobUsual(java, 'minecraft:max_health') === undefined) return void this.addon.note(`${id} stays as it is: only mobs of the game's can be changed`)
    const usual = this.addon.game.behaviour(gamesFile(id))?.['minecraft:entity']
    if (!usual) return void this.addon.note(`${id} stays as it is: Mojang's own file, to compare it with, is not there`)
    const [now, before] = [file, usual].map(one => this.components(one))
    const differs = part => !alike(component(now, part), component(before, part))
    const number = (all, part, key) => average(component(all, part)?.[key])
    // (How fast the game's mobs are is not quite the same in both editions, and neither is how large: it changes by as much.)
    const times = (attribute, part, otherwise) => (number(now, part, 'value') / (number(before, part, 'value') ?? otherwise)) * host.mobUsual(java, attribute)
    const attributes = {
      'minecraft:max_health': differs('health') ? (number(now, 'health', 'max') ?? number(now, 'health', 'value')) : undefined,
      'minecraft:movement_speed': differs('movement') ? times('minecraft:movement_speed', 'movement') : undefined,
      'minecraft:attack_damage': differs('attack') ? number(now, 'attack', 'damage') : undefined,
      'minecraft:follow_range': differs('follow_range') ? number(now, 'follow_range', 'value') : undefined,
      'minecraft:knockback_resistance': differs('knockback_resistance') ? (number(now, 'knockback_resistance', 'value') ?? 0) : undefined,
      'minecraft:scale': differs('scale') ? times('minecraft:scale', 'scale', 1) : undefined,
    }
    const has = part => component(now, part) !== undefined && component(now, part) !== false
    const table = component(now, 'loot')?.table
    if (differs('loot')) {
      const value = table && this.loot.named(table, true)
      if (table && !value) this.addon.note(`${id} drops what it did: there is no ${table}`)
      else this.loot.standIn(`entities/${java.slice('minecraft:'.length)}`, value)
    }
    const taken = ['health', 'movement', 'attack', 'follow_range', 'knockback_resistance', 'scale', 'experience_reward', 'fire_immune', 'burns_in_daylight', 'loot']
    const rest = Object.keys({ ...before, ...now }).map(key => key.replace(/^minecraft:/, '')).filter(part => !taken.includes(part) && differs(part))
    if (rest.length) this.addon.note(`${id}: what its file changes of ${rest.slice(0, 5).join(', ')}${rest.length > 5 ? ` and ${rest.length - 5} more` : ''} is not taken`)
    return {
      mob: java,
      attributes: Object.entries(attributes).filter(([attribute, value]) => Number.isFinite(value) && host.mobUsual(java, attribute) !== undefined),
      experience: differs('experience_reward') ? this.experience(id, now) : undefined,
      fireproof: differs('fire_immune') ? has('fire_immune') : undefined,
      burnsInDaylight: differs('burns_in_daylight') ? has('burns_in_daylight') : undefined,
    }
  }

  /** What a player gets who kills one. */
  experience(id, all) {
    const reward = list(component(all, 'experience_reward')?.on_death)[0]
    if (reward === undefined) return 0
    return this.addon.try(`the experience of ${id}`, () => Math.max(0, Math.round(Number(molang(reward, what => (what === 'last_hit_by_player' ? 1 : 0)))))) ?? 0
  }

  look(name, id, about, look) {
    const { shape } = look
    const path = look.pictures.find(one => one && this.addon.fileOf(one, ['.png', '.tga'])) ?? look.pictures[0]
    const picture = this.addon.sized(path, solidity(String(look.material)), 512)
    if (!picture) return undefined
    const found = this.shapes.get(shape) ?? this.addon.game.shape(shape)
    if (!found) {
      // One of the game's own shapes: that of a person at least is known here.
      if (/humanoid|player|zombie|skeleton/.test(shape) && picture.width === 64 && picture.height === 64) return { [/slim/i.test(shape) ? 'slim-person' : 'person']: picture.png }
      return void this.addon.note(`${id} looks like the mob it is made like: ${shape} is not in the add-on`)
    }
    const { like, ...plain } = found
    const width = plain.description?.texture_width ?? picture.width
    const bones = look.seen(found.bones ?? []).map(({ poly_mesh: mesh, texture_meshes: flat, ...bone }) => bone)
    const own = this.movements(name, id, about, bones)
    return {
      shape: {
        geometry: JSON.stringify({ format_version: '1.12.0', 'minecraft:geometry': [{ ...plain, description: { identifier: `geometry.${name}`, texture_width: width, texture_height: Math.round((width * picture.height) / picture.width), ...plain.description }, bones }] }),
        texture: picture.png,
        animations: own && JSON.stringify({ format_version: '1.8.0', animations: own }),
        head: bones.find(bone => bone.name.toLowerCase() === 'head')?.name,
        armour: false,
      },
    }
  }

  /** Its animations by what they are for, which their names say: `walk`, `idle`, `attack`, `hurt`, `death`. */
  movements(name, id, { animations: given = {}, scripts = {}, animation_controllers: more, particle_effects: particles = {}, sound_effects: sounds = {} }, bones) {
    const variables = variablesOf(scripts)
    // (An effect has a short name here, which stands for its id. Some write that id at once.)
    const known = (short, ids, make) => (typeof short === 'string' && short ? this.addon.try(`${short}, which ${id} gives off`, () => make(ids[short] ?? short)) : undefined)
    const named = { particles: short => known(short, particles, one => this.particles.id(one)), sounds: short => known(short, sounds, one => this.sounds.id(one)) }
    const all = Object.entries(given).filter(([short, full]) => typeof full === 'string' && !/baby|look_at/.test(short + full) && this.movement(full))
    const note = why => this.addon.note(`${id} moves a little less than on Bedrock: ${why}`)
    const own = {}
    const taken = new Set()
    const put = (role, moves) => {
      if (moves) own[role] = role === 'walk' || role === 'idle' ? { ...moves, loop: true } : moves
    }
    const made = (full, role) => movement(this.movement(full), bones, variables, { length: usualLength[role], note, named })
    for (const [role, called] of roles) {
      if (own[role]) continue
      const found = all.find(([short, full]) => !taken.has(full) && called.test(`${short} ${full.split('.').slice(2).join('.')}`.toLowerCase()))
      if (!found) continue
      taken.add(found[1])
      put(role, made(found[1], role))
      const begins = own[role] && !['walk', 'idle'].includes(role) && this.begins(found[0], [given, ...list(more)], bones, variables, named)
      if (begins) for (const [kind, some] of Object.entries(begins)) own[role][kind] = both(own[role][kind], some)
    }
    if (!own.walk) {
      // The game's own walk, which the add-on only names: legs and arms that swing by turns.
      const swings = (of, sign, far) => [of.name, { rotation: [`math.cos(query.modified_distance_moved * 38.17) * ${sign * far} * query.modified_move_speed`, 0, 0] }]
      const legs = bones.flatMap(bone => {
        const called = bone.name.toLowerCase().replace(/[_-]/g, '')
        if (/^(leg0|leg3|rightleg|leftarm|frontrightleg|backleftleg|legfrontright|legbackleft)$/.test(called)) return [swings(bone, 1, called.includes('arm') ? 60 : 80)]
        if (/^(leg1|leg2|leftleg|rightarm|frontleftleg|backrightleg|legfrontleft|legbackright)$/.test(called)) return [swings(bone, -1, called.includes('arm') ? 60 : 80)]
        return []
      })
      if (legs.length) own.walk = { loop: true, bones: Object.fromEntries(legs) }
    }
    // What always plays, whatever it is called, goes along with standing and walking.
    for (const short of list(scripts.animate)) {
      const full = typeof short === 'string' ? all.find(one => one[0] === short)?.[1] : undefined
      const moves = full && !taken.has(full) && made(full)
      if (!moves) continue
      for (const role of ['idle', 'walk']) {
        if (!own[role]) put(role, moves)
        else {
          own[role].bones = together(own[role].bones, moves.bones)
          for (const kind of ['particle_effects', 'sound_effects']) own[role][kind] = both(own[role][kind], moves[kind])
        }
      }
    }
    const names = Object.keys(own)
    return names.length ? Object.fromEntries(names.map(role => [`animation.${name}.${role}`, own[role]])) : undefined
  }

  /** What a mob gives off as this animation begins, because a state of one of its controllers says so. */
  begins(short, named, bones, variables, names) {
    const controllers = named.flatMap(one => (typeof one === 'string' ? [one] : Object.values(one))).map(full => this.controllers.get(full) ?? {})
    const states = controllers.flatMap(({ states = {} }) => Object.values(states))
    const plays = states.filter(({ animations }) => list(animations).some(one => one === short || (one && typeof one === 'object' && short in one)))
    const at = kind => ({ '0.0': plays.flatMap(state => list(state[kind])) })
    return cuesOf({ particle_effects: at('particle_effects'), sound_effects: at('sound_effects') }, bones, variables, names)
  }

  soundsOf(id) {
    const { events = {} } = this.heard[id] ?? {}
    const one = event => {
      const said = events[event]
      const sound = typeof said === 'string' ? said : said?.sound
      return (sound && this.sounds.id(sound)) ?? ''
    }
    return { ambient: one('ambient'), hurt: one('hurt'), death: one('death') }
  }

  spawns(id) {
    return [...this.rules].flatMap(([of, rules]) => rules.map(rule => [rule, share(rule, of, id)])).flatMap(([rule, part]) => {
      const weight = (component(rule, 'weight')?.default ?? 0) * part
      if (weight <= 0) return []
      const biomes = biomesOf(component(rule, 'biome_filter'))
      if (!biomes.length) {
        this.addon.note(`${id} does not turn up by itself: none of the biomes it asks for is there`)
        return []
      }
      const [min, max] = herd(rule)
      return [{ biomes, weight: Math.min(Math.max(1, Math.round(weight)), 65535), min, max }]
    })
  }

  /** The picture of its spawn egg. */
  egg(about) {
    if (about?.texture) {
      const of = this.items.textures[about.texture]?.textures ?? this.addon.game.item(about.texture)
      const path = Array.isArray(of) ? of[about.texture_index ?? 0] : of
      return this.addon.picture(typeof path === 'string' ? path : (path?.path ?? about.texture), 'square', 64)
    }
    const colour = (text, otherwise) => (/^#[0-9a-f]{6}$/i.test(text ?? '') ? [1, 3, 5].map(at => parseInt(text.slice(at, at + 2), 16)) : otherwise)
    return eggPicture(colour(about?.base_color, [126, 142, 160]), colour(about?.overlay_color, [70, 80, 96]))
  }
}

/** An egg in one colour with spots in another. */
function eggPicture(base, spots) {
  const pixels = new Uint8Array(16 * 16 * 4)
  const spotted = new Set(['6,4', '7,4', '9,6', '10,6', '5,8', '5,9', '8,9', '9,10', '8,10', '11,10', '6,12', '7,12', '10,12'])
  for (let y = 1; y < 15; y++) {
    // (Narrower at the top.)
    const wide = (y < 9 ? 5.2 : 5.4) * Math.sqrt(Math.max(0, 1 - ((y - 8.7) / (y < 9 ? 7.6 : 5.6)) ** 2))
    for (let x = 0; x < 16; x++) {
      const aside = x - 7.5
      if (Math.abs(aside) > wide) continue
      const light = 1.12 - (aside / 5 + (y - 8) / 7) * 0.16 - (Math.abs(aside) > wide - 1 ? 0.22 : 0)
      const colour = spotted.has(`${x},${y}`) ? spots : base
      colour.forEach((value, i) => (pixels[(y * 16 + x) * 4 + i] = Math.min(255, Math.max(0, Math.round(value * light)))))
      pixels[(y * 16 + x) * 4 + 3] = 255
    }
  }
  return host.png(16, 16, pixels)
}
