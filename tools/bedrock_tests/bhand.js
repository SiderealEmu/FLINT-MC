// A Bedrock player who does what it is told, one line of JSON after another on stdin:
//   {"do":"use"}  {"do":"click","at":[0,-61,2],"face":1}  {"do":"touch","kind":"cow"} ...
// For checks written in Python (tools/parity/found.py): it answers each line with {"done":n}, and says by
// itself {"ready":id}, {"died":true}, {"heard":7} (somebody told it "hand 7"), {"gone":why}.
// usage: node bhand.js <port> <name>
const bedrock = require('bedrock-protocol')
const readline = require('readline')
const port = +process.argv[2], name = process.argv[3]
const say = o => process.stdout.write(JSON.stringify(o, (k, x) => typeof x === 'bigint' ? Number(x) : x) + '\n')
const sleep = ms => new Promise(r => setTimeout(r, ms))
// What Java calls otherwise.
const KINDS = { villager: 'villager_v2', zombie_villager: 'zombie_villager_v2', oak_boat: 'boat', oak_chest_boat: 'chest_boat', end_crystal: 'ender_crystal', firework_rocket: 'fireworks_rocket', interaction: 'armor_stand', furnace_minecart: 'minecart',
  evoker: 'evocation_illager', zombified_piglin: 'zombie_pigman', tropical_fish: 'tropicalfish', mannequin: 'player' }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const EYE = 1.62001
let me, tick = 0n, slot = 0, eye = { x: 0, y: 0, z: 0 }, look = { pitch: 0, yaw: 0 }, stands = true, flags = [], once = [], keep = new Set(), windows = [], up = false, mode = 'survival'
const seen = new Map()  // runtime id: kind, in the order they came
const newest = kind => [...seen].reverse().find(e => e[1] === (KINDS[kind] || kind))?.[0]

