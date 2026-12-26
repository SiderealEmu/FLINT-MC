// Bedrock's commands: each becomes the one that Flint has for it, which is Java's, or something that is done here.
import { server } from '../../../sdk/server.js'
import { dimensionId, flintsOf, full, lacks, own, place, plus, short, textOf } from './core.js'
import { blockOf, effectOf, enchantmentOf, entityOf, itemOf, soundOf } from './ids.js'
import { particleText } from './particles.js'
import { biomeNamed } from '../biomes.js'

// ----- reading a line -----

/** The words of a line. What is in quotes or brackets belongs together: `@e[type=cow, c=1]`, `{"rawtext": []}`. */
export function wordsOf(line) {
  const words = []
  let [word, depth, quote] = ['', 0, '']
  for (let i = 0; i < line.length; i++) {
    const sign = line[i]
    if (quote) {
      word += sign
      if (sign === '\\') word += line[++i] ?? ''
      else if (sign === quote) quote = ''
    } else if (/\s/.test(sign) && depth === 0) {
      if (word) words.push(word)
      word = ''
    } else {
      if (sign === '"' && (depth > 0 || word === '')) quote = sign
      if ('[{'.includes(sign)) depth++
      if (']}'.includes(sign)) depth--
      word += sign
    }
  }
  if (word) words.push(word)
  return words
}
const plain = word => (/^".*"$/s.test(word ?? '') ? word.slice(1, -1).replace(/\\(.)/g, '$1') : word)

class Reader {
  constructor(line) {
    this.words = wordsOf(line)
    this.at = 0
  }
  get done() {
    return this.at >= this.words.length
  }
  get next() {
    return this.words[this.at]
  }
  take(what = 'something more') {
    if (this.done) throw new SyntaxError(`${what} is missing`)
    return this.words[this.at++]
  }
  /** The next word if it is one of these. */
  if(test) {
    return !this.done && (test instanceof RegExp ? test.test(this.next) : this.next === test) ? this.take() : undefined
  }
  rest() {
    const all = this.words.slice(this.at).join(' ')
    this.at = this.words.length
    return all
  }
  /** `~ ~1 ~`, which may stand without spaces between: `~~1~`. */
  coordinates(count = 3) {
    const all = []
    while (all.length < count) {
      const word = this.take('a coordinate')
      const parts = word.match(/[~^][-+.\d]*|[-+]?[\d.]+/g)
      if (!parts || parts.join('') !== word) throw new SyntaxError(`${word} is no coordinate`)
      all.push(...parts.map(part => part.replace('+', '')))
    }
    if (all.length > count) this.words.splice(this.at, 0, all.splice(count).join(''))
    return all.join(' ')
  }
  get isPlace() {
    return !this.done && /^([~^]|[-+]?[\d.]+$)/.test(this.next)
  }
}

// ----- who -----

const modes = { s: 'survival', c: 'creative', a: 'adventure', 0: 'survival', 1: 'creative', 2: 'adventure', d: 'survival', default: 'survival', spectator: 'spectator' }
const modeOf = word => modes[word?.toLowerCase()] ?? word?.toLowerCase()
const yes = (text, change) => (text.startsWith('!') ? `!${change(text.slice(1))}` : change(text))

/** The tag of all mobs of a family: made in index.js. */
export const familyTag = family => `#${own.addon.names.id}:family/${family.toLowerCase().replace(/[^a-z0-9_.-]/g, '_')}`

const split = text => {
  const parts = []
  let [part, depth, quote] = ['', 0, false]
  for (const sign of text) {
    if (sign === '"') quote = !quote
    if (!quote && '{['.includes(sign)) depth++
    if (!quote && '}]'.includes(sign)) depth--
    if (sign === ',' && depth === 0 && !quote) {
      parts.push(part)
      part = ''
    } else part += sign
  }
  return part.trim() ? [...parts, part] : parts
}

const bags = { hotbar: 9, inventory: 27, enderchest: 27 }
/** The slots that a place of Bedrock's names; undefined: there is none like it. Without one: all that a player carries. */
function slotsAt(location, slot) {
  if (!location) return ['container.*', 'weapon.offhand', 'armor.*']
  const name = location.replace(/^slot\./, '')
  if (/^(weapon\.(mainhand|offhand)|armor\.(head|chest|legs|feet))$/.test(name)) return [name]
  return name in bags && (slot === undefined || Number(slot) < bags[name]) ? [`${name}.${slot === undefined ? '*' : Number(slot)}`] : undefined
}

/**
 * What somebody has to have. Java's selectors look into bags with predicates, which are files: those for the lines of functions,
 * and for what stands in the scripts as it is, are made as the server starts (`own.predicates`: their names, by what they say).
 */
