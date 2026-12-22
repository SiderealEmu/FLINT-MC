// A Bedrock player in a data pack's own dimensions (the pack of tools/parity/world_packs.py's
// "dimensions" case: fl:sky, fl:deep/caves, fl:plain, fl:hell). They are dimensions of the
// server's own to the client, with their own heights, but for one that looks like the Nether:
// that is the Nether to it, and between the two the client has to pass through another one.
// Also the recovery compass data after a death.
// usage: node bpackdim.js <port> <rcon port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const [port, rport, rpass] = [+process.argv[2], +process.argv[3], process.argv[4] || 'parity']
const sleep = ms => new Promise(r => setTimeout(r, ms))
const show = v => String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 400)
let bad = 0
function check(name, ok, detail) { console.log(ok ? 'PASS' : 'FAIL', name, ok ? '' : ':: ' + show(detail)); if (!ok) bad++ }

function rcon() {
  const s = net.connect(rport, '127.0.0.1')
  let buf = Buffer.alloc(0), next = 1
  const waiting = new Map()
  s.on('data', d => {
    buf = Buffer.concat([buf, d])
    while (buf.length >= 4 && buf.length >= 4 + buf.readInt32LE(0)) {
      const n = buf.readInt32LE(0), id = buf.readInt32LE(4)
      const w = waiting.get(id)
      if (w) { waiting.delete(id); w(buf.slice(12, 2 + n).toString()) }
      buf = buf.slice(4 + n)
    }
  })
  const send = (type, text) => new Promise(resolve => {
    const id = next++, body = Buffer.from(text), b = Buffer.alloc(14 + body.length)
    b.writeInt32LE(10 + body.length, 0); b.writeInt32LE(id, 4); b.writeInt32LE(type, 8); body.copy(b, 12)
    waiting.set(id, resolve); s.write(b)
  })
  return send(3, rpass).then(() => ({ cmd: c => send(2, c), end: () => s.end() }))
}