function input(extra) {
  c.queue('player_auth_input', Object.assign({
    pitch: look.pitch, yaw: look.yaw, position: { ...eye }, move_vector: { x: 0, z: 0 }, head_yaw: look.yaw,
    input_data: [...(stands ? ['vertical_collision'] : []), ...keep, ...once.splice(0)], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: look.pitch, z: look.yaw }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined, vehicle_rotation: undefined, predicted_vehicle: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: -1, z: 0 }, raw_move_vector: { x: 0, z: 0 },
  }, extra))
}
const legacy = { legacy_request_id: 0, legacy_transactions: undefined }
const nothing = { network_id: 0 }
const act = (transaction_type, transaction_data) => c.queue('inventory_transaction', { transaction: { legacy, transaction_type, actions: [], transaction_data } })
const item = (action_type, at, face, click) => act('item_use', { action_type, trigger_type: 'player_input', block_position: at, face, hotbar_slot: slot, hand: 'main_hand', held_item: nothing,
  player_pos: eye, click_pos: click, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' })
const at3 = a => ({ x: a[0], y: a[1], z: a[2] })
const dig = (action, a, face) => input({ block_action: [{ action, position: at3(a), face }] })
const swing = () => c.queue('animate', { action_id: 'swing_arm', runtime_entity_id: me, data: 0, has_swing_source: false })

const DEEDS = {
  hold: d => { slot = d.slot; c.queue('mob_equipment', { runtime_entity_id: me, item: nothing, slot, selected_slot: slot, window_id: 'inventory' }) },
  use: () => { look = { pitch: 30, yaw: 0 }; input(); item('click_air', at3([0, 0, 0]), 255, at3([0, 0, 0])) },
  release: () => act('item_release', { action_type: 'release', hotbar_slot: slot, held_item: nothing, head_pos: eye, hand: 'main_hand' }),
  click: d => item('click_block', at3(d.at), d.face, { x: 0.5, y: 1, z: 0.5 }),
  // (Whoever breaks it at once says so in the same breath.)
  dig: d => { dig('start_break', d.at, 1) },
  stop: d => { dig('abort_break', d.at, 1) },
  drop: () => c.queue('item_stack_request', { requests: [{ request_id: -1 - 2 * Number(tick), actions: [{ type_id: 'drop', legacy_type_id: 3, count: 1, source: { slot_type: { container_id: 'hotbar', dynamic_container_id: undefined }, slot, stack_id: d_id() }, randomly: false }], custom_names: [], cause: 'chat_public' }] }),
  swap: () => { once.push('swap_offhand'); input() },
  sneak: d => { once.push(d.on ? 'start_sneaking' : 'stop_sneaking'); d.on ? keep.add('sneaking') : keep.delete('sneaking'); input() },
  sprint: d => { once.push(d.on ? 'start_sprinting' : 'stop_sprinting'); d.on ? keep.add('sprinting') : keep.delete('sprinting'); input() },
  hit: d => { const id = newest(d.kind); if (id === undefined) return 'nobody'; swing(); act('item_use_on_entity', { entity_runtime_id: id, action_type: 'attack', hotbar_slot: slot, hand: 'main_hand', held_item: nothing, player_pos: eye, click_pos: at3([0, 0, 0]) }) },
  touch: d => { const id = newest(d.kind); if (id === undefined) return 'nobody'; act('item_use_on_entity', { entity_runtime_id: id, action_type: 'interact', hotbar_slot: slot, hand: 'main_hand', held_item: nothing, player_pos: eye, click_pos: at3([0, 0, 0]) }) },
  close: () => { const w = windows.pop(); if (w) c.queue('container_close', { window_id: w.window_id, window_type: w.window_type, server: false }) },
  walk: d => { eye = { x: d.at[0], y: d.at[1] + EYE, z: d.at[2] }; stands = d.at[1] <= -60; input() },
  // Moves in a screen, several requests one after the other: ["place", 1, ["hotbar", 0], ["crafting_input", 32]],
  // ["craft", "minecraft:stick"], ["consume", 1, [..]], ["trade", 0], ["enchant", 0], ["name", "x"], ["grind"].
  stack: async d => {
    const names = [], said = []
    for (const actions of d.requests) {
      const id = asked
      asked -= 2
      c.queue('item_stack_request', { requests: [{ request_id: id, actions: actions.map(a => move(a, names)), custom_names: names.splice(0), cause: 'chat_public' }] })
      for (let i = 0; i < 40 && !answers.has(id); i++) await sleep(10)
      said.push(answers.get(id) || 'no answer')
      await sleep(50)
    }
    return said.join()
  },
  back: () => c.queue('respawn', { position: { x: 0, y: 0, z: 0 }, state: 2, runtime_entity_id: me }),
  where: () => JSON.stringify([eye, look, [...seen].slice(-4)], (k, x) => typeof x === 'bigint' ? Number(x) : x),
}
const held = {}
const d_id = () => held[slot] || 0
let asked = -1000001, recipes = {}, offers = [], trades = []
const answers = new Map()
const OF_STACK = { take: 0, place: 1, swap: 2, drop: 3, destroy: 4, consume: 5 }
const spot = ([container_id, slot]) => ({ slot_type: { container_id, dynamic_container_id: undefined }, slot, stack_id: 0 })
const OUT = ['creative_output', 50]
// (Flint numbers the ways a Java recipe is told to Bedrock: "stick_0".)
const recipe_of = n => recipes[n + '_0'] || (Object.entries(recipes).find(([id]) => id.startsWith(n + '_')) || [0, 0])[1]
function move([what, n, from, to], names) {
  const recipe = (type_id, legacy_type_id, recipe_network_id, more) => ({ type_id, legacy_type_id, recipe_network_id, times_crafted: 1, ...more })
  switch (what) {
    case 'craft': return recipe('craft_recipe', 10, recipe_of(n), { times_crafted: from || 1 })
    case 'beacon': return { type_id: 'beacon_payment', legacy_type_id: 10, primary_effect: n, secondary_effect: from }
    case 'enchant': return recipe('craft_recipe', 10, offers[n] || 0)
    case 'trade': return recipe('craft_recipe', 10, trades[n] || 0, { times_crafted: from || 1 })
    case 'grind': return recipe('craft_grindstone_request', 16, 0, { cost: 0 })
    case 'name': names.push(n); return { type_id: 'optional', legacy_type_id: 15, recipe_network_id: 0, filtered_string_index: 0 }
    case 'loom': return { type_id: 'craft_loom_request', legacy_type_id: 17, pattern: n, times_crafted: 1 }
    case 'consume': case 'destroy': return { type_id: what, legacy_type_id: OF_STACK[what], count: n, source: spot(from) }
    case 'drop': return { type_id: what, legacy_type_id: 3, count: n, source: spot(from), randomly: false }
    default: return { type_id: what, legacy_type_id: OF_STACK[what], count: n, source: spot(from === 'out' ? OUT : from), destination: spot(to) }
  }
}
// (The library reads an unsigned number as one with a sign.)
const unzig = v => v >= 0 ? v * 2 : -v * 2 - 1

c.on('packet', des => {
  const n = des.data.name, p = des.data.params
  if (n === 'start_game') { me = BigInt(p.runtime_entity_id); eye = { ...p.player_position } }
  else if (n === 'add_entity') seen.set(BigInt(p.runtime_id), p.entity_type.replace('minecraft:', ''))
  else if (n === 'add_player') seen.set(BigInt(p.runtime_id), 'player')
  else if (n === 'add_item_entity') seen.set(BigInt(p.runtime_entity_id), 'item')
  else if (n === 'add_painting') seen.set(BigInt(p.runtime_entity_id), 'painting')
  else if (n === 'remove_entity') seen.delete(BigInt(p.entity_id_self))
  else if (n === 'move_player' && BigInt(p.runtime_id) === me) { eye = { ...p.position }; look = { pitch: p.pitch, yaw: p.yaw }; stands = true; once.push('handled_teleport'); up && input() }
  else if (n === 'respawn' && p.state === 1) { eye = { ...p.position }; once.push('handled_teleport') }
  else if (n === 'item_stack_response') p.responses.forEach(r => answers.set(r.request_id, r.status))
  else if (n === 'crafting_data') for (const list of Object.values(p)) Array.isArray(list) && list.forEach(r => { if (r.recipe_id && r.network_id) recipes[r.recipe_id] = r.network_id })
  else if (n === 'player_enchant_options') offers = p.options.map(o => unzig(o.option_id))
  else if (n === 'update_trade') trades = (p.offers.value.Recipes?.value.value || []).map(r => r.netId?.value ?? 0)
  else if (n === 'death_info') say({ died: true })
  // (`/tellraw` with "hand 7": all that was told before has come.)
  else if (n === 'text') { const m = /hand (\d+)/.exec(p.message || JSON.stringify(p)); m && say({ heard: +m[1] }) }
  else if (n === 'container_open') windows.push(p)
  else if (n === 'container_close') windows = windows.filter(w => w.window_id !== p.window_id)
  else if (n === 'inventory_slot' && (p.window_id === 'inventory' || p.window_id === 0)) held[p.slot] = p.item.stack_id
  else if (n === 'inventory_content' && (p.window_id === 'inventory' || p.window_id === 0)) p.input.forEach((x, i) => { held[i] = x.stack_id })
})
c.on('error', e => say({ error: String(e && e.message) }))
c.on('kick', e => { say({ gone: JSON.stringify(e.message || e.reason || e) }); process.exit(0) })
c.on('close', () => { say({ gone: 'hung up' }); process.exit(0) })
c.once('spawn', async () => {
  await sleep(500)
  up = true
  setInterval(() => input(), 50)
  say({ ready: me })
})
readline.createInterface({ input: process.stdin }).on('line', async line => {
  const d = JSON.parse(line)
  let said
  try { said = await DEEDS[d.do](d) } catch (e) { said = 'failed: ' + e.message }
  say({ done: d.n, said })
}).on('close', () => process.exit(0))
