// Who and what a plugin has standing around: `npcs: { keeper: { at: [10, 64, 3], name: 'Otto', onClick(player) { ... } } }` and
// `holograms: { welcome: { at: [0, 66, 0], text: 'Welcome!' } }`. The world keeps none of them. They are there while the plugin
// runs and their place is in play, so nobody stands there twice and nothing is left behind.
import { convert } from './convert.js'
import { takesParts } from './names.js'
import { server } from './server.js'
import { every } from './time.js'

const theirs = {
  npcs: { onClick: 'onClick', onUse: 'onClick', onInteract: 'onClick', onHit: 'onHit', onAttack: 'onHit', onSpawn: 'onSpawn' },
  holograms: { onSpawn: 'onSpawn' },
}
/** Where that is. Whole numbers are the middle of that block, as `/summon` has it. */
function placeOf({ what, at }) {
  const place = convert('Location', at, `${what}: at`)
  const middle = value => (Number.isInteger(value) ? value + 0.5 : value)
  return { ...place, x: middle(place.x), z: middle(place.z) }
}

const places = ['at', 'location', 'position', 'pos']

/** One of them, as the plugin writes it: `[where it is, what it does, what else there is of it]`. */
function parted(sort, name, one) {
  const where = `${sort}.${name}`
  if (one === null || typeof one !== 'object') throw new TypeError(`${where} has to be an object: { at: [0, 64, 0], ${sort === 'npcs' ? "name: 'Otto', onClick(player) { ... }" : "text: 'Welcome!'"} }`)
  const [does, rest] = [{}, {}]
  for (const [key, value] of Object.entries(one)) {
    if (typeof value !== 'function' || !/^on[A-Z]/.test(key)) rest[key] = value
    else if (Object.hasOwn(theirs[sort], key)) does[theirs[sort][key]] = value
    else throw new TypeError(`${where} has a function "${key}", and nobody calls it there: it can have ${[...new Set(Object.values(theirs[sort]))].join(', ')}`)
  }
  const at = places.map(key => rest[key]).find(place => place !== undefined)
  for (const key of places) delete rest[key]
  if (at === undefined) throw new TypeError(`${where} has no \`at\`, the place where it stands: { at: [0, 64, 0], ... }`)
  if (at === null || typeof at !== 'object') throw new TypeError(`${where}: at is ${JSON.stringify(at)}, not a place: [0, 64, 0] or { x: 0, y: 64, z: 0 }`)
  return [at, does, rest]
}

/** What `onClick(player, npc)` or `onClick({ player, npc })` is told. What comes of it is no answer to anything. */
const calls = run => (player, npc) => {
  const done = run(...(takesParts(run) ? [{ player, npc }] : [player, npc]))
  return typeof done?.then === 'function' ? done.then(() => undefined) : undefined
}

function person(name, one) {
  const [at, does, { holds, equipment = {}, ...npc }] = parted('npcs', name, one)
  const wears = { ...equipment, ...(holds === undefined ? {} : { hand: holds }) }
  return {
    what: `npcs.${name}`, at, does,
    check: () => void convert('Npc', npc, `npcs.${name}`),
    spawn(place) {
      const id = server.spawnNpc(place, convert('Npc', npc, `npcs.${name}`))
      if (Object.keys(wears).length) server.setEquipment(id, wears)
      return id
    },
  }
}

function hologram(name, one) {
  const [at, does, { text, every: often, ...data }] = parted('holograms', name, one)
  if (text === undefined) throw new TypeError(`holograms.${name} has no \`text\`: a text, a list of lines, or a function that gives one`)
  const read = () => [typeof text === 'function' ? text() : text].flat().join('\n')
  let shown
  return {
    what: `holograms.${name}`, at, does,
    often: typeof text === 'function' ? (often ?? '5s') : undefined,
    check() {},
    spawn(place) {
      shown = read()
      return server.spawnEntity('text_display', place, { billboard: 'center', ...data, text: shown })
    },
    again(id) {
      const now = read()
      if (now !== shown) server.mergeEntityData(id, { text: (shown = now) })
    },
  }
}

/**
 * All that a plugin has standing around. `heard`: what events mean to them, `[event, what, fits, run]`, as in own.js.
 * `start`: puts them there (`call(what, run)` tells of what goes wrong), and again whenever their place comes into play or
 * somebody did away with them.
 */
export function standingOf({ npcs = {}, holograms = {} }) {
  const named = (all, make) => Object.entries(all).map(([name, one]) => make(name, one))
  const all = [...named(npcs, person), ...named(holograms, hologram)]
  if (!all.length) return { check() {}, heard: [], start() {} }

  const isThere = one => one.id !== undefined && server.getEntity(one.id) !== undefined
  const put = one => {
    one.place ??= placeOf(one)
    if (isThere(one) || !server.isInPlay(one.place)) return
    one.id = one.spawn(one.place)
    server.setSaved(one.id, false)
    one.does.onSpawn?.(server.getEntity(one.id))
  }
  const heard = []
  for (const one of all) {
    const { onClick, onHit } = one.does
    if (onClick) heard.push(['onInteractEntity', `onClick of ${one.what}`, ([, entity, hand]) => entity.id === one.id && hand === 'main-hand', calls(onClick)])
    if (onHit) heard.push(['onBlow', `onHit of ${one.what}`, ([, { target }]) => target !== undefined && target.id === one.id, (player, { target }) => calls(onHit)(player, target)])
  }
  return {
    heard,
    check: () => all.forEach(one => one.check()),
    start(call) {
      for (const one of all) {
        call(one.what, () => put(one))
        if (one.often !== undefined) every(one.often, () => isThere(one) && one.again(one.id))
      }
      // (No more than some at a time, however many there are.)
      let next = 0
      every(20, () => {
        for (let left = Math.min(all.length, 20); left > 0; left--) {
          const one = all[next++ % all.length]
          call(one.what, () => put(one))
        }
      })
    },
  }
}
