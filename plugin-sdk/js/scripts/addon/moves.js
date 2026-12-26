// The movements of an add-on's mobs, with formulas that Flint knows (src/plugin/formula.rs). In add-ons they ask for
// much more: variables that the pack works out beforehand are put in where they stand, and what nobody can answer is 0.
import { between, parse } from './molang.js'

/** What Flint can answer. */
const known = new Set(['anim_time', 'life_time', 'delta_time', 'modified_distance_moved', 'modified_move_speed', 'ground_speed', 'vertical_speed', 'target_x_rotation', 'target_y_rotation', 'health', 'max_health', 'is_on_ground', 'is_moving', 'is_in_water', 'is_on_fire', 'is_baby', 'has_rider', 'is_riding', 'is_alive'])
/** What is not 0 where nobody can answer it. */
const usual = { model_scale: 1, is_on_screen: 1, body_y_rotation: 0, head_y_rotation: 'target_y_rotation', head_x_rotation: 'target_x_rotation', time_stamp: 'life_time', is_in_water_or_rain: 'is_in_water', is_jumping: 0 }
/** The functions Flint knows, and how many numbers each takes. */
const functions = { abs: 1, acos: 1, asin: 1, atan: 1, atan2: 2, ceil: 1, clamp: 3, copy_sign: 2, cos: 1, exp: 1, floor: 1, hermite_blend: 1, inverse_lerp: 3, lerp: 3, lerprotate: 3, ln: 1, max: 2, min: 2, min_angle: 1, mod: 2, pow: 2, round: 1, sin: 1, sqrt: 1, trunc: 1 }

/** How long a blow takes, in seconds. */
const blow = 0.3
const number = value => ({ is: 'number', value })
const query = name => ({ is: 'call', name: `query.${name}`, given: [] })
const same = (a, value) => a.is === 'number' && Number(a.value) === value

/** Whether a formula asks for this anywhere. */
const asks = (part, name) => part.name === name || [part.a, part.b, part.yes, part.no, ...(part.given ?? [])].some(inner => inner && asks(inner, name))
/** The same formula with something else where it asks for this. */
const swapped = (part, name, to) => {
  if (part.name === name) return to
  const inner = Object.fromEntries(['a', 'b', 'yes', 'no'].flatMap(key => (part[key] ? [[key, swapped(part[key], name, to)]] : [])))
  return { ...part, ...inner, ...(part.given && { given: part.given.map(one => swapped(one, name, to)) }) }
}

/** What a variable is that goes on from what it was: `v.turn = v.turn + query.delta_time * 90;` counts the time. */
function since(name, formula) {
  const own = `variable.${name}`
  if (!asks(formula, own)) return formula
  const { is, sign, a, b } = formula
  if (is !== 'two' || sign !== '+') return number(0)
  const more = asks(a, own) ? b : a
  return asks(more, own) ? number(0) : swapped(more, 'query.delta_time', query('life_time'))
}

/** The variables that a mob's look works out before each picture: `variable.swing = math.sin(query.life_time * 90);`. */
export function variablesOf({ initialize = [], pre_animation: before = [] } = {}) {
  const all = new Map([
    ['attack_time', { is: 'call', name: 'math.min', given: [{ is: 'two', sign: '/', a: query('anim_time'), b: number(blow) }, number(1)] }],
    ['gliding_speed_value', number(1)],
  ])
  for (const text of [...[initialize].flat(), ...[before].flat()]) {
    for (const one of String(text).split(';')) {
      const [, name, formula] = /^\s*(?:variable|v)\.(\w+)\s*=(?!=)([^]*)$/i.exec(one) ?? []
      if (!name) continue
      try {
        all.set(name.toLowerCase(), since(name.toLowerCase(), parse(formula)))
      } catch {
        // (More than a formula: it stays 0.)
      }
    }
  }
  return all
}

