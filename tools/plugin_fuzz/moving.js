// Random shapes of mobs, movements and particle effects, as Blockbench and Snowstorm write them: JSON with
// formulas (Molang) in it.
const queries = ['anim_time', 'life_time', 'delta_time', 'modified_distance_moved', 'modified_move_speed', 'ground_speed', 'vertical_speed', 'target_x_rotation', 'target_y_rotation', 'health', 'max_health', 'is_on_ground', 'is_moving', 'is_in_water', 'is_on_fire', 'is_baby', 'has_rider', 'is_riding', 'is_alive']
const variables = ['particle_age', 'particle_lifetime', 'particle_random_1', 'particle_random_4', 'emitter_age', 'emitter_lifetime', 'emitter_random_2', 'many', 'own', 'curve']
const functions = { abs: 1, acos: 1, asin: 1, atan: 1, ceil: 1, clamp: 3, copy_sign: 2, cos: 1, exp: 1, floor: 1, hermite_blend: 1, inverse_lerp: 3, lerp: 3, lerprotate: 3, ln: 1, max: 2, min: 2, min_angle: 1, mod: 2, pow: 2, round: 1, sin: 1, sqrt: 1, trunc: 1, ease_in_sine: 3, ease_out_bounce: 3, ease_in_out_elastic: 3 }
/** What a mob or a player can play. */
export const moves = ['idle', 'walk', 'attack', 'hurt', 'death', 'spin', 'nod']

