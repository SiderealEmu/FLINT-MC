// Bedrock drop key check against Flint (offline mode, flat world, rcon on): the drop key or
// D-pad down sends no item stack request but a "normal" inventory transaction, one action for
// the hotbar slot and one for the world. The item has to leave the inventory, lie in the world
// and be picked up again.
// usage: node bdrop.js <port> <rcon port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const [port, rport, rpass] = [+process.argv[2], +process.argv[3], process.argv[4] || 'x']
const NAME = 'Dropper'
const sleep = ms => new Promise(r => setTimeout(r, ms))
const text = v => JSON.stringify(v, (k, x) => typeof x === 'bigint' ? String(x) : x)
let bad = 0
function check(what, ok, got) { if (!ok) bad++; console.log(ok ? 'PASS' : 'FAIL', what, ok ? '' : (text(got) || '').slice(0, 500)) }

function rcon() {
  const s = net.connect(rport, '127.0.0.1'), waiting = new Map()
  let buf = Buffer.alloc(0), next = 1
  s.on('data', d => {
    buf = Buffer.concat([buf, d])
    while (buf.length >= 4 && buf.length >= 4 + buf.readInt32LE(0)) {
      const n = buf.readInt32LE(0), id = buf.readInt32LE(4), w = waiting.get(id)
      waiting.delete(id)
      if (w) w(buf.slice(12, 2 + n).toString())
      buf = buf.slice(4 + n)
    }
  })
  const send = (type, line) => new Promise(resolve => {
    const id = next++, body = Buffer.from(line), b = Buffer.alloc(14 + body.length)
    b.writeInt32LE(10 + body.length, 0); b.writeInt32LE(id, 4); b.writeInt32LE(type, 8); body.copy(b, 12)
    waiting.set(id, resolve); s.write(b)
  })
  return send(3, rpass).then(() => ({ cmd: c => send(2, c), end: () => s.end() }))
}

const AIR = { network_id: 0, count: 0, metadata: 0, block_runtime_id: 0, extra: { has_nbt: 0, can_place_on: [], can_destroy: [] } }

async function main() {
  const r = await rcon()
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: NAME, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  const inv = new Map()
  let items = [], taken = [], start
  c.on('packet', d => {
    const { name, params: p } = d.data
    if (name === 'add_item_entity') items.push(p)
    if (name === 'take_item_entity') taken.push(p)
    if (name === 'inventory_content' && String(p.window_id) === 'inventory') p.input.forEach((s, i) => inv.set(i, s))
    if (name === 'inventory_slot' && String(p.window_id) === 'inventory') inv.set(p.slot, p.item)
  })
  c.on('error', e => { bad++; console.log('ERR', e && e.message) })
  c.once('start_game', p => { start = p })
  await new Promise((resolve, reject) => { c.once('spawn', resolve); setTimeout(() => reject(new Error('no spawn after 30 s')), 30000) })
  c.queue('set_local_player_as_initialized', { runtime_entity_id: start.runtime_entity_id })
  await sleep(1500)
  const has = async () => +((await r.cmd(`clear ${NAME} minecraft:oak_planks 0`)).match(/\d+/) || [0])[0]
  const drop = async (slot, count) => {
    const old = inv.get(slot)
    c.queue('inventory_transaction', { transaction: {
      legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'normal',
      actions: [
        { source_type: 'world_interaction', window_id: undefined, flags: 0, slot: 0, old_item: AIR, new_item: { ...old, count } },
        { source_type: 'container', window_id: 0, flags: undefined, slot, old_item: old, new_item: old.count > count ? { ...old, count: old.count - count } : AIR },
      ], transaction_data: undefined } })
    await sleep(500)
  }
  const pre = [`gamerule spawn_mobs false`, `kill @e[type=item]`, `clear ${NAME}`, `tp ${NAME} ~ ~ ~ 0 0`]
  for (const mode of ['survival', 'creative']) {
    for (const l of [...pre, `gamemode ${mode} ${NAME}`, `item replace entity ${NAME} hotbar.2 with minecraft:oak_planks 5`]) await r.cmd(l)
    await sleep(600)
    items = []; taken = []
    await drop(2, 1)
    check(`${mode}: one of five leaves the inventory`, await has() === 4, await has())
    check(`${mode}: and is sent as an item in the world`, items.length === 1 && items[0].item.count === 1, items)
    check(`${mode}: the client is told what is left`, (inv.get(2) || {}).count === 4, inv.get(2))
    await drop(2, 4)
    check(`${mode}: then the whole rest`, await has() === 0 && items.length === 2, [await has(), items])
    await r.cmd(`execute at ${NAME} run tp @e[type=item] ~ ~0.2 ~`)
    await sleep(2600)
    check(`${mode}: all five are picked up again`, await has() === 5 && taken.length > 0, [await has(), taken])
  }
  // What the server does not have is not dropped, whatever the client says.
  for (const l of pre) await r.cmd(l)
  await sleep(500)
  items = []
  await r.cmd(`item replace entity ${NAME} hotbar.5 with minecraft:oak_planks 3`)
  await sleep(500)
  const held = inv.get(5)
  await r.cmd(`clear ${NAME}`)
  await sleep(500)
  inv.set(5, held)
  await drop(5, 3)
  check('nothing comes out of an empty slot', items.length === 0, items)
  check('and the client is told that it is empty', inv.get(5).network_id === 0, inv.get(5))
  // Mojang's server drops what is said or nothing: some of a stack, out of any slot, but no more than is there.
  await r.cmd(`item replace entity ${NAME} inventory.4 with minecraft:oak_planks 5`)
  await sleep(500)
  items = []
  await drop(13, 2)
  check('two of five fall out of a slot of the inventory', await has() === 3 && items.length === 1 && items[0].item.count === 2, [await has(), items])
  items = []
  inv.set(13, { ...inv.get(13), count: 64 })
  await drop(13, 64)
  check('sixty-four of three do not', await has() === 3 && items.length === 0, [await has(), items])
  check('and the client gets its three back', inv.get(13).count === 3, inv.get(13))
  r.end(); c.close()
  console.log(bad ? `FAILED (${bad})` : 'ALL PASS')
  process.exit(bad ? 1 : 0)
}
main().catch(e => { console.log('FAIL', e.message); process.exit(1) })