/** A formula in Flint's words, as text or a number. `own`: what `this` is, the way the bone is by itself. */
function written(text, variables, own) {
  const within = []
  const simple = part => {
    switch (part.is) {
      case 'number':
        return number(Number(part.value))
      case 'text':
        return part
      case 'not': {
        const a = simple(part.a)
        return a.is === 'number' ? number(a.value ? 0 : 1) : { is: 'not', a }
      }
      case 'minus': {
        const a = simple(part.a)
        return a.is === 'number' ? number(-a.value) : { is: 'minus', a }
      }
      case 'choice': {
        const a = simple(part.a)
        if (a.is === 'number') return simple(a.value ? part.yes : part.no)
        return { is: 'choice', a, yes: simple(part.yes), no: simple(part.no) }
      }
      case 'two':
        return two(part)
    }
    const [space, name] = part.name.split('.')
    if (part.name === 'this') return number(own)
    if (space === 'variable') {
      const formula = variables.get(part.name.slice('variable.'.length))
      // (One that goes on from what it was is not known here.)
      if (!formula || within.includes(name)) return number(0)
      within.push(name)
      const found = simple(formula)
      within.pop()
      return found
    }
    if (space === 'math') {
      if (name === 'pi') return number(Math.PI)
      const given = part.given.map(simple)
      if (/^(random|random_integer)$/.test(name)) return simple({ is: 'two', sign: '/', a: { is: 'two', sign: '+', a: given[0] ?? number(0), b: given[1] ?? number(1) }, b: number(2) })
      if (!(name.startsWith('ease_') ? given.length === 3 : functions[name] === given.length)) throw new Error(`there is no ${part.name}`)
      return { ...part, given }
    }
    if (space !== 'query') return number(0)
    if (known.has(name)) return query(name)
    return typeof usual[name] === 'string' ? query(usual[name]) : number(usual[name] ?? 0)
  }
  const two = ({ sign, a: first, b: second }) => {
    if (sign === '??') return first.is === 'call' && first.name.startsWith('variable.') && !variables.has(first.name.slice('variable.'.length)) ? simple(second) : simple(first)
    const [a, b] = [simple(first), simple(second)]
    // (Only what nobody can answer is held against a text.)
    if (a.is === 'text' || b.is === 'text') return number(a.is === b.is ? between(sign, a.value, b.value) : sign === '!=' ? 1 : 0)
    if (a.is === 'number' && b.is === 'number') return number(between(sign, a.value, b.value))
    if ((sign === '*' && (same(a, 0) || same(b, 0))) || (sign === '/' && same(a, 0)) || (sign === '&&' && (same(a, 0) || same(b, 0)))) return number(0)
    if ((sign === '+' && same(a, 0)) || (sign === '*' && same(a, 1))) return b
    if ((['+', '-'].includes(sign) && same(b, 0)) || (['*', '/'].includes(sign) && same(b, 1))) return a
    return { is: 'two', sign, a, b }
  }
  const text_ = part => {
    switch (part.is) {
      case 'number':
        return part.value < 0 ? `(${plain(part.value)})` : plain(part.value)
      case 'not':
        return `!${text_(part.a)}`
      case 'minus':
        return `(-${text_(part.a)})`
      case 'choice':
        return `(${text_(part.a)} ? ${text_(part.yes)} : ${text_(part.no)})`
      case 'two':
        return `(${text_(part.a)} ${part.sign} ${text_(part.b)})`
      case 'call':
        return part.given.length ? `${part.name}(${part.given.map(one => bare(text_(one))).join(', ')})` : part.name
    }
    throw new Error('a text is no number')
  }
  const found = simple(parse(text))
  if (found.is === 'number') return found.value
  const all = bare(text_(found))
  if (all.length > 1000) throw new Error('it is too long')
  return all
}

const plain = value => String(Math.round(value * 1e5) / 1e5)
/** Whether the brackets in a text belong together. */
const closes = text => {
  let open = 0
  for (const sign of text) if ((open += (sign === '(') - (sign === ')')) < 0) return false
  return open === 0
}

/** Without the brackets round all of it. */
const bare = text => text.replace(/^\((.*)\)$/, (whole, inner) => (closes(inner) ? inner : whole))