export function moving({ int, rnd, pick, chance }) {
  const number = () => pick([0, 1, -1, 0.5, 90, 1e9, 0.001, Math.round(rnd() * 3600 - 1800) / 10])
  /** A formula. `of`: what may be asked in it. */
  function formula(of, deep = 0) {
    if (deep > 4 || chance(0.35)) return chance(0.5) ? String(number()) : pick(of)
    const f = () => formula(of, deep + 1)
    return pick([
      () => `${f()} ${pick(['+', '-', '*', '/', '&&', '||', '<', '>', '<=', '>=', '==', '!='])} ${f()}`,
      () => `(${f()} ? ${f()} : ${f()})`,
      () => `${pick(['-', '!'])}(${f()})`,
      () => {
        const name = pick(Object.keys(functions))
        return `${pick(['math', 'Math'])}.${name}(${Array.from({ length: functions[name] }, f).join(', ')})`
      },
      () => (of.includes('variable.own') ? `(variable.${pick(['own', 'none'])} ?? ${f()})` : f()),
      () => (of.includes('variable.own') ? `math.random${pick(['', '_integer'])}(${f()}, ${f()})` : `(${f()})`),
      () => (chance(0.02) ? pick(['query.nothing', 'math.nothing(1)', '(', '1 +', '', 'variable.x = 1']) : f()),
    ])()
  }
  const asked = queries.map(q => pick(['query.', 'q.']) + q)
  const inMotion = () => (chance(0.6) ? number() : formula(asked))
  const three = make => (chance(0.1) ? make() : [make(), make(), make()])
  const at = () => [int(33) - 16, int(33), int(33) - 16]
  const time = seconds => (Math.round(rnd() * seconds * 20) / 20).toFixed(chance(0.8) ? 2 : 4)

  /** A geometry file, and what its bones and locators are called. */
  function geometry() {
    const names = []
    const spots = []
    const bones = Array.from({ length: 1 + int(8) }, (_, i) => {
      const name = pick([`bone${i}`, i ? `Bone ${i}` : 'head', i === 1 ? 'rightItem' : `arm_${i}`])
      const bone = { name, pivot: at(), ...(names.length && chance(0.6) && { parent: pick(names) }), ...(chance(0.3) && { rotation: [number() % 360, 0, 45] }), ...(chance(0.1) && { mirror: true }) }
      names.push(name)
      spots.push(name)
      if (chance(0.7)) {
        bone.cubes = Array.from({ length: 1 + int(3) }, () => {
          const uv = chance(0.7) ? [int(32), int(32)] : Object.fromEntries(['north', 'east', 'south', 'west', 'up', 'down'].filter(() => chance(0.8)).map(f => [f, { uv: [int(32), int(32)], uv_size: [int(33) - 16, int(33) - 16] }]))
          return { origin: at(), size: [int(12), int(12), int(12)], uv, ...(chance(0.2) && { inflate: rnd() - 0.3 }), ...(chance(0.2) && { pivot: at(), rotation: [0, pick([30, 45, 90]), 0] }), ...(chance(0.1) && { mirror: true }) }
        })
      }
      if (chance(0.4)) {
        bone.locators = { [`spot${i}`]: chance(0.7) ? at() : { offset: at(), rotation: [0, 90, 0] } }
        spots.push(`spot${i}`)
      }
      return bone
    })
    const text = JSON.stringify({ format_version: '1.12.0', 'minecraft:geometry': [{ description: { identifier: 'geometry.mess', texture_width: 64, texture_height: 64, visible_bounds_width: 3, visible_bounds_height: 3 }, bones }] })
    return { text, names, spots }
  }

  /** An animation file for these bones. `gives`: `{ particle, sound }`, names of what may come with it. */
  function animations(names, spots, gives, asks = inMotion) {
    const movement = () => {
      const seconds = pick([0.05, 0.5, 1, 2.5, 60])
      const channel = () => {
        if (chance(0.4)) return three(asks)
        const keys = Array.from({ length: 1 + int(5) }, () => time(seconds)).sort((a, b) => a - b)
        return Object.fromEntries(keys.map(key => [key, pick([() => three(asks), () => ({ post: three(asks), ...(chance(0.5) && { pre: three(asks) }), ...(chance(0.4) && { lerp_mode: 'catmullrom' }) })])()]))
      }
      const some = (often, make) => (chance(often) ? Object.fromEntries(Array.from({ length: 1 + int(3) }, () => [time(seconds), chance(0.3) ? [make(), make()] : make()])) : undefined)
      const spot = () => (chance(0.02) ? 'nowhere' : pick(spots))
      const script = () => (chance(0.5) ? { pre_effect_script: `variable.${pick(['count', 'spread', 'speed', 'volume', 'pitch', 'many'])} = ${formula(asked, 2)};` } : {})
      return {
        ...(chance(0.8) && { loop: pick([true, true, false, 'hold_on_last_frame']) }),
        ...(chance(0.8) && { animation_length: seconds }),
        ...(chance(0.1) && asks === inMotion && { anim_time_update: formula(asked, 3) }),
        bones: Object.fromEntries(names.filter(() => chance(0.7)).map(name => [name, Object.fromEntries(['rotation', 'position', 'scale'].filter(() => chance(0.6)).map(c => [c, channel()]))])),
        particle_effects: some(0.5, () => ({ effect: gives.particle(), ...(chance(0.7) && { locator: spot() }), ...script() })),
        sound_effects: some(0.4, () => ({ effect: gives.sound(), ...(chance(0.3) && { locator: spot() }), ...script() })),
      }
    }
    return JSON.stringify({ format_version: '1.8.0', animations: Object.fromEntries(moves.filter(() => chance(0.7)).map(name => [`animation.mess.${name}`, movement()])) })
  }

  /** A particle effect, as Snowstorm saves it. */
  function particles() {
    const own = variables.map(v => `variable.${v}`)
    const f = () => (chance(0.4) ? Math.abs(number()) % 20 : formula(own))
    const small = () => (chance(0.7) ? rnd() * 3 : f())
    const colour = () => (chance(0.5) ? '#' + Array.from({ length: pick([6, 8]) }, () => pick([...'0123456789ABCDEF'])).join('') : [small(), small(), small(), small()])
    const shapes = {
      point: () => ({ offset: three(small) }),
      sphere: () => ({ radius: small(), surface_only: chance(0.5) }),
      box: () => ({ half_dimensions: [small(), small(), small()] }),
      disc: () => ({ radius: small(), plane_normal: pick(['x', 'y', 'z', [small(), small(), small()]]) }),
      custom: () => ({ offset: [small(), small(), small()] }),
      entity_aabb: () => ({}),
    }
    const shape = pick(Object.keys(shapes))
    const about = {
      'minecraft:emitter_initialization': { creation_expression: 'variable.own = 1;', per_update_expression: `variable.own = ${formula(own, 2)};` },
      ...pick([
        () => ({ 'minecraft:emitter_rate_instant': { num_particles: f() } }),
        () => ({ 'minecraft:emitter_rate_steady': { spawn_rate: f(), max_particles: f() } }),
      ])(),
      ...pick([
        () => ({ 'minecraft:emitter_lifetime_once': { active_time: small() } }),
        () => ({ 'minecraft:emitter_lifetime_looping': { active_time: small(), sleep_time: small() } }),
        () => ({ 'minecraft:emitter_lifetime_expression': { activation_expression: f(), expiration_expression: f() } }),
      ])(),
      [`minecraft:emitter_shape_${shape}`]: { ...shapes[shape](), direction: pick(['outwards', 'inwards', [small(), small(), small()]]) },
      'minecraft:particle_lifetime_expression': pick([() => ({ max_lifetime: small() }), () => ({ expiration_expression: formula(own) })])(),
      'minecraft:particle_initial_speed': f(),
      'minecraft:particle_initial_spin': { rotation: f(), rotation_rate: f() },
      ...pick([
        () => ({ 'minecraft:particle_motion_dynamic': { linear_acceleration: [f(), f(), f()], linear_drag_coefficient: small(), rotation_acceleration: f() } }),
        () => ({ 'minecraft:particle_motion_parametric': { relative_position: [f(), f(), f()], rotation: f() } }),
        () => ({}),
      ])(),
      'minecraft:particle_appearance_billboard': {
        size: [small(), small()],
        facing_camera_mode: pick(['rotate_xyz', 'rotate_y', 'lookat_xyz', 'direction_y', 'emitter_transform_xy']),
        uv: { texture_width: 16, texture_height: 16, ...pick([() => ({ uv: [0, 0], uv_size: [16, 16] }), () => ({ uv: [f(), f()], uv_size: [4, 4] }), () => ({ flipbook: { base_UV: [0, 0], size_UV: [4, 4], step_UV: [4, 0], frames_per_second: int(20), max_frame: small(), stretch_to_lifetime: chance(0.5), loop: chance(0.5) } })])() },
      },
      'minecraft:particle_appearance_lighting': {},
      'minecraft:particle_appearance_tinting': { color: chance(0.5) ? colour() : { interpolant: f(), gradient: chance(0.5) ? { '0.0': colour(), 0.5: colour(), '1.0': colour() } : [colour(), colour()] } },
    }
    const components = Object.fromEntries(Object.entries(about).filter(() => chance(0.92)))
    const type = pick(['linear', 'bezier', 'catmull_rom', 'bezier_chain'])
    const nodes = type === 'bezier_chain' ? { '0.0': { value: number(), slope: number() }, 0.5: { left_value: 1, right_value: number(), slope: 1 }, '1.0': { value: 0, slope: 0 } } : [number(), number(), number(), number()]
    const curve = { type, nodes, input: f(), horizontal_range: f() }
    return JSON.stringify({ format_version: '1.10.0', particle_effect: { description: { identifier: 'mess:q', basic_render_parameters: { material: pick(['particles_alpha', 'particles_blend', 'particles_add']), texture: 'textures/particle/q' } }, curves: { 'variable.curve': curve }, components } })
  }
  return { geometry, animations, particles, number }
}
