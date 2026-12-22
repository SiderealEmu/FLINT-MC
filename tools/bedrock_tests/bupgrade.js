// Live update check for Bedrock (RakNet): two bots stay connected while the server hands
// itself over to a new process, twice (the second update goes through a relay chain).
// usage: node bupgrade.js <port> <server log> [enc]
// The log must start with "server pid <n>"; updates are asked for with SIGHUP, so this
// runs on the server's machine. Run the server with FLINT_TEST_BEDROCK_ENCRYPTION=1 (and
// pass "enc") to check that the encryption state moves too: the bot library's goodbye
// does not get out when encrypted, so the leaving check is skipped then.
// With the gems plugin (plugin-sdk/examples/gems) loaded and BedOne an operator, it also checks
// that a player whom a plugin held still can walk again (the plugins start anew).
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const logFile = process.argv[3]
const enc = process.argv[4] === 'enc'
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail === undefined ? '' : detail]); console.log((ok ? 'PASS ' : 'FAIL ') + name + (ok || detail === undefined ? '' : '  ' + short(detail))) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
const log = () => fs.readFileSync(logFile, 'utf8')
const firstPid = +(/server pid (\d+)/.exec(log()) || [])[1]
function serverPid() { const m = [...log().matchAll(/\(process (\d+)\)/g)]; return m.length ? +m[m.length - 1][1] : firstPid }

function bot(name) {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}; c.bad = []; c.pos = null; c.tick = 0n
  c.on('packet', (des) => { const n = des.data.name; (c.got[n] = c.got[n] || []).push(des.data.params) })
  c.on('error', e => c.bad.push('error ' + (e && e.message)))
  c.on('kick', e => c.bad.push('kick ' + short(e)))
  c.on('close', () => c.bad.push('closed'))
  c.once('start_game', p => { c.pos = p.player_position; c.rid = BigInt(p.runtime_entity_id) })
  c.ready = new Promise(r => c.once('spawn', () => {
    c.queue('set_local_player_as_initialized', { runtime_entity_id: c.rid })
    c.timer = setInterval(() => {
      c.queue('player_auth_input', {
        pitch: 0, yaw: 0, position: c.pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
        input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
        interact_rotation: { x: 0, z: 0 }, tick: c.tick++, delta: { x: 0, y: 0, z: 0 },
        analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
      })
    }, 50)
    r()
  }))
  c.count = n => (c.got[n] || []).length
  c.since = (n, from) => (c.got[n] || []).slice(from)
  c.say = msg => c.queue('text', { needs_translation: false, category: 'authored', type: 'chat', source_name: name, message: msg, xuid: '', platform_chat_id: '', has_filtered_message: false })
  c.name = name
  return c
}

const watched = ['start_game', 'change_dimension', 'play_status', 'disconnect', 'remove_entity', 'add_player', 'level_chunk', 'inventory_content', 'text', 'move_entity', 'player_list', 'resource_packs_info', 'respawn']

