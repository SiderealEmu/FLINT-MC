// Bedrock check of projectiles against a survival-mode Flint: a fully drawn bow shoots a
// minecraft:arrow actor flagged critical (Geyser's mapping) with the bow sound, it moves
// every tick on the way (Bedrock clients don't fly projectiles themselves), sticks in a
// wall with the hit sound and stops being critical, walking up picks it up (TakeItemActor),
// a snowball is drawn at half size with the throw sound, and an ender pearl starts the
// client's cooldown and takes the thrower to the wall for 5 damage, and a crossbow loads
// (its sounds, chargedItem in its NBT) and fires a critical arrow when used again, and a
// lingering potion leaves a minecraft:area_effect_cloud (Geyser's metadata: radius, colour,
// mob_spell particles, the client's own timer off) that shrinks as it gives its effect, and
// a wind charge (minecraft:wind_charge_projectile) bursts on the wall with the wind
// explosion particles and the wind_charge.burst sound, and an arrow swings a bell (its
// Bell block actor ringing, as Geyser sends it), and a powered dispenser shoots an arrow
// (level event SoundLaunch) and a fire charge as a small fireball (SoundBlazeFireball)
// that lights the wall it hits, and hitting a fireball sends it back the way the player
// looks (SetActorMotion), into the wall where it explodes, and sneaking with a shield
// raises it (as Geyser does), so a dispenser's arrow only makes the item.shield.block sound,
// while standing up lowers it and the next arrow hurts, and a summoned lightning bolt is a
// minecraft:lightning_bolt actor with its thunder and impact sounds that lights the block it
// strikes and goes away, and a powered dispenser shoots a minecraft:fireworks_rocket actor
// carrying its Fireworks (metadata 16) that launches and bursts (actor event
// firework_particles, the large.blast and twinkle sounds), and with an elytra on,
// start_gliding in the air sets the player's gliding flag, a rocket used while gliding
// pushes the player (set_entity_motion), and landing clears the flag, and a fishing rod
// casts a minecraft:fishing_hook actor naming its owner (owner_eid, for the line) with the
// throw sound into a pond, where a fish bites (the splash sound, the wake particles) and
// reeling in takes the hook away and lands the catch (an item actor and an orb), and a hook
// cast at a cow catches on it (target_eid).
// The server must read console commands from a file: node bproj.js <port> <console file>
// appends "op BedProj" to it.
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

let tick = 0n
let sneak = false, air = false, glide = false
function inputFlags() {
  const f = air ? [] : ['vertical_collision']
  if (sneak) f.push('sneaking')
  if (glide) { f.push('start_gliding'); glide = false }
  return f
}
function input(c, eye, rot) {
  c.queue('player_auth_input', {
    pitch: rot.pitch, yaw: rot.yaw, position: eye, move_vector: { x: 0, z: 0 }, head_yaw: rot.yaw,
    input_data: inputFlags(), input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: rot.pitch, z: rot.yaw }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  })
}

