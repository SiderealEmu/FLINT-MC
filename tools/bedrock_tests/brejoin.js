// Live updates that change what a Bedrock game is told only while it joins: the items, blocks and
// creatures of plugins. The new version sends such players to where they are, and their games join
// again by themselves; nobody is told that they left. Where the server is set not to
// (`bedrock_rejoin`), the update waits until they have left.
// usage: node brejoin.js <flint> <cache folder> <new folder> <port>
// It starts Flint itself, in the new folder (not on Windows: updates are asked for with SIGHUP).
const bedrock = require('bedrock-protocol')
const { spawn } = require('child_process')
const dgram = require('dgram')
const fs = require('fs')
const path = require('path')
const [flint, cache, dir] = process.argv.slice(2, 5).map(p => path.resolve(p))
const port = +process.argv[5]
const results = []
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
function check(name, ok, detail) { results.push(!!ok); console.log((ok ? 'PASS ' : 'FAIL ') + name + (ok || detail === undefined ? '' : '  ' + short(detail))) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
async function until(what, ms = 30000) { const end = Date.now() + ms; while (!what() && Date.now() < end) await sleep(50); return !!what() }
const text = name => { try { return fs.readFileSync(`${dir}/${name}`, 'utf8') } catch { return '' } }
const lamps = fs.readFileSync(path.join(__dirname, '../../plugin-sdk/js/examples/lamps.js'), 'utf8')

function settings(rejoin) {
  fs.writeFileSync(`${dir}/flint.toml`, `online_mode = false
level_type = "flat"
gamemode = "creative"
[java]
bind = "127.0.0.1:${port}"
[bedrock]
bind = "127.0.0.1:${port}"
lan_visibility = false
nethernet = false
[upgrade]
watch = true
bedrock_rejoin = ${rejoin}
`)
}
let more = 0
/** The program in place in one step; with something more at its end it is another one. */
function put() {
  fs.copyFileSync(flint, `${dir}/flint.new`)
  fs.appendFileSync(`${dir}/flint.new`, '\0'.repeat(++more))
  fs.renameSync(`${dir}/flint.new`, `${dir}/flint`)
}

// The game keeps its socket from one server to the next, so it comes back from the same port.
let from = 0
const socket = dgram.createSocket
dgram.createSocket = (...a) => { const s = socket(...a); if (from) { s.bind(from); from = 0 } return s }

/** A player whose game goes where it is sent, as the real one does. */
class Player {
  constructor(name, local) { Object.assign(this, { name, local, joins: 0, sent: [], heard: [], bad: [] }); this.join('127.0.0.1', port) }
  join(host, port) {
    const c = this.c = bedrock.createClient({ host, port, offline: true, username: this.name, raknetBackend: 'jsp-raknet', version: '1.26.70', skipPing: true, useRaknetWorkers: false })
    c.prependListener('connect_allowed', () => {
      const line = c.connection, go = line.connect
      line.connect = (...a) => { from = this.local; const r = go.apply(line, a); from = 0; return r }
    })
    c.on('packet', ({ data: { name, params } }) => {
      if (name === 'text') this.heard.push([params.message, ...(params.parameters || [])].join(' '))
      if (name === 'disconnect') this.bad.push(params)
      if (name === 'start_game') Object.assign(this, { start: params, blocks: params.block_properties.map(b => b.name) })
      if (name === 'transfer') { this.sent.push(params); clearInterval(this.timer); c.removeAllListeners(); c.on('error', () => {}); c.close(); setTimeout(() => this.join(params.server_address, params.port), 700) }
    })
    c.on('error', e => this.bad.push(`error ${e && e.message}`))
    c.on('close', () => this.bad.push('closed'))
    c.once('spawn', () => {
      this.joins++
      const at = this.at = { ...this.start.player_position }
      c.queue('set_local_player_as_initialized', { runtime_entity_id: this.start.runtime_entity_id })
      let tick = 0n
      this.timer = setInterval(() => {
        if (this.goes-- > 0) at.x += 0.2
        c.queue('player_auth_input', {
          pitch: 0, yaw: 0, position: at, move_vector: { x: 0, z: 0 }, head_yaw: 0,
          input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
          interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
          analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
        })
      }, 50)
    })
  }
  leave() { clearInterval(this.timer); this.c.removeAllListeners(); this.c.on('error', () => {}); this.c.disconnect() }
}

async function main() {
  fs.mkdirSync(`${dir}/plugins`, { recursive: true })
  fs.cpSync(cache, `${dir}/cache`, { recursive: true })
  put()
  settings(false)
  const log = fs.openSync(`${dir}/server.log`, 'w')
  const server = spawn('./flint', ['flint.toml'], { cwd: dir, stdio: ['ignore', log, log] })
  const pid = () => +([...text('server.log').matchAll(/\(process (\d+)\)/g)].pop() || [0, server.pid])[1]
  process.on('exit', () => { try { process.kill(pid(), 'SIGTERM') } catch {} })
  await until(() => text('server.log').includes('Flint ready'), 60000)
  const said = async (what, ms) => { const from = text('live-updates.log').length; what(); await until(() => /\] Update(d to| failed)/.test(text('live-updates.log').slice(from)), ms); return text('live-updates.log').slice(from).trim() }

  const a = new Player('BedOne', 0)
  await until(() => a.joins === 1)
  a.goes = 20
  const b = new Player('BedTwo', port + 1)
  await until(() => b.joins === 1)
  await sleep(1500)
  check('two players are here', a.joins === 1 && b.joins === 1 && !a.blocks.includes('lamps:lamp'), [a.joins, b.joins, a.bad, b.bad])

  // Set not to send anybody: a new version with other blocks waits until they have left.
  fs.writeFileSync(`${dir}/plugins/lamps.js`, lamps)
  let line = await said(put)
  check('a plugin brings blocks, and nobody may be sent away: refused', /Update failed/.test(line) && /lamps:/.test(line) && /Bedrock players/.test(line) && /tries again by itself/.test(line), line)
  await sleep(500)
  check('both stayed', !a.bad.length && !b.bad.length && !a.sent.length, [a.bad, b.bad])
  b.leave()
  await sleep(1000)
  check('one left: the other still stands in the way', !/\] Updated to/.test(text('live-updates.log')))
  line = await said(() => a.leave())
  check('the last one leaves, and the update goes on by itself', /\] Updated to/.test(line), line)

  // From here on they may be.
  settings(true)
  line = await said(() => process.kill(pid(), 'SIGHUP'))
  const c = new Player('BedOne', 0)
  await until(() => c.joins === 1)
  c.goes = 20
  const d = new Player('BedTwo', port + 1)
  await until(() => d.joins === 1)
  await sleep(1500)
  check('they are told of the blocks as they join', c.blocks.includes('lamps:lamp') && d.blocks.includes('lamps:lamp'), c.blocks)

  line = await said(() => process.kill(pid(), 'SIGHUP'))
  await sleep(1500)
  check('nothing changed: both go on in their connection', /\] Updated to/.test(line) && !/told anew/.test(line) && !c.sent.length && !d.sent.length && !c.bad.length && !d.bad.length, [line, c.bad, d.bad])

  fs.unlinkSync(`${dir}/plugins/lamps.js`)
  line = await said(() => process.kill(pid(), 'SIGHUP'))
  await sleep(1500)
  check('the blocks go: what is left is what it was, and both go on', /\] Updated to/.test(line) && !/told anew/.test(line) && !c.sent.length && !d.sent.length && !c.bad.length && !d.bad.length, [line, c.bad, d.bad])

  for (const [what, file, block] of [['they come back', 'lamps.js', 'lamps:lamp'], ['others come', 'ahead.js', 'ahead:lamp']]) {
    const was = [c, d].map(p => [p.joins, p.sent.length, { ...p.at }, p.heard.length]), at = text('server.log').length
    fs.writeFileSync(`${dir}/plugins/${file}`, lamps)
    line = await said(() => process.kill(pid(), 'SIGHUP'))
    check(`${what}: the update goes ahead, and says who is told anew`, /\] Updated to/.test(line) && /2 player\(s\) stayed connected, 2 of whom are told anew/.test(line), line)
    await until(() => [c, d].every((p, i) => p.joins > was[i][0]), 20000)
    await sleep(2500)
    for (const [p, [joins, sent, pos, heard]] of [[c, was[0]], [d, was[1]]]) {
      check(`${what}: ${p.name} was sent to where they came from`, p.sent.length === sent + 1 && p.sent.at(-1).server_address === '127.0.0.1' && p.sent.at(-1).port === port, p.sent)
      check(`${what}: ${p.name}'s game joined again, once, and stays`, p.joins === joins + 1 && !p.bad.length, [p.joins, p.bad])
      check(`${what}: ${p.name}'s game knows the blocks of now`, p.blocks.includes('lamps:lamp') && p.blocks.includes(block), p.blocks)
      const now = p.start.player_position
      check(`${what}: ${p.name} stands where they stood`, Math.hypot(now.x - pos.x, now.y - pos.y, now.z - pos.z) < 0.5, [pos, now])
      check(`${what}: nobody tells ${p.name} that somebody left or joined`, !p.heard.slice(heard).some(t => /multiplayer\.player|the game/.test(t)), p.heard.slice(heard))
    }
    const lines = text('server.log').slice(at).split('\n').filter(l => /(left|joined) the game/.test(l))
    check(`${what}: nor does the server's log`, !lines.length, lines)
  }

  // They are here like everybody else afterwards.
  const heard = c.heard.length
  d.leave()
  await until(() => c.heard.length > heard, 5000)
  check('who leaves later has left', c.heard.slice(heard).some(t => /left/.test(t)), c.heard.slice(heard))
  c.leave()
  const ok = results.filter(Boolean).length
  console.log(`${ok}/${results.length} passed`)
  process.exit(ok === results.length ? 0 : 1)
}
main().catch(e => { console.log('FAIL script error', e); process.exit(1) })
