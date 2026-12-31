// Bedrock display and interaction entities against a creative-mode Flint with RCON on
// (Geyser's mapping; Bedrock has neither entity): a text display is an armor stand at no
// size with a text shape fastened to it (the PrimitiveShapes packet, decoded here by hand
// in gophertunnel v1.64.1's layout, since the protocol library has an older one), and a
// change of its data sends a new shape; an interaction is an invisible armor stand with the
// interaction's box (at most 64 high), hitting and using it is noted on the entity, and a
// responding one swings the player's arm; a block display is a falling block that does not
// fall, at the middle of its block; one that is turned or stretched and an item display are
// held up by an entity of Flint's own, put in place by its properties, or for a client without
// Flint's packs by an invisible fox, put in place by animations; a shown name is an armor
// stand of its own; markers and empty item displays are not sent at all; a killed text
// display takes its shape along.
// usage: node bdisplay.js <bedrock port> <rcon port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const port = +process.argv[2], rconPort = +process.argv[3], rconPass = process.argv[4] || 'parity'
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail === undefined ? '' : detail]) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 500) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

function rconClient() {
  const s = net.connect(rconPort, '127.0.0.1')
  let buf = Buffer.alloc(0), id = 0
  const waiting = new Map()
  s.on('data', d => {
    buf = Buffer.concat([buf, d])
    while (buf.length >= 4 && buf.length >= buf.readInt32LE(0) + 4) {
      const n = buf.readInt32LE(0), rid = buf.readInt32LE(4), body = buf.slice(12, n + 2).toString()
      buf = buf.slice(n + 4)
      const w = waiting.get(rid)
      if (w) { waiting.delete(rid); w(body) }
    }
  })
  const send = (kind, text) => new Promise(resolve => {
    const b = Buffer.from(text + '\0\0'), h = Buffer.alloc(12)
    h.writeInt32LE(b.length + 8, 0); h.writeInt32LE(++id, 4); h.writeInt32LE(kind, 8)
    waiting.set(id, resolve); s.write(Buffer.concat([h, b]))
  })
  return { login: () => send(3, rconPass), cmd: t => send(2, t), close: () => s.end() }
}
const after = (t, mark) => String(t).split(mark)[1]

// ---- PrimitiveShapes (id 328) in gophertunnel v1.64.1's layout. ----
function decodeShapes(b) {
  const o = { i: 0 }
  const uv = () => { let v = 0n, s = 0n, x; do { x = b[o.i++]; v |= BigInt(x & 0x7f) << s; s += 7n } while (x & 0x80); return v }
  const zz = () => { const u = uv(); return (u >> 1n) ^ -(u & 1n) }
  const f32 = () => { const v = b.readFloatLE(o.i); o.i += 4; return v }
  const vec = () => ({ x: f32(), y: f32(), z: f32() })
  const bool = () => b[o.i++] !== 0
  const opt = f => bool() ? f() : undefined
  const colour = () => { const v = b.readInt32BE(o.i); o.i += 4; return { a: v & 255, r: (v >>> 8) & 255, g: (v >>> 16) & 255, b: (v >>> 24) & 255 } }
  const str = () => { const n = Number(uv()); const s = b.slice(o.i, o.i + n).toString(); o.i += n; return s }
  const header = Number(uv())
  if ((header & 0x3ff) !== 328) throw new Error('not PrimitiveShapes')
  const out = []
  for (let n = Number(uv()); n > 0; n--) {
    const s = { id: uv() }
    s.type = opt(() => b[o.i++])
    s.location = opt(vec)
    s.scale = opt(f32)
    s.rotation = opt(vec)
    s.timeLeft = opt(f32)
    s.maxDistance = opt(f32)
    s.colour = opt(colour)
    s.dimension = opt(() => Number(zz()))
    s.attached = opt(zz)
    s.dataType = Number(uv())
    if (s.dataType === 2) {
      s.text = str(); s.useRotation = bool(); s.background = opt(colour); s.lineGap = f32()
      s.depthTest = bool(); s.backface = bool(); s.backfaceText = bool()
    } else if (s.dataType !== 0) throw new Error('unexpected shape data ' + s.dataType)
    out.push(s)
  }
  if (o.i !== b.length) throw new Error(`PrimitiveShapes: ${b.length - o.i} bytes left over`)
  return out
}

