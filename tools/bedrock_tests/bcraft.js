// Bedrock crafting check against a creative-mode Flint: the CraftingData packet decodes,
// planks are crafted in the 2×2 inventory grid, a crafting table is placed and opened, sticks
// are crafted in its 3×3 grid, and what is left in the grid comes back when it closes.
// usage: node bcraft.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Carpenter', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })

let reqId = -1
const responses = () => (got.item_stack_response || []).flatMap(p => p.responses)
async function request(actions) {
  const id = reqId; reqId -= 2
  c.queue('item_stack_request', { requests: [{ request_id: id, actions, custom_names: [], cause: 'chat_public' }] })
  for (let i = 0; i < 40; i++) {
    const r = responses().find(r => r.request_id === id)
    if (r) return r
    await sleep(25)
  }
  return null
}
function slotOf(r, container, index) {
  const g = r && r.containers && r.containers.find(g => g.slot_type.container_id === container)
  return g && g.slots.find(s => s.slot === index)
}

c.once('spawn', async () => {
  await sleep(1500)
  const reg = got.item_registry && got.item_registry[0]
  const ids = {}
  for (const e of (reg && reg.itemstates) || []) ids[e.name] = e.runtime_id
  const cd = got.crafting_data && got.crafting_data[0]
  check('CraftingData decoded', cd && cd.shaped_recipes.length > 500 && cd.shapeless_recipes.length > 500,
    cd ? `${cd.shaped_recipes.length} shaped, ${cd.shapeless_recipes.length} shapeless, ${cd.smithing_transform_recipes.length} smithing, ${cd.potion_type_recipes.length} potions` : 'missing')
  if (!cd) return finish()
  const outIs = (r, name) => r.output && r.output[0] && r.output[0].network_id === ids[name]
  const planksRecipe = cd.shapeless_recipes.find(r => outIs(r, 'minecraft:oak_planks') && r.input.length === 1 && r.input[0].name === 'minecraft:oak_log')
  const stickRecipe = cd.shaped_recipes.find(r => outIs(r, 'minecraft:stick') && r.width === 1 && r.height === 2)
  const tableRecipe = cd.shaped_recipes.find(r => outIs(r, 'minecraft:crafting_table'))
  check('recipes found (planks from logs, sticks, crafting table)', planksRecipe && stickRecipe && tableRecipe, short([planksRecipe && planksRecipe.network_id, stickRecipe && stickRecipe.input, tableRecipe && tableRecipe.input[0]]))
  check('crafting table recipe uses the planks tag', tableRecipe && tableRecipe.input[0].descriptor_type === 'item_tag' && tableRecipe.input[0].tag === 'minecraft:planks', short(tableRecipe && tableRecipe.input[0]))
  if (!planksRecipe || !stickRecipe) return finish()

  const creative = got.creative_content[0].items
  const pick = async (name, count, hotbar) => {
    const e = creative.find(x => x.item.network_id === ids[name])
    const r = await request([{ type_id: 'craft_creative', legacy_type_id: 12, item_id: e.entry_id, times_crafted: 1 },
      { type_id: 'take', legacy_type_id: 0, count, source: slot('creative_output', 50, 0), destination: slot('hotbar', hotbar, 0) }])
    const s = slotOf(r, 'hotbar', hotbar)
    return s ? s.item_stack_id : 0
  }

  // 2×2 grid: one log makes four planks.
  const logId = await pick('minecraft:oak_log', 1, 0)
  let r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 0, logId), destination: slot('crafting_input', 28, 0) }])
  check('log placed in the 2x2 grid', r && r.status === 'ok', short(r))
  const gridId = slotOf(r, 'crafting_input', 28) ? slotOf(r, 'crafting_input', 28).item_stack_id : 0
  r = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: planksRecipe.network_id, times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('crafting_input', 28, gridId) },
    { type_id: 'take', legacy_type_id: 0, count: 4, source: slot('creative_output', 50, 0), destination: slot('hotbar', 1, 0) }])
  const planks = slotOf(r, 'hotbar', 1)
  check('crafted 4 planks in the 2x2 grid', r && r.status === 'ok' && planks && planks.count === 4, short(r))
  const bad = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: planksRecipe.network_id, times_crafted: 1 },
    { type_id: 'take', legacy_type_id: 0, count: 4, source: slot('creative_output', 50, 0), destination: slot('hotbar', 2, 0) }])
  check('crafting from an empty grid is refused', bad && bad.status !== 'ok', short(bad))

  // Place a crafting table and open it.
  await pick('minecraft:crafting_table', 1, 0)
  const sg = got.start_game[0].player_position
  const bx = Math.floor(sg.x) + 1, by = Math.round(sg.y - 1.62) - 1, bz = Math.floor(sg.z)
  const held = (got.inventory_content || []).length ? { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } } : null
  const use = (x, y, z) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x, y, z }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: held, player_pos: sg, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  use(bx, by, bz)
  await sleep(400)
  use(bx, by + 1, bz)
  await sleep(400)
  const open = (got.container_open || []).find(p => p.window_type === 'workbench')
  check('crafting table opened (workbench container)', open && open.coordinates.x === bx && open.coordinates.y === by + 1, short(got.container_open))
  if (!open) return finish()

  // Two planks in the 3×3 grid make four sticks.
  let pid = planks.item_stack_id
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 1, pid), destination: slot('crafting_input', 33, 0) }])
  pid = slotOf(r, 'hotbar', 1) ? slotOf(r, 'hotbar', 1).item_stack_id : pid
  const a = slotOf(r, 'crafting_input', 33)
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 1, pid), destination: slot('crafting_input', 36, 0) }])
  pid = slotOf(r, 'hotbar', 1) ? slotOf(r, 'hotbar', 1).item_stack_id : pid
  const b = slotOf(r, 'crafting_input', 36)
  check('planks placed in the table grid', a && b && a.count === 1 && b.count === 1, short(r))
  r = await request([{ type_id: 'craft_recipe', legacy_type_id: 10, recipe_network_id: stickRecipe.network_id, times_crafted: 1 },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('crafting_input', 33, a && a.item_stack_id) },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('crafting_input', 36, b && b.item_stack_id) },
    { type_id: 'take', legacy_type_id: 0, count: 4, source: slot('creative_output', 50, 0), destination: slot('hotbar', 3, 0) }])
  const sticks = slotOf(r, 'hotbar', 3)
  check('crafted 4 sticks at the table', r && r.status === 'ok' && sticks && sticks.count === 4, short(r))

  // Leave a plank in the grid and close: it comes back to the inventory.
  r = await request([{ type_id: 'place', legacy_type_id: 1, count: 1, source: slot('hotbar', 1, pid), destination: slot('crafting_input', 40, 0) }])
  check('plank left in the grid', r && r.status === 'ok' && slotOf(r, 'hotbar', 1) && slotOf(r, 'hotbar', 1).count === 1, short(r))
  const before = (got.inventory_slot || []).length
  c.queue('container_close', { window_id: open.window_id, window_type: 'workbench', server: false })
  await sleep(500)
  const back = (got.inventory_slot || []).slice(before).find(p => p.window_id === 'inventory' && p.slot === 1)
  check('closing returned the plank to the hotbar', back && back.item.count === 2, short((got.inventory_slot || []).slice(before)))

  // Recipe book (auto-craft): a button straight from a plank in the hotbar.
  const button = cd.shapeless_recipes.find(r => outIs(r, 'minecraft:wooden_button'))
  r = await request([{ type_id: 'craft_recipe_auto', legacy_type_id: 11, recipe_network_id: button.network_id, times_crafted: 1,
      ingredients: [{ type: 'name', legacy_type: 1, name: 'minecraft:oak_planks', metadata: 0, count: 1 }] },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('hotbar', 1, back ? back.item.stack_id : 0) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 4, 0) }])
  check('recipe book auto-craft made a button', r && r.status === 'ok' && slotOf(r, 'hotbar', 4) && slotOf(r, 'hotbar', 4).count === 1, short(r))
  r = await request([{ type_id: 'craft_recipe_auto', legacy_type_id: 11, recipe_network_id: button.network_id, times_crafted: 1, ingredients: [] },
    { type_id: 'consume', legacy_type_id: 5, count: 1, source: slot('hotbar', 3, sticks ? sticks.item_stack_id : 0) },
    { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 5, 0) }])
  check('auto-craft with the wrong ingredient is refused', r && r.status !== 'ok', short(r))
  finish()
})

function finish() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' | ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
  c.disconnect(); setTimeout(() => process.exit(0), 200)
}
setTimeout(() => { console.log('TIMEOUT'); finish() }, 30000)
