// Calls everything the plugin API has with random values, and gives random answers to events. It says
// each before it does it.
import { every, plugin, server, settings } from 'flint-plugin'
import * as host from 'flint:server'
import { events, functions, types } from 'flint:tables'
import { moves } from './moving.js'
import { names as own, things } from './things.js'
import words from './words.json'

let state = 1
const rnd = () => {
  state = (state + 0x6d2b79f5) | 0
  let t = Math.imul(state ^ (state >>> 15), 1 | state)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
const int = n => Math.floor(rnd() * n)
const pick = list => list[int(list.length)]
const chance = p => rnd() < p
// A name of the game's, or of the things it brings itself.
const one = kind => (own[kind] && chance(0.3) ? pick(own[kind]) : pick(words[kind]))

const nasty = ['', ' ', '§', '§k§l%s', 'a'.repeat(300), 'x'.repeat(70000), 'minecraft:', ':', 'no:such_thing', '\u0000', '😀\u202e', '../../..', '{', '[', '"', "'; DROP", '#minecraft:planks', '-1', 'NaN', '\n\n\n', '%1$s %n %', 'é'.repeat(1000), '@a', '@e[limit=1]', '\\u0000', '~ ~ ~']
const names = ['a', 'b', 'mess:thing', 'Alex', 'Steve', 'red', 'mess', 'mess:one', 'minecraft:overworld']
const particles = ['flame', 'dust', 'block', 'item', 'note', 'end_rod', 'explosion', 'sculk_charge', 'shriek', 'vibration', 'dust_color_transition', 'trail', 'entity_effect', 'falling_dust', 'heart', 'portal', 'mess:none', 'firework', 'flash', 'tinted_leaves', 'dragon_breath', 'effect', 'instant_effect', 'dust_pillar', 'block_marker', 'block_crumble'].map(p => (p.includes(':') ? p : `minecraft:${p}`))
const extra = ['', '{color:[1.0,0.0,0.0],scale:1.0}', '{block_state:"minecraft:stone"}', '{item:"minecraft:stone"}', '{roll:1.0}', '{delay:3}', '{color:-1}', '{', '{color:[1,0,0,0.5]}', '{duration:20,color:[1.0,0.5,0.0],target:[0.0,70.0,0.0]}']
const sounds = ['minecraft:entity.pig.ambient', 'minecraft:block.note_block.harp', 'minecraft:music_disc.cat', 'minecraft:entity.ender_dragon.growl', 'minecraft:ui.button.click', 'mess:none', 'minecraft:block.stone.break', 'minecraft:item.goat_horn.sound.0']
const states = ['minecraft:oak_stairs[facing=east]', 'minecraft:oak_stairs[facing=east,half=top,waterlogged=true]', 'minecraft:chest', 'minecraft:furnace[lit=true]', 'minecraft:redstone_wire[power=7]', 'minecraft:oak_door[half=upper]', 'minecraft:oak_door[half=lower]', 'minecraft:water', 'minecraft:water[level=5]', 'minecraft:lava', 'minecraft:air', 'minecraft:red_bed[part=head]', 'minecraft:piston[extended=true]', 'minecraft:moving_piston', 'minecraft:end_portal', 'minecraft:nether_portal', 'minecraft:spawner', 'minecraft:jigsaw', 'minecraft:structure_block', 'minecraft:oak_sign', 'minecraft:oak_wall_sign[facing=up]', 'minecraft:sculk_sensor', 'minecraft:wheat[age=7]', 'minecraft:tnt', 'minecraft:oak_leaves[distance=99]', 'minecraft:barrel', 'minecraft:hopper', 'minecraft:beacon', 'minecraft:lectern[has_book=true]', 'minecraft:chiseled_bookshelf', 'minecraft:decorated_pot', 'minecraft:end_gateway', 'minecraft:fire', 'minecraft:kelp', 'minecraft:bubble_column', 'minecraft:rail', 'minecraft:command_block', 'minecraft:player_head', 'minecraft:trial_spawner', 'minecraft:vault', 'minecraft:shulker_box', 'minecraft:bee_nest', 'minecraft:campfire', 'minecraft:jukebox', 'minecraft:brewing_stand', 'minecraft:crafter', 'minecraft:respawn_anchor[charges=4]', 'minecraft:light[level=15]', 'minecraft:barrier']
const snbt = ['{}', '{', '{NoAI:1b}', '{Tags:["a"]}', '{CustomName:"x"}', '{Motion:[0.0,1.0,0.0]}', '{Passengers:[{id:"minecraft:pig"}]}', '{Health:0.0f}', '{Health:NaNf}', '{Items:[{Slot:0b,id:"minecraft:stone",count:1}]}', '{Pos:[1e300,0.0,0.0]}', '{UUID:[I;1,2,3,4]}', '{Size:100}', '{item:{id:"minecraft:stone",count:1}}', '{transformation:{}}', '{Rotation:[NaNf,1e30f]}', '{active_effects:[{id:"minecraft:speed",amplifier:127b,duration:-1}]}', '{attributes:[{id:"minecraft:scale",base:16.0}]}', '{equipment:{head:{id:"minecraft:stone"}}}', '{Fire:32767s}', '{Air:-30000s}', '{NoGravity:1b,Glowing:1b}', '{block_state:{Name:"minecraft:tnt"}}', '{text:"hi"}', '{fuse:1}', '{Invulnerable:1b}']
const components = ['{}', '{"minecraft:damage":5}', '{"minecraft:custom_name":"x"}', '{"minecraft:enchantments":{"minecraft:sharpness":255}}', '{"minecraft:max_stack_size":99}', '{"minecraft:bundle_contents":[{id:"minecraft:stone"}]}', '{"minecraft:container":[{slot:3,item:{id:"minecraft:stone"}}]}', '{', '{"minecraft:potion_contents":{potion:"minecraft:swiftness"}}', '{"minecraft:dyed_color":255}', '{"minecraft:written_book_content":{title:"a",author:"b",pages:["c"]}}', '{"minecraft:nothing":1}', '[minecraft:damage=3]', '{"minecraft:max_damage":0}', '{"minecraft:lore":["a","b"]}', '{"minecraft:profile":"Steve"}', '{"minecraft:item_model":"minecraft:stone"}', '{"minecraft:custom_data":{a:1}}', '{"minecraft:map_id":2147483647}', '{"minecraft:fireworks":{explosions:[{shape:"star",colors:[I;1]}],flight_duration:-1b}}']

let [players, entities, middle] = [[], [], { x: 0, y: 70, z: 0 }]
const shownIds = []

const word = name => {
  if (chance(0.04)) return pick(nasty)
  const key = name.toLowerCase()
  // (--many: what has a name may be kept under it, so many are new.)
  if (settings.many && chance(0.5)) return `${chance(0.3) ? 'mess:' : ''}n${n}`
  if (/uuid|^who$|holder/.test(key)) return chance(0.7) && players.length ? pick(pick([players.map(p => p.uuid), players.map(p => p.name)])) : pick(['00000000-0000-0000-0000-000000000000', ...names])
  if (key === 'particle') return own.particle && chance(0.3) ? pick(own.particle) : pick(particles) + pick(extra)
  if (/sound|hurt|death|ambient/.test(key)) return pick(sounds)
  if (/effect/.test(key)) return one('effect')
  if (/enchant/.test(key)) return one('enchantment')
  if (/biome/.test(key)) return pick(words.biome)
  if (/attribute/.test(key)) return pick(['minecraft:scale', 'minecraft:max_health', 'minecraft:movement_speed', 'minecraft:gravity', 'minecraft:entity_interaction_range', 'minecraft:jump_strength', 'minecraft:follow_range'])
  if (/^components$/.test(key)) return pick(components)
  if (/^data$/.test(key)) return pick(snbt)
  // (Of `set-block-effects`: what is there, so that something comes of it.)
  if (key === 'blocks') return chance(0.6) ? pick(['minecraft:grass_block', 'minecraft:dirt', '#minecraft:dirt', 'mess:*', 'minecraft:furnace[lit=true]']) : pick(states)
  if (key === 'every') return pick([1, 2, 5, 20, 100])
  if (/^block$|palette|places|breaks|stops/.test(key)) return chance(0.5) ? pick(states) : one('block')
  // (Of a menu.)
  if (key === 'pictures' && chance(0.9)) return pick(own.menuPicture ?? ['mess:none'])
  if (/^item$|icon|ingredient|base|addition|template|reagent|bottle|shapeless/.test(key)) return one('item')
  if (/^kind$|^kinds$/.test(key)) return one('entity')
  if (/^fluid$/.test(key)) return pick(['minecraft:water', 'minecraft:lava', 'minecraft:flowing_water', 'mess:none'])
  if (/sql/.test(key)) return pick(['SELECT 1', 'CREATE TABLE IF NOT EXISTS t (a)', 'INSERT INTO t VALUES (?)', 'SELECT * FROM t', 'DROP TABLE t', 'PRAGMA user_version', 'ATTACH "x" AS y', 'WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c LIMIT 100000) SELECT max(x) FROM c', 'garbage'])
  if (/^id$/.test(key)) return chance(0.5) ? pick(names) : one(pick(['item', 'block', 'entity', 'effect', 'enchantment', 'biome']))
  if (/^language$/.test(key)) return pick(['en_us', 'de_de', 'xx_xx', 'pt_br'])
  if (/^table$/.test(key)) return pick(['minecraft:blocks/stone', 'minecraft:chests/simple_dungeon', 'minecraft:entities/zombie', 'minecraft:gameplay/fishing'])
  if (/^recipe$/.test(key)) return pick(['minecraft:stick', 'minecraft:oak_planks', 'minecraft:none'])
  if (/^advancement$/.test(key)) return pick(['minecraft:story/root', 'minecraft:end/elytra', 'mess:none'])
  if (/^criteria$|^criterion$/.test(key)) return pick(['dummy', 'health', 'deathCount', 'trigger', 'crafting_table', 'elytra'])
  if (/^what$/.test(key)) return pick(['minecraft:village_plains', 'minecraft:plains', '#minecraft:village', 'minecraft:jump', 'minecraft:stone', 'minecraft:stronghold'])
  if (/^name$/.test(key)) return pick([...names, 'keepInventory', 'doDaylightCycle', 'motd', 'randomTickSpeed', 'minecraft:village/plains/houses/plains_small_house_1', 'minecraft:igloo/top'])
  if (/^event$/.test(key)) return pick(Object.keys(events).filter(e => !usual.has(e))).replace(/[A-Z]/g, c => '_' + c.toLowerCase())
  if (/^(group|permission)s?$/.test(key)) return pick(['vip', 'red', 'mess', 'a'])
  if (/^tag$/.test(key)) return pick(['minecraft:planks', '#minecraft:logs', 'minecraft:undead', 'none'])
  return chance(0.3) ? pick([...words.item, ...states]) : pick([...names, 'Some text', '§6Gold\nand more', 'one two three'])
}
const near = (axis, spread) => Math.floor(middle[axis]) + int(spread * 2 + 1) - spread
const whole = (type, name) => {
  const big = { u8: [0, 255], u16: [0, 65535], u32: [0, 4294967295], s8: [-128, 127], s16: [-32768, 32767], s32: [-2147483648, 2147483647], u64: [0n, 18446744073709551615n], s64: [-9223372036854775808n, 9223372036854775807n] }[type]
  const long = type.endsWith('64')
  if (type === 's32' && chance(0.95)) {
    if (/^player$|^viewer$/.test(name) && players.length) return pick(players).id
    if (/^(id|entity|by|only|owner|shooter|attacker|target|vehicle|who|ignore|mob|rider|passenger|other|structure|angryAt)$/.test(name)) return shownIds.length && chance(0.25) ? pick(shownIds) : chance(0.2) && players.length ? pick(players).id : entities.length ? pick(entities).id : 1
  }
  if (type === 's32' && /^[xyz]$|surface|minY|lowest|highest/i.test(name) && chance(0.97)) return near(name === 'z' ? 'z' : name === 'x' ? 'x' : 'y', 12)
  if (type === 's8') return chance(0.03) ? pick(big) : int(40) - 20
  // (Seconds since 1970, so that some come while it plays.)
  if (type === 'u64' && name === 'at' && chance(0.9)) return BigInt(Math.floor(Date.now() / 1000) + int(20) - 3)
  const n = chance(0.03) ? pick(big) : pick([0, 1, 2, 3, 5, 10, 20, 64, 100, 1 + int(200)])
  return long ? BigInt(n) : typeof n === 'number' ? n : Number(n)
}
const part = (type, name) => {
  if (/^[xyz]$/.test(name) && chance(0.97)) return middle[name] + (rnd() - 0.5) * 24
  if (/yaw|pitch/.test(name)) return (rnd() - 0.5) * 360
  return chance(0.05) ? pick([NaN, Infinity, -Infinity, 1e30, -1e30, 1e300, -0]) : pick([0, 0.5, 1, 1, 2, -1, 5, 10, rnd(), rnd() * 100, -rnd()])
}
// (Hundreds of long ones would take this plugin longer to make than it has.)
const bytes = often => {
  const long = made < 5000 && chance(often)
  made += long ? 3000 : 0
  return new Uint8Array(long ? 100000 : int(64)).map(() => int(256))
}
let depth = 0
// How much has been made for this call.
let made = 0
// Whether it has its long list (--long).
let long = false
function value(type, name) {
  made++
  if (type === null) return undefined
  if (Array.isArray(type)) {
    const [is, of] = type
    if (is === 'list') {
      if (of === 'u8') return bytes(depth ? 0.01 : 0.05)
      // (--long: the first list of a call has thousands in it, of a few different ones.)
      if (settings.long && !long && chance(0.7)) {
        long = true
        const some = Array.from({ length: 1 + int(40) }, () => value(of, name))
        return Array.from({ length: settings.long }, (_, i) => some[i % some.length])
      }
      // (A chunk's columns.)
      const n = of === 's8' ? (chance(0.9) ? 256 : int(300)) : depth > 4 || made > 5000 ? 0 : chance(0.02) ? 300 : int(4)
      return Array.from({ length: n }, () => value(of, name))
    }
    if (is === 'option') return chance(depth > 3 ? 0.15 : 0.55) ? value(of, name) : undefined
    if (is === 'tuple') return type.slice(1).map((t, i) => value(t, name))
    if (is === 'time') return chance(0.2) ? pick(['1s', '0.5s', '2m', '90d']) : value(of, name)
    if (is === 'result') return { tag: 'err', val: 'no' }
    throw new Error(`what is ${JSON.stringify(type)}?`)
  }
  if (type === 'bytes') return bytes(0.05)
  if (type === 'snbt') return pick(snbt)
  if (type === 'string') return word(name)
  if (type === 'bool') return chance(0.5)
  if (type === 'char') return pick(['a', '😀', '\u0000'])
  if (type === 'f32' || type === 'f64') return part(type, name)
  if (/^[us]\d+$/.test(type)) return whole(type, name)
  const [kind, is] = types[type] ?? []
  if (type === 'ItemStack') {
    return { id: chance(0.9) ? one('item') : word('item'), count: chance(0.9) ? 1 + int(64) : whole('u8', 'count'), damage: chance(0.8) ? 0 : int(300), name: chance(0.2) ? 'A name' : undefined, lore: [], enchantments: chance(0.2) ? [{ id: one('enchantment'), level: 1 + int(255) }] : [], components: chance(0.25) ? pick(components) : undefined }
  }
  depth++
  try {
    if (kind === 'enum') return pick(is)
    if (kind === 'flags') return Object.fromEntries(is.map(f => [f, chance(0.4)]))
    if (kind === 'record') return Object.fromEntries(Object.entries(is).map(([field, [t]]) => [field, value(t, /^[xyz]$|^id$/.test(field) || typeof t !== 'string' ? field : field)]))
    if (kind === 'variant') {
      const [tag, t] = pick(Object.entries(is))
      return t === null ? { tag } : { tag, val: value(t, tag) }
    }
  } finally {
    depth--
  }
  throw new Error(`what is ${JSON.stringify(type)}?`)
}

const short = v => {
  const text = JSON.stringify(v, (_, x) => (typeof x === 'bigint' ? `${x}n` : typeof x === 'number' && !Number.isFinite(x) ? String(x) : x instanceof Uint8Array ? `${x.length} bytes` : typeof x === 'string' && x.length > 60 ? `${x.slice(0, 20)}...${x.length}` : x))
  return text.length > 700 ? `${text.slice(0, 700)}...` : text
}
const never = new Set(['log', 'kick', 'transfer', 'addBan', 'setServerSetting', 'setAllowed', 'setOperator', 'cancelTask', 'schedule', 'httpSend'])
// What the others need something of: in every part of the functions (--part).
const makes = new Set(['spawnEntity', 'setBlock', 'giveItem', 'setSlot', 'setAttribute', 'teleport'])
// Whether there is a list in it that can be long.
const lists = (type, deep = 0) => {
  if (Array.isArray(type)) return type[0] === 'list' ? !['u8', 's8'].includes(type[1]) : type.slice(1).some(t => lists(t, deep))
  const [kind, is] = types[type] ?? []
  return deep < 6 && (kind === 'record' ? Object.values(is).some(([t]) => lists(t, deep + 1)) : kind === 'variant' && Object.values(is).some(t => lists(t, deep + 1)))
}
let n = 0
const said = new Map()

function mess() {
  const [part, parts] = settings.part.split('/').map(Number)
  const all = settings.only.length
    ? settings.only
    : Object.keys(functions).filter((f, i) => !never.has(f) && !settings.skip.includes(f) && (!parts || i % parts === part % parts || makes.has(f)))
        .filter(f => !settings.long || makes.has(f) || functions[f].some(([, type]) => lists(type)))
  players = server.onlinePlayers()
  if (players.length) {
    const { x, y, z, dimension } = pick(players).location
    middle = { x: Math.max(-1e6, Math.min(1e6, x)), y: Math.max(-60, Math.min(300, y)), z: Math.max(-1e6, Math.min(1e6, z)), dimension }
    entities = server.entitiesNear({ ...middle, yaw: 0, pitch: 0 }, 24).slice(0, 200)
  }
  if (settings.many) return again(all)
  for (let i = 0; i < settings.each; i++) {
    if (settings.until && settings.from + n >= settings.until) return
    state = (settings.seed * 1000003 + settings.from + n) | 0
    rnd()
    const name = pick(all)
    made = 0
    long = false
    const args = functions[name].map(([param, type]) => (name === 'playAnimation' && param === 'name' && chance(0.9) ? pick(moves) : value(type, param)))
    server.log('info', `#${settings.from + n} ${name} ${short(args)}`)
    n++
    let end = 'ok'
    globalThis.asked = Infinity
    try {
      const back = server[name](...args)
      if (typeof back === 'number' && back > 0 && /^(spawn|show|open)/.test(name)) shownIds.push(back)
      if (shownIds.length > 60) shownIds.shift()
    } catch (error) {
      end = String(error?.message ?? error?.payload ?? error)
      if (/^(Type|Range)Error/.test(String(error))) server.log('warn', `MY OWN: ${name} ${String(error).slice(0, 200)}`)
    }
    const took = Date.now() - globalThis.asked
    if (took > 100) {
      server.log('warn', `SLOW ${took} ms: #${settings.from + n - 1} ${name} ${short(args)}`)
      const who = typeof args[0] === 'number' && server.getEntity(args[0])
      if (who) server.log('warn', `  ${short(who)} scale ${server.attribute(who.id, 'minecraft:scale')} sight ${server.attribute(who.id, 'minecraft:follow_range')}`)
    }
    const s = said.get(name) ?? { ok: 0, no: 0, why: '' }
    end === 'ok' ? s.ok++ : (s.no++, (s.why = end))
    said.set(name, s)
  }
}

// One function so many times in a row, with other values each time (--many): what the server keeps of that
// must have an end. Those that take long are given up after a second.
let turn = 0
function again(all) {
  if (++turn % 4) return
  const name = all[(turn / 4 - 1) % all.length]
  const from = Date.now()
  let [i, ok, why] = [0, 0, '']
  for (; i < settings.many && Date.now() - from < 1000; i++) {
    state = (settings.seed * 1000003 + settings.from + n++) | 0
    rnd()
    made = 0
    try {
      server[name](...functions[name].map(([param, type]) => value(type, param)))
      ok++
    } catch (error) {
      why = String(error?.message ?? error?.payload ?? error).slice(0, 120)
    }
  }
  server.log('info', `MANY ${name} ${i} times, ${ok} went well, in ${Date.now() - from} ms ${why}`)
}

// Events it does not answer at random: people have to get in, and its command has to run.
const usual = new Set(['onLogin', 'onCommand', 'onComplete', 'onTimer', 'onWord'])
let answers = 0
const given = {}
const answer = (event, type) => () => {
  // (Fewer and fewer to what happens all the time.)
  const times = (given[event] ??= 0)
  if (rnd() * 100 >= settings.answers / (1 + times / 50)) return undefined
  made = 0
  const say = value(type, event)
  // (That would be the last it hears of this event.)
  if (say === 'unhandled' || say?.tag === 'unhandled') return undefined
  given[event]++
  server.log('info', `#A${answers++} ${event} ${short(say)}`)
  return say
}

export default plugin({
  ...Object.fromEntries(Object.entries(events).filter(([event]) => !usual.has(event)).map(([event, type]) => [event, answer(event, type)])),
  name: 'Mess',
  content() {
    if (!words.things) return {}
    state = words.seed
    return things({ rnd, int, pick, chance, value })
  },
  settings: {
    seed: { whole: 1 },
    from: { whole: 0 },
    until: { whole: 0 },
    each: { whole: 5 },
    only: { texts: [], about: "Only these calls" },
    part: { text: '', about: 'Only every so many of the functions: 3/12' },
    long: { whole: 0, about: 'So many things in one list of each call' },
    many: { whole: 0, about: 'Call each function so many times in a row' },
    skip: { texts: [], about: "Not these" },
    answers: { whole: 0, about: 'How many of a hundred events get a random answer' },
  },
  commands: {
    mess: {
      description: 'What came of it',
      run({ reply }) {
        for (const name of Object.keys(functions)) {
          const s = said.get(name)
          server.log('info', `CAME ${name} ${s ? `${s.ok} ok ${s.no} no ${s.why.slice(0, 160).replaceAll('\n', ' ')}` : 'never'}`)
        }
        reply(`${n} calls, ${answers} answers`)
      },
    },
  },
  enable() {
    every(1, mess)
  },
})