/**
 * An animation for a body with these bones, or undefined if nothing of it moves. `note(why)` hears what is left out.
 */
export function movement(animation, bones, variables, { length, note, named }) {
  const own = new Map(bones.map(bone => [bone.name.toLowerCase(), bone]))
  const moved = {}
  for (const [name, channels] of Object.entries(animation.bones ?? {})) {
    const bone = own.get(name.toLowerCase())
    if (!bone) continue
    const all = {}
    for (const [channel, still] of [['rotation', bone.rotation ?? [0, 0, 0]], ['position', [0, 0, 0]], ['scale', [1, 1, 1]]]) {
      if (channels[channel] === undefined || channels[channel] === null) continue
      const one = (value, axis) => {
        if (typeof value === 'string') return written(value, variables, still[axis] ?? 0)
        if (typeof value === 'number') return value
        throw new Error('it is no number')
      }
      const three = value => (Array.isArray(value) ? [0, 1, 2].map(axis => one(value[axis] ?? value[0], axis)) : [0, 1, 2].map(axis => one(value, axis)))
      const moment = value => {
        if (!value || typeof value !== 'object' || Array.isArray(value)) return three(value)
        return Object.fromEntries(Object.entries(value).flatMap(([part, to]) => (part === 'pre' || part === 'post' ? [[part, three(to)]] : part === 'lerp_mode' ? [[part, to]] : [])))
      }
      try {
        const value = channels[channel]
        const keys = value && typeof value === 'object' && !Array.isArray(value) && value.pre === undefined && value.post === undefined
        all[channel] = keys ? Object.fromEntries(Object.entries(value).map(([time, to]) => [time, moment(to)])) : moment(value)
      } catch (error) {
        note(`the ${channel} of ${name}: ${error.message}`)
      }
    }
    if (Object.keys(all).length) moved[bone.name] = all
  }
  const cues = named && cuesOf(animation, bones, variables, named)
  if (!Object.keys(moved).length && !(cues && Object.keys({ ...cues.particle_effects, ...cues.sound_effects }).length)) return undefined
  const { loop, animation_length: long, anim_time_update: clock } = animation
  let time
  try {
    time = clock === undefined ? undefined : written(String(clock), variables, 0)
  } catch {
    // (Then it goes by as time does.)
  }
  return { loop, animation_length: long ?? length, anim_time_update: typeof time === 'string' ? time : undefined, bones: moved, ...cues }
}

const list = value => (value === undefined || value === null ? [] : Array.isArray(value) ? value : [value])

/**
 * What an animation gives off, by Flint's names. `named`: what the mob's look calls its particles and its sounds, as
 * `{ particles, sounds }`, functions that are undefined for what nobody knows.
 */
export function cuesOf({ particle_effects: particles = {}, sound_effects: sounds = {} }, bones, variables, named) {
  const points = new Set(bones.flatMap(bone => [bone.name, ...Object.keys(bone.locators ?? {})]).map(name => name.toLowerCase()))
  const told = script => String(script ?? '').split(';').flatMap(one => {
    const [, name, formula] = /^\s*(?:variable|v)\.([\w.]+)\s*=(?!=)([^]*)$/i.exec(one) ?? []
    try {
      return name ? [`variable.${name} = ${written(formula, variables, 0)}`] : []
    } catch {
      return []
    }
  }).slice(0, 16).join('; ')
  const of = (all, name) => Object.fromEntries(Object.entries(all).flatMap(([time, some]) => {
    const good = list(some).flatMap(one => {
      const effect = name(typeof one === 'string' ? one : one?.effect)
      if (!effect) return []
      const script = told(one.pre_effect_script)
      return [{ effect, ...(points.has(String(one.locator).toLowerCase()) && { locator: one.locator }), ...(script && { pre_effect_script: script }) }]
    })
    return good.length ? [[time, good]] : []
  }))
  return { particle_effects: of(particles, named.particles), sound_effects: of(sounds, named.sounds) }
}

/** How long one takes that says nothing of it, by what it is for. */
export const usualLength = { attack: blow, hurt: 0.5, death: 1 }