async function main() {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedProj', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => console.log('ERR', e && e.message))
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  const spawn = start.player_position
  const me = start.runtime_entity_id
  let eye = { x: spawn.x, y: spawn.y, z: spawn.z }
  const rot = { yaw: 0, pitch: 0 }
  const timer = setInterval(() => input(c, eye, rot), 50)
  fs.appendFileSync(consoleFile, 'op BedProj\n')
  await sleep(3500)   // the op, and spawn protection
  const run = async (cmd, ms) => {
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms || 300)
  }
  const feetY = Math.round(spawn.y - 1.62)
  const X = Math.floor(spawn.x) + 20, Z = Math.floor(spawn.z), y = feetY
  const at = (dx, dy, dz) => `${X + dx} ${y + dy} ${Z + dz}`
  const mark = () => Object.fromEntries(Object.entries(c.got).map(([k, v]) => [k, v.length]))
  const since = (m, n) => (c.got[n] || []).slice(m[n] || 0)
  const healths = m => since(m, 'update_attributes').filter(p => String(p.runtime_entity_id) === String(me)).flatMap(p => p.attributes.filter(a => a.name === 'minecraft:health').map(a => a.current))
  const sounds = m => since(m, 'level_sound_event').map(p => String(p.sound_id))
  const use = (slot) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_air', trigger_type: 'player_input', block_position: { x: 0, y: 0, z: 0 }, face: 255, hotbar_slot: slot, hand: 'main_hand',
      held_item: { network_id: 0 }, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  const release = (slot) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_release', actions: [],
    transaction_data: { action_type: 'release', hotbar_slot: slot, held_item: { network_id: 0 }, head_pos: eye, hand: 'main_hand' } } })
  const walk = async (tx, tz) => {
    while (Math.abs(eye.x - tx) > 0.01 || Math.abs(eye.z - tz) > 0.01) {
      eye = { x: eye.x + Math.max(-0.8, Math.min(0.8, tx - eye.x)), y: eye.y, z: eye.z + Math.max(-0.8, Math.min(0.8, tz - eye.z)) }
      await sleep(60)
    }
  }
  const flag = (p, name) => {
    const f = p && p.metadata && p.metadata.find(x => x.key === 'flags')
    return !!(f && f.value && f.value[name])
  }

  await run('gamerule natural_health_regeneration false')
  await run('difficulty normal')
  await run(`fill ${at(-4, 0, -2)} ${at(4, 5, 16)} air`)
  await run(`fill ${at(-3, 0, 12)} ${at(3, 4, 12)} stone`)
  await run('clear BedProj')
  await run('give BedProj bow')
  await run('give BedProj arrow 3', 400)
  eye = { x: X + 0.5, y: y + 1.62, z: Z + 0.5 }
  await sleep(600)

  // ---- a full draw: a critical arrow into the wall ----
  let m = mark()
  use(0)
  await sleep(1300)
  release(0)
  await sleep(500)
  const arrows = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:arrow')
  check('the bow shoots a minecraft:arrow actor', arrows.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  const a = arrows[0]
  check('flagged critical', flag(a, 'critical'), short(a && a.metadata))
  check('with the bow sound', sounds(m).includes('bow'), short(sounds(m)))
  if (a) {
    const id = String(a.runtime_id)
    const moves = since(m, 'move_entity').filter(p => String(p.runtime_entity_id) === id)
    check('it moves every tick on the way', moves.length >= 3 && moves.some(p => p.position.z > Z + 5 && p.position.z < Z + 12), short(moves.map(p => p.position.z)))
    await sleep(600)
    check('it hits the wall with the hit sound', sounds(m).includes('bow.hit'), short(sounds(m)))
    const data = since(m, 'set_entity_data').filter(p => String(p.runtime_entity_id) === id)
    check('and stops being critical', data.length && !flag(data[data.length - 1], 'critical'), short(data.map(p => flag(p, 'critical'))))
    // ---- walking up picks it up ----
    const m2 = mark()
    await walk(X + 0.5, Z + 10.5)
    await sleep(700)
    const taken = since(m2, 'take_item_entity').filter(p => String(p.runtime_entity_id) === id)
    check('walking up picks it up (TakeItemActor)', taken.length === 1 && String(taken[0].target) === String(me), short(since(m2, 'take_item_entity')))
    const gone = since(m2, 'remove_entity').map(p => String(p.entity_id_self))
    check('and the actor goes', gone.includes(String(a.unique_id)), short(gone))
    await walk(X + 0.5, Z + 0.5)
    await sleep(300)
  }

  // ---- snowballs ----
  await run('give BedProj snowball 4', 400)
  m = mark()
  rot.pitch = -20
  await sleep(150)
  use(2)
  await sleep(500)
  const balls = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:snowball')
  check('a snowball actor', balls.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  const scale = balls[0] && balls[0].metadata.find(x => x.key === 'scale')
  check('drawn at half size', scale && Math.abs(scale.value - 0.5) < 1e-6, short(balls[0] && balls[0].metadata))
  check('with the throw sound', sounds(m).includes('throw'), short(sounds(m)))
  await sleep(2500)
  const gone = since(m, 'remove_entity').map(p => String(p.entity_id_self))
  check('it breaks', balls[0] && gone.includes(String(balls[0].unique_id)), short(gone))

  // ---- ender pearls ----
  await run('give BedProj ender_pearl 2', 400)
  rot.pitch = 0
  await sleep(200)
  m = mark()
  const hp0 = 20
  use(3)
  await sleep(100)
  use(3)
  await sleep(1500)
  const pearls = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:ender_pearl')
  check('one pearl, the second blocked by the cooldown', pearls.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  const cd = since(m, 'client_start_item_cooldown')
  check('the client is told the cooldown', cd.some(p => p.category === 'ender_pearl' && p.duration === 20), short(cd))
  const tp = since(m, 'move_player').filter(p => String(p.runtime_id) === String(me))
  check('teleported to the wall', tp.some(p => p.position.z > Z + 9 && p.position.z < Z + 12), short(tp.map(p => p.position)))
  const t = tp.find(p => p.position.z > Z + 9)
  if (t) eye = { x: t.position.x, y: t.position.y, z: Math.min(t.position.z, Z + 11.6) }
  await sleep(500)
  const hp = healths(m)
  check('for 5 damage', hp.length && Math.min(...hp) === hp0 - 5, short(hp))

  // ---- crossbows: load for 1.25 s, then fire ----
  await run('give BedProj crossbow', 400)
  rot.yaw = 180
  await sleep(200)
  m = mark()
  use(4)
  await sleep(1600)
  release(4)
  await sleep(300)
  check('the crossbow loading sounds', ['crossbow.loading.start', 'crossbow.loading.middle', 'crossbow.loading.end'].every(n => sounds(m).includes(n)), short(sounds(m)))
  const slots = since(m, 'inventory_slot').concat(since(m, 'inventory_content'))
  check('the loaded crossbow carries chargedItem', /chargedItem/.test(short(slots).concat(JSON.stringify(slots, (k, x) => typeof x === 'bigint' ? x.toString() : x))), short(slots).slice(0, 200))
  check('nothing fired while loading', !since(m, 'add_entity').some(p => p.entity_type === 'minecraft:arrow'), short(since(m, 'add_entity').map(p => p.entity_type)))
  m = mark()
  use(4)
  await sleep(500)
  const bolts = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:arrow')
  check('using it again fires a critical arrow', bolts.length === 1 && flag(bolts[0], 'critical'), short(bolts.map(p => p.metadata)))
  check('with the crossbow sound', sounds(m).includes('crossbow.shoot'), short(sounds(m)))

  // ---- lingering potions ----
  await run('give BedProj lingering_potion[potion_contents={potion:"minecraft:regeneration"}]', 400)
  // Back on the ground: the pearl left the bot where it hit the wall (a client would fall).
  eye = { x: eye.x, y: spawn.y, z: eye.z }
  rot.pitch = 90
  await sleep(300)
  m = mark()
  use(5)
  await sleep(2000)
  rot.pitch = 0
  const clouds = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:area_effect_cloud')
  check('a lingering potion leaves an area effect cloud', clouds.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  const md = (p, k) => { const e = p && p.metadata && p.metadata.find(x => x.key === k); return e && e.value }
  if (clouds.length) {
    const cl = clouds[0]
    check('radius 3, 6 wide, particles of an effect in the potion colour', md(cl, 'area_effect_cloud_radius') === 3 && md(cl, 'boundingbox_width') === 6 &&
      md(cl, 'area_effect_cloud_particle_id') === 35 && md(cl, 'potion_color') === (0xFFCD5CAB | 0), short(cl.metadata))
    check('the client timer is off', md(cl, 'area_effect_cloud_duration') === 2147483647, short(cl.metadata))
    const upd = since(m, 'set_entity_data').filter(p => String(p.runtime_entity_id) === String(cl.runtime_id)).map(p => md(p, 'area_effect_cloud_radius'))
    check('it shrinks as it gives its effect', upd.length && upd[upd.length - 1] < 2.5, short(upd.slice(-3)))
  }
  const eff = since(m, 'mob_effect').filter(p => String(p.runtime_entity_id) === String(me))
  check('regeneration for the thrower', eff.some(p => p.duration === 225), short(eff))

  // ---- wind charges ----
  await run('give BedProj wind_charge 2', 400)   // into the slot the potion left
  rot.yaw = 0
  await walk(eye.x, Z + 7.5)
  await sleep(300)
  m = mark()
  use(5)
  await sleep(800)
  const winds = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:wind_charge_projectile')
  check('a wind charge is thrown', winds.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  check('with its cooldown', since(m, 'client_start_item_cooldown').some(p => p.category === 'wind_charge' && p.duration === 10), short(since(m, 'client_start_item_cooldown')))
  check('it bursts with the wind_charge.burst sound', sounds(m).includes('wind_charge.burst'), short(sounds(m)))
  const parts = since(m, 'spawn_particle_effect').map(p => p.particle_name)
  check('and the wind explosion particles', parts.includes('minecraft:wind_explosion_emitter'), short(parts))

  // ---- an arrow rings a bell ----
  await run(`setblock ${at(0, 2, 10)} stone`)
  await run(`setblock ${at(0, 1, 10)} bell[attachment=ceiling,facing=north]`, 400)
  await run('give BedProj arrow 2', 400)
  await walk(X + 0.5, Z + 7.5)
  rot.yaw = 0; rot.pitch = 0
  await sleep(300)
  m = mark()
  use(0)
  await sleep(1300)
  release(0)
  await sleep(700)
  const nbtv = (p, k) => { const v = p && p.nbt && p.nbt.value && p.nbt.value[k]; return v && v.value }
  const bells = since(m, 'block_entity_data').filter(p => p.position.x === X && p.position.y === y + 1 && p.position.z === Z + 10)
  check('an arrow swings the bell (a ringing Bell block actor, from the north)', bells.some(p => nbtv(p, 'id') === 'Bell' && nbtv(p, 'Ringing') === 1 && nbtv(p, 'Direction') === 2), short(bells))
  check('with the bell sound', sounds(m).includes('block.bell.hit'), short(sounds(m)))

  // ---- a powered dispenser shoots an arrow ----
  await run(`setblock ${at(-2, 0, 6)} dispenser[facing=west]{Items:[{Slot:0b,id:"minecraft:arrow",count:2}]}`, 400)
  m = mark()
  await run(`setblock ${at(-2, 1, 6)} redstone_block`, 700)
  const shots = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:arrow')
  check('a powered dispenser shoots an arrow', shots.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  const lev = since(m, 'level_event').map(p => p.event)
  check('with the launch level event (1002, bedrock-protocol calls it sound_shoot)', lev.some(e => e === 'sound_shoot' || e === 1002), short(lev))

  // ---- a fire charge from a dispenser: a small fireball that lights the wall's face ----
  await run(`setblock ${at(2, 0, 8)} dispenser[facing=south]{Items:[{Slot:0b,id:"minecraft:fire_charge",count:1}]}`, 400)
  m = mark()
  await run(`setblock ${at(2, 1, 8)} redstone_block`, 1500)
  const smalls = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:small_fireball')
  check('a dispensed fire charge flies as a minecraft:small_fireball actor', smalls.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  const lev2 = since(m, 'level_event').map(p => p.event)
  check('with the blaze fireball level event (1009)', lev2.some(e => e === 1009 || String(e).toLowerCase().includes('blaze')), short(lev2))
  const lit = since(m, 'update_block').filter(p => p.position.x === X + 2 && p.position.y === y && p.position.z === Z + 11)
  check('it lit the space in front of the wall', lit.length > 0, short(lit))

  // ---- hitting a fireball sends it back the way the player looks ----
  await walk(X - 1.5, Z + 5.5)
  rot.yaw = 0; rot.pitch = 0
  await sleep(300)
  m = mark()
  await run(`summon fireball ${X - 1.5} ${y + 1} ${Z + 7.5} {Motion:[0.0d,0.0d,0.0d],acceleration_power:0.0d}`, 600)
  const fbs = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:fireball')
  check('a minecraft:fireball actor', fbs.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  if (fbs.length) {
    const rid = BigInt(fbs[0].runtime_id)
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
      transaction_data: { entity_runtime_id: rid, action_type: 'attack', hotbar_slot: 0, hand: 'main_hand',
        held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 } } } })
    await sleep(1500)
    const motion = since(m, 'set_entity_motion').filter(p => String(p.runtime_entity_id) === String(rid))
    check('hitting it sends it back the way the player looks (set_entity_motion south)', motion.some(p => p.velocity.z > 0.9), short(motion))
    check('it explodes on the wall', sounds(m).includes('explode'), short(sounds(m)))
    const gone = since(m, 'remove_entity').map(p => String(p.entity_id_self))
    check('and is gone', gone.includes(String(rid)), short(gone))
  }

  // ---- sneaking raises a shield: a dispenser's arrow is blocked; standing, the next one hurts ----
  await run('clear BedProj')
  await run('give BedProj shield', 400)
  await run(`setblock ${at(3, 0, 2)} dispenser[facing=west]{Items:[{Slot:0b,id:"minecraft:arrow",count:2}]}`, 400)
  await walk(X + 0.5, Z + 2.5)
  rot.yaw = -90; rot.pitch = 0
  await sleep(300)
  sneak = true
  await sleep(600)   // past the shield's quarter second delay
  m = mark()
  await run(`setblock ${at(3, 1, 2)} redstone_block`, 800)
  check('a shield raised by sneaking blocks the arrow (item.shield.block)', sounds(m).includes('item.shield.block'), short(sounds(m)))
  check('and the player takes no damage', healths(m).length === 0, short(healths(m)))
  sneak = false
  await sleep(1300)  // lowered, and past the blocked hit's invulnerability
  await run(`setblock ${at(3, 1, 2)} air`, 300)
  m = mark()
  await run(`setblock ${at(3, 1, 2)} redstone_block`, 800)
  const hp2 = healths(m)
  check('standing up lowers it: the next arrow hurts', hp2.length > 0 && !sounds(m).includes('item.shield.block'), short([hp2, sounds(m)]))

  // ---- a summoned lightning bolt: the actor, its thunder and impact, fire where it struck ----
  m = mark()
  await run(`summon lightning_bolt ${at(-3, 0, 3)}`, 1500)
  const strikes = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:lightning_bolt')
  check('a summoned bolt is a minecraft:lightning_bolt actor', strikes.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  check('with the thunder and impact sounds (thunder, explode)', sounds(m).includes('thunder') && sounds(m).includes('explode'), short(sounds(m)))
  const fireAt = since(m, 'update_block').filter(p => p.position.x === X - 3 && p.position.y === y && p.position.z === Z + 3)
  check('it lit the block it struck', fireAt.length > 0, short(fireAt))
  if (strikes.length) {
    const gone = since(m, 'remove_entity').map(p => String(p.entity_id_self))
    check('and is gone after its flashes', gone.includes(String(strikes[0].unique_id)) || gone.includes(String(strikes[0].runtime_id)), short(gone))
  }

  // ---- a dispenser's firework rocket: the actor and its Fireworks, the launch, the burst ----
  const fw = '{Slot:0b,id:"minecraft:firework_rocket",count:1,components:{"minecraft:fireworks":{flight_duration:0b,explosions:[{shape:"large_ball",colors:[I;11743532],has_twinkle:1b}]}}}'
  await run(`setblock ${at(-3, 0, 9)} dispenser[facing=up]{Items:[${fw}]}`, 400)
  m = mark()
  await run(`setblock ${at(-4, 0, 9)} redstone_block`, 2200)
  const fws = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:fireworks_rocket')
  check('a dispenser shoots a minecraft:fireworks_rocket actor', fws.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  const shown = fws.length && fws[0].metadata.find(x => x.key === 'minecart_display_block' || x.key === 16)
  check('carrying its Fireworks (metadata 16)', shown && JSON.stringify(shown.value).includes('Explosions'), short(shown))
  check('with the launch sound', sounds(m).includes('launch'), short(sounds(m)))
  if (fws.length) {
    const rid = String(fws[0].runtime_id)
    const ev = since(m, 'entity_event').filter(p => String(p.runtime_entity_id) === rid).map(p => p.event_id)
    check('it bursts (actor event firework_particles)', ev.includes('firework_particles'), short(ev))
    check('with the large blast and twinkle sounds', sounds(m).includes('large.blast') && sounds(m).includes('twinkle'), short(sounds(m)))
  }

  // ---- gliding: start_gliding in the air, a rocket's push, landing ----
  await run('clear BedProj')
  await run('item replace entity BedProj armor.chest with elytra')
  await run('give BedProj firework_rocket 2', 400)
  const own = mm => since(mm, 'set_entity_data').filter(p => String(p.runtime_entity_id) === String(me))
  air = true
  eye = { x: eye.x, y: y + 6 + 1.62, z: eye.z }
  await sleep(400)
  m = mark()
  glide = true
  await sleep(500)
  check('start_gliding with an elytra sets the gliding flag', own(m).some(p => flag(p, 'gliding')), short(own(m).map(p => flag(p, 'gliding'))))
  m = mark()
  use(0)
  await sleep(500)
  check('a rocket used while gliding goes off', since(m, 'add_entity').some(p => p.entity_type === 'minecraft:fireworks_rocket'), short(since(m, 'add_entity').map(p => p.entity_type)))
  const push = since(m, 'set_entity_motion').filter(p => String(p.runtime_entity_id) === String(me))
  check('and pushes the glider (set_entity_motion)', push.length > 0, short(push))
  m = mark()
  air = false
  eye = { x: eye.x, y: y + 1.62, z: eye.z }
  await sleep(500)
  const after = own(m)
  check('landing ends the glide', after.length && !flag(after[after.length - 1], 'gliding'), short(after.map(p => flag(p, 'gliding'))))

  // ---- fishing: a hook bobs in a pond, a fish bites, reeling in lands the catch ----
  await run('clear BedProj')
  await run(`fill ${at(-3, -3, 3)} ${at(3, -1, 9)} water`, 400)
  await run('give BedProj fishing_rod[enchantments={lure:5}]', 400)
  await walk(X + 0.5, Z + 0.5)
  rot.yaw = 0; rot.pitch = 0
  await sleep(300)
  m = mark()
  use(0)
  await sleep(600)
  const hooks = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:fishing_hook')
  check('a fishing rod casts a minecraft:fishing_hook actor', hooks.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  check('naming its owner (owner_eid), for the line', hooks.length && String(md(hooks[0], 'owner_eid')) === String(me), short(hooks[0] && hooks[0].metadata))
  check('with the throw sound', sounds(m).includes('throw'), short(sounds(m)))
  if (hooks.length) {
    const hid = String(hooks[0].runtime_id)
    for (let i = 0; i < 150 && !sounds(m).includes('splash'); i++) await sleep(100)
    check('a fish bites with a splash', sounds(m).includes('splash'), short(sounds(m)))
    const parts = since(m, 'spawn_particle_effect').map(p => p.particle_name)
    check('after its wake (water_wake_particle)', parts.includes('minecraft:water_wake_particle'), short(parts.slice(0, 10)))
    const m2 = mark()
    use(0)
    await sleep(600)
    const gone = since(m2, 'remove_entity').map(p => String(p.entity_id_self))
    check('reeling in takes the hook away', gone.includes(hid) || gone.includes(String(hooks[0].unique_id)), short(gone))
    check('and lands the catch (an item actor)', since(m2, 'add_item_entity').length >= 1, short(since(m2, 'add_item_entity').length))
    check('with an orb', since(m2, 'add_entity').some(p => p.entity_type === 'minecraft:xp_orb'), short(since(m2, 'add_entity').map(p => p.entity_type)))
  }

  // ---- a hook cast at a cow catches on it ----
  m = mark()
  await run(`summon cow ${at(0, 0, -4)} {NoAI:1b}`, 500)
  const cows = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:cow')
  rot.yaw = 180; rot.pitch = 10
  await sleep(300)
  use(0)
  await sleep(900)
  const hooks2 = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:fishing_hook')
  check('a cow and a hook', cows.length === 1 && hooks2.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  if (cows.length && hooks2.length) {
    const hid = String(hooks2[0].runtime_id)
    const targets = since(m, 'set_entity_data').filter(p => String(p.runtime_entity_id) === hid).map(p => md(p, 'target_eid')).filter(v => v !== undefined)
    check('it catches on the cow (target_eid)', targets.some(v => String(v) === String(cows[0].runtime_id)), short(targets))
    use(0)
    await sleep(300)
  }

  // ---- llama spit flies and is gone where it lands; a shulker bullet breaks when hit ----
  m = mark()
  await run(`summon llama_spit ${X + 3.5} ${y + 3} ${Z + 0.5} {Motion:[0.5d,0.0d,0.0d]}`, 1500)
  const spits = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:llama_spit')
  check('llama spit flies as a minecraft:llama_spit actor', spits.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  if (spits.length) {
    const gone = since(m, 'remove_entity').map(p => String(p.entity_id_self))
    check('the spit is gone once it lands', gone.includes(String(spits[0].runtime_id)) || gone.includes(String(spits[0].unique_id)), short(gone))
  }
  m = mark()
  await run(`summon shulker_bullet ${X + 0.5} ${y + 1} ${Z + 2.5} {NoGravity:1b}`, 500)
  const bullets = since(m, 'add_entity').filter(p => p.entity_type === 'minecraft:shulker_bullet')
  check('a minecraft:shulker_bullet actor', bullets.length === 1, short(since(m, 'add_entity').map(p => p.entity_type)))
  if (bullets.length) {
    const rid = BigInt(bullets[0].runtime_id)
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
      transaction_data: { entity_runtime_id: rid, action_type: 'attack', hotbar_slot: 0, hand: 'main_hand',
        held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 } } } })
    await sleep(500)
    const gone = since(m, 'remove_entity').map(p => String(p.entity_id_self))
    check('hitting a shulker bullet breaks it', gone.includes(String(rid)) || gone.includes(String(bullets[0].unique_id)), short(gone))
    check('with the bullet hit sound', sounds(m).includes('bullet.hit'), short(sounds(m)))
  }

  // ---- the twelfth eye of ender in a ring of end portal frames opens the portal ----
  {
    const ring = []
    for (let i = 0; i < 3; i++) ring.push([4 + i, -5, 'south'], [4 + i, -1, 'north'], [3, -4 + i, 'east'], [7, -4 + i, 'west'])
    for (const [dx, dz, facing] of ring) await run(`setblock ${at(dx, 0, dz)} end_portal_frame[facing=${facing},eye=${!(dx === 5 && dz === -1)}]`, 100)
    await run('clear BedProj')   // the fishing catch took slot 1
    await run('give BedProj ender_eye 2', 400)
    await walk(X + 5.5, Z + 1.5)
    m = mark()
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
      transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: X + 5, y, z: Z - 1 }, face: 1, hotbar_slot: 0, hand: 'main_hand',
        held_item: { network_id: 0 }, player_pos: eye, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
    await sleep(700)
    const ups = since(m, 'update_block')
    const upAt = (dx, dz) => ups.filter(p => p.position.x === X + dx && p.position.y === y && p.position.z === Z + dz).map(p => p.block_runtime_id)
    check('an eye of ender goes into the frame (update_block)', upAt(5, -1).length > 0, short(ups.map(p => p.position)))
    check('with the fill sound (block.end_portal_frame.fill)', sounds(m).includes('block.end_portal_frame.fill'), short(sounds(m)))
    const inner = []
    for (let i = 0; i < 3; i++) for (let k = 0; k < 3; k++) inner.push(upAt(4 + i, -4 + k).pop())
    check('end portal blocks fill the middle', inner.every(v => v !== undefined && v === inner[0]), short(inner))
    const ps = since(m, 'play_sound').map(p => p.name)
    check('with the portal sound (block.end_portal.spawn)', ps.includes('block.end_portal.spawn'), short(ps))
  }

  await run('gamerule natural_health_regeneration true')
  await run('difficulty easy')
  clearInterval(timer)
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.close()
  process.exit(pass === results.length ? 0 : 1)
}
main().catch(e => { console.log('ERROR', e); process.exit(1) })