async function update(n, a, b) {
  const pid = serverPid()
  const before = {}
  for (const c of [a, b]) before[c.name] = Object.fromEntries(watched.map(w => [w, c.count(w)]))
  const done = (log().match(/Updated to version/g) || []).length
  const t0 = Date.now()
  process.kill(pid, 'SIGHUP')
  while ((log().match(/Updated to version/g) || []).length === done && Date.now() - t0 < 30000) await sleep(50)
  const took = Date.now() - t0
  check(`update ${n}: the server handed over to a new process`, serverPid() !== pid, { pid, now: serverPid(), took })
  await sleep(2500)
  for (const [c, other] of [[a, b], [b, a]]) {
    const was = before[c.name], tag = `update ${n}, ${c.name}: `
    check(tag + 'still connected', !c.bad.length, c.bad)
    const fresh = ['start_game', 'change_dimension', 'play_status', 'disconnect', 'resource_packs_info', 'respawn'].filter(w => c.count(w) !== was[w])
    check(tag + 'no login, loading screen or respawn', !fresh.length, fresh)
    const gone = c.since('remove_entity', was.remove_entity).map(p => BigInt(p.entity_id_self))
    const back = c.since('add_player', was.add_player).filter(p => p.username === other.name)
    check(tag + 'the other player was taken away and shown again', gone.includes(other.rid) && back.length === 1, { gone, back: back.length })
    check(tag + 'the other player kept its entity id', back.length && BigInt(back[0].runtime_id) === other.rid, back.length && back[0].runtime_id)
    const chunks = c.count('level_chunk') - was.level_chunk
    check(tag + 'chunks came again', chunks >= 20, chunks)
    check(tag + 'the inventory came again', c.count('inventory_content') > was.inventory_content, c.count('inventory_content') - was.inventory_content)
  }
  // The game works: chat both ways, movement seen by the other.
  const ta = b.count('text'), tb = a.count('text'), mv = b.count('move_entity')
  a.say(`hello after update ${n}`)
  b.say(`hi back after update ${n}`)
  a.pos = { x: a.pos.x + 1.5, y: a.pos.y, z: a.pos.z }
  await sleep(1200)
  check(`update ${n}: chat from ${a.name} reaches ${b.name}`, b.since('text', ta).some(t => String(t.message).includes(`hello after update ${n}`)), b.since('text', ta).map(t => t.message))
  check(`update ${n}: chat from ${b.name} reaches ${a.name}`, a.since('text', tb).some(t => String(t.message).includes(`hi back after update ${n}`)), a.since('text', tb).map(t => t.message))
  check(`update ${n}: ${b.name} sees ${a.name} walk`, b.since('move_entity', mv).some(p => BigInt(p.runtime_entity_id) === a.rid), b.since('move_entity', mv).slice(0, 2))
  check(`update ${n}: nobody was dropped afterwards`, !a.bad.length && !b.bad.length, [a.bad, b.bad])
}

async function main() {
  check('the log names the server process', firstPid > 0, firstPid)
  const a = bot('BedOne')
  await a.ready
  const b = bot('BedTwo')
  await b.ready
  await sleep(1500)
  check('before: the bots see each other', a.since('add_player', 0).some(p => p.username === 'BedTwo') && b.since('add_player', 0).some(p => p.username === 'BedOne'))
  check('before: both got chunks', a.count('level_chunk') >= 20 && b.count('level_chunk') >= 20, [a.count('level_chunk'), b.count('level_chunk')])

  // (Answered only where there is the gems plugin and BedOne may use it.)
  const locks = () => (a.got.update_client_input_locks || []).map(p => Number(typeof p.locks === 'object' ? p.locks._value : p.locks))
  a.queue('command_request', { command: '/gems steer', origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
  await sleep(1000)
  const held = locks()
  await update(1, a, b)
  if (held.length) check('update 1: a player whom a plugin held still can walk again', held.join() === '80' && locks().join() === '80,0', locks())
  else console.log('(no gems plugin for BedOne: nobody was held still)')
  await update(2, a, b)

  // Someone new joins the newest process directly and meets the carried-over players.
  const na = a.count('add_player')
  const c = bot('BedNew')
  await c.ready
  await sleep(1500)
  check('a new player joins after the updates', !c.bad.length && c.count('level_chunk') >= 20, c.bad)
  check('the new player sees the carried-over players', ['BedOne', 'BedTwo'].every(n => c.since('add_player', 0).some(p => p.username === n)), c.since('add_player', 0).map(p => p.username))
  check('a carried-over player sees the new one', a.since('add_player', na).some(p => p.username === 'BedNew'))

  // Leaving through the relays reaches the game.
  const lists = c.count('player_list')
  clearInterval(b.timer)
  b.removeAllListeners('close')
  b.disconnect()
  await sleep(1500)
  if (!enc) check('a carried-over player leaving is seen by the others', c.since('player_list', lists).some(p => [].concat(p.records || []).some(r => r.type === 'remove')), c.since('player_list', lists))
  check('the other carried-over player is still connected', !a.bad.length, a.bad)

  const ok = results.filter(r => r[1]).length
  console.log(`${ok}/${results.length} passed`)
  for (const x of [a, c]) { clearInterval(x.timer); x.removeAllListeners('close'); x.disconnect() }
  setTimeout(() => process.exit(ok === results.length ? 0 : 1), 400)
}
main().catch(e => { console.log('FAIL script error', e); process.exit(1) })