function hasItem(text) {
  const all = text.startsWith('[') ? split(text.slice(1, -1)) : [text]
  return all.map(one => {
    const { item, location, slot, quantity = '1..' } = Object.fromEntries(split(one.trim().slice(1, -1)).map(pair => pair.split('=').map(word => word.trim())))
    const known = itemOf(item)
    const id = known ?? full(item)
    const mine = own.addon.names.own.has(full(item))
    const [, not, least, range, most] = /^(!?)(\d*)(\.\.)?(\d*)$/.exec(quantity) ?? [undefined, '', '1', '..', '']
    // (`..3` and `0` are had by who has nothing of it.)
    const none = !Number(least || 0)
    const count = none ? (range && !most ? undefined : { min: Number(range ? most : 0) + 1 }) : range ? { min: Number(least), ...(most && { max: Number(most) }) } : Number(least)
    if (count === undefined) return ''
    const is = { ...(mine ? { predicates: { 'minecraft:custom_data': { 'flint:item': id } } } : { items: id }), count }
    const slots = slotsAt(location, slot)
    const has = { type: 'minecraft:any_of', terms: (slots ?? []).map(at => ({ type: 'minecraft:entity_properties', entity: 'this', predicate: { slots: { [at]: is } } })) }
    const key = JSON.stringify(has)
    // (One wrong file, and the server starts without any data pack.)
    if (!own.running && slots && known && !own.predicates.has(key)) own.predicates.set(key, `${own.addon.names.id}:has/${own.predicates.size}`)
    const isNot = none !== (not === '!') ? '!' : ''
    if (own.predicates.has(key)) return `predicate=${isNot}${own.predicates.get(key)}`
    // One a script puts together as it runs: what a player's data says. (That knows no ranges.)
    if (count.min > 1) lacks('a range of numbers in hasitem')
    const data = `{${mine ? `components:{"minecraft:custom_data":{"flint:item":"${id}"}}` : `id:"${id}"`}${count.min ? '' : `,count:${count}`}}`
    const at = /^slot\.(?:weapon|armor)\.(\w+)$/.exec(location)?.[1]
    return `nbt=${isNot}${at === 'mainhand' ? `{SelectedItem:${data}}` : at ? `{equipment:{${at}:${data}}}` : `{Inventory:[${data}]}`}`
  }).filter(Boolean)
}
/** Makes ready for what the scripts ask of bags. */
export function foresee(code) {
  for (const [, text] of code.matchAll(/hasitem\s*=\s*(\{[^{}$]*\}|\[[^\][$]*\])/g)) {
    try {
      hasItem(text)
    } catch {
      // (It says so when it is asked.)
    }
  }
}

/** `@e[type=cow,r=5,c=1]` as `@e[type=minecraft:cow,distance=..5,limit=1,sort=nearest]`. */
export function selector(word) {
  const [, who, , given = ''] = /^(@\w+)(\[(.*)\])?$/s.exec(word) ?? []
  if (!who) {
    // (A name with a space in it is a player's from Bedrock.)
    const name = plain(word)
    return /\s/.test(name) ? ((own.running && server.findPlayer(name)?.uuid) || word) : name
  }
  const [out, range] = [[], {}]
  let nearest
  for (const part of split(given)) {
    const at = part.indexOf('=')
    const [key, value] = [part.slice(0, at).trim(), part.slice(at + 1).trim()]
    if (key === 'type') out.push(`type=${yes(value, entityOf)}`)
    else if (key === 'family') out.push(`type=${yes(value, familyTag)}`)
    else if (key === 'm') out.push(`gamemode=${yes(value, modeOf)}`)
    else if (key === 'c') nearest = Number(value)
    else if (key === 'hasitem') out.push(...hasItem(value))
    else if (['r', 'rm', 'l', 'lm', 'rx', 'rxm', 'ry', 'rym'].includes(key)) range[key] = value
    else if (['x', 'y', 'z'].includes(key) && value.startsWith('~')) {
      if (value !== '~') lacks(`${key}=${value} in a selector`)
    } else if (['has_property', 'haspermission'].includes(key)) lacks(`${key} in a selector`)
    else if (key) out.push(`${key}=${value}`)
  }
  for (const [name, most, least] of [['distance', 'r', 'rm'], ['level', 'l', 'lm'], ['x_rotation', 'rx', 'rxm'], ['y_rotation', 'ry', 'rym']]) {
    if (range[most] !== undefined || range[least] !== undefined) out.push(`${name}=${range[least] ?? ''}..${range[most] ?? ''}`)
  }
  const base = who === '@initiator' ? '@s' : who
  if (nearest !== undefined && base !== '@s') out.push(`limit=${Math.max(1, Math.abs(nearest))}`, ...(base === '@r' ? [] : [`sort=${nearest < 0 ? 'furthest' : 'nearest'}`]))
  return out.length ? `${base}[${out.join(',')}]` : base
}
const isWho = word => word !== undefined && !/^([~^]|[-+]?[\d.]+$)/.test(word)

// ----- what -----