const name = 'BedDisplay'
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = { shapes: [] }
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })
// The library would read packet 328 the old way: take it before it does.
const readPacket = c.readPacket.bind(c)
c.readPacket = buf => {
  let h = 0, s = 0, i = 0, x
  do { x = buf[i++]; h |= (x & 0x7f) << s; s += 7 } while (x & 0x80 && i < 5)
  if ((h & 0x3ff) !== 328) return readPacket(buf)
  try { got.shapes.push(...decodeShapes(buf)) } catch (e) { results.push(['shapes decode', false, e.message]) }
}

const st = { pos: null }
let tick = 0n
function input() {
  c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: st.pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  })
}

function finish() {
  let ok = true
  for (const [n, pass, v] of results) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (v === '' ? '' : ' ' + v)); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}

c.once('spawn', async () => {
  const sg = got.start_game[0]
  c.queue('set_local_player_as_initialized', { runtime_entity_id: sg.runtime_entity_id })
  const me = BigInt(sg.runtime_entity_id)
  st.pos = { ...sg.player_position }
  setInterval(input, 50)
  const rcon = rconClient()
  await rcon.login()
  await sleep(1200)
  const fx = Math.floor(sg.player_position.x), fy = Math.round(sg.player_position.y - 1.62), fz = Math.floor(sg.player_position.z)
  await rcon.cmd(`op ${name}`)
  await rcon.cmd(`gamemode creative ${name}`)
  await rcon.cmd('gamerule spawn_mobs false')
  await rcon.cmd('gamerule spawn_monsters false')
  await rcon.cmd('kill @e[type=!player]')
  await rcon.cmd(`fill ${fx - 4} ${fy} ${fz - 4} ${fx + 8} ${fy + 4} ${fz + 8} air`)
  await rcon.cmd(`fill ${fx - 4} ${fy - 1} ${fz - 4} ${fx + 8} ${fy - 1} ${fz + 8} stone`)
  await rcon.cmd(`tp ${name} ${fx + 0.5} ${fy} ${fz + 0.5}`)
  await sleep(600)
  st.pos = { x: fx + 0.5, y: fy + 1.62, z: fz + 0.5 }

  const meta = (p, key) => { const m = (p.metadata || []).find(m => m.key === key); return m && m.value }
  const count = n => (got[n] || []).length
  const since = (n, from) => (got[n] || []).slice(from)
  const datas = id => (got.set_entity_data || []).filter(p => BigInt(p.runtime_entity_id) === id)
  const lastData = (id, key) => { const m = datas(id).flatMap(p => p.metadata).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
  const moves = id => (got.move_entity || []).filter(p => BigInt(p.runtime_entity_id) === id)
  const data = async (sel, path) => after(await rcon.cmd(`data get entity ${sel} ${path}`), 'entity data: ')
  const near = (a, b, e) => Math.abs(a - b) < (e || 1e-3)
  const id = p => p && BigInt(p.runtime_id)
  const shapesOf = (eid, from) => got.shapes.slice(from || 0).filter(s => s.id === eid)
  // Summon one (at exactly x, z: whole numbers would be moved to the block's middle);
  // returns its add_entity packet, the one nearest to where it was put.
  const summon = async (kind, x, z, nbt) => {
    const n = count('add_entity')
    await rcon.cmd(`summon ${kind} ${x.toFixed(2)} ${fy} ${z.toFixed(2)} ${nbt || '{}'}`)
    await sleep(500)
    const d = q => Math.hypot(q.position.x - x, q.position.z - z)
    return since('add_entity', n).filter(q => d(q) < 1.5).sort((a, b) => d(a) - d(b))[0]
  }
  const use = (eid, action) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: eid, action_type: action, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: st.pos, click_pos: { x: 0, y: 0, z: 0 } } } })

  // ---- Text displays. ----
  const [tx, tz] = [fx + 2.5, fz + 3.5]
  let ns = got.shapes.length
  let p = await summon('text_display', tx, tz, '{text:"Hello",Tags:["t"]}')
  const t = id(p)
  check('a text display is an armor stand at its place', p && p.entity_type === 'minecraft:armor_stand' && near(p.position.x, tx) && near(p.position.y, fy) && near(p.position.z, tz), short(p && [p.entity_type, p.position]))
  check('at no size, with no box', p && meta(p, 'scale') === 0 && meta(p, 'boundingbox_width') === 0 && meta(p, 'boundingbox_height') === 0, short(p && [meta(p, 'scale'), meta(p, 'boundingbox_width'), meta(p, 'boundingbox_height')]))
  let sh = shapesOf(t, ns).pop()
  check('its text is a text shape fastened to it', sh && sh.type === 4 && sh.attached === t && sh.text === 'Hello' && sh.dimension === 0, short(sh))
  check('placed and sized the way Java draws one line', sh && near(sh.location.x, 0) && near(sh.location.y, 0.225) && near(sh.location.z, 0) && near(sh.scale, 0.25 / 0.266071429, 1e-4), short(sh && [sh.location, sh.scale]))
  check('fixed text keeps its turn; seen from 64 blocks; Java\'s default background', sh && sh.useRotation && sh.maxDistance === 64 && sh.background && sh.background.a === 64 && sh.background.r === 0 && sh.depthTest, short(sh && [sh.useRotation, sh.maxDistance, sh.background, sh.depthTest]))
  ns = got.shapes.length
  const na = count('add_entity'), nr = count('remove_entity')
  await rcon.cmd('data merge entity @e[tag=t,limit=1] {text:"Changed",billboard:"center",see_through:1b,background:-16776961}')
  await sleep(500)
  sh = shapesOf(t, ns).pop()
  check('a change of its data sends a new shape, the same actor', sh && sh.text === 'Changed' && count('add_entity') === na && count('remove_entity') === nr, short(sh))
  check('billboarded text turns to the camera; see-through and its own background', sh && !sh.useRotation && !sh.depthTest && sh.background && sh.background.a === 255 && sh.background.b === 255, short(sh && [sh.useRotation, sh.depthTest, sh.background]))
  p = await summon('text_display', tx + 2, tz, '{text:"one two three four five",line_width:50,Tags:["w"]}')
  sh = shapesOf(id(p)).pop()
  check('long text breaks into lines where Java would', sh && sh.text.split('\n').length === 3 && sh.text.startsWith('one two'), short(sh && sh.text))
  check('and the anchor moves for them', sh && near(sh.location.y, 0.25 * 3 - 0.025 - 0.125 * 2), short(sh && sh.location))
  ns = got.shapes.length
  await rcon.cmd('kill @e[tag=t]')
  await sleep(500)
  sh = shapesOf(t, ns).pop()
  check('a killed text display takes its shape along', sh && sh.type === undefined && sh.dataType === 0 && (got.remove_entity || []).some(q => BigInt(q.entity_id_self) === t), short(sh))
  await rcon.cmd('kill @e[type=text_display]')

  // ---- Interactions. ----
  const [ix, iz] = [fx + 2.5, fz + 0.5]
  p = await summon('interaction', ix, iz, '{width:2f,height:3f,response:1b,Tags:["i"]}')
  const it = id(p)
  check('an interaction is an invisible armor stand', p && p.entity_type === 'minecraft:armor_stand' && meta(p, 'flags') && meta(p, 'flags').invisible, short(p && [p.entity_type, meta(p, 'flags')]))
  check('with the interaction\'s box', p && near(meta(p, 'boundingbox_width'), 2) && near(meta(p, 'boundingbox_height'), 3) && near(meta(p, 'scale'), 1), short(p && [meta(p, 'boundingbox_width'), meta(p, 'boundingbox_height')]))
  p = await summon('interaction', ix + 3, iz, '{height:100f}')
  check('a very tall one is 64 high on Bedrock', p && near(meta(p, 'boundingbox_height'), 64), short(p && meta(p, 'boundingbox_height')))
  use(it, 'attack')
  await sleep(500)
  check('hitting it is noted on the entity', /\[I;/.test(await data('@e[tag=i,limit=1]', 'attack.player') || '') && (await data('@e[tag=i,limit=1]', 'Pos')) !== undefined, short(await data('@e[tag=i,limit=1]', 'attack')))
  const nanim = count('animate')
  use(it, 'interact')
  await sleep(500)
  check('using it is noted too', /\[I;/.test(await data('@e[tag=i,limit=1]', 'interaction.player') || ''), short(await data('@e[tag=i,limit=1]', 'interaction')))
  check('a responding interaction swings the player\'s arm', since('animate', nanim).some(q => BigInt(q.runtime_entity_id) === me && (q.action_id === 'swing_arm' || q.action_id === 1)), short(since('animate', nanim)))
  await rcon.cmd('kill @e[type=interaction]')

  // ---- Block displays. ----
  const [bx, bz] = [fx - 2, fz + 2]
  // Stone's block id as Mojang's server gives it (src/assets/bedrock_item_blocks.txt).
  const STONE = 2150698529 | 0
  p = await summon('block_display', bx, bz, '{block_state:"minecraft:stone",Tags:["b"]}')
  const bd = id(p)
  check('a block display is a falling block', p && p.entity_type === 'minecraft:falling_block', short(p && p.entity_type))
  check('of its block', p && meta(p, 'variant') === STONE, short(p && meta(p, 'variant')))
  check('at the middle of the block Java draws, full size, not falling', p && near(p.position.x, bx + 0.5) && near(p.position.y, fy) && near(p.position.z, bz + 0.5) && near(meta(p, 'scale'), 1) && !meta(p, 'flags').affected_by_gravity && meta(p, 'flags').no_ai,
    short(p && [p.position, meta(p, 'scale'), meta(p, 'flags')]))
  // (Bedrock never moves a falling block that does not fall: it comes anew, by a second number.)
  const second = bd ^ 0x20000000n
  await rcon.cmd('data merge entity @e[tag=b,limit=1] {transformation:{translation:[0f,1f,0f],left_rotation:[0f,0f,0f,1f],scale:[1f,1f,1f],right_rotation:[0f,0f,0f,1f]}}')
  await sleep(500)
  const mv = (got.add_entity || []).find(q => id(q) === second)
  const went = i => (got.remove_entity || []).some(q => BigInt(q.entity_id_self) === i)
  check('moved by its translation, it comes anew and the old one goes', mv && near(mv.position.y, fy + 1) && near(mv.position.x, bx + 0.5) && meta(mv, 'variant') === STONE && went(bd) && !went(second), short(mv && mv.position))
  await rcon.cmd('data merge entity @e[tag=b,limit=1] {transformation:{translation:[0f,1f,0f],left_rotation:[0f,0.38268343f,0f,0.9238795f],scale:[1f,1f,1f],right_rotation:[0f,0f,0f,1f]}}')
  await sleep(500)
  // Flint's own entity holds things up for clients that take its packs, a fox for others.
  const holds = q => q && ['flint:hand', 'minecraft:fox'].includes(q.entity_type)
  const own = q => q && q.entity_type === 'flint:hand'
  const holders = () => (got.add_entity || []).filter(holds)
  const told = (i, n) => since('set_entity_data', n).filter(q => BigInt(q.runtime_entity_id) === i).map(q => q.properties).filter(q => q.floats.length + q.ints.length)
  const playing = i => (got.animate_entity || []).filter(q => q.runtime_entity_ids.some(r => BigInt(r) === i))
  const fox = holders().pop()
  check('turned, what holds things takes its place', fox && id(fox) === bd && went(second), short(fox && fox.entity_type))
  check('unseen, with no box, in the middle of the block', fox && meta(fox, 'flags').invisible === !own(fox) && !meta(fox, 'flags').affected_by_gravity && meta(fox, 'boundingbox_width') === 0 && near(fox.position.y, fy + 1.5), short(fox && [fox.position, meta(fox, 'flags')]))
  check('it holds the block', (got.mob_equipment || []).some(q => BigInt(q.runtime_entity_id) === bd && q.item.network_id !== 0), short((got.mob_equipment || []).pop()))
  if (own(fox)) check('and has the properties that put it in place', fox.properties.ints.length === 3 && fox.properties.floats.length === 28 && !playing(bd).length, short(fox.properties))
  else check('and plays the animations that put it in place', playing(bd).length >= 6 && playing(bd).slice(-1)[0].stop_condition.includes('v.swelling_scale1='), short(playing(bd).slice(-1)))
  await rcon.cmd('data merge entity @e[tag=b,limit=1] {transformation:{translation:[0f,0f,0f],left_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],right_rotation:[0f,0f,0f,1f]}}')
  await sleep(500)
  p = (got.add_entity || []).filter(q => id(q) === bd).pop()
  check('unturned and twice the size, it is a falling block of twice the size', p && p.entity_type === 'minecraft:falling_block' && near(meta(p, 'scale'), 2), short(p && [p.entity_type, meta(p, 'scale')]))
  p = await summon('block_display', bx, bz + 3, '{block_state:"minecraft:stone",transformation:{translation:[0f,0f,0f],left_rotation:[0f,0f,0f,1f],scale:[1f,2f,1f],right_rotation:[0f,0f,0f,1f]}}')
  check('a stretched one is held up', holds(p), short(p && p.entity_type))

  // ---- Item displays. ----
  p = await summon('item_display', bx + 2, bz + 3, '{item:{id:"minecraft:apple"},CustomName:"Snack",CustomNameVisible:1b,Tags:["f"]}')
  const it2 = p && id(p)
  check('an item display is held up', holds(p) && (got.mob_equipment || []).some(q => BigInt(q.runtime_entity_id) === it2 && q.item.network_id !== 0), short(p && p.entity_type))
  const sign = (got.add_entity || []).filter(q => q.entity_type === 'minecraft:armor_stand').pop()
  check('its name is an armor stand of its own', sign && meta(sign, 'nametag') === 'Snack' && meta(sign, 'scale') === 0 && near(sign.position.y, p.position.y), short(sign && [meta(sign, 'nametag'), sign.position]))
  const nd = count('set_entity_data')
  await rcon.cmd('data merge entity @e[tag=f,limit=1] {start_interpolation:0,interpolation_duration:10,transformation:{translation:[0f,1f,0f],left_rotation:[0f,0f,0f,1f],scale:[1f,1f,1f],right_rotation:[0f,0f,0f,1f]}}')
  await sleep(400)
  // (Property 0 is how long it takes, 1 the count of changes, 8 how high the item is.)
  const glide = told(it2, nd).pop()
  if (own(p)) check('it glides when Java\'s does', glide && glide.floats.some(f => f.index === 0 && near(f.value, 0.5)) && glide.floats.some(f => f.index === 8 && near(f.value, 16)) && glide.ints.some(f => f.index === 1 && f.value === 1), short(glide))
  else check('it glides when Java\'s does', playing(it2).slice(-1)[0].stop_condition.includes('q.life_time'), short(playing(it2).slice(-1)))
  let ng = (got.remove_entity || []).length
  await rcon.cmd('kill @e[tag=f]')
  await sleep(400)
  check('killed, what holds it and the name go', since('remove_entity', ng).length === 2, short(since('remove_entity', ng)))

  // ---- Not sent. ----
  const n0 = count('add_entity')
  await rcon.cmd(`summon item_display ${fx + 1.5} ${fy} ${fz + 1.5} {Tags:["e"]}`)
  await rcon.cmd(`summon marker ${fx + 1.5} ${fy} ${fz + 2.5}`)
  await sleep(600)
  check('empty item displays and markers are not sent', count('add_entity') === n0, short(since('add_entity', n0).map(q => q.entity_type)))
  await rcon.cmd('item replace entity @e[tag=e] contents with apple')
  await sleep(400)
  check('given an item, a display comes', since('add_entity', n0).length === 1 && holds(since('add_entity', n0)[0]), short(since('add_entity', n0).map(q => q.entity_type)))
  if (!results.some(r => r[0] === 'no decode errors' || r[0] === 'shapes decode')) check('no decode errors', true)
  await rcon.cmd('kill @e[type=!player]')
  rcon.close()
  finish()
})
setTimeout(() => { check('finished in time', false); finish() }, 60000)
