// How a mob of an add-on looks when it has just come: which of its shapes and pictures it has, and which parts of it are
// seen. The add-on's render controllers say it in formulas; they are asked once, for a grown mob that stands still.
import { holds, molang } from './molang.js'

const list = value => (value === undefined || value === null ? [] : Array.isArray(value) ? value : [value])
const lower = all => new Map(Object.entries(all ?? {}).map(([name, value]) => [name.toLowerCase(), value]))

export class Look {
  /**
   * `about`: the description in the mob's entity file. `controllers`: all render controllers there are, by their names.
   * `components`: what the mob is made of. `properties`: its own, as its behaviour file has them.
   */
  constructor(about, controllers, components, properties) {
    const value = (name, key = 'value') => components[`minecraft:${name}`]?.[key]
    this.about = about
    this.properties = properties ?? {}
    this.variables = new Map()
    this.known = {
      variant: value('variant'), mark_variant: value('mark_variant'), skin_id: value('skin_id'), model_scale: 1, is_alive: 1, is_on_ground: 1, is_on_screen: 1,
      is_tamed: +('minecraft:is_tamed' in components), is_saddled: +('minecraft:is_saddled' in components), is_chested: +('minecraft:is_chested' in components),
      is_sheared: +('minecraft:is_sheared' in components), is_baby: 0,
    }
    this.ask = this.ask.bind(this)
    const { initialize, pre_animation: before } = about.scripts ?? {}
    for (const text of [...list(initialize), ...list(before)]) for (const one of String(text).split(';')) this.sets(one)
    const [name] = list(about.render_controllers)
      .flatMap(one => (typeof one === 'string' ? [[one, 'true']] : Object.entries(one ?? {})))
      .filter(([, when]) => this.is(when))
      .map(([name]) => name)
    this.controller = controllers.get(name) ?? {}
    this.arrays = lower(Object.assign({}, ...Object.values(this.controller.arrays ?? {})))
  }

  /** `variable.angry = query.is_angry` */
  sets(text) {
    const [, space, name, formula] = /^\s*(variable|v|temp|t)\.(\w+)\s*=(?!=)([^]*)$/i.exec(text) ?? []
    if (!name) return
    try {
      this.variables.set(`${space[0].toLowerCase() === 'v' ? 'variable' : 'temp'}.${name.toLowerCase()}`, molang(formula, this.ask))
    } catch {
      // (More than a formula: it stays 0.)
    }
  }

  ask(name, given) {
    if (/^(variable|temp)\./.test(name)) return this.variables.get(name)
    if (name === 'property') return this.property(given[0])
    if (name === 'has_property') return given[0] in this.properties
    if (name.startsWith('array.')) {
      const all = list(this.arrays.get(name))
      return all.length ? this.which(all[Math.max(0, Math.floor(Number(given[0]) || 0)) % all.length]) : undefined
    }
    // (One of its shapes, pictures or materials is its own name, for `one`.)
    return /^(geometry|texture|material)\./.test(name) ? name : this.known[name]
  }

  property(name) {
    const { default: usual, values, range } = this.properties[name] ?? {}
    if (usual === undefined) return values?.[0] ?? range?.[0]
    return typeof usual === 'string' && !values?.includes(usual) ? molang(usual, this.ask) : usual
  }

  which(formula) {
    try {
      return molang(formula, this.ask)
    } catch {
      return undefined
    }
  }

  is(formula) {
    try {
      return typeof formula === 'string' ? holds(formula, this.ask) : formula !== false && formula !== 0
    } catch {
      return true
    }
  }

  /** One of its shapes, pictures or materials: the one that a formula of the controller's names, or else the usual one. */
  one(kind, formula) {
    const all = this.about[{ texture: 'textures', material: 'materials' }[kind] ?? kind]
    const found = formula === undefined ? undefined : this.which(formula)
    const [, name] = typeof found === 'string' ? found.split(/\.(.*)/) : []
    return (name && lower(all).get(name)) ?? all?.default ?? Object.values(all ?? {})[0]
  }

  get shape() {
    return this.one('geometry', this.controller.geometry)
  }

  /** The files of its picture: the one it has now, and the usual one. */
  get pictures() {
    return [this.one('texture', list(this.controller.textures)[0]), this.one('texture')]
  }

  get material() {
    return this.one('material', Object.values(list(this.controller.materials)[0] ?? {})[0])
  }

  /** These bones without those that the controller hides (`{ "Bag*": false }`) and what hangs on them. */
  seen(bones) {
    const hidden = new Set()
    for (const [name, when] of list(this.controller.part_visibility).flatMap(Object.entries)) {
      const called = new RegExp(`^${name.replace(/[.+?^${}()|[\]\\]/g, '\\$&').replaceAll('*', '.*')}$`, 'i')
      const is = this.is(when)
      for (const bone of bones) if (called.test(bone.name)) hidden[is ? 'delete' : 'add'](bone.name)
    }
    const parents = new Map(bones.map(bone => [bone.name.toLowerCase(), bone]))
    const out = (bone, depth = 0) => hidden.has(bone.name) || (bone.parent !== undefined && depth < 64 && parents.has(String(bone.parent).toLowerCase()) && out(parents.get(String(bone.parent).toLowerCase()), depth + 1))
    // (A bone may also say of itself that it is never drawn: that is of its own boxes alone.)
    return bones.filter(bone => !out(bone)).map(({ neverRender: never, cubes, ...bone }) => (never ? bone : { ...bone, cubes }))
  }
}

/** All render controllers in the files of an add-on, and the game's, by their names. */
export function controllersOf(addon) {
  const own = new Map(addon.all(addon.resources, 'render_controllers').flatMap(([, file]) => Object.entries(file.render_controllers ?? {})))
  return { get: name => own.get(name) ?? addon.game.controller(name) }
}