/** `["facing"="north","open"=true]`, or `["facing":"north"]`, as an object. */
const statesOf = word => Object.fromEntries([...word.matchAll(/"([^"]+)"\s*[=:]\s*("([^"]*)"|[^,\]\s]+)/g)].map(([, name, value, text]) => [name, text ?? (value === 'true' ? true : value === 'false' ? false : Number(value))]))

function block(r) {
  const name = plain(r.take('a block'))
  const word = /^([^[]+)(\[.*\])$/s.exec(name)
  const states = word?.[2] ?? r.if(/^\[/)
  // (A number behind a block's name said which one of its kind it was: that is long ago.)
  if (!states) r.if(/^-?\d+$/)
  const java = blockOf(word?.[1] ?? name, states ? statesOf(states) : {})
  if (!java) throw new SyntaxError(`there is no block ${name}`)
  return { java, plain: states ? java : java.startsWith('\x01') ? java.replace(/ .*/, '\x02') : java.replace(/\[.*/, '') }
}
function item(r) {
  const name = plain(r.take('an item'))
  const java = itemOf(name)
  if (!java) throw new SyntaxError(`there is no item ${name}`)
  return java
}

/** A text of Bedrock's as a text of Java's commands. */
export function component(message) {
  if (message === null || typeof message !== 'object') return { text: String(message ?? '') }
  if (Array.isArray(message)) return message.length ? [{ text: '' }, ...message.map(component)] : { text: '' }
  if (message.rawtext) return component(message.rawtext)
  if (message.translate !== undefined) {
    const given = Array.isArray(message.with) ? message.with : (message.with?.rawtext ?? [])
    return { translate: String(message.translate), fallback: textOf({ translate: message.translate }), ...(given.length ? { with: given.map(component) } : {}) }
  }
  if (message.score) return { score: { name: selector(String(message.score.name)), objective: message.score.objective } }
  if (message.selector) return { selector: selector(message.selector) }
  return { text: String(message.text ?? '') }
}
const raw = r => JSON.stringify(component(JSON.parse(r.rest())))

const causes = {
  anvil: 'falling_anvil', block_explosion: 'explosion', campfire: 'campfire', contact: 'cactus', drowning: 'drown', entity_attack: 'mob_attack', entity_explosion: 'explosion', fall: 'fall', falling_block: 'falling_block', fire: 'in_fire', fire_tick: 'on_fire',
  fireworks: 'fireworks', fly_into_wall: 'fly_into_wall', freezing: 'freeze', lava: 'lava', lightning: 'lightning_bolt', magic: 'magic', magma: 'hot_floor', override: 'generic_kill', projectile: 'arrow', self_destruct: 'generic_kill', sonic_boom: 'sonic_boom',
  soul_campfire: 'campfire', stalactite: 'falling_stalactite', stalagmite: 'stalagmite', starve: 'starve', suffocation: 'in_wall', suicide: 'generic_kill', thorns: 'thorns', void: 'out_of_world', wither: 'wither',
}

/** Flint's name of a loot table, one of the add-on's or the game's: `loot_tables/chests/simple_dungeon.json`, `chests/simple_dungeon`. */
export function tableOf(path) {
  const name = path.replace(/^loot_tables\//, '').replace(/\.json$/, '').toLowerCase()
  return own.loot.get(`loot_tables/${name}.json`) ?? `minecraft:${name}`
}

/** Something that is done here: `run(who, where)` for each that the command is run by. */
class Deed {
  constructor(run) {
    this.run = run
  }
}
const deed = run => new Deed(run)
const each = (who, where, target, run) => {
  const all = server.select(selector(target), where, who?.flint)
  for (const one of all) run(own.entityOf(one))
  if (!all.length) throw new Error('No targets matched selector')
}

const commands = {
  give(r) {
    const [who, what] = [selector(r.take('a player')), item(r)]
    return `give ${who} ${what} ${r.if(/^\d+$/) ?? 1}`
  },
  clear(r) {
    if (r.done) return 'clear @s'
    const who = selector(r.take())
    if (r.done) return `clear ${who}`
    const what = item(r)
    r.if(/^-?\d+$/)
    const most = r.if(/^-?\d+$/)
    return `clear ${who} ${what}${most === undefined || most === '-1' ? '' : ` ${most}`}`
  },
  effect(r) {
    const who = selector(r.take('a player'))
    const what = r.take('an effect')
    if (what === 'clear') return `effect clear ${who}${r.done ? '' : ` ${effectOf(r.take())}`}`
    const [seconds = '30', level = '0', hides = 'false'] = [r.if(/^(\d+|infinite)$/), r.if(/^\d+$/), r.if(/^(true|false)$/)]
    return seconds === '0' ? `effect clear ${who} ${effectOf(what)}` : `effect give ${who} ${effectOf(what)} ${seconds} ${level} ${hides}`
  },
  enchant: r => `enchant ${selector(r.take('a player'))} ${enchantmentOf(r.take('an enchantment'))} ${r.if(/^\d+$/) ?? 1}`,
  xp(r) {
    const [, amount, levels] = /^(-?\d+)(l?)$/i.exec(r.take('a number')) ?? []
    if (amount === undefined) throw new SyntaxError('how much is missing')
    return `experience add ${r.done ? '@s' : selector(r.take())} ${amount} ${levels ? 'levels' : 'points'}`
  },
  gamemode: r => `gamemode ${modeOf(r.take('a game mode'))} ${r.done ? '@s' : selector(r.take())}`,
  gamerule(r) {
    const name = r.take('a game rule')
    const java = own.rules.of(name)
    if (!java) return deed(() => lacks(`the game rule ${name}`))
    return r.done ? `gamerule ${java}` : `gamerule ${java} ${own.rules.text(java, r.next === 'true' ? true : r.next === 'false' ? false : r.next)}`
  },
  time(r) {
    const [way, what] = [r.take('add, set or query'), r.take('a time')]
    return `time ${way} ${{ sunrise: '23000', sunset: '12000' }[what] ?? what}`
  },
  difficulty: r => `difficulty ${{ p: 'peaceful', e: 'easy', n: 'normal', h: 'hard', 0: 'peaceful', 1: 'easy', 2: 'normal', 3: 'hard' }[r.next] ?? r.next}`,
  kill: r => `kill ${r.done ? '@s' : selector(r.take())}`,
  tp(r) {
    const to = r.isPlace ? undefined : selector(r.take('who or where'))
    if (to !== undefined && (r.done || /^(true|false)$/.test(r.next))) return `tp @s ${to}`
    if (!r.isPlace) return `tp ${to} ${selector(r.take())}`
    const at = r.coordinates()
    if (r.if('facing')) return `tp ${to ?? '@s'} ${at} facing ${r.isPlace ? r.coordinates() : `entity ${selector(r.take('who to look at'))}`}`
    const turn = r.isPlace ? [r.coordinates(1), r.isPlace ? r.coordinates(1) : '~'].join(' ') : ''
    return `tp ${to ?? '@s'} ${at} ${turn}`.trim()
  },
  summon(r) {
    const id = r.take('a mob')
    const kind = entityOf(id)
    const named = !r.done && !r.isPlace ? plain(r.take()) : undefined
    const at = r.isPlace ? r.coordinates() : '~ ~ ~'
    let turn
    if (r.isPlace) turn = [r.coordinates(1), r.isPlace ? r.coordinates(1) : '0'].map(one => Number(one.replace('~', '')) || 0)
    else if (r.if('facing')) r.isPlace ? r.coordinates() : r.take()
    const event = !r.done && named === undefined ? plain(r.take()) : undefined
    const name = named ?? (r.done ? undefined : plain(r.take()))
    const data = [name ? `CustomName:${JSON.stringify(name)}` : '', turn ? `Rotation:[${turn.map(one => `${one}f`)}]` : ''].filter(Boolean)
    const summon = `summon ${kind} ${at}${data.length ? ` {${data.join(',')}}` : ''}`
    if ((!event || event === 'minecraft:entity_spawned') && !own.projectiles.has(full(id))) return summon
    return deed((who, where) => {
      const mob = own.dimensionAt(where.dimension).spawnEntity(id, placed(at, where), { spawnEvent: event, initialRotation: turn?.[0] })
      if (name) mob.nameTag = name
    })
  },
  setblock(r) {
    const at = r.coordinates()
    return `setblock ${at} ${block(r).java} ${r.if(/^(replace|destroy|keep)$/) ?? ''}`.trim()
  },
  fill(r) {
    const [from, to, what] = [r.coordinates(), r.coordinates(), block(r).java]
    const way = r.if(/^(replace|destroy|keep|hollow|outline)$/) ?? ''
    return `fill ${from} ${to} ${what} ${way}${way === 'replace' && !r.done ? ` ${block(r).plain}` : ''}`.trim()
  },
  clone(r) {
    const corners = [r.coordinates(), r.coordinates(), r.coordinates()].join(' ')
    const [mask, way] = [r.if(/^(replace|masked|filtered)$/) ?? '', r.if(/^(force|move|normal)$/) ?? '']
    return `clone ${corners} ${mask}${mask === 'filtered' ? ` ${block(r).plain}` : ''} ${way}`.replace(/ +/g, ' ').trim()
  },
  testfor: r => `execute if entity ${selector(r.take('who'))}`,
  testforblock(r) {
    const at = r.coordinates()
    return `execute if block ${at} ${block(r).plain}`
  },
  testforblocks(r) {
    const corners = [r.coordinates(), r.coordinates(), r.coordinates()].join(' ')
    return `execute if blocks ${corners} ${r.if('masked') ?? 'all'}`
  },
  playsound(r) {
    const name = plain(r.take('a sound'))
    const sound = soundOf(name)
    if (!sound) return deed(() => lacks(`the sound ${name}`))
    const who = r.done || r.isPlace ? '@s' : selector(r.take())
    const at = r.isPlace ? r.coordinates() : '~ ~ ~'
    return `playsound ${sound} master ${who} ${at} ${r.rest()}`.trim()
  },
  stopsound(r) {
    const who = selector(r.take('a player'))
    const sound = r.done ? undefined : soundOf(plain(r.take()))
    return `stopsound ${who}${sound ? ` * ${sound}` : ''}`
  },
  particle(r) {
    const name = plain(r.take('a particle'))
    const particle = particleText(name)
    const at = r.isPlace ? r.coordinates() : '~ ~ ~'
    if (!particle) return deed(() => lacks(`the particle ${name}`))
    return `particle ${particle} ${at}`
  },
  tellraw: r => `tellraw ${selector(r.take('a player'))} ${raw(r)}`,
  title(r, isRaw = false) {
    const [who, what] = [selector(r.take('a player')), r.take('title, subtitle, actionbar, times or clear').toLowerCase()]
    if (['times', 'clear', 'reset'].includes(what)) return `title ${who} ${what} ${r.rest()}`.trim()
    return `title ${who} ${what} ${isRaw ? raw(r) : JSON.stringify({ text: r.rest() })}`
  },
  titleraw: r => commands.title(r, true),
  scoreboard(r) {
    const [kind, way] = [r.take('objectives or players'), r.if(/^\w+$/) ?? 'list']
    if (kind === 'objectives') {
      if (way === 'add') {
        const [name, criteria] = [plain(r.take('a name')), r.if('dummy') ?? 'dummy']
        return `scoreboard objectives add ${name} ${criteria}${r.done ? '' : ` ${JSON.stringify({ text: plain(r.rest()) })}`}`
      }
      if (way === 'setdisplay') return `scoreboard objectives setdisplay ${r.take('a place').toLowerCase().replace('belowname', 'below_name')}${r.done ? '' : ` ${plain(r.take())}`}`
      return `scoreboard objectives ${way} ${plain(r.rest())}`.trim()
    }
    if (r.done) return `scoreboard players ${way}`
    const who = selector(r.take())
    if (way === 'test') {
      const [name, least, most = '*'] = [r.take('an objective'), r.take('a number'), r.if(/^(\*|-?\d+)$/)]
      return `execute if score ${who} ${name} matches ${least === '*' && most === '*' ? '-2147483648' : least.replace('*', '')}..${most.replace('*', '')}`
    }
    if (way === 'random') return `execute store result score ${who} ${r.take('an objective')} run random value ${r.take('a number')}..${r.take('a number')}`
    if (way === 'operation') return `scoreboard players operation ${who} ${r.take('an objective')} ${r.take('a sign')} ${selector(r.take('who'))} ${r.take('an objective')}`
    return `scoreboard players ${way} ${who} ${r.rest()}`.trim()
  },
  tag: r => `tag ${selector(r.take('who'))} ${r.rest()}`,
  damage(r) {
    const [who, amount, cause = 'none'] = [selector(r.take('who')), r.take('how much'), r.if(/^\w+$/)]
    const by = r.if(/^(entity|damager)$/) && selector(r.take('who does it'))
    return `damage ${who} ${amount} minecraft:${causes[cause] ?? 'generic'}${by ? ` by ${by}` : ''}`
  },
  loot(r) {
    const way = r.take('where it goes')
    const slot = () => `${r.take('a slot').replace(/^slot\./, '')}${r.if(/^\d+$/)?.replace(/^/, '.') ?? ''}`
    const to = {
      give: () => selector(r.take('who')),
      insert: () => r.coordinates(),
      spawn: () => r.coordinates(),
      replace: () => (r.take('block or entity') === 'block' ? `block ${r.coordinates()} ${slot()}` : `entity ${selector(r.take('who'))} ${slot()}`),
    }[way]?.()
    if (!to) throw new SyntaxError(`loot ${way} is not known`)
    const many = way === 'replace' ? r.if(/^\d+$/) : undefined
    const from = r.take('where it comes from')
    const what = { loot: () => tableOf(plain(r.take('a table'))), kill: () => selector(r.take('who')), mine: () => r.coordinates() }[from]?.()
    if (!what) throw new SyntaxError(`loot ... ${from} is not known`)
    const tool = r.if(/^(mainhand|offhand)$/)
    return `loot ${way} ${to}${many ? ` ${many}` : ''} ${from} ${what}${tool && from !== 'kill' ? ` ${tool}` : ''}`
  },
  replaceitem(r) {
    const where = r.take('block or entity') === 'block' ? `block ${r.coordinates()}` : `entity ${selector(r.take('who'))}`
    const [name, number] = [r.take('a slot').replace(/^slot\./, ''), r.take('the number of the slot')]
    r.if(/^(destroy|keep)$/)
    const what = item(r)
    const slot = /^(weapon|armor)\./.test(name) ? name : `${name.replace(/^equippable$/, 'container')}.${number}`
    return `item replace ${where} ${slot} with ${what} ${r.if(/^\d+$/) ?? 1}`
  },
  ride(r) {
    const [who, way] = [selector(r.take('who')), r.take('what they do')]
    if (way === 'start_riding') return `ride ${who} mount ${selector(r.take('what they ride'))}`
    if (way === 'stop_riding') return `ride ${who} dismount`
    if (way === 'evict_riders') return deed((self, where) => each(self, where, who, one => one.getComponent('rideable')?.ejectRiders()))
    throw new SyntaxError(`ride ${way} is not known here`)
  },
  spreadplayers: r => `spreadplayers ${r.coordinates(2)} ${r.take('a distance')} ${r.take('a range')} false ${selector(r.take('who'))}`,
  function(r) {
    const name = plain(r.take('a function')).toLowerCase()
    return own.functions.has(name) ? `function ${own.functions.get(name)}` : name.includes(':') ? `function ${name}` : deed(() => lacks(`the function ${name}`))
  },
  schedule(r) {
    if (r.take('what') !== 'delay') return deed(() => lacks('schedule on_area_loaded'))
    const [way, name] = [r.take('add or clear'), plain(r.take('a function')).toLowerCase()]
    const function_ = own.functions.get(name) ?? name
    return way === 'clear' ? `schedule clear ${function_}` : `schedule function ${function_} ${r.rest()}`
  },
  scriptevent(r) {
    const [id, message] = [r.take('an id'), r.rest()]
    return deed(who => own.scriptEvent({ id, message, sourceType: who ? 'Entity' : 'Server', sourceEntity: who }))
  },
  event(r) {
    r.take('entity')
    const [who, name] = [r.take('who'), plain(r.take('an event'))]
    return deed((self, where) => each(self, where, who, one => one.triggerEvent(name)))
  },
  playanimation(r) {
    const [who, name] = [r.take('who'), plain(r.take('an animation'))]
    return deed((self, where) => each(self, where, who, one => one.playAnimation(name)))
  },
  camerashake(r) {
    const way = r.take('add or stop')
    const who = r.done ? '@s' : r.take()
    const [intensity, duration] = [Number(r.if(/^[\d.]+$/) ?? 0.5), Number(r.if(/^[\d.]+$/) ?? 1)]
    return deed((self, where) => each(self, where, who, one => (way === 'stop' ? one.camera?.stopShaking() : one.camera?.addShake({ intensity, duration }))))
  },
  camera(r) {
    const [who, way] = [r.take('who'), r.take('what it does')]
    if (way === 'clear') return deed((self, where) => each(self, where, who, one => one.camera?.clear()))
    if (way === 'fade') {
      let [fadeTime, fadeColor]= []
      if (r.if('time')) fadeTime = Object.fromEntries(['fadeInTime', 'holdTime', 'fadeOutTime'].map(name => [name, Number(r.take('a time'))]))
      if (r.if('color')) fadeColor = Object.fromEntries(['red', 'green', 'blue'].map(name => [name, Number(r.take('a colour')) / 255]))
      return deed((self, where) => each(self, where, who, one => one.camera?.fade({ fadeTime, fadeColor })))
    }
    if (way !== 'set') return deed(() => lacks(`camera ${way}`))
    const preset = r.take('a camera')
    const options = {}
    const ease = r.if('ease') && { easeTime: Number(r.take('a time')), easeType: r.take('how').replace(/^(in_out|in|out).*/, (_, how) => ({ in: 'In', out: 'Out', in_out: 'InOut' })[how]) }
    const at = r.if('pos') && r.coordinates()
    const turn = r.if('rot') && r.coordinates(2)
    const facing = r.if('facing') && (r.isPlace ? { at: r.coordinates() } : { who: r.take('who') })
    return deed((self, where) => {
      if (ease) options.easeOptions = ease
      if (at) options.location = placed(at, where)
      if (turn) options.rotation = (([x, y]) => ({ x: relative(x, where.pitch), y: relative(y, where.yaw) }))(turn.split(' '))
      if (facing?.at) options.facingLocation = placed(facing.at, where)
      if (facing?.who) options.facingEntity = own.entityOf(server.select(selector(facing.who), where, self?.flint)[0])
      each(self, where, who, one => one.camera?.setCamera(preset, options))
    })
  },
  inputpermission(r) {
    const [way, who, what, state] = [r.take('set or query'), r.take('who'), r.take('what'), r.if(/^(enabled|disabled)$/)]
    const category = { camera: 1, movement: 2, lateral_movement: 4, sneak: 5, jump: 6 }[what] ?? 0
    return deed((self, where) => each(self, where, who, one => way === 'set' && one.inputPermissions?.setPermissionCategory(category, state === 'enabled')))
  },
  place(r) {
    const [kind, name] = [r.take('what'), plain(r.take('a name'))]
    // (What Bedrock's commands say after the place, Java's do not know.)
    const at = () => (r.isPlace ? ` ${r.coordinates()}` : '')
    if (kind === 'structure') return `place structure ${flintsOf('structure', name)}${at()}`
    if (kind === 'jigsaw') return `place jigsaw ${flintsOf('template_pool', name)} ${full(plain(r.take('the name of a jigsaw block')))} ${r.take('how deep')}${at()}`
    if (!/^feature(rule)?$/.test(kind)) return `place ${kind} ${name} ${r.rest()}`
    const found = own.features[kind](name)
    return found ? `place feature ${found}${r.done ? '' : ` ${r.coordinates()}`}` : deed(() => lacks(`the ${kind} ${name}`))
  },
  locate(r) {
    const [kind, name] = [r.take('what'), plain(r.take('a name'))]
    if (kind === 'biome') return `locate biome ${biomeNamed(name) ?? full(name)}`
    const id = flintsOf('structure', name)
    const java = { endcity: 'end_city', ruins: '#ocean_ruin', ...Object.fromEntries(['village', 'shipwreck', 'mineshaft', 'ruined_portal'].map(many => [many, `#${many}`])) }[short(id)]
    return `locate structure ${java ? java.replace(/^#?/, sign => `${sign}minecraft:`) : id}`
  },
  structure(r) {
    const [way, name] = [r.take('load, save or delete'), plain(r.take('a name'))]
    const id = name.includes(':') ? name : `mystructure:${name}`
    if (way === 'delete') return deed(() => own.structures.delete(id))
    if (way === 'save') {
      const [from, to] = [r.coordinates(), r.coordinates()]
      return deed((self, where) => {
        own.structures.delete(id)
        own.structures.createFromWorld(id, own.dimensionAt(where.dimension), placed(from, where), placed(to, where), { includeEntities: !/\bfalse\b/.test(r.rest()) })
      })
    }
    const at = r.coordinates()
    const rotation = { '90_degrees': 'Rotate90', '180_degrees': 'Rotate180', '270_degrees': 'Rotate270' }[r.if(/_degrees$/)] ?? 'None'
    const mirror = { x: 'X', z: 'Z', xz: 'XZ' }[r.if(/^(none|x|z|xz)$/)] ?? 'None'
    return deed((self, where) => own.structures.place(id, own.dimensionAt(where.dimension), placed(at, where), { rotation, mirror }))
  },
  execute(r) {
    const chain = []
    // (Until version 1.19.50: `execute @a ~ ~ ~ detect ~ ~-1 ~ stone 0 say hi`.)
    if (/^@/.test(r.next ?? '')) {
      chain.push(`as ${selector(r.take())} at @s positioned ${r.coordinates()}`)
      if (r.if('detect')) chain.push(`if block ${r.coordinates()} ${block(r).plain}`)
      return last(chain, r)
    }
    while (!r.done) {
      const way = r.take()
      if (way === 'run') return last(chain, r)
      if (['as', 'at'].includes(way)) chain.push(`${way} ${selector(r.take('who'))}`)
      else if (way === 'positioned') chain.push(r.if('as') ? `positioned as ${selector(r.take('who'))}` : `positioned ${r.coordinates()}`)
      else if (way === 'rotated') chain.push(r.if('as') ? `rotated as ${selector(r.take('who'))}` : `rotated ${r.coordinates(2)}`)
      else if (way === 'facing') chain.push(r.if('entity') ? `facing entity ${selector(r.take('who'))} ${r.take('eyes or feet')}` : `facing ${r.coordinates()}`)
      else if (way === 'in') chain.push(`in ${r.take('a dimension').replace(/^(minecraft:)?nether$/, 'the_nether')}`)
      else if (['align', 'anchored'].includes(way)) chain.push(`${way} ${r.take()}`)
      else if (['if', 'unless'].includes(way)) chain.push(`${way} ${condition(r)}`)
      else throw new SyntaxError(`execute ${way} is not known`)
    }
    return `execute ${chain.join(' ')}`
  },
}
Object.assign(commands, { teleport: commands.tp, experience: commands.xp })
// What only changes how Bedrock's own server works.
for (const name of ['tickingarea', 'mobevent', 'music', 'dialogue', 'fog', 'hud', 'setmaxplayers', 'clearspawnpoint', 'aimassist', 'controlscheme', 'gametest', 'reload', 'script', 'stop', 'save', 'wsserver', 'connect']) commands[name] = () => deed(() => lacks(`the command ${name}`))
// Players' names and selectors are all there is to change in these.
for (const name of ['kick', 'spawnpoint', 'msg', 'tell', 'w', 'op', 'deop', 'recipe']) commands[name] = r => `${name} ${r.words.map(word => (word.startsWith('@') ? selector(word) : word)).join(' ')}`

function condition(r) {
  const kind = r.take('block, blocks, entity or score')
  if (kind === 'entity') return `entity ${selector(r.take('who'))}`
  if (kind === 'block') {
    const at = r.coordinates()
    return `block ${at} ${block(r).plain}`
  }
  if (kind === 'blocks') return `blocks ${r.coordinates()} ${r.coordinates()} ${r.coordinates()} ${r.take('all or masked')}`
  if (kind !== 'score') throw new SyntaxError(`execute if ${kind} is not known`)
  const [who, name, sign] = [selector(r.take('who')), r.take('an objective'), r.take('matches or a sign')]
  return `score ${who} ${name} ${sign} ${sign === 'matches' ? r.take('a number') : `${selector(r.take('who'))} ${r.take('an objective')}`}`
}
/** What an `execute` ends with. What is done here is done by a command of the add-on's own. */
function last(chain, r) {
  const command = translated(r.rest())
  if (!(command instanceof Deed)) return `execute ${chain.join(' ')} run ${command}`
  return Object.assign(deed(command.run), { chain: chain.join(' ') })
}

const relative = (word, from) => (word.startsWith('~') ? from + (Number(word.slice(1)) || 0) : Number(word))
/** Where `~ ~1 ~` is for somebody who stands somewhere. */
function placed(text, where) {
  const [x, y, z] = text.split(' ')
  if (text.startsWith('^')) {
    const [left, up, ahead] = [x, y, z].map(word => Number(word.slice(1)) || 0)
    const [a, b] = [(where.yaw * Math.PI) / 180, (where.pitch * Math.PI) / 180]
    const on = { x: -Math.sin(a) * Math.cos(b), y: -Math.sin(b), z: Math.cos(a) * Math.cos(b) }
    const over = { x: -Math.sin(a) * Math.sin(b), y: Math.cos(b), z: Math.cos(a) * Math.sin(b) }
    return plus(where, { x: on.x * ahead + over.x * up + Math.cos(a) * left, y: on.y * ahead + over.y * up, z: on.z * ahead + over.z * up + Math.sin(a) * left })
  }
  return { x: relative(x, where.x), y: relative(y, where.y), z: relative(z, where.z) }
}

/** A line of Bedrock's as one of Flint's, or as a deed. */
export function translated(line) {
  const r = new Reader(line.trim().replace(/^\//, ''))
  const name = r.take('a command').toLowerCase()
  const make = commands[name]
  if (make) return make(r)
  return line.trim().replace(/^\//, '')
}

const seen = new Map()
function known(line) {
  if (!seen.has(line)) {
    if (seen.size > 2000) seen.clear()
    seen.set(line, translated(line))
  }
  return seen.get(line)
}

// Deeds behind an `execute`: the server says who does them, and where.
const waiting = new Map()
let next = 0
// (Each add-on's has a name of its own, so that no two are in each other's way.)
export const deeds = () => `${own.addon.names.id}-deed`
// (Those in functions are there for good: `f0`, `f1`...)
const always = []
export function doDeed(number) {
  const run = number?.startsWith('f') ? always[Number(number.slice(1))] : waiting.get(Number(number))
  const { entity } = server.getOrigin()
  run?.(entity && own.entityOf(entity), server.commandPlace() ?? server.spawnLocation())
}

/** A line of a function: what stands in it here, or nothing. */
export function lineOf(line) {
  if (!line.trim() || line.trim().startsWith('#')) return ''
  const made = translated(line)
  if (!(made instanceof Deed)) return made
  const does = `${own.addon.names.id}:${deeds()} f${always.push(made.run) - 1}`
  return made.chain === undefined ? does : `execute ${made.chain} run ${does}`
}

/** Runs a command as an entity, or in a dimension. */
export function runAs(self, line) {
  let made
  try {
    made = known(String(line))
  } catch (error) {
    throw Object.assign(new Error(`${line}: ${error.message}`), { name: 'CommandError' })
  }
  const isMob = self?.flint !== undefined && self.id !== undefined && !self.heightRange
  const by = isMob ? `execute as ${self.id} at @s run ` : self ? `execute in ${dimensionId(self.flint).replace('minecraft:nether', 'minecraft:the_nether')} positioned 0.0 0.0 0.0 run ` : ''
  try {
    if (!(made instanceof Deed)) server.runQuietly(by + made)
    else if (made.chain === undefined) made.run(isMob ? self : undefined, isMob ? self.now.location : place(self?.flint ?? 'overworld', { x: 0, y: 0, z: 0 }))
    else {
      const number = next++
      waiting.set(number, made.run)
      if (next > 256) waiting.delete(number - 256)
      server.runQuietly(`${by}execute ${made.chain} run ${own.addon.names.id}:${deeds()} ${number}`)
    }
    return { successCount: 1 }
  } catch (error) {
    server.log('debug', `${line}: ${error.message ?? error}`)
    return { successCount: 0 }
  }
}
export { short }
