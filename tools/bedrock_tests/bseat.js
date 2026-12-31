// The hearts of a mount on a Bedrock client's screen (SetHud, element 10): away while its player
// sits on something that isn't alive (a display is an armor stand or a fox to it), there on a horse,
// and never put back against /hud. Displays are what plugins let players sit on.
// A scripted client reads the packets but draws nothing.
// usage: node bseat.js <port> <rcon port> [rcon password]   (offline mode, flat world, operator rcon)
const bedrock = require('bedrock-protocol')
const net = require('net')
const [port, rport, rpass] = [+process.argv[2], +process.argv[3], process.argv[4] || 'x']
const NAME = 'Sitter', HEARTS = 10, SET_HUD = 308
const sleep = ms => new Promise(r => setTimeout(r, ms))
let bad = 0
const check = (what, ok, got) => { if (!ok) bad++; console.log(ok ? 'PASS' : 'FAIL', what, ok ? '' : JSON.stringify(got, (k, v) => typeof v === 'bigint' ? String(v) : v)) }

function rcon() {
  const s = net.connect(rport, '127.0.0.1'), waiting = new Map()
  let buf = Buffer.alloc(0), next = 1
  s.on('data', d => {
    buf = Buffer.concat([buf, d])
    while (buf.length >= 4 && buf.length >= 4 + buf.readInt32LE(0)) {
      const n = buf.readInt32LE(0), w = waiting.get(buf.readInt32LE(4))
      waiting.delete(buf.readInt32LE(4))
      if (w) w(buf.slice(12, 2 + n).toString())
      buf = buf.slice(4 + n)
    }
  })
  const send = (type, line) => new Promise(resolve => {
    const id = next++, body = Buffer.from(line), b = Buffer.alloc(14 + body.length)
    b.writeInt32LE(10 + body.length, 0); b.writeInt32LE(id, 4); b.writeInt32LE(type, 8); body.copy(b, 12)
    waiting.set(id, resolve); s.write(b)
  })
  return send(3, rpass).then(() => c => send(2, c))
}

// SetHud by hand: a list of elements, then hide (0) or put back (1).
function hud(raw) {
  let i = 0
  const uvar = () => { let v = 0, s = 0, x; do { x = raw[i++]; v += (x & 127) * 2 ** s; s += 7 } while (x & 128); return v }
  if ((uvar() & 1023) !== SET_HUD) return null
  const zz = () => { const v = uvar(); return v % 2 ? -(v + 1) / 2 : v / 2 }
  const parts = Array.from({ length: uvar() }, zz)
  return { parts, shown: zz() === 1 }
}

async function main() {
  const cmd = await rcon()
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: NAME, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  // What happened, in order: 'hide', 'show' and 'on', 'off' of links.
  let seen = [], hidden = false, me = null
  c.on('error', e => { if (!/Read error/.test(e && e.message)) { bad++; console.log('ERR', e && e.message) } })
  c.on('packet', d => {
    const { name, params: p } = d.data
    if (name === 'start_game') me = p
    if (name === 'set_entity_link') seen.push(p.link.type === 'none' || p.link.type === 0 ? 'off' : 'on')
    const h = d.buffer && hud(d.buffer)
    if (h && h.parts.includes(HEARTS)) { hidden = !h.shown; seen.push(h.shown ? 'show' : 'hide') }
  })
  await new Promise((ok, no) => { c.once('spawn', ok); setTimeout(() => no(new Error('no spawn after 20 s')), 20000) })
  c.queue('set_local_player_as_initialized', { runtime_entity_id: me.runtime_entity_id })
  await sleep(1500)
  const at = `execute at ${NAME} run summon`
  const ride = async (kind, nbt = '{Tags:["seat"]}') => {
    seen = []
    await cmd(`${at} ${kind} ~ ~ ~1 ${nbt}`); await sleep(300)
    const said = await cmd(`ride ${NAME} mount @e[tag=seat,limit=1]`); await sleep(400)
    return { said, seen: [...seen] }
  }
  const leave = async () => { await cmd(`ride ${NAME} dismount`); await sleep(300); await cmd('kill @e[tag=seat]'); await sleep(300) }
  await cmd('gamerule spawn_mobs false')

  const stool = '{Tags:["seat"],text:{text:""},background:0}'
  for (const [kind, nbt] of [['text_display', stool], ['item_display', '{Tags:["seat"],item:{id:"minecraft:stone",count:1}}'], ['block_display', '{Tags:["seat"],block_state:{Name:"minecraft:stone"}}'],
    ['interaction'], ['armor_stand'], ['minecart'], ['oak_boat']]) {
    const r = await ride(kind, nbt)
    check(`${kind}: the hearts go before the player sits`, hidden && r.seen.join() === 'hide,on', r)
    await leave()
    check(`${kind}: and are back after`, !hidden, seen)
  }
  for (const kind of ['horse', 'camel', 'pig', 'strider']) {
    const r = await ride(kind, '{Tags:["seat"],NoAI:1b,Tame:1b}')
    check(`${kind}: a mount keeps its hearts`, !hidden && r.seen.join() === 'on', r)
    await leave()
  }

  await ride('text_display', stool)
  await cmd(`${at} horse ~ ~ ~1 {Tags:["horse"],NoAI:1b,Tame:1b}`); await sleep(300)
  await cmd(`ride ${NAME} dismount`); await cmd(`ride ${NAME} mount @e[tag=horse,limit=1]`); await sleep(400)
  check('from a seat onto a horse: hearts', !hidden, seen)
  await leave(); await cmd('kill @e[tag=horse]')

  await ride('text_display', stool)
  await cmd('kill @e[tag=seat]'); await sleep(400)
  check('a seat that goes brings them back', !hidden, seen)

  await ride('text_display', stool)
  seen = []
  // (/hud is Bedrock's own: its players may say it, RCON not.)
  await cmd(`op ${NAME}`)
  const say = async line => {
    c.queue('command_request', { command: line, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(400)
  }
  await say('/hud @s reset horse_health')
  check('/hud reset does not bring a seat\'s hearts', hidden && !seen.includes('show'), seen)
  await say('/hud @s hide horse_health')
  await leave()
  await sleep(200)
  check('what /hud hid stays hidden after sitting', hidden, seen)
  await say('/hud @s reset horse_health')
  check('until /hud puts it back', !hidden, seen)

  console.log(bad ? `${bad} FAILED` : 'ALL PASS')
  process.exit(bad ? 1 : 0)
}
main().catch(e => { console.log('FAIL', e.message); process.exit(1) })