async function main() {
  const r = await rcon()
  for (const c of ['gamerule respawn_radius 0', 'gamerule spawn_mobs false', 'gamerule immediate_respawn true', 'execute in overworld run setworldspawn 0 -60 0']) await r.cmd(c)
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'PackDimBed', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  let log = [], closed = false, start
  c.on('packet', des => log.push([des.data.name, des.data.params]))
  c.on('error', e => { console.log('ERR', e && e.message); bad++ })
  c.on('close', () => { closed = true })
  c.on('disconnect', p => { closed = true; console.log('DISCONNECT', show(p)) })
  c.once('start_game', p => { start = p })
  await new Promise((resolve, reject) => { c.once('spawn', resolve); setTimeout(() => reject(new Error('no spawn after 20 s')), 20000) })
  c.queue('set_local_player_as_initialized', { runtime_entity_id: start.runtime_entity_id })
  await sleep(1500)
  await r.cmd('gamemode creative PackDimBed')
  await r.cmd('execute in overworld run tp PackDimBed 8 100 8')
  await sleep(2500)
  const of = name => log.filter(l => l[0] === name).map(l => l[1])
  // The server's own, numbered from 1000 in the order of their ids (caves, hell, plain, sky).
  const told = Object.fromEntries((of('dimension_data')[0] || { definitions: [] }).definitions.map(d => [d.id, [d.min_y, d.height_range, d.generator, d.dimension_type, d.render_clouds]]))
  check('the server tells of its own dimensions', show(told) === show({ 'fl:deep/caves': [-64, 192, 'void', 1000, false], 'fl:plain': [-64, 384, 'void', 1002, true], 'fl:sky': [0, 256, 'void', 1003, true] }), told)
  // Goes to `dim`, which has to show as Bedrock's `looks`, by way of `via` (null: directly).
  async function go(dim, looks, via) {
    log = []
    await r.cmd(`execute in ${dim} run tp PackDimBed 8 100 8`)
    await sleep(3500)
    const changes = of('change_dimension').map(p => p.dimension)
    check(`to ${dim}: dimension changes ${show(via === null ? [looks] : [via, looks])}`, show(changes) === show(via === null ? [looks] : [via, looks]), changes)
    const last = log.map(l => l[0]).lastIndexOf('change_dimension')
    const chunks = log.slice(last).filter(l => l[0] === 'level_chunk').map(l => l[1])
    const near = new Set(chunks.filter(k => k.dimension === looks && Math.abs(k.x) <= 1 && Math.abs(k.z) <= 1).map(k => k.x + ' ' + k.z))
    check(`  the chunks around arrive in it (${chunks.length} in all)`, near.size === 9 && chunks.every(k => k.dimension === looks), [near.size, chunks.length])
    if (via !== null) {
      const empty = log.slice(0, last).filter(l => l[0] === 'level_chunk').map(l => l[1])
      check('  a few empty ones on the way', empty.length === 49 && empty.every(k => k.dimension === via && k.sub_chunk_count === 0), empty.length)
    }
    const acks = of('player_action').filter(p => String(p.action).includes('dimension_change')).length
    check('  every change is acknowledged', acks === changes.length, acks)
    check('  still connected', !closed)
  }
  await go('fl:plain', 1002, null)
  await go('fl:sky', 1003, null)
  await go('minecraft:the_nether', 1, null)
  await go('fl:hell', 1, 0)
  await go('fl:deep/caves', 1000, null)
  await go('minecraft:the_end', 2, null)
  await go('overworld', 0, null)
  await go('fl:plain', 1002, null)
  // Dying there and respawning in the overworld, and dying in the Nether: the compass knows
  // both places.
  const died = () => {
    const d = of('set_entity_data').filter(p => String(p.runtime_entity_id) === String(start.runtime_entity_id)).map(p => Object.fromEntries(p.metadata.map(m => [m.key, m.value]))).filter(m => 'player_has_died' in m || '129' in m)
    return d.length ? d[d.length - 1] : null
  }
  log = []
  await r.cmd('gamemode survival PackDimBed')
  await r.cmd('kill PackDimBed')
  await sleep(1000)
  c.queue('respawn', { position: { x: 0, y: 0, z: 0 }, state: 2, runtime_entity_id: start.runtime_entity_id })
  c.queue('player_action', { runtime_entity_id: start.runtime_entity_id, action: 'respawn', position: { x: 0, y: 0, z: 0 }, result_position: { x: 0, y: 0, z: 0 }, face: 0 })
  await sleep(3500)
  check('back in the overworld', /minecraft:overworld/.test(await r.cmd('data get entity PackDimBed Dimension')), await r.cmd('data get entity PackDimBed Dimension'))
  const away = died()
  check('its last death is told, in the dimension it was in', away && +away.player_has_died === 1 && +away.player_last_death_dimension === 1002, away)
  await r.cmd('execute in the_nether run tp PackDimBed 8 100 8'); await sleep(1500)
  log = []
  await r.cmd('kill PackDimBed'); await sleep(1000)
  c.queue('respawn', { position: { x: 0, y: 0, z: 0 }, state: 2, runtime_entity_id: start.runtime_entity_id })
  c.queue('player_action', { runtime_entity_id: start.runtime_entity_id, action: 'respawn', position: { x: 0, y: 0, z: 0 }, result_position: { x: 0, y: 0, z: 0 }, face: 0 })
  await sleep(3500)
  const d = died()
  check('a death in the Nether is where the compass points', d && +d.player_has_died === 1 && +d.player_last_death_dimension === 1 && d.player_last_death_position && d.player_last_death_position.x === 8, d)
  check('still connected at the end', !closed)
  // Leaving in one of them and coming back.
  await r.cmd('gamemode creative PackDimBed')
  await r.cmd('execute in fl:sky run tp PackDimBed 8 100 8'); await sleep(2000)
  c.close(); await sleep(2500)
  const again = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'PackDimBed', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  const order = [], arrived = []
  again.on('error', e => { console.log('ERR', e && e.message); bad++ })
  again.on('packet', des => {
    if (['dimension_data', 'start_game'].includes(des.data.name)) order.push(des.data.name)
    if (des.data.name === 'level_chunk') arrived.push(des.data.params.dimension)
  })
  const back = await new Promise(resolve => { again.once('start_game', resolve); setTimeout(() => resolve({}), 15000) })
  await sleep(3000)
  check('someone who left in one of them starts there again', String(back.dimension) === '1003' && show(order) === show(['dimension_data', 'start_game']), [back.dimension, order])
  check('  with its chunks', arrived.length >= 9 && arrived.every(d => d === 1003), arrived.length)
  again.close(); r.end()
  console.log(bad ? 'SOME FAILED' : 'ALL PASS')
  setTimeout(() => process.exit(bad ? 1 : 0), 300)
}
main().catch(e => { console.log('FAIL', e); process.exit(1) })
