// Bedrock ender dragon check against Flint (fresh End, normal world, creative): the
// console sends the player to the End above the podium. Checks the dragon and its eight
// body parts (invisible armour stands with ids dragon + 1..8 that move with it), the ten
// pillar crystals, the boss bar (Flint re-sends the whole bar on Bedrock when it changes), the flap and growl sounds, a punch on the body part
// (boss bar down by 1.25 of 200), a summoned crystal's beam target and hidden base, and
// /kill removing the dragon with its parts and bar.
// The server must read console commands from a file: node bdragon.js <port> <console file>
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
const say = cmd => fs.appendFileSync(consoleFile, cmd + '\n')
const end = cmd => say('execute in minecraft:the_end run ' + cmd)

let tick = 0n
function input(c, eye) {
  c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: eye, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  })
}

async function main() {
  const name = 'BedDragon'
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  let eye = null
  let rid = null
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
    if (n === 'change_dimension') {
      eye = { ...p.position }
      if (p.loading_screen_id !== undefined) setTimeout(() => c.queue('serverbound_loading_screen', { type: 2, loading_screen_id: p.loading_screen_id }), 200)
    }
    if (n === 'move_player' && rid !== null && BigInt(p.runtime_id) === rid) eye = { ...p.position }
  })
  c.on('error', e => console.log('ERR', e && e.message))
  let closed = false
  c.on('close', () => { closed = true })
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  rid = BigInt(start.runtime_entity_id)
  c.queue('set_local_player_as_initialized', { runtime_entity_id: start.runtime_entity_id })
  eye = { ...start.player_position }
  const timer = setInterval(() => { if (eye) input(c, eye) }, 50)
  const adds = () => c.got.add_entity || []
  const meta = (p, key) => (p.metadata || []).find(m => m.key === key)

  end(`tp ${name} 0.5 90 0.5`)
  let cd
  for (let i = 0; i < 120 && !cd; i++) { await sleep(50); cd = (c.got.change_dimension || [])[0] }
  check('in the End', cd && cd.dimension === 2, short(cd))
  let dragon
  for (let i = 0; i < 200 && !dragon; i++) { await sleep(50); dragon = adds().find(p => p.entity_type === 'minecraft:ender_dragon') }
  check('the dragon spawns', dragon, short(adds().map(p => p.entity_type)))
  await sleep(6000)
  const did = dragon ? BigInt(dragon.runtime_id) : 0n
  const parts = adds().filter(p => p.entity_type === 'minecraft:armor_stand' && BigInt(p.runtime_id) > did && BigInt(p.runtime_id) <= did + 8n)
  check('eight body parts as armour stands with the next ids', parts.length === 8, short(parts.map(p => p.runtime_id)))
  const flags = parts.length ? meta(parts[2], 'flags') : null
  check('the parts are invisible', flags && flags.value && flags.value.invisible, short(flags))
  const width = parts.length ? meta(parts[2], 'boundingbox_width') : null
  check('the body part is 5 wide', width && Math.abs(width.value - 5) < 0.01, short(parts[2] && parts[2].metadata.map(m => m.key)))
  const moved = new Set((c.got.move_entity || []).map(p => BigInt(p.runtime_entity_id)).filter(id => id > did && id <= did + 8n))
  check('the parts move with the dragon', moved.size === 8, short([...moved]))
  const crystals = adds().filter(p => p.entity_type === 'minecraft:ender_crystal')
  check('ten pillar crystals', crystals.length === 10, crystals.length)
  const bar = (c.got.boss_event || []).find(p => p.type === 'show_bar')
  check('the boss bar shows', bar, short(c.got.boss_event))
  const sounds = (c.got.play_sound || []).map(p => p.name)
  check('the wings flap', sounds.includes('mob.enderdragon.flap'), short([...new Set(sounds)]))
  check('the dragon growls', sounds.includes('mob.enderdragon.growl'), short([...new Set(sounds)]))

  // A punch on the body part, right after a teleport to the dragon.
  let hit
  for (let i = 0; i < 5 && !hit; i++) {
    const nb = (c.got.boss_event || []).length
    const nm = (c.got.move_player || []).length
    end(`tp ${name} @e[type=minecraft:ender_dragon,limit=1]`)
    for (let k = 0; k < 60 && (c.got.move_player || []).length === nm; k++) await sleep(20)
    await sleep(60)
    c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
      transaction_data: { entity_runtime_id: did + 3n, action_type: 'attack', hotbar_slot: 0, hand: 'main_hand',
        held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: eye, click_pos: { x: 0, y: 0, z: 0 } } } })
    await sleep(600)
    hit = (c.got.boss_event || []).slice(nb).find(p => (p.type === 'show_bar' || p.type === 'set_bar_progress') && p.progress < 0.999)
  }
  check('a punch on the body part costs 1.25 health', hit && Math.abs(hit.progress - 198.75 / 200) < 1e-4, short(hit))

  // A summoned crystal with a beam target and no base.
  end(`tp ${name} 0.5 90 0.5`)
  await sleep(500)
  const nc = adds().length
  end('summon minecraft:end_crystal 4.5 80 4.5 {beam_target:[I;0,100,0],ShowBottom:0b}')
  let summoned
  for (let i = 0; i < 60 && !summoned; i++) { await sleep(50); summoned = adds().slice(nc).find(p => p.entity_type === 'minecraft:ender_crystal') }
  const target = summoned && meta(summoned, 'block_target')
  check('the crystal beam aims at its target', target && target.value.x === 0 && target.value.y === 100 && target.value.z === 0, short(summoned && summoned.metadata))
  const cf = summoned && meta(summoned, 'flags')
  check('its bedrock base is hidden', cf && cf.value && !cf.value.showbase, short(cf))
  const pillarFlags = crystals.length ? meta(crystals[0], 'flags') : null
  check('pillar crystals show their base', pillarFlags && pillarFlags.value && pillarFlags.value.showbase, short(pillarFlags))

  // /kill: the dragon, its parts and the bar go.
  const nr = (c.got.remove_entity || []).length
  const nb = (c.got.boss_event || []).length
  end('kill @e[type=minecraft:ender_dragon]')
  await sleep(1500)
  const removed = new Set((c.got.remove_entity || []).slice(nr).map(p => BigInt(p.entity_id_self)))
  check('/kill removes the dragon', removed.has(did), short([...removed]))
  check('and its parts', [1n, 2n, 3n, 4n, 5n, 6n, 7n, 8n].every(k => removed.has(did + k)), short([...removed]))
  check('the boss bar goes', (c.got.boss_event || []).slice(nb).some(p => p.type === 'hide_bar'), short((c.got.boss_event || []).slice(nb)))
  check('the client stayed connected', !closed)

  clearInterval(timer)
  for (const [n, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' :: ' + d))
  console.log(results.every(r => r[1]) ? 'ALL PASS' : 'SOME FAILED')
  c.close()
  setTimeout(() => process.exit(0), 500)
}
main().catch(e => { console.log('ERROR', e); process.exit(1) })
